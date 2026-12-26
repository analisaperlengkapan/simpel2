//! IAM API error handling

use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Serialize;

use authenc_types::AuthencError;

/// Error response JSON structure
#[derive(Debug, Serialize)]
pub struct ErrorResponse {
    pub error: String,
    pub message: String,
}

/// API error wrapper that implements IntoResponse
pub struct ApiError(pub AuthencError);

impl From<AuthencError> for ApiError {
    fn from(err: AuthencError) -> Self {
        ApiError(err)
    }
}

/// The `error` field is client-visible; never include internal payloads such as
/// PostgreSQL relation/constraint names.
fn public_error(err: &AuthencError) -> String {
    match err {
        AuthencError::DatabaseError(_)
        | AuthencError::CryptoError(_)
        | AuthencError::ConfigError(_)
        | AuthencError::InternalError(_) => "internal_error".to_string(),
        other => format!("{other:?}"),
    }
}

/// The HTTP status each error answers with. Shared with the gRPC service, which
/// maps it to a gRPC code, so the two transports cannot classify an error
/// differently.
pub(crate) fn http_status(err: &AuthencError) -> StatusCode {
    match err {
        AuthencError::AuthenticationFailed(_)
        | AuthencError::InvalidCredentials
        | AuthencError::InvalidToken(_)
        | AuthencError::TokenExpired
        | AuthencError::InvalidMfaCode
        | AuthencError::MfaRequired
        | AuthencError::Unauthorized(_) => StatusCode::UNAUTHORIZED,
        AuthencError::AuthorizationFailed(_)
        | AuthencError::UserDisabled
        | AuthencError::AccountLocked { .. }
        | AuthencError::RealmDisabled => StatusCode::FORBIDDEN,
        AuthencError::UserNotFound(_)
        | AuthencError::RealmNotFound(_)
        | AuthencError::ClientNotFound(_)
        | AuthencError::SessionNotFound(_)
        | AuthencError::NotFound(_) => StatusCode::NOT_FOUND,
        AuthencError::ValidationError(_)
        | AuthencError::WebAuthnError(_)
        | AuthencError::OAuth2Error(_) => StatusCode::BAD_REQUEST,
        AuthencError::Conflict(_)
        | AuthencError::UsernameAlreadyExists(_)
        | AuthencError::EmailAlreadyExists(_) => StatusCode::CONFLICT,
        AuthencError::RateLimitExceeded => StatusCode::TOO_MANY_REQUESTS,
        AuthencError::NotImplemented(_) => StatusCode::NOT_IMPLEMENTED,
        AuthencError::DatabaseError(_)
        | AuthencError::CryptoError(_)
        | AuthencError::ConfigError(_)
        | AuthencError::InternalError(_) => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = http_status(&self.0);
        let message = if status == StatusCode::INTERNAL_SERVER_ERROR {
            "Internal server error".to_string()
        } else {
            self.0.to_string()
        };

        let error_response = ErrorResponse {
            error: public_error(&self.0),
            message,
        };

        (status, Json(error_response)).into_response()
    }
}

/// Result type alias for IAM API handlers
pub type ApiResult<T> = std::result::Result<T, ApiError>;

#[cfg(test)]
mod tests {
    use super::public_error;
    use authenc_types::AuthencError;

    #[test]
    fn database_details_are_not_exposed() {
        let error = public_error(&AuthencError::database(
            "Query failed: 42P01: relation \"authenc.secret\" does not exist",
        ));
        assert_eq!(error, "internal_error");
        assert!(!error.contains("authenc.secret"));
    }

    #[test]
    fn client_errors_keep_their_message() {
        let error = public_error(&AuthencError::conflict("admin terakhir"));
        assert!(error.contains("admin terakhir"));
    }
}
