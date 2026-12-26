use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use lib_perlengkapan::response::ApiResponse;
use tonic::{Code, Status};

use crate::shared::error::{AppError, AppResult};
use crate::shared::grpc::clients::{AuthencClient, OnBehalfOf};
use crate::shared::middleware::{BearerToken, Claims, ClientIp};

use super::models::{
    CreateIamUserRequest, IamUser, LookupPegawaiRequest, PegawaiLookup, SyncIamUserRequest,
};

/// Said when nothing answered a lookup: nothing changed, so simply try again.
const LOOKUP_TAK_TERJAWAB: &str =
    "Data pegawai sedang tidak dapat dibaca. Coba lagi beberapa saat lagi.";

/// Said when nothing answered a creation: authenc itself, or the employee data it
/// checks a NIP against. The account may exist: the answer can be lost after
/// authenc has saved it, so "try again" alone would be wrong.
const BUAT_TAK_TERJAWAB: &str = "Layanan identitas atau data pegawai tidak menjawab. \
     Periksa daftar pengguna sebelum mencoba lagi; akun mungkin sudah dibuat.";

/// Said when nothing answered a refresh. Repeating it is safe: it copies the same
/// data again.
const SINKRON_TAK_TERJAWAB: &str =
    "Layanan identitas atau data pegawai tidak menjawab. Coba lagi beberapa saat lagi.";

/// POST /iam/pegawai/lookup — one MySIMKARI employee by exact NIP.
///
/// `Claims` is only "somebody is signed in"; whether they may do this is
/// authenc's answer (see the module docs).
pub async fn lookup_pegawai(
    State(authenc): State<AuthencClient>,
    _claims: Claims,
    BearerToken(token): BearerToken,
    client_ip: ClientIp,
    Json(req): Json<LookupPegawaiRequest>,
) -> AppResult<Json<ApiResponse<PegawaiLookup>>> {
    let found = authenc
        .lookup_pegawai(&OnBehalfOf::new(token, client_ip.address()), req.nip)
        .await
        .map_err(|s| to_app_error(s, LOOKUP_TAK_TERJAWAB))?;
    Ok(Json(ApiResponse::success(
        found.into(),
        "Data pegawai ditemukan",
    )))
}

/// POST /iam/users — create the account of one MySIMKARI employee in authenc.
pub async fn create_user(
    State(authenc): State<AuthencClient>,
    _claims: Claims,
    BearerToken(token): BearerToken,
    client_ip: ClientIp,
    Json(req): Json<CreateIamUserRequest>,
) -> AppResult<(StatusCode, Json<ApiResponse<IamUser>>)> {
    let account = authenc
        .create_account(&OnBehalfOf::new(token, client_ip.address()), req.into())
        .await
        .map_err(|s| to_app_error(s, BUAT_TAK_TERJAWAB))?;
    Ok((
        StatusCode::CREATED,
        Json(ApiResponse::success(account.into(), "Akun berhasil dibuat")),
    ))
}

/// POST /iam/users/{id}/mysimkari — copy the employee's current MySIMKARI data into
/// the account.
pub async fn sync_user(
    State(authenc): State<AuthencClient>,
    _claims: Claims,
    BearerToken(token): BearerToken,
    client_ip: ClientIp,
    Path(id): Path<uuid::Uuid>,
    Json(req): Json<SyncIamUserRequest>,
) -> AppResult<Json<ApiResponse<IamUser>>> {
    let account = authenc
        .sync_account(&OnBehalfOf::new(token, client_ip.address()), id, req.nip)
        .await
        .map_err(|s| to_app_error(s, SINKRON_TAK_TERJAWAB))?;
    Ok(Json(ApiResponse::success(
        account.into(),
        "Data akun diperbarui dari MySIMKARI",
    )))
}

