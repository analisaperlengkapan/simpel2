use super::KebutuhanBmnService;
use crate::kebutuhan_bmn::models::*;
use crate::kebutuhan_bmn::repository::{KebutuhanBmnRepository, UserInfo};
use crate::shared::error::{AppError, AppResult};
use crate::shared::satker_scope::SatkerScope;
use crate::workflow::engine::TransitionRequest;
use lib_perlengkapan::audit::{AuditAction, AuditEvent};
use tracing::{info, warn};
use uuid::Uuid;

/// Who performed a transition, as far as the caller knew.
struct AuditActor<'a> {
    user_id: Option<Uuid>,
    info: Option<&'a UserInfo>,
    role: &'a str,
}

impl KebutuhanBmnService {
    /// Transition pengajuan to a new status using workflow engine
    ///
    /// This method now uses the centralized workflow engine for:
    /// - Transition validation
    /// - Role-based authorization
    /// - Audit logging
    /// - Activity tracking
    ///
    /// Requirements: REQ-K004, REQ-W004, REQ-W005
    #[allow(clippy::too_many_arguments)]
    pub async fn transition_pengajuan_status(
        &self,
        id: Uuid,
        request: WorkflowTransitionRequest,
        user_id: Option<Uuid>,
        user_info: Option<UserInfo>,
        user_role: String,
        audit_role: Option<String>,
        client_ip: String,
    ) -> AppResult<PengajuanKebutuhanBmn> {
        let current = self.repository.get_pengajuan_by_id(id).await?;
        let target_status = KebutuhanBmnStatus::from_code(request.target_status)
            .ok_or_else(|| AppError::BadRequest("Invalid target status code".to_string()))?;

        // Convert status codes to state names for workflow engine
        let from_state = current.status.to_state_name();
        let to_state = target_status.to_state_name();

        // Validate transition using workflow engine
        if !self
            .workflow_engine
            .config()
            .is_valid_transition(from_state, to_state)
        {
            return Err(AppError::BadRequest(format!(
                "Cannot transition from {} to {}",
                current.status.label(),
                target_status.label()
            )));
        }

        // Some transitions require comment
        let requires_comment = matches!(
            target_status,
            KebutuhanBmnStatus::RevisiSatker | KebutuhanBmnStatus::Rejected
        );

        if requires_comment && request.komentar.is_none() {
            return Err(AppError::BadRequest(
                "Komentar diperlukan untuk transisi ini".to_string(),
            ));
        }

        info!(
            "Transitioning pengajuan {} from {} to {} via workflow engine",
            id,
            current.status.label(),
            target_status.label()
        );

        // Use workflow engine for transition
        let transition_request = TransitionRequest {
            entity_id: id,
            from_state: from_state.to_string(),
            to_state: to_state.to_string(),
            user_id: user_id.unwrap_or_else(Uuid::nil),
            user_role: user_role.clone(),
            audit_role,
            catatan: request.komentar.clone(),
            ip_address: client_ip.clone(),
        };

        // Execute transition through workflow engine
        let _transition_result = self
            .workflow_engine
            .transition(transition_request)
            .await
            .map_err(AppError::from)?;

        // Get updated pengajuan
        let updated = self.repository.get_pengajuan_by_id(id).await?;

        // Update all satkers to new status and create activity logs.
        //
        // `All` on purpose, and not the caller's scope: this is the campaign's
        // own fan-out over its children, already gated by the campaign-level
        // role check. Handing it a narrower scope would silently advance only
        // some participants and leave the rest behind — a partial transition
        // is worse than a refused one.
        let satkers = self
            .repository
            .get_pengajuan_satkers(id, &SatkerScope::All)
            .await?;
        for satker in satkers {
            self.repository
                .update_satker_status(satker.id, target_status.to_code(), user_id)
                .await?;

            // Create activity log for each satker
            self.repository
                .create_aktivitas(
                    satker.id,
                    Some(current.status_kode),
                    target_status.to_code(),
                    &format!("Transition to {}", target_status.label()),
                    request.komentar.clone(),
                    user_id,
                    user_info.clone(),
                )
                .await?;
        }

        Ok(updated)
    }

