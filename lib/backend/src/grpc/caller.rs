//! The person behind a service-to-service gRPC call.
//!
//! mTLS says which SERVICE is calling. It does not say for whom. An operation
//! that only an administrator may perform therefore needs two more facts from
//! the service that received the browser's request:
//!
//! * the person's own access token, so the server that owns the decision
//!   verifies it itself instead of believing "I checked already";
//! * the address the person came from, because the peer address the server sees
//!   is the calling pod, and an audit row that names a pod names nobody.
//!
//! The two sides live in different crates and never share a type, so the
//! metadata keys and their parsing live here once: [`set_caller`] writes what
//! [`bearer_token`] and [`client_ip`] read.

use std::net::IpAddr;

use tonic::metadata::{MetadataMap, MetadataValue};

/// Metadata key of the person's credential, `Bearer <access token>`.
pub const AUTHORIZATION: &str = "authorization";

/// Metadata key of the person's address, resolved by the service the browser
/// called (see [`crate::client_ip`]); never copied from a request header.
pub const CLIENT_IP: &str = "x-simpel-client-ip";

/// The token holds a character that cannot travel in gRPC metadata, so it
/// cannot be a token authenc issued.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("access token is not valid gRPC metadata")]
pub struct InvalidToken;

/// Attach the caller to an outgoing request.
///
/// The token is marked sensitive: HPACK then never puts it in the connection's
/// header table, and tonic prints it as `Sensitive` in debug output.
pub fn set_caller(
    metadata: &mut MetadataMap,
    token: &str,
    client_ip: Option<IpAddr>,
) -> Result<(), InvalidToken> {
    let mut bearer =
        MetadataValue::try_from(format!("Bearer {token}")).map_err(|_| InvalidToken)?;
    bearer.set_sensitive(true);
    metadata.insert(AUTHORIZATION, bearer);
    if let Some(ip) = client_ip {
        let ip = MetadataValue::try_from(ip.to_string())
            .expect("an IP address is always printable ASCII");
        metadata.insert(CLIENT_IP, ip);
    }
    Ok(())
}

/// The caller's access token, when the request carries one.
pub fn bearer_token(metadata: &MetadataMap) -> Option<&str> {
    metadata
        .get(AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
        .filter(|token| !token.is_empty())
}

/// The caller's address, when the calling service knew it. A value that is not
/// an address is absence, not an error: it only decorates the audit row.
pub fn client_ip(metadata: &MetadataMap) -> Option<IpAddr> {
    metadata.get(CLIENT_IP)?.to_str().ok()?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_one_side_writes_the_other_side_reads() {
        let mut metadata = MetadataMap::new();
        let ip: IpAddr = "2001:db8::7".parse().unwrap();
        set_caller(&mut metadata, "aaa.bbb.ccc", Some(ip)).unwrap();
        assert_eq!(bearer_token(&metadata), Some("aaa.bbb.ccc"));
        assert_eq!(client_ip(&metadata), Some(ip));
    }

    #[test]
    fn an_unknown_address_is_left_out() {
        let mut metadata = MetadataMap::new();
        set_caller(&mut metadata, "t", None).unwrap();
        assert_eq!(client_ip(&metadata), None);
        assert!(metadata.get(CLIENT_IP).is_none());
    }

    #[test]
    fn a_missing_or_foreign_credential_is_no_token() {
        let mut metadata = MetadataMap::new();
        assert_eq!(bearer_token(&metadata), None);
        for value in ["Basic abc", "Bearer ", "bearer abc"] {
            metadata.insert(AUTHORIZATION, value.parse().unwrap());
            assert_eq!(bearer_token(&metadata), None, "{value:?}");
        }
    }

    #[test]
    fn an_address_that_does_not_parse_is_ignored() {
        let mut metadata = MetadataMap::new();
        metadata.insert(CLIENT_IP, "not-an-ip".parse().unwrap());
        assert_eq!(client_ip(&metadata), None);
    }

    #[test]
    fn a_token_that_cannot_be_metadata_is_refused_and_never_printed() {
        let mut metadata = MetadataMap::new();
        assert_eq!(set_caller(&mut metadata, "a\nb", None), Err(InvalidToken));
        set_caller(&mut metadata, "rahasia", None).unwrap();
        assert!(!format!("{metadata:?}").contains("rahasia"));
    }
}