/// Answer the browser with the status and sentence authenc's REST console would
/// have given.
///
/// Only codes authenc sets deliberately keep their message. The text of an
/// "unavailable" can come from the transport or the mesh (addresses, English
/// connection errors), so it goes to the log and the person gets `unanswered`.
fn to_app_error(status: Status, unanswered: &str) -> AppError {
    let message = status.message().to_string();
    match status.code() {
        Code::InvalidArgument => AppError::BadRequest(message),
        Code::Unauthenticated => AppError::Authentication(message),
        Code::PermissionDenied => AppError::Authorization(message),
        Code::NotFound => AppError::NotFound(message),
        Code::AlreadyExists => AppError::Conflict(message),
        // `Cancelled` is what tonic's client reports when its own timer fires.
        Code::Unavailable | Code::DeadlineExceeded | Code::Cancelled => {
            tracing::error!("authenc IamAdminService did not answer: {status}");
            AppError::ServiceUnavailable(unanswered.to_string())
        }
        _ => AppError::Internal(format!("authenc IamAdminService: {status}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::response::IntoResponse;

    async fn answer(status: Status) -> (StatusCode, serde_json::Value) {
        let response = to_app_error(status, BUAT_TAK_TERJAWAB).into_response();
        let code = response.status();
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        (code, serde_json::from_slice(&body).unwrap())
    }

    /// The portal shows `message` as it is, so it must be the sentence authenc
    /// wrote, under the status the REST console used.
    #[tokio::test]
    async fn authencs_refusal_reaches_the_browser_unchanged() {
        for (status, http) in [
            (Status::invalid_argument("NIP wajib diisi."), 400),
            (Status::unauthenticated("Token has been revoked"), 401),
            (Status::permission_denied("Admin role required"), 403),
            (Status::not_found("NIP 1 tidak ditemukan."), 404),
            (Status::already_exists("NIP ini sudah memiliki akun."), 409),
        ] {
            let sentence = status.message().to_string();
            let (code, body) = answer(status).await;
            assert_eq!(code.as_u16(), http, "{sentence}");
            assert_eq!(body["message"], sentence);
        }
    }

    #[tokio::test]
    async fn an_unanswered_creation_tells_the_admin_to_check_first() {
        for status in [
            Status::unavailable("tcp connect error: 10.1.2.3:9088"),
            Status::deadline_exceeded("Timeout expired"),
            Status::cancelled("Timeout expired"),
        ] {
            let (code, body) = answer(status).await;
            assert_eq!(code, StatusCode::SERVICE_UNAVAILABLE);
            assert_eq!(body["message"], BUAT_TAK_TERJAWAB);
        }
    }

    #[tokio::test]
    async fn an_internal_failure_does_not_show_its_cause() {
        let (code, body) = answer(Status::internal("relation authenc.users")).await;
        assert_eq!(code, StatusCode::INTERNAL_SERVER_ERROR);
        assert!(!body.to_string().contains("authenc.users"), "{body}");
    }

    // ---- the whole way: browser request in, gRPC call out, answer back ----

    use std::sync::{Arc, Mutex};

    use axum::Router;
    use axum::body::{Body, Bytes};
    use axum::extract::Request;
    use axum::http::HeaderMap;
    use axum::routing::post;
    use http_body_util::{BodyExt, StreamBody};
    use prost::Message;
    use tower::ServiceExt;

    use crate::shared::grpc::clients::authenc::v1::{
        CreateAccountRequest, CreateAccountResponse, IamAccount, LookupPegawaiResponse,
        SyncAccountRequest, SyncAccountResponse,
    };

    /// One gRPC call as authenc received it.
    struct Heard {
        path: String,
        headers: HeaderMap,
        message: Bytes,
    }

    /// Stand-in for authenc: records every call and gives each the same answer.
    /// (Only client code is generated here, so it speaks the wire format itself:
    /// a five-byte prefix, the message, and the status in the trailers.)
    async fn fake_authenc(
        answer: Result<Vec<u8>, Status>,
    ) -> (AuthencClient, Arc<Mutex<Vec<Heard>>>) {
        let heard: Arc<Mutex<Vec<Heard>>> = Arc::default();
        let log = heard.clone();
        let service = Router::new().fallback(move |request: Request| {
            let (log, answer) = (log.clone(), answer.clone());
            async move {
                let (parts, body) = request.into_parts();
                let framed = body.collect().await.unwrap().to_bytes();
                log.lock().unwrap().push(Heard {
                    path: parts.uri.path().to_string(),
                    headers: parts.headers,
                    message: framed.slice(5..),
                });
                match answer {
                    Err(status) => status.into_http::<Body>(),
                    Ok(message) => {
                        let mut framed = vec![0];
                        framed.extend((message.len() as u32).to_be_bytes());
                        framed.extend(message);
                        let mut trailers = HeaderMap::new();
                        trailers.insert("grpc-status", "0".parse().unwrap());
                        let frames = [
                            http_body::Frame::data(Bytes::from(framed)),
                            http_body::Frame::trailers(trailers),
                        ];
                        axum::http::Response::builder()
                            .header("content-type", "application/grpc")
                            .body(Body::new(StreamBody::new(futures::stream::iter(
                                frames.map(Ok::<_, std::convert::Infallible>),
                            ))))
                            .unwrap()
                    }
                }
            }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(
            tonic::transport::Server::builder()
                .add_routes(tonic::service::Routes::from(service))
                .serve_with_incoming(tonic::transport::server::TcpIncoming::from(listener)),
        );
        (AuthencClient::connect_lazy(url).unwrap(), heard)
    }

    /// Send what the portal sends, as a signed-in person coming from `10.9.8.7`.
    async fn send(
        authenc: AuthencClient,
        path: &str,
        body: serde_json::Value,
    ) -> (StatusCode, serde_json::Value) {
        let app = Router::new()
            .route("/iam/users", post(create_user))
            .route("/iam/users/{id}/mysimkari", post(sync_user))
            .route("/iam/pegawai/lookup", post(lookup_pegawai))
            .with_state(authenc);
        let mut request = Request::post(path)
            .header("content-type", "application/json")
            .header("authorization", "Bearer token.of.admin")
            .body(Body::from(body.to_string()))
            .unwrap();
        // What `require_authentication` and the server's connect info leave behind.
        request
            .extensions_mut()
            .insert(Claims::with_roles(uuid::Uuid::nil(), "admin", ["admin"]));
        request
            .extensions_mut()
            .insert(axum::extract::ConnectInfo(std::net::SocketAddr::from((
                [10, 9, 8, 7],
                4321,
            ))));
        let response = app.oneshot(request).await.unwrap();
        let code = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (code, serde_json::from_slice(&bytes).unwrap())
    }

    #[track_caller]
    fn assert_on_behalf_of_the_admin(call: &Heard, method: &str) {
        assert_eq!(
            call.path,
            format!("/authenc.v1.IamAdminService/{method}"),
            "wrong method"
        );
        assert_eq!(call.headers["authorization"], "Bearer token.of.admin");
        assert_eq!(call.headers["x-simpel-client-ip"], "10.9.8.7");
    }

    #[tokio::test]
    async fn a_created_account_comes_back_as_the_portal_reads_it() {
        let answer = CreateAccountResponse {
            account: Some(IamAccount {
                id: "6f1c0a52-0000-0000-0000-000000000001".to_string(),
                username: "200000000000000009".to_string(),
                satker_code: "0300010".to_string(),
                enabled: true,
                require_password_change: true,
                ..Default::default()
            }),
        };
        let (authenc, heard) = fake_authenc(Ok(answer.encode_to_vec())).await;
        let (code, body) = send(
            authenc,
            "/iam/users",
            serde_json::json!({
                "password": "Sementara-2026!",
                "nip": "20000000 000000 0009",
            }),
        )
        .await;

        assert_eq!(code, StatusCode::CREATED);
        assert_eq!(body["success"], true);
        assert_eq!(body["data"]["id"], "6f1c0a52-0000-0000-0000-000000000001");
        assert_eq!(body["data"]["satker_code"], "0300010");
        assert_eq!(body["data"]["require_password_change"], true);
        assert_eq!(body["data"]["roles"], serde_json::json!([]));
        assert!(!body.to_string().contains("Sementara-2026!"));

        let calls = heard.lock().unwrap();
        assert_eq!(calls.len(), 1);
        assert_on_behalf_of_the_admin(&calls[0], "CreateAccount");
        let sent = CreateAccountRequest::decode(calls[0].message.clone()).unwrap();
        assert_eq!(sent.password.as_deref(), Some("Sementara-2026!"));
        // Untouched: normalising the NIP is authenc's job, in one place.
        assert_eq!(sent.nip, "20000000 000000 0009");
    }

    /// Naming nobody is a mistake to report, not an account to make up.
    #[tokio::test]
    async fn an_account_without_a_nip_is_never_asked_for() {
        let (authenc, heard) = fake_authenc(Ok(Vec::new())).await;
        let app = Router::new()
            .route("/iam/users", post(create_user))
            .with_state(authenc);
        let mut request = Request::post("/iam/users")
            .header("content-type", "application/json")
            .header("authorization", "Bearer token.of.admin")
            .body(Body::from(r#"{"username":"budi","email":"budi@x.id"}"#))
            .unwrap();
        request
            .extensions_mut()
            .insert(Claims::with_roles(uuid::Uuid::nil(), "admin", ["admin"]));
        let response = app.oneshot(request).await.unwrap();
        assert!(response.status().is_client_error(), "{}", response.status());
        assert!(heard.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_refresh_names_the_account_and_only_the_nip_that_was_given() {
        const ID: &str = "6f1c0a52-0000-0000-0000-000000000001";
        let answer = SyncAccountResponse {
            account: Some(IamAccount {
                id: ID.to_string(),
                nama: Some("E2E Pegawai Bandung".to_string()),
                ..Default::default()
            }),
        };
        let (authenc, heard) = fake_authenc(Ok(answer.encode_to_vec())).await;
        let path = format!("/iam/users/{ID}/mysimkari");
        for body in [
            serde_json::json!({}),
            serde_json::json!({ "nip": "200000000000000009" }),
        ] {
            let (code, body) = send(authenc.clone(), &path, body).await;
            assert_eq!(code, StatusCode::OK);
            assert_eq!(body["data"]["nama"], "E2E Pegawai Bandung");
        }

        let calls = heard.lock().unwrap();
        let sent: Vec<_> = calls
            .iter()
            .map(|call| {
                assert_on_behalf_of_the_admin(call, "SyncAccount");
                SyncAccountRequest::decode(call.message.clone()).unwrap()
            })
            .collect();
        assert!(sent.iter().all(|s| s.user_id == ID));
        assert_eq!(sent[0].nip, None);
        assert_eq!(sent[1].nip.as_deref(), Some("200000000000000009"));
    }

    #[tokio::test]
    async fn a_lookup_answers_with_the_employee_and_the_account_check() {
        let answer = LookupPegawaiResponse {
            nip: "200000000000000009".to_string(),
            nama: "E2E Pegawai Bandung".to_string(),
            sudah_terdaftar: true,
            nip_account_count: 2,
            ..Default::default()
        };
        let (authenc, heard) = fake_authenc(Ok(answer.encode_to_vec())).await;
        let (code, body) = send(
            authenc,
            "/iam/pegawai/lookup",
            serde_json::json!({ "nip": "200000000000000009" }),
        )
        .await;

        assert_eq!(code, StatusCode::OK);
        assert_eq!(body["data"]["nama"], "E2E Pegawai Bandung");
        assert_eq!(body["data"]["sudah_terdaftar"], true);
        assert_eq!(body["data"]["nip_account_count"], 2);
        assert_on_behalf_of_the_admin(&heard.lock().unwrap()[0], "LookupPegawai");
    }

    /// The refusal is authenc's, so the call must reach it (that is where the
    /// `AUTHZ_FAILURE` row is written), once.
    #[tokio::test]
    async fn a_refusal_is_authencs_and_is_asked_for_once() {
        let refusal = Status::permission_denied("Khusus administrator IAM.");
        let (authenc, heard) = fake_authenc(Err(refusal)).await;
        let (code, body) = send(
            authenc,
            "/iam/users",
            serde_json::json!({ "nip": "200000000000000009" }),
        )
        .await;
        assert_eq!(code, StatusCode::FORBIDDEN);
        assert_eq!(body["message"], "Khusus administrator IAM.");
        assert_eq!(heard.lock().unwrap().len(), 1);
    }
}