    /// Transition a single satker's status using workflow engine
    ///
    /// Requirements: REQ-K004, REQ-W004, REQ-W005
    pub async fn transition_satker_status(
        &self,
        satker_id: Uuid,
        request: WorkflowTransitionRequest,
        user_id: Option<Uuid>,
        user_info: Option<UserInfo>,
        user_role: String,
        scope: &SatkerScope,
    ) -> AppResult<PengajuanKebutuhanBmnSatker> {
        // Scoped read BEFORE the write, and it is the only read of this row:
        // the status checks below are workflow guards, not authorization. A
        // row in the right state still belongs to whichever satker owns it,
        // and every path from here stamps a validator identity onto it.
        let current = self.repository.get_satker_by_id(satker_id, scope).await?;
        let target_status = KebutuhanBmnStatus::from_code(request.target_status)
            .ok_or_else(|| AppError::BadRequest("Invalid target status code".to_string()))?;

        // Convert status codes to state names for workflow engine
        let from_state = current.status.to_state_name();
        let to_state = target_status.to_state_name();

        // Validate transition using workflow engine
        if !self
            .workflow_engine
            .config()
            .is_valid_transition(from_state, to_state)
        {
            return Err(AppError::BadRequest(format!(
                "Cannot transition from {} to {}",
                current.status.label(),
                target_status.label()
            )));
        }

        info!(
            "Transitioning satker {} from {} to {} via workflow engine",
            satker_id,
            current.status.label(),
            target_status.label()
        );

        // Authorize the transition by role. NOTE: the satker-level status lives
        // in `pengajuan_kebutuhan_bmn_satker` and is updated below via the
        // satker-specific repository — we must NOT drive the DB write through the
        // generic engine, whose `status_table` maps `kebutuhan_bmn` to the PARENT
        // `pengajuan_kebutuhan_bmn` table (the satker id isn't there, so the
        // engine's SELECT/UPDATE errors out). Validate the role directly instead.
        self.workflow_engine
            .validate_approver_role(&user_role, to_state)
            .map_err(|e| AppError::WorkflowError(e.to_string()))?;

        // Update status (satker-specific table)
        let updated = self
            .repository
            .update_satker_status(satker_id, target_status.to_code(), user_id)
            .await?;

        // Create activity log
        self.repository
            .create_aktivitas(
                satker_id,
                Some(current.status_kode),
                target_status.to_code(),
                &format!("Transition to {}", target_status.label()),
                request.komentar.clone(),
                user_id,
                user_info.clone(),
            )
            .await?;

        // The per-satker activity row above is this module's own history; the
        // cross-module trail (`/audit`, the admin Audit Log page) is a different
        // table, and the generic engine — which would have written to it — is
        // deliberately bypassed here. Without this the busiest workflow in the
        // system left no trace where auditors look: 267 activity rows on staging,
        // none in `audit_log`.
        self.audit_satker_transition(
            &current,
            target_status,
            request.komentar.as_deref(),
            AuditActor {
                user_id,
                info: user_info.as_ref(),
                role: &user_role,
            },
        )
        .await;

        // Tell the role whose move comes next. This path does not go through the engine's
        // `transition` (see above), so the engine's notifications never ran for it: the satker's
        // submission, the wilayah's forward and every return were announced to nobody, in the
        // busiest workflow in the system. Best-effort and after the commit: a notifier having a
        // bad day never undoes a decision.
        if let Err(e) = self
            .workflow_engine
            .beri_tahu_giliran(crate::workflow::engine::Giliran {
                entity_type: "kebutuhan_bmn",
                entity_id: updated.pengajuan_id,
                to_state,
                satker_codes: std::slice::from_ref(&updated.satker_id),
                // A satker added without a name is still named by its code.
                satker_nama: Some(
                    updated
                        .satker_nama
                        .as_deref()
                        .filter(|nama| !nama.trim().is_empty())
                        .unwrap_or(updated.satker_id.as_str()),
                ),
                catatan: request.komentar.as_deref(),
                pemohon: None,
                aktor: user_id.unwrap_or_else(Uuid::nil),
            })
            .await
        {
            warn!(error = %e, satker_id = %satker_id, "could not tell the next role about a kebutuhan satker move");
        }

        Ok(updated)
    }

