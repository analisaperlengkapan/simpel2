//! Audit events for every pakaian dinas activity.
//!
//! The module already wrote the two events that mattered most to the approval
//! chain (a validator's move and a profile import). Every other activity a
//! person performs — creating a campaign, editing a size, importing a roster,
//! exporting a report — changed data or moved it out of the system without
//! leaving a row in `perlengkapan.audit_log`. These helpers make that emission
//! one line at each call site and keep the vocabulary consistent:
//!
//! * `module` is always `pakaian_dinas`;
//! * `action_name` is `pakaian_dinas.<resource>.<verb>` (e.g.
//!   `pakaian_dinas.pengajuan.create`);
//! * the actor is the request's person (id + `Nama (NIP)`), under the role
//!   they acted with, and `metadata.roles` keeps every role the token held.

use crate::shared::middleware::Claims;
use lib_perlengkapan::audit::{AuditAction, AuditEvent};

pub const MODULE: &str = "pakaian_dinas";

/// What the trail shows for the caller: `Nama (NIP)`, else whichever is
/// known, else the login. Never the handler's `unknown` placeholder.
pub fn label(claims: &Claims) -> String {
    crate::shared::actor::label_of(claims).unwrap_or_else(|| claims.username.clone())
}

/// Build an audit event for an activity performed by `claims` under
/// `acting_role` — the role that actually authorized the handler.
///
/// Do not pass the token's primary role here. A dual-role administrator may
/// create a campaign as `validator_pusat` (the only role that endpoint accepts)
/// while their primary role is `admin`; recording `admin` would hide the row
/// from an `actor_role=validator_pusat` filter. Use
/// [`Claims::acting_role`] with the handler's allowed roles.
///
/// `resource_id` is the record the action touched, when there is one. `message`
/// is the human summary the audit page renders; do not put a person's NIP or a
/// full payload in it when a count will do (see `impor_profil`).
pub fn event(
    claims: &Claims,
    acting_role: &str,
    action: AuditAction,
    action_name: &str,
    resource_type: &str,
    resource_id: Option<String>,
    message: impl Into<String>,
) -> AuditEvent {
    let semua_peran: Vec<String> = claims.role_set().iter().map(str::to_string).collect();

    let mut event = AuditEvent::new(MODULE, action, resource_type)
        .actor(claims.user_id, label(claims))
        .action_name(action_name)
        .message(message)
        .metadata(serde_json::json!({
            "roles": semua_peran,
            "satker_code": claims.satker_code.clone(),
            "role_source": "acting",
        }));
    if !acting_role.trim().is_empty() {
        event = event.role(acting_role);
    }
    if let Some(id) = resource_id {
        event = event.resource_id(id);
    }
    event
}

/// An activity with no authorizing role (self-service profile edits, report
/// downloads). Record the primary role for identity, but mark it as primary so
/// an auditor does not mistake it for the role that authorized a policy gate.
pub fn event_primary(
    claims: &Claims,
    action: AuditAction,
    action_name: &str,
    resource_type: &str,
    resource_id: Option<String>,
    message: impl Into<String>,
) -> AuditEvent {
    let role = claims.acting_role(&[]);
    add_metadata(
        event(
            claims,
            &role,
            action,
            action_name,
            resource_type,
            resource_id,
            message,
        ),
        serde_json::json!({ "role_source": "primary" }),
    )
}

/// Merge `extra` into the event's metadata object, preserving the identity
/// fields the helper already set.
pub fn add_metadata(mut event: AuditEvent, extra: serde_json::Value) -> AuditEvent {
    match (&mut event.metadata, extra) {
        (Some(serde_json::Value::Object(base)), serde_json::Value::Object(extra)) => {
            base.extend(extra);
        }
        (slot, extra) => *slot = Some(extra),
    }
    event
}
