// ============================================================================
// Workflow Engine Module
// Description: Core workflow engine for state transitions and approval validation
// Requirements: REQ-W004, REQ-W005
// ============================================================================

use crate::workflow::config::WorkflowConfig;
use chrono::{DateTime, Utc};
use deadpool_postgres::Pool;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use uuid::Uuid;

/// The engine's own internal actor (the scheduled expiry sweeper, system-side
/// completion steps, and the audited break-glass path). It is the only role
/// that bypasses a state's required role.
///
/// It is **not** a role a person can hold: `Claims` refuses to carry it out of a
/// token (see `shared::middleware::RESERVED_ROLES`), because roles are database
/// rows in authenc and nothing else would stop someone minting one by that name.
pub const INTERNAL_ACTOR_ROLE: &str = "system";

/// Workflow engine error types
#[derive(Debug, thiserror::Error)]
pub enum WorkflowError {
    #[error("Invalid state: {0}")]
    InvalidState(String),

    #[error("Invalid transition from {from} to {to}")]
    InvalidTransition { from: String, to: String },

    #[error("Insufficient permissions: required role {required_role}")]
    InsufficientPermissions { required_role: String },

    #[error("Entity not found: {0}")]
    EntityNotFound(Uuid),

    #[error("Database error: {0}")]
    DatabaseError(#[from] tokio_postgres::Error),

    #[error("Pool error: {0}")]
    PoolError(#[from] deadpool_postgres::PoolError),

    #[error("Authenc client error: {0}")]
    AuthencError(String),

    #[error("Notification error: {0}")]
    NotificationError(String),

    #[error("Audit error: {0}")]
    AuditError(String),
}

pub type Result<T> = std::result::Result<T, WorkflowError>;

/// What an engine refusal means to the caller.
///
/// Both services used to wrap every engine error in `AppError::Internal`, so a role that was
/// simply not allowed to make a move ("Insufficient permissions: required role operator_satker")
/// came back as HTTP 500 "An internal error occurred": the screen could not tell a refusal from a
/// crash, and an on-call reading the logs saw an ERROR for something that worked as designed. A
/// refusal is an answer to the request, so it keeps its own status; only what really is a fault
/// stays a 500.
impl From<WorkflowError> for crate::shared::error::AppError {
    fn from(e: WorkflowError) -> Self {
        use crate::shared::error::AppError;
        match e {
            WorkflowError::InsufficientPermissions { required_role } => AppError::Authorization(
                format!("Aksi ini hanya dapat dilakukan oleh peran {required_role}"),
            ),
            WorkflowError::InvalidTransition { from, to } => AppError::BadRequest(format!(
                "Perpindahan status dari {from} ke {to} tidak diperbolehkan"
            )),
            WorkflowError::InvalidState(msg) => AppError::BadRequest(msg),
            WorkflowError::EntityNotFound(id) => {
                AppError::NotFound(format!("Data alur kerja tidak ditemukan: {id}"))
            }
            other => AppError::Internal(format!("Workflow transition failed: {other}")),
        }
    }
}

/// Workflow transition request
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransitionRequest {
    /// Entity ID (e.g., kebutuhan_bmn.id)
    pub entity_id: Uuid,

    /// Current state
    pub from_state: String,

    /// Target state
    pub to_state: String,

    /// User performing the transition
    pub user_id: Uuid,

    /// Role the engine executes under (from JWT claims, or `system` for an
    /// audited break-glass override).
    pub user_role: String,

    /// Role to attribute in the audit trail when it differs from the execution
    /// role. Break-glass runs as `system` so the engine bypasses the workflow's
    /// role table, but the human who authorized it is an administrator; without
    /// this, filtering by the administrator's role would miss the transition.
    #[serde(default)]
    pub audit_role: Option<String>,

    /// Optional notes/comments
    pub catatan: Option<String>,

    /// IP address of the user
    pub ip_address: String,
}

/// Workflow transition result
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransitionResult {
    /// Entity ID
    pub entity_id: Uuid,

    /// New state
    pub new_state: String,

    /// Timestamp of transition
    pub transitioned_at: DateTime<Utc>,

    /// Activity record ID
    pub activity_id: Uuid,
}

/// Core workflow engine
pub struct WorkflowEngine {
    /// Workflow configuration
    config: WorkflowConfig,

    /// Database connection pool
    db_pool: Pool,

    /// Document generator (port). Optional because document generation is
    /// only meaningful for entity types that produce SK/surat after approval.
    docs: Option<Arc<dyn crate::contracts::DocumentGenerator>>,

    /// Notification sender (port).
    notifier: Option<Arc<dyn crate::contracts::NotificationSender>>,

    /// Audit sink (port). Optional — dev/test boleh tanpa, produksi wajib
    /// terinjeksi agar setiap transisi tercatat di `perlengkapan.audit_log`
    /// (BPK-ready).
    audit_sink: Option<Arc<dyn crate::contracts::AuditSink>>,

    /// V1.4: in-process event bus. Optional — bila ter-inject, setiap
    /// transisi sukses mem-publish `DomainEvent::WorkflowTransitioned`
    /// agar subscriber lain (real-time monitoring, search index, dst)
    /// tap-in tanpa men-tightly-couple engine.
    event_bus: Option<Arc<crate::shared::events::EventBus>>,
}

pub mod documents;
pub mod notifications;
pub(crate) use notifications::Giliran;
pub mod transition;

impl WorkflowEngine {
    /// Create a new workflow engine with the given configuration
    pub fn new(config: WorkflowConfig, db_pool: Pool) -> Self {
        Self {
            config,
            db_pool,
            docs: None,
            notifier: None,
            audit_sink: None,
            event_bus: None,
        }
    }
    /// Inject a document generator (replaces the deleted gRPC client).
    pub fn with_document_generator(
        mut self,
        docs: Arc<dyn crate::contracts::DocumentGenerator>,
    ) -> Self {
        self.docs = Some(docs);
        self
    }
    /// Inject a notification sender (replaces the deleted gRPC client).
    pub fn with_notification_sender(
        mut self,
        notifier: Arc<dyn crate::contracts::NotificationSender>,
    ) -> Self {
        self.notifier = Some(notifier);
        self
    }
    /// Inject the audit sink (typically `PgAuditSink`). Setiap transisi
    /// sukses akan mem-publish AuditEvent ke sink ini.
    pub fn with_audit_sink(mut self, audit_sink: Arc<dyn crate::contracts::AuditSink>) -> Self {
        self.audit_sink = Some(audit_sink);
        self
    }
    /// V1.4: inject in-process event bus. Subscriber lain (notifier
    /// dispatcher, real-time monitoring, dst) dapat tap-in via
    /// `shared::events::spawn_subscriber`. Audit sink lama tetap valid
    /// secara paralel utk back-compat.
    pub fn with_event_bus(mut self, bus: Arc<crate::shared::events::EventBus>) -> Self {
        self.event_bus = Some(bus);
        self
    }
    /// Create a workflow engine for Kebutuhan BMN
    pub fn for_kebutuhan_bmn(db_pool: Pool) -> Self {
        Self::new(WorkflowConfig::default_kebutuhan_bmn(), db_pool)
    }
    /// Create a workflow engine for Pemakaian BMN
    pub fn for_pemakaian_bmn(db_pool: Pool) -> Self {
        Self::new(WorkflowConfig::default_pemakaian_bmn(), db_pool)
    }
    /// Create a workflow engine for Penghapusan BMN
    pub fn for_penghapusan_bmn(db_pool: Pool) -> Self {
        Self::new(WorkflowConfig::default_penghapusan_bmn(), db_pool)
    }
    // NOTE: there is deliberately no `get_current_state` here. It read `status`
    // from `perlengkapan.kebutuhan_bmn`, a table that has never existed, and it
    // was hard-coded to that one entity despite the engine being generic across
    // four workflows. It had zero callers, so the broken query was never issued.
    // Callers that need the current state read it from the owning repository;
    // `transition()` resolves the right table through `status_table()`.

    /// Get all valid next states from the current state
    pub fn get_next_states(&self, current_state: &str) -> Vec<String> {
        self.config.get_next_states(current_state)
    }
    /// Check if a state is terminal (no outgoing transitions)
    pub fn is_terminal_state(&self, state: &str) -> bool {
        self.config.is_terminal_state(state)
    }
    /// Get the workflow configuration
    pub fn config(&self) -> &WorkflowConfig {
        &self.config
    }
    /// Compute an RFC3339 deadline for a target state using the config's
    /// `sla_minutes` mapping. Returns None if no SLA is configured for that
    /// state — the notification then omits a deadline rather than inventing
    /// one. Weekend/holiday-aware business-hour math can be layered on top
    /// later; for now we use wall-clock minutes, which matches how the UI
    /// renders countdowns today.
    pub(crate) fn compute_sla_deadline(&self, target_state: &str) -> Option<String> {
        let minutes = self.config.sla_minutes.get(target_state).copied()?;
        if minutes == 0 {
            return None;
        }
        let deadline = Utc::now() + chrono::Duration::minutes(minutes as i64);
        Some(deadline.to_rfc3339())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_validate_transition() {
        let config = WorkflowConfig::default_kebutuhan_bmn();
        let pool = deadpool_postgres::Pool::builder(deadpool_postgres::Manager::new(
            tokio_postgres::Config::new(),
            tokio_postgres::NoTls,
        ))
        .build()
        .unwrap();

        let engine = WorkflowEngine::new(config, pool);

        // Valid transition
        assert!(engine.validate_transition("DRAFT", "INPUT_BARANG").is_ok());

        // Invalid transition
        assert!(engine.validate_transition("DRAFT", "APPROVED").is_err());
    }

    #[test]
    fn test_get_next_states() {
        let config = WorkflowConfig::default_kebutuhan_bmn();
        let pool = deadpool_postgres::Pool::builder(deadpool_postgres::Manager::new(
            tokio_postgres::Config::new(),
            tokio_postgres::NoTls,
        ))
        .build()
        .unwrap();

        let engine = WorkflowEngine::new(config, pool);

        let next_states = engine.get_next_states("DRAFT");
        assert_eq!(next_states.len(), 2);
        assert!(next_states.contains(&"INPUT_BARANG".to_string()));
        assert!(next_states.contains(&"CANCELLED".to_string()));
    }

    #[test]
    fn test_is_terminal_state() {
        let config = WorkflowConfig::default_kebutuhan_bmn();
        let pool = deadpool_postgres::Pool::builder(deadpool_postgres::Manager::new(
            tokio_postgres::Config::new(),
            tokio_postgres::NoTls,
        ))
        .build()
        .unwrap();

        let engine = WorkflowEngine::new(config, pool);

        assert!(engine.is_terminal_state("REJECTED"));
        assert!(engine.is_terminal_state("CANCELLED"));
        assert!(!engine.is_terminal_state("DRAFT"));
    }
}

#[cfg(test)]
mod app_error_mapping_tests {
    use super::*;
    use crate::shared::error::AppError;

    #[test]
    fn a_refusal_is_not_an_internal_error() {
        let e: AppError = WorkflowError::InsufficientPermissions {
            required_role: "operator_satker".into(),
        }
        .into();
        assert!(matches!(e, AppError::Authorization(m) if m.contains("operator_satker")));

        let e: AppError = WorkflowError::InvalidTransition {
            from: "DRAFT".into(),
            to: "APPROVED".into(),
        }
        .into();
        assert!(
            matches!(e, AppError::BadRequest(m) if m.contains("DRAFT") && m.contains("APPROVED"))
        );

        let e: AppError = WorkflowError::InvalidState("bad".into()).into();
        assert!(matches!(e, AppError::BadRequest(_)));
        let e: AppError = WorkflowError::EntityNotFound(Uuid::nil()).into();
        assert!(matches!(e, AppError::NotFound(_)));
    }

    #[test]
    fn a_real_fault_stays_a_fault() {
        let e: AppError = WorkflowError::AuthencError("down".into()).into();
        assert!(matches!(e, AppError::Internal(m) if m.contains("Workflow transition failed")));
    }
}