    /// Emit the audit event for a committed satker transition.
    ///
    /// Best-effort by design, like the engine's own emission: the status change
    /// and its activity row are already committed, and a hiccup in the audit
    /// table must not turn a decision that happened into an error that says it
    /// did not.
    async fn audit_satker_transition(
        &self,
        from: &PengajuanKebutuhanBmnSatker,
        to: KebutuhanBmnStatus,
        komentar: Option<&str>,
        actor: AuditActor<'_>,
    ) {
        let Some(sink) = &self.audit_sink else {
            return;
        };
        let mut event =
            AuditEvent::new("kebutuhan_bmn", AuditAction::Custom, "kebutuhan_bmn_satker")
                .role(actor.role)
                .action_name("workflow.transition")
                .resource_id(from.id.to_string())
                .message(match komentar.filter(|k| !k.trim().is_empty()) {
                    Some(k) => k.to_string(),
                    None => format!("{} → {}", from.status.label(), to.label()),
                })
                .metadata(serde_json::json!({
                    "from_status_kode": from.status_kode,
                    "to_status_kode": to.to_code(),
                    "from": from.status.label(),
                    "to": to.label(),
                    "pengajuan_id": from.pengajuan_id,
                    "satker_code": from.satker_id,
                    "actor_role": actor.role,
                    "actor_nip": actor.info.and_then(|u| u.nip.clone()),
                }));
        // Name only when the caller supplied one: an empty string would show as a
        // blank actor in the trail, which is worse than an honest absence.
        event.actor_user_id = actor.user_id;
        event.actor_username = actor
            .info
            .and_then(|u| u.nama.clone())
            .filter(|n| !n.trim().is_empty());
        if let Err(e) = sink.log(event).await {
            warn!(error = %e, satker_id = %from.id, "audit sink write failed for satker transition");
        }
    }

    /// Get allowed next states for a pengajuan using workflow engine
    ///
    /// Requirements: REQ-K004
    pub fn get_allowed_transitions(
        &self,
        current_status: KebutuhanBmnStatus,
    ) -> Vec<WorkflowTransitionInfo> {
        let current_state = current_status.to_state_name();
        let next_states = self.workflow_engine.get_next_states(current_state);

        next_states
            .into_iter()
            .filter_map(|state_name| {
                KebutuhanBmnStatus::from_state_name(&state_name).map(|status| {
                    WorkflowTransitionInfo {
                        status_kode: status.to_code(),
                        status_nama: status.label().to_string(),
                        requires_comment: matches!(
                            status,
                            KebutuhanBmnStatus::RevisiSatker | KebutuhanBmnStatus::Rejected
                        ),
                    }
                })
            })
            .collect()
    }

    // ========================================================================
    // Satker Workflow Operations (Validator Wilayah & Pusat)
    // ========================================================================

    /// Operator Satker submits to Validator Wilayah
    /// Updates satker with lampiran and catatan, transitions to SubmitWilayah
    pub async fn submit_satker_to_wilayah(
        &self,
        satker_id: Uuid,
        request: SubmitKebutuhanSatkerRequest,
        user_id: Option<Uuid>,
        user_info: Option<UserInfo>,
        user_role: String,
        scope: &SatkerScope,
    ) -> AppResult<PengajuanKebutuhanBmnSatker> {
        // Scoped read BEFORE the write, and it is the only read of this row:
        // the status checks below are workflow guards, not authorization. A
        // row in the right state still belongs to whichever satker owns it,
        // and every path from here stamps a validator identity onto it.
        let current = self.repository.get_satker_by_id(satker_id, scope).await?;

        // Only allow from InputBarang or RevisiSatker
        if !matches!(
            current.status,
            KebutuhanBmnStatus::InputBarang | KebutuhanBmnStatus::RevisiSatker
        ) {
            return Err(AppError::BadRequest(
                "Pengajuan hanya bisa dikirim saat status Input Barang atau Revisi".to_string(),
            ));
        }

        // Update satker with lampiran and catatan
        self.repository
            .update_satker_submit_data(
                satker_id,
                request.catatan_satker.clone(),
                Some(request.lampiran_surat_permohonan.clone()),
                Some(request.lampiran_pendukung.clone()),
            )
            .await?;

        // V029 (#24): bekukan snapshot analisis (usulan ↔ eksisting SIMAN +
        // kondisi + gap) saat submit. Validator Wilayah & Pusat membaca
        // snapshot ini (lihat `get_analisis_kelayakan`) sehingga melihat data
        // konsisten dgn operator — tidak ada fetch SIMAN ulang yg bisa drift.
        // Best-effort: kegagalan snapshot tidak memblok submit.
        let (barang_list, _) = self
            .repository
            .get_satker_barang(satker_id, 1, 1000, None)
            .await?;
        // `current` is the participation row this submit is about, so its
        // satker_id is the satker whose existing assets the snapshot compares
        // against.
        let (_, _, snapshot) = self
            .compute_live_analisis(barang_list, &current.satker_id)
            .await;
        match serde_json::to_value(&snapshot) {
            Ok(v) => {
                if let Err(e) = self.repository.save_analisis_snapshot(satker_id, &v).await {
                    warn!(
                        "Gagal menyimpan snapshot analisis utk satker {}: {}",
                        satker_id, e
                    );
                }
            }
            Err(e) => warn!("Gagal serialize snapshot analisis: {}", e),
        }

        info!(
            "Operator Satker submitting {} to Validator Wilayah",
            satker_id
        );

        // Transition to SubmitWilayah
        let transition_request = WorkflowTransitionRequest {
            target_status: KebutuhanBmnStatus::SubmitWilayah.to_code(),
            komentar: request.catatan_satker.clone(),
        };

        self.transition_satker_status(
            satker_id,
            transition_request,
            user_id,
            user_info,
            user_role,
            scope,
        )
        .await
    }

