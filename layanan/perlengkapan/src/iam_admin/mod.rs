//! IAM admin console: the portal's REST door to authenc (#1214).
//!
//! A frontend may not call a core service. So the portal calls these routes and
//! this module calls authenc's gRPC `IamAdminService`. It forwards; it owns
//! nothing:
//!
//! * **No user master here.** Accounts and roles live in authenc, the IAM source
//!   of truth (`layanan/AGENTS.md`; see also the note in `admin/mod.rs`). There is
//!   no table, no cache and no copy of an account in this service.
//! * **No admin decision here.** The administrator's own access token travels with
//!   the call and authenc decides, with the same check as its REST console
//!   (permanent `admin` grant read from the database, revocation, MFA). Refusing
//!   here first would be weaker (the token's role says nothing about a grant that
//!   expires) and would lose the `AUTHZ_FAILURE` audit row authenc writes for a
//!   failed attempt.
//! * **The address travels too**, so authenc's audit row names the administrator's
//!   address and not this pod's.
//!
//! Every route sits under `/iam`: the gateway can restrict that prefix to the
//! administrators' network together with authenc's `/api/v1/iam`
//! (`infra/helm/simpel/templates/istio/iam-allowlist.yaml`).

pub mod handlers;
pub mod models;

pub use handlers::{create_user, lookup_pegawai, sync_user};