    /// Validator Wilayah action: forward to pusat or return to operator
    pub async fn validator_wilayah_action(
        &self,
        satker_id: Uuid,
        request: ValidatorWilayahActionRequest,
        user_id: Option<Uuid>,
        user_info: Option<UserInfo>,
        user_role: String,
        scope: &SatkerScope,
    ) -> AppResult<PengajuanKebutuhanBmnSatker> {
        // Scoped read BEFORE the write, and it is the only read of this row:
        // the status checks below are workflow guards, not authorization. A
        // row in the right state still belongs to whichever satker owns it,
        // and every path from here stamps a validator identity onto it.
        let current = self.repository.get_satker_by_id(satker_id, scope).await?;

        if current.status != KebutuhanBmnStatus::SubmitWilayah {
            return Err(AppError::BadRequest(
                "Aksi Validator Wilayah hanya bisa dilakukan saat status Submit Wilayah"
                    .to_string(),
            ));
        }

        // Update validator wilayah info
        self.repository
            .update_satker_validator_wilayah(satker_id, user_id, request.catatan.clone())
            .await?;

        match request.aksi.as_str() {
            "forward" => {
                info!(
                    "Validator Wilayah forwarding {} to Validator Pusat",
                    satker_id
                );
                let transition_request = WorkflowTransitionRequest {
                    target_status: KebutuhanBmnStatus::SubmitPusat.to_code(),
                    komentar: request.catatan,
                };
                self.transition_satker_status(
                    satker_id,
                    transition_request,
                    user_id,
                    user_info,
                    user_role,
                    scope,
                )
                .await
            }
            "return" => {
                if request.catatan.is_none() {
                    return Err(AppError::BadRequest(
                        "Catatan diperlukan saat mengembalikan ke Operator Satker".to_string(),
                    ));
                }
                info!(
                    "Validator Wilayah returning {} to Operator Satker",
                    satker_id
                );
                let transition_request = WorkflowTransitionRequest {
                    target_status: KebutuhanBmnStatus::RevisiSatker.to_code(),
                    komentar: request.catatan,
                };
                self.transition_satker_status(
                    satker_id,
                    transition_request,
                    user_id,
                    user_info,
                    user_role,
                    scope,
                )
                .await
            }
            _ => Err(AppError::BadRequest(
                "Action harus 'forward' atau 'return'".to_string(),
            )),
        }
    }

    /// Validator Pusat makes final decision: approve or reject
    /// NO revision/return - only approve or reject with alasan
    pub async fn validator_pusat_keputusan(
        &self,
        satker_id: Uuid,
        request: ValidatorPusatKeputusanRequest,
        user_id: Option<Uuid>,
        user_info: Option<UserInfo>,
        user_role: String,
        scope: &SatkerScope,
    ) -> AppResult<PengajuanKebutuhanBmnSatker> {
        // Scoped read BEFORE the write, and it is the only read of this row:
        // the status checks below are workflow guards, not authorization. A
        // row in the right state still belongs to whichever satker owns it,
        // and every path from here stamps a validator identity onto it.
        let current = self.repository.get_satker_by_id(satker_id, scope).await?;

        if !matches!(
            current.status,
            KebutuhanBmnStatus::SubmitPusat | KebutuhanBmnStatus::AnalisisKelayakan
        ) {
            return Err(AppError::BadRequest(
                "Keputusan Validator Pusat hanya bisa dibuat saat status Submit Pusat atau Analisis Kelayakan".to_string(),
            ));
        }

        let sync_risky = self.is_integrasi_sync_risky().await;
        let override_requested = request.override_darurat.unwrap_or(false);
        let override_reason = request
            .override_reason
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        if sync_risky {
            if !override_requested {
                return Err(AppError::BadRequest(
                    "Keputusan Validator Pusat dikunci karena sinkronisasi data integrasi bermasalah. Gunakan override darurat terotorisasi.".to_string(),
                ));
            }

            if !Self::may_override_sync_lock(&user_role) {
                return Err(AppError::Authorization(
                    "Override darurat hanya boleh dilakukan oleh Validator Pusat yang mengambil keputusan".to_string(),
                ));
            }

            if override_reason.as_ref().map(|s| s.len()).unwrap_or(0) < 20 {
                return Err(AppError::BadRequest(
                    "Alasan override darurat wajib diisi minimal 20 karakter".to_string(),
                ));
            }
        }

        let keputusan_alasan = if sync_risky && override_requested {
            let base_reason = request
                .alasan
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            let override_note =
                format!("[OVERRIDE DARURAT] {}", override_reason.unwrap_or_default());

            match base_reason {
                Some(reason) => Some(format!("{}\n\n{}", reason, override_note)),
                None => Some(override_note),
            }
        } else {
            request.alasan.clone()
        };

        // Update validator pusat info
        self.repository
            .update_satker_validator_pusat(
                satker_id,
                user_id,
                keputusan_alasan.clone(),
                request.is_approved,
            )
            .await?;

        let target_status = if request.is_approved {
            info!(
                "Validator Pusat approving kebutuhan BMN satker {}",
                satker_id
            );
            KebutuhanBmnStatus::Approved
        } else {
            info!(
                "Validator Pusat rejecting kebutuhan BMN satker {}",
                satker_id
            );
            KebutuhanBmnStatus::Rejected
        };

        // Honor the config's mandatory feasibility-analysis gate
        // (SUBMIT_PUSAT → ANALISIS_KELAYAKAN → decision). A keputusan issued while
        // still in SubmitPusat first advances through AnalisisKelayakan so the
        // analysis step is recorded in the audit trail before the final decision,
        // rather than attempting the (intentionally) invalid SubmitPusat→Approved
        // transition directly.
        if current.status == KebutuhanBmnStatus::SubmitPusat {
            self.transition_satker_status(
                satker_id,
                WorkflowTransitionRequest {
                    target_status: KebutuhanBmnStatus::AnalisisKelayakan.to_code(),
                    komentar: keputusan_alasan.clone(),
                },
                user_id,
                user_info.clone(),
                user_role.clone(),
                scope,
            )
            .await?;
        }

        let transition_request = WorkflowTransitionRequest {
            target_status: target_status.to_code(),
            komentar: keputusan_alasan,
        };

        self.transition_satker_status(
            satker_id,
            transition_request,
            user_id,
            user_info,
            user_role,
            scope,
        )
        .await
    }

    /// Who may override the "integrasi sync failed" lock on a final decision.
    ///
    /// The Validator Pusat who is making the decision — the lock is a
    /// data-quality guard on THEIR call, so waiving it is theirs to do (with a
    /// written reason, enforced by the caller, and stamped into the alasan).
    ///
    /// It used to be `admin`, matched by a *prefix* (`starts_with("admin_")`),
    /// which admitted any role someone cared to name `admin_<anything>`. It also
    /// asked an administrator to override a decision the same administrator was
    /// not allowed to take: the workflow engine (rightly) refuses admin the
    /// APPROVED/REJECTED transition, so the override could never complete.
    fn may_override_sync_lock(user_role: &str) -> bool {
        user_role.eq_ignore_ascii_case("validator_pusat")
    }

    async fn is_integrasi_sync_risky(&self) -> bool {
        let Some(sync) = self.get_integrasi_sync_metadata().await else {
            return false;
        };

        let mysimkari_risky = sync.mysimkari.state.contains("FAILED")
            || sync
                .mysimkari
                .error_message
                .as_deref()
                .map(|e| !e.trim().is_empty())
                .unwrap_or(false);

        let siman_risky = sync.siman.state.contains("FAILED")
            || sync
                .siman
                .error_message
                .as_deref()
                .map(|e| !e.trim().is_empty())
                .unwrap_or(false);

        mysimkari_risky || siman_risky
    }

    // ========================================================================
    // Satker Operations
    // ========================================================================
}
