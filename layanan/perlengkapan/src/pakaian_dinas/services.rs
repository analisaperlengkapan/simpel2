//! # Pakaian Dinas Services
//!
//! Business logic layer for Pakaian Dinas module.
//! Handles workflow, validation, and integration with other services.

use std::sync::Arc;

use chrono::NaiveDate;
use uuid::Uuid;

use super::models::*;
use super::repository::PakaianDinasRepository;
use crate::contracts::AuditSink;
use crate::shared::error::{AppError, AppResult, bad_request, conflict};
use crate::shared::grpc::clients::IntegrasiClient;
use crate::shared::grpc::clients::integrasi::v1::{DataSource, SyncState};
use crate::shared::satker_scope::SatkerScope;
use lib_perlengkapan::audit::{AuditAction, AuditEvent};

/// Who is acting: what the audit trail and the activity row must say about the caller.
///
/// A validator's approval used to reach the audit trail with no actor at all (`actor_id` and
/// `actor_name` both null), so "who approved this satker" had no answer there, only in the
/// per-satker activity row. The id is what makes the entry attributable; the name is what a
/// reader of the trail recognises.
#[derive(Debug, Clone, Copy)]
pub struct Aktor<'a> {
    pub id: Uuid,
    pub nip: &'a str,
    pub nama: &'a str,
    /// The login name from the token: the last resort when no name or NIP was carried.
    pub username: &'a str,
}

impl Aktor<'_> {
    /// What the audit trail shows for the caller, `Nama (NIP)`: see [`crate::shared::actor::label`].
    /// A token that carries neither a name nor a NIP would otherwise print the handler's
    /// "unknown" placeholder as if it were a name.
    pub fn nama_audit(&self) -> String {
        crate::shared::actor::label(Some(self.nama), Some(self.nip), Some(self.username))
            .unwrap_or_else(|| self.username.to_string())
    }
}

/// Validate periode pengajuan pakaian dinas (Fase 1.8). Mengembalikan
/// `AppError::BadRequest` (422) jika:
/// - salah satu tgl_mulai / tgl_selesai `None` (keduanya wajib), ATAU
/// - tgl_mulai > tgl_selesai.
///
/// Extracted sbg pure function agar dapat di-unit-test tanpa DB.
pub fn validate_periode_pakaian_dinas(
    tgl_mulai: Option<NaiveDate>,
    tgl_selesai: Option<NaiveDate>,
) -> Result<(), AppError> {
    match (tgl_mulai, tgl_selesai) {
        (None, _) | (_, None) => Err(bad_request(
            "Periode (tanggal mulai + tanggal selesai) wajib diisi",
        )),
        (Some(start), Some(end)) if start > end => Err(bad_request(
            "Tanggal mulai tidak boleh lebih besar dari tanggal selesai",
        )),
        _ => Ok(()),
    }
}

/// Validate scope satker pengajuan (#19). Accepts `all`/`semua`, `sebagian`,
/// `wilayah`. `sebagian` butuh `satker_ids` non-kosong; `wilayah` butuh
/// `wilayah_id`. Pure → unit-testable tanpa DB.
pub fn validate_scope_satker(
    pilihan_satker: &str,
    wilayah_id: Option<&str>,
    satker_ids: Option<&[String]>,
) -> Result<(), AppError> {
    validate_scope_satker_banyak(pilihan_satker, wilayah_id, None, satker_ids)
}

/// Seperti [`validate_scope_satker`], dengan daftar wilayah (satu atau lebih Kejaksaan Tinggi).
pub fn validate_scope_satker_banyak(
    pilihan_satker: &str,
    wilayah_id: Option<&str>,
    wilayah_ids: Option<&[String]>,
    satker_ids: Option<&[String]>,
) -> Result<(), AppError> {
    let ada_wilayah = wilayah_id.is_some_and(|w| !w.trim().is_empty())
        || wilayah_ids.is_some_and(|ws| ws.iter().any(|w| !w.trim().is_empty()));
    match pilihan_satker {
        "all" | "semua" => Ok(()),
        "sebagian" => {
            if satker_ids.is_none_or(|ids| ids.is_empty()) {
                Err(bad_request(
                    "Satker harus dipilih jika pilihan satker = 'sebagian'",
                ))
            } else {
                Ok(())
            }
        }
        "wilayah" => {
            if !ada_wilayah {
                Err(bad_request(
                    "Wilayah harus dipilih jika pilihan satker = 'wilayah'",
                ))
            } else {
                Ok(())
            }
        }
        _ => Err(bad_request(
            "Pilihan satker harus 'all', 'sebagian', atau 'wilayah'",
        )),
    }
}

/// Service for Pakaian Dinas business logic
#[derive(Clone)]
pub struct PakaianDinasService {
    pub(crate) repository: PakaianDinasRepository,
    /// gRPC client ke layanan-integrasi (resilient, Fase 2.2). Opsional —
    /// `None` saat integrasi tidak tersedia; sinkronisasi freshness pegawai
    /// (Fase 2.4) graceful-degrade ke "tidak diketahui".
    integrasi_client: Option<IntegrasiClient>,
    /// Cross-module audit sink (#16/#40). Opsional — `None` saat belum
    /// di-inject; transisi validator tetap berjalan, hanya tanpa jejak audit.
    audit_sink: Option<Arc<dyn AuditSink>>,
    /// In-app notifier for handovers (a satker moving to the next role). Optional:
    /// without it the workflow runs and nobody is told, as before.
    notifier: Option<Arc<dyn crate::contracts::NotificationSender>>,
}

impl PakaianDinasService {
    pub fn new(repository: PakaianDinasRepository) -> Self {
        Self {
            repository,
            integrasi_client: None,
            audit_sink: None,
            notifier: None,
        }
    }

    /// Inject IntegrasiClient (Fase 2.4) untuk laporan freshness sync MySIMKARI.
    pub fn with_integrasi_client(mut self, client: IntegrasiClient) -> Self {
        self.integrasi_client = Some(client);
        self
    }

    /// Inject cross-module audit sink (#16/#40) — jejak transisi validator
    /// pakaian dinas ke `perlengkapan.audit_log`.
    pub fn with_notifier(
        mut self,
        notifier: Arc<dyn crate::contracts::NotificationSender>,
    ) -> Self {
        self.notifier = Some(notifier);
        self
    }

    pub fn with_audit_sink(mut self, sink: Arc<dyn AuditSink>) -> Self {
        self.audit_sink = Some(sink);
        self
    }

    /// Roster pegawai satker (dari replika `integrasi.mysimkari_pegawai`,
    /// non-lossy — termasuk gender & foto) + info kesegaran sinkronisasi
    /// MySIMKARI (Fase 2.4). Wizard ukuran menampilkan `last_sync_at` dan
    /// banner bila data berpotensi basi (sync gagal / belum pernah sync).
    ///
    /// Catatan arsitektur: panggilan gRPC MySIMKARI langsung bersifat
    /// *field-poor* (tanpa gender/foto), sedangkan replika kaya field dan
    /// disinkronkan oleh layanan-integrasi. Maka roster tetap dibaca dari
    /// replika; "realtime" diwujudkan sebagai transparansi kesegaran +
    /// fallback aware, bukan tarik-langsung yang lossy.
    pub async fn get_pegawai_roster_with_sync(
        &self,
        satker_code: &str,
        scope: &SatkerScope,
    ) -> AppResult<PegawaiRosterWithSync> {
        let pegawai = self
            .repository
            .get_mysimkari_pegawai_by_satker(satker_code, scope)
            .await?;

        let sync = match &self.integrasi_client {
            Some(client) => Self::fetch_mysimkari_sync(client).await,
            None => None,
        };

        Ok(PegawaiRosterWithSync {
            total: pegawai.len() as i64,
            pegawai,
            sync,
        })
    }

    /// Best-effort probe status sinkronisasi MySIMKARI. Kegagalan probe
    /// (gRPC timeout/circuit-open) dikembalikan sbg `None` (tidak diketahui),
    /// tidak memblokir penyajian roster.
    async fn fetch_mysimkari_sync(client: &IntegrasiClient) -> Option<PegawaiSyncInfo> {
        match client.get_sync_status(DataSource::Mysimkari).await {
            Ok(status) => {
                let state = SyncState::try_from(status.state).unwrap_or(SyncState::Unspecified);
                let last_sync_at = if status.last_sync_at.trim().is_empty() {
                    None
                } else {
                    Some(status.last_sync_at)
                };
                // "segar" = sync terakhir COMPLETED dan ada timestamp.
                let segar = matches!(state, SyncState::Completed) && last_sync_at.is_some();
                Some(PegawaiSyncInfo {
                    sumber: "mysimkari".to_string(),
                    state: state.as_str_name().to_string(),
                    last_sync_at,
                    segar,
                    records_synced: status.records_synced,
                    error_message: if status.error_message.trim().is_empty() {
                        None
                    } else {
                        Some(status.error_message)
                    },
                })
            }
            Err(e) => {
                tracing::warn!("Probe sync MySIMKARI gagal (tidak memblokir roster): {}", e);
                None
            }
        }
    }

    // ============ Master: Jenis Pakaian Dinas ============

    pub async fn get_all_jenis(
        &self,
        page: i32,
        per_page: i32,
    ) -> AppResult<(Vec<JenisPakaianDinas>, i64)> {
        self.repository.get_all_jenis(page, per_page).await
    }

    pub async fn get_jenis_by_id(&self, id: Uuid) -> AppResult<JenisPakaianDinas> {
        self.repository.get_jenis_by_id(id).await
    }

    pub async fn create_jenis(
        &self,
        request: CreateJenisPakaianDinasRequest,
    ) -> AppResult<JenisPakaianDinas> {
        // Validate request
        use validator::Validate;
        request
            .validate()
            .map_err(|e| bad_request(&e.to_string()))?;

        self.repository.create_jenis(request).await
    }

    pub async fn set_jenis_ada_pilihan_hijab(
        &self,
        id: Uuid,
        ada_pilihan_hijab: bool,
    ) -> AppResult<JenisPakaianDinas> {
        self.repository
            .set_jenis_ada_pilihan_hijab(id, ada_pilihan_hijab)
            .await
    }

    pub async fn update_jenis(
        &self,
        id: Uuid,
        request: CreateJenisPakaianDinasRequest,
    ) -> AppResult<JenisPakaianDinas> {
        use validator::Validate;
        request
            .validate()
            .map_err(|e| bad_request(&e.to_string()))?;

        self.repository.update_jenis(id, request).await
    }

    pub async fn delete_jenis(&self, id: Uuid) -> AppResult<()> {
        self.repository.delete_jenis(id).await
    }

    // ============ Master: Spesifikasi ============

    pub async fn get_all_spesifikasi(
        &self,
        page: i32,
        per_page: i32,
        jenis_id: Option<Uuid>,
    ) -> AppResult<(Vec<SpesifikasiPakaianDinas>, i64)> {
        self.repository
            .get_all_spesifikasi(page, per_page, jenis_id)
            .await
    }

    pub async fn get_spesifikasi_by_id(&self, id: Uuid) -> AppResult<SpesifikasiPakaianDinas> {
        self.repository.get_spesifikasi_by_id(id).await
    }

    pub async fn create_spesifikasi(
        &self,
        mut request: CreateSpesifikasiRequest,
    ) -> AppResult<SpesifikasiPakaianDinas> {
        use validator::Validate;
        request
            .validate()
            .map_err(|e| bad_request(&e.to_string()))?;

        // Validate gender value
        let gender = request.gender.to_uppercase();
        if !["L", "P", "SEMUA"].contains(&gender.as_str()) {
            return Err(bad_request("Gender harus L, P, atau SEMUA"));
        }

        // Grup ukuran adalah data referensi (V019), bukan daftar tetap di kode: harus ada
        // dan aktif. Dinormalkan ke kodenya, supaya "baju" tersimpan sebagai "BAJU".
        request.ukuran_group = self
            .grup_spesifikasi_sah(&request.ukuran_group, true)
            .await?;

        // Verify jenis exists
        self.repository
            .get_jenis_by_id(request.jenis_pakaian_dinas_id)
            .await?;

        // Dua spesifikasi bernama sama di bawah satu jenis menjadi DUA kolom
        // ukuran yang identik pada formulir pengisian, dan laporan memilih
        // salah satunya lewat `MAX(CASE WHEN ukuran_group = ...)` tanpa
        // memberi tahu yang mana. Terbukti bisa terjadi: menekan Simpan dua
        // kali menghasilkan baris kembar tanpa keberatan apa pun.
        if self
            .repository
            .spesifikasi_nama_terpakai(request.jenis_pakaian_dinas_id, &request.nama, None)
            .await?
        {
            return Err(bad_request(&format!(
                "Spesifikasi \"{}\" sudah ada pada jenis ini",
                request.nama.trim()
            )));
        }

        self.repository.create_spesifikasi(request).await
    }

    pub async fn update_spesifikasi(
        &self,
        id: Uuid,
        mut request: CreateSpesifikasiRequest,
    ) -> AppResult<SpesifikasiPakaianDinas> {
        use validator::Validate;
        request
            .validate()
            .map_err(|e| bad_request(&e.to_string()))?;

        // Spesifikasi yang sudah memakai grup yang kemudian dinonaktifkan tetap bisa
        // disunting; yang tak boleh adalah menunjuk grup yang tidak ada.
        request.ukuran_group = self
            .grup_spesifikasi_sah(&request.ukuran_group, false)
            .await?;

        // Profil menyimpan ukuran per spesifikasi, bukan per grup: mengganti grup spesifikasi yang
        // sudah punya isian membuat ukuran "L" milik BAJU terbaca sebagai ukuran SEPATU, dan
        // menyimpan ulangnya ditolak. Ditolak di sini, dengan jumlahnya, bukan dibiarkan rusak.
        let sekarang = self.repository.get_spesifikasi_by_id(id).await?;
        if sekarang.ukuran_group != request.ukuran_group {
            let n = self.repository.jumlah_isian_profil_spesifikasi(id).await?;
            if n > 0 {
                return Err(bad_request(&format!(
                    "Spesifikasi ini sudah punya {n} isian ukuran pada profil pegawai dengan grup \"{}\"; \
                     mengganti grupnya membuat isian itu tak sah. Buat spesifikasi baru untuk grup yang lain",
                    sekarang.ukuran_group
                )));
            }
        }

        // Mengganti nama (atau memindahkan ke jenis lain) tidak boleh menghasilkan keadaan yang
        // ditolak saat membuat: dua spesifikasi bernama sama pada satu jenis. Hanya pasangan
        // (jenis, nama) yang BERUBAH diperiksa, supaya spesifikasi kembar yang sudah ada tetap
        // bisa dinonaktifkan atau dirapikan oleh admin tanpa harus menamainya ulang dulu.
        let pasangan_berubah = sekarang.jenis_pakaian_dinas_id != request.jenis_pakaian_dinas_id
            || sekarang.nama.trim().to_uppercase() != request.nama.trim().to_uppercase();
        if pasangan_berubah
            && self
                .repository
                .spesifikasi_nama_terpakai(request.jenis_pakaian_dinas_id, &request.nama, Some(id))
                .await?
        {
            return Err(bad_request(&format!(
                "Spesifikasi \"{}\" sudah ada pada jenis ini",
                request.nama.trim()
            )));
        }

        self.repository.update_spesifikasi(id, request).await
    }

    pub async fn delete_spesifikasi(&self, id: Uuid) -> AppResult<()> {
        self.repository.delete_spesifikasi(id).await
    }

    // ============ Master: SubSpesifikasi ============

    pub async fn get_all_subspesifikasi(
        &self,
        page: i32,
        per_page: i32,
        spesifikasi_id: Option<Uuid>,
    ) -> AppResult<(Vec<SubSpesifikasiPakaianDinas>, i64)> {
        self.repository
            .get_all_subspesifikasi(page, per_page, spesifikasi_id)
            .await
    }

    pub async fn get_subspesifikasi_by_id(
        &self,
        id: Uuid,
    ) -> AppResult<SubSpesifikasiPakaianDinas> {
        self.repository.get_subspesifikasi_by_id(id).await
    }

    pub async fn create_subspesifikasi(
        &self,
        request: CreateSubSpesifikasiRequest,
    ) -> AppResult<SubSpesifikasiPakaianDinas> {
        use validator::Validate;
        request
            .validate()
            .map_err(|e| bad_request(&e.to_string()))?;

        // Verify spesifikasi exists
        self.repository
            .get_spesifikasi_by_id(request.spesifikasi_id)
            .await?;

        if self
            .repository
            .subspesifikasi_nama_terpakai(request.spesifikasi_id, &request.nama)
            .await?
        {
            return Err(bad_request(&format!(
                "Subspesifikasi \"{}\" sudah ada pada spesifikasi ini",
                request.nama.trim()
            )));
        }

        self.repository.create_subspesifikasi(request).await
    }

    pub async fn delete_subspesifikasi(&self, id: Uuid) -> AppResult<()> {
        self.repository.delete_subspesifikasi(id).await
    }

    // ============ Master: Ukuran ============

    pub async fn get_all_ukuran(&self, group: Option<String>) -> AppResult<Vec<Ukuran>> {
        self.repository.get_all_ukuran(group).await
    }

    // ============ Pengajuan ============

    pub async fn get_all_pengajuan(
        &self,
        page: i32,
        per_page: i32,
        tahun: Option<i32>,
        scope: &crate::shared::satker_scope::SatkerScope,
    ) -> AppResult<(Vec<PengajuanPakaianDinas>, i64)> {
        let (mut items, total) = self
            .repository
            .get_all_pengajuan(page, per_page, tahun, scope)
            .await?;
        // How far each campaign on this page has got, in the caller's scope: the campaign list
        // shows it, and the dashboard reads the same list.
        let ids: Vec<Uuid> = items.iter().map(|p| p.id).collect();
        let mut progres = self.repository.hitung_progres_kegiatan(&ids, scope).await?;
        for item in &mut items {
            item.progres = progres.remove(&item.id);
        }
        Ok((items, total))
    }

    pub async fn get_pengajuan_by_id(&self, id: Uuid) -> AppResult<PengajuanPakaianDinas> {
        self.repository.get_pengajuan_by_id(id).await
    }

    /// Campaign detail for a READ endpoint, gated on the same visibility the
    /// list uses. Out of scope answers NotFound, matching the list: a campaign
    /// absent from your list must not be readable by id.
    pub async fn get_pengajuan_by_id_scoped(
        &self,
        id: Uuid,
        scope: &SatkerScope,
    ) -> AppResult<PengajuanPakaianDinas> {
        if !self.repository.campaign_in_scope(id, scope).await? {
            return Err(AppError::NotFound("Pengajuan tidak ditemukan".to_string()));
        }
        // The satker counts on the answer are the caller's own view, not the whole campaign's.
        self.repository
            .get_pengajuan_by_id_in_scope(id, scope)
            .await
    }

    pub async fn create_pengajuan(
        &self,
        request: CreatePengajuanRequest,
        user_id: Option<Uuid>,
    ) -> AppResult<PengajuanPakaianDinas> {
        use validator::Validate;
        request
            .validate()
            .map_err(|e| bad_request(&e.to_string()))?;

        // Fase 1.8: periode WAJIB regardless of is_reguler — stakeholder
        // eksplisit minta "pilih periode (tanggal kapan mulai sampai
        // tanggal kapan berakhir)" sbg input utama (plan §4.1).
        validate_periode_pakaian_dinas(request.tgl_mulai, request.tgl_selesai)?;

        // Validate spesifikasi_ids is not empty
        if request.spesifikasi_ids.is_empty() {
            return Err(bad_request(
                "Minimal satu spesifikasi pakaian harus dipilih",
            ));
        }

        // Validate scope satker (#19: tambah opsi "wilayah").
        validate_scope_satker_banyak(
            &request.pilihan_satker,
            request.wilayah_id.as_deref(),
            request.wilayah_ids.as_deref(),
            request.satker_ids.as_deref(),
        )?;

        self.repository.create_pengajuan(request, user_id).await
    }

    /// Satker untuk pemilih "satuan kerja tertentu" (lihat repositori).
    pub async fn list_satker_pilihan(
        &self,
        q: Option<&str>,
        wilayah: Option<&str>,
        batas: i64,
    ) -> AppResult<Vec<SatkerPilihan>> {
        self.repository.list_satker_pilihan(q, wilayah, batas).await
    }

    /// Wilayah hukum untuk form kampanye: setiap Kejaksaan Tinggi dan "KEJAKSAAN AGUNG" (lihat repositori).
    pub async fn list_wilayah_pilihan(
        &self,
    ) -> AppResult<Vec<crate::kebutuhan_bmn::models::WilayahKejati>> {
        self.repository.list_wilayah_pilihan().await
    }

    pub async fn delete_pengajuan(&self, id: Uuid) -> AppResult<()> {
        self.repository.delete_pengajuan(id).await
    }

    pub async fn update_pengajuan(
        &self,
        id: Uuid,
        request: UpdatePengajuanRequest,
    ) -> AppResult<PengajuanPakaianDinas> {
        use validator::Validate;
        request
            .validate()
            .map_err(|e| bad_request(&e.to_string()))?;
        self.repository.update_pengajuan(id, &request).await
    }

    // ============ Pengajuan Satker ============

    pub async fn get_pengajuan_satker_list(
        &self,
        pengajuan_id: Uuid,
        page: i32,
        per_page: i32,
        filter: &SatkerListFilter,
        scope: &SatkerScope,
    ) -> AppResult<(Vec<PengajuanSatker>, i64)> {
        let (mut items, total) = self
            .repository
            .get_pengajuan_satker_list(pengajuan_id, page, per_page, filter, scope)
            .await?;
        // The card says "12 dari 15", so it needs the roster behind the count. Read for
        // this page's rows only, with the definition of "filled" the warnings use.
        let ids: Vec<Uuid> = items.iter().map(|s| s.id).collect();
        let isian = self
            .repository
            .hitung_isian_baris(pengajuan_id, &ids)
            .await?;
        for item in &mut items {
            if let Some((roster, terisi)) = isian.get(&item.id) {
                item.pegawai_roster = Some(*roster);
                item.pegawai_terisi = Some(*terisi);
            }
        }
        Ok((items, total))
    }

    /// Progress of a whole campaign for monitoring, inside the caller's scope.
    pub async fn progres(
        &self,
        pengajuan_id: Uuid,
        scope: &SatkerScope,
    ) -> AppResult<ProgresPakaianDinas> {
        self.repository.hitung_progres(pengajuan_id, scope).await
    }

    pub async fn get_pengajuan_satker_by_id(
        &self,
        id: Uuid,
        scope: &SatkerScope,
    ) -> AppResult<PengajuanSatker> {
        self.repository.get_pengajuan_satker_by_id(id, scope).await
    }

    // ============ Workflow Actions ============

    /// Process workflow action (approve/reject) for a satker submission
    pub async fn process_validator_action(
        &self,
        request: ValidatorActionRequest,
        aktor: &Aktor<'_>,
        user_roles: &[String],
        scope: &SatkerScope,
    ) -> AppResult<PengajuanSatker> {
        let (user_nip, user_nama) = (aktor.nip, aktor.nama);
        // Scoped read FIRST, and it is the only read of this row: everything
        // below — the transition, the activity row stamped with the actor's
        // NIP, the audit event — hangs off it. `determine_next_status` gates
        // the ROLE, which answers "may a validator_wilayah ever approve"; it
        // has never answered "may THIS validator approve THIS satker's row".
        let satker = self
            .repository
            .get_pengajuan_satker_by_id(request.pengajuan_satker_id, scope)
            .await?;

        // The stage the caller saw when they opened the dialog. Without this,
        // a dual-role account could open "Teruskan" on a wilayah-stage row,
        // lose the race to another validator, and have its confirmation read as
        // the pusat move — finalising the campaign from a dialog that said
        // "forward". A row that has moved on is a conflict, not a new decision.
        if let Some(tahap) = request.tahap.as_deref() {
            Self::pastikan_tahap(satker.aktivitas_id, tahap)?;
        }

        // Determine next status based on current status, action, and role.
        // Invalid (status, action, role) combos return 422 here — this doubles
        // as the RBAC + workflow guard for the validator action.
        //
        // The caller may hold several roles; act as the first one for which the
        // move is valid. (This used to test only `claims.role`, so which role a
        // multi-role user was checked as depended on the order the token listed
        // them in.)
        let jalur_pusat = self
            .repository
            .satker_jalur_pusat(&satker.satker_id)
            .await?;
        let (user_role, next_status) =
            Self::resolve_actor(satker.aktivitas_id, &request.aksi, user_roles, jalur_pusat)?;
        let user_role = user_role.as_str();

        // The campaign's dates, last: an unauthorised or impossible move is
        // answered as that, not as "closed". After the end date nothing moves;
        // before the start, only the satker's own submission is refused.
        self.repository
            .pastikan_periode(satker.pengajuan_id, request.aksi == "submit")
            .await?;

        // Persist the transition + record an activity row (atomic). This is
        // the real per-satker workflow advance that replaces the prior no-op.
        self.repository
            .transition_satker_with_activity(
                request.pengajuan_satker_id,
                satker.aktivitas_id,
                next_status,
                request.komentar.clone(),
                Some(user_nip),
                Some(user_nama),
                None,
                Some(user_role),
            )
            .await?;

        // Audit trail (#16) — best-effort, swallowed on failure so a flaky
        // sink never rolls back a committed transition.
        if let Some(sink) = &self.audit_sink {
            let action = match request.aksi.as_str() {
                "submit" => AuditAction::Submit,
                "approve" => AuditAction::Approve,
                "reject" => AuditAction::Reject,
                _ => AuditAction::Update,
            };
            let event = AuditEvent::new("pakaian_dinas", action, "pengajuan_satker")
                .actor(aktor.id, aktor.nama_audit())
                .role(user_role)
                .resource_id(request.pengajuan_satker_id.to_string())
                .action_name("pakaian_dinas.validator_action")
                .message(request.komentar.clone().unwrap_or_default())
                .metadata(serde_json::json!({
                    "from_status": satker.aktivitas_id,
                    "to_status": next_status,
                    "aksi": request.aksi,
                    "role": user_role,
                }));
            let _ = sink.log(event).await;
        }

        // Tell the role whose turn it now is. Best-effort and after the commit: a
        // notifier having a bad day never undoes a decision.
        self.beri_tahu_transisi(&satker, next_status, request.komentar.as_deref())
            .await;

        // Return the freshly-transitioned satker.
        self.repository
            .get_pengajuan_satker_by_id(request.pengajuan_satker_id, scope)
            .await
    }

    /// Satker rows waiting on the caller's role, inside the caller's scope. A
    /// wilayah validator's are those at the wilayah step (including the ones pusat
    /// sent back), pusat's those at the pusat step, an operator's those returned
    /// for correction. Any other role has no turn in this flow.
    pub async fn hitung_menunggu(
        &self,
        roles: &[String],
        scope: &SatkerScope,
    ) -> AppResult<MenungguPakaianDinas> {
        let (peran, statuses): (&str, &[i32]) = if roles.iter().any(|r| r == "validator_wilayah") {
            ("validator_wilayah", &[1001, 1007, 1012])
        } else if roles.iter().any(|r| r == "validator_pusat") {
            ("validator_pusat", &[1004, 1010])
        } else if roles.iter().any(|r| r == "operator_satker") {
            ("operator_satker", &[1003])
        } else {
            return Ok(MenungguPakaianDinas {
                jumlah: 0,
                peran: String::new(),
            });
        };
        let jumlah = self.repository.hitung_menunggu(statuses, scope).await?;
        Ok(MenungguPakaianDinas {
            jumlah,
            peran: peran.to_string(),
        })
    }

    /// Pre-flight readiness for the confirmation dialog the UI shows before a
    /// move. Advisory: it never blocks a transition. What it answers follows the
    /// scope of the action:
    ///
    /// * `satker`: ONE satker (the operator submitting, or a validator moving a
    ///   single row on): how many of its employees still have no size.
    /// * `wilayah` / `pusat`: a BULK move of the rows in `terpilih`: how complete
    ///   those rows are, and, apart from that, which satker in scope are left
    ///   behind (never submitted; for `pusat` also not yet forwarded).
    pub async fn kesiapan(
        &self,
        pengajuan_id: Uuid,
        tahap: &str,
        satker_code: Option<&str>,
        terpilih: &[Uuid],
        scope: &SatkerScope,
    ) -> AppResult<KesiapanPakaianDinas> {
        match tahap {
            "satker" => {
                let kode = satker_code
                    .map(str::trim)
                    .filter(|k| !k.is_empty())
                    .ok_or_else(|| bad_request("satker_code wajib diisi untuk tahap satker"))?;
                self.repository
                    .hitung_kesiapan_satker(pengajuan_id, kode, scope)
                    .await
            }
            "wilayah" | "pusat" => {
                self.repository
                    .hitung_kesiapan_level(pengajuan_id, terpilih, tahap, scope)
                    .await
            }
            _ => Err(bad_request(
                "Tahap kesiapan harus 'satker', 'wilayah', atau 'pusat'",
            )),
        }
    }

    /// Remember the caller as somebody who can be told things (see
    /// `migrations/V017__pengguna_dikenal.sql`). Best-effort: it never fails the
    /// request it rides on.
    pub async fn catat_pengguna(&self, claims: &crate::shared::middleware::Claims) {
        let nama = claims.nama.as_deref().or(claims.name.as_deref());
        if let Err(e) = self
            .repository
            .catat_pengguna(
                claims.user_id,
                nama,
                &claims.roles,
                claims.satker_code.as_deref(),
            )
            .await
        {
            tracing::warn!(error = %e, "could not record the pakaian dinas user");
        }
    }

    /// Write one pakaian dinas activity to the cross-module audit trail.
    ///
    /// Best-effort, exactly like the validator transition's own emission: a
    /// sink having a bad day is logged and swallowed so an audit hiccup never
    /// fails the person's action. When the sink is not injected (some unit
    /// harnesses), the call is a no-op rather than an error.
    pub async fn catat_audit(&self, event: AuditEvent) {
        let Some(sink) = &self.audit_sink else {
            return;
        };
        if let Err(e) = sink.log(event).await {
            tracing::warn!(error = %e, "could not record a pakaian dinas activity");
        }
    }

    /// Write an audit event that is the request's whole purpose, and fail the
    /// request when it cannot be written.
    ///
    /// The browser-generated export endpoints only report that a file was made;
    /// unlike a business mutation, nothing else has already happened that a
    /// failed audit write could protect. Returning success without a row would
    /// silently lose the export from the trail, so these callers must wait for
    /// the sink to confirm the insert.
    pub async fn catat_audit_required(&self, event: AuditEvent) -> AppResult<()> {
        let Some(sink) = &self.audit_sink else {
            tracing::error!("audit sink is not configured; refusing a report-only request");
            return Err(AppError::Internal(
                "jejak audit tidak tersedia; aktivitas tidak dicatat".to_string(),
            ));
        };
        sink.log(event).await.map_err(|e| {
            tracing::error!(error = %e, "could not record a required audit activity");
            AppError::Internal("jejak audit gagal ditulis; aktivitas tidak dicatat".to_string())
        })
    }

    /// Notify the users the satker's move hands work to.
    async fn beri_tahu_transisi(&self, satker: &PengajuanSatker, ke: i32, catatan: Option<&str>) {
        use crate::contracts::{NotificationChannel, NotificationMessage};
        let Some(notifier) = &self.notifier else {
            return;
        };
        let nama = satker
            .satker_nama
            .clone()
            .unwrap_or_else(|| satker.satker_id.clone());
        let Some(pesan) = super::notifikasi::pesan_untuk_transisi(ke, &nama, catatan) else {
            return;
        };
        let penerima = match self
            .repository
            .penerima_peran(pesan.peran_tujuan, &satker.satker_id)
            .await
        {
            Ok(p) => p,
            Err(e) => {
                tracing::warn!(error = %e, "could not resolve the notification recipients");
                return;
            }
        };
        for user_id in penerima {
            let message = NotificationMessage {
                event: pesan.event.to_string(),
                recipient_user_id: user_id,
                channels: vec![NotificationChannel::InApp],
                priority: pesan.prioritas,
                title: pesan.judul.clone(),
                body: pesan.isi.clone(),
                variables: Some(serde_json::json!({
                    "pengajuan_id": satker.pengajuan_id,
                    "pengajuan_satker_id": satker.id,
                    "satker_id": satker.satker_id,
                    "status_baru": ke,
                })),
                deeplink: Some(format!(
                    "/pakaian-dinas/pengajuan/{}/satker",
                    satker.pengajuan_id
                )),
                recipient_email: None,
            };
            if let Err(e) = notifier.send(message).await {
                tracing::warn!(error = %e, %user_id, "pakaian dinas notification failed");
            }
        }
    }

    /// Per-satker workflow activity history (#40). Oldest-first list backing
    /// the FE timeline.
    pub async fn list_satker_aktivitas(
        &self,
        pengajuan_satker_id: Uuid,
        scope: &SatkerScope,
    ) -> AppResult<Vec<PengajuanSatkerAktivitas>> {
        self.repository
            .list_satker_aktivitas(pengajuan_satker_id, scope)
            .await
    }

    /// Pick the caller's role that makes `(current_status, action)` valid, and
    /// the status it leads to. Deterministic: roles are tried in the order given
    /// (the caller passes them sorted). No valid role → the error for the first
    /// one, which names a role the caller actually holds.
    fn resolve_actor(
        current_status: i32,
        action: &str,
        roles: &[String],
        jalur_pusat: bool,
    ) -> AppResult<(String, i32)> {
        let mut first_err = None;
        for role in roles {
            match Self::determine_next_status(current_status, action, role, jalur_pusat) {
                Ok(next) => return Ok((role.clone(), next)),
                Err(e) => {
                    first_err.get_or_insert(e);
                }
            }
        }
        Err(first_err.unwrap_or_else(|| bad_request("Akun tidak memiliki role untuk aksi ini")))
    }

    /// The statuses each gate may act on. Mirrors the frontend's
    /// `status_query`/`tahap_untuk_status`: `satker` = still being filled (or sent back),
    /// `wilayah` = waiting on the wilayah validator (fresh submission or one
    /// pusat returned), `pusat` = waiting on the pusat validator.
    pub(crate) fn status_pada_tahap(status: i32, tahap: &str) -> bool {
        match tahap {
            "satker" => matches!(status, 1000 | 1003),
            "wilayah" => matches!(status, 1001 | 1007 | 1012),
            "pusat" => matches!(status, 1004 | 1010),
            _ => false,
        }
    }

    /// Refuse a move whose row is no longer at the stage the caller saw. An
    /// unknown stage is the caller's mistake (400); a moved row is a conflict
    /// (409) so the UI can tell "reload and retry" from "bad request".
    fn pastikan_tahap(status: i32, tahap: &str) -> AppResult<()> {
        if !matches!(tahap, "satker" | "wilayah" | "pusat") {
            return Err(bad_request(
                "Tahap harus salah satu dari: satker, wilayah, pusat",
            ));
        }
        if Self::status_pada_tahap(status, tahap) {
            return Ok(());
        }
        let label = AktivitasStatus::from_i32(status)
            .map(|s| s.label().to_string())
            .unwrap_or_else(|| status.to_string());
        Err(conflict(&format!(
            "Satker ini sudah berpindah dari tahap '{tahap}' (status sekarang '{label}'). Muat ulang daftar lalu ulangi aksinya."
        )))
    }

    /// Determine the next workflow status based on current status and action.
    ///
    /// `jalur_pusat`: the satker has no Kejaksaan Tinggi above it (Kejaksaan Agung, its pusat units, the
    /// attachés, Rumah Sakit Adhyaksa; `PakaianDinasRepository::satker_jalur_pusat`). The wilayah step
    /// belongs to the Kejati, and only a `validator_wilayah` can act on it, so a row of such a satker sent
    /// there waits for a role that does not exist for it. Its submission goes straight to the pusat
    /// validator, and a return from pusat goes back to the operator (there is no wilayah to receive it).
    fn determine_next_status(
        current_status: i32,
        action: &str,
        role: &str,
        jalur_pusat: bool,
    ) -> AppResult<i32> {
        let current = AktivitasStatus::from_i32(current_status)
            .ok_or_else(|| bad_request("Status aktivitas tidak valid"))?;

        if jalur_pusat {
            match (current.clone(), action, role) {
                (
                    AktivitasStatus::Input | AktivitasStatus::RevisiPelaksana,
                    "submit",
                    "operator_satker",
                ) => return Ok(AktivitasStatus::SubmitToPusat.to_i32()),
                (AktivitasStatus::SubmitToPusat, "reject", "validator_pusat") => {
                    return Ok(AktivitasStatus::RevisiPelaksana.to_i32());
                }
                _ => {}
            }
        }

        match (current.clone(), action, role) {
            // Satker mengajukan ke validator wilayah.
            //
            // Peran di sini dulu `"pelaksana"` — nama yang TIDAK ADA di IAM.
            // Peran yang disemai hanya operator_satker, validator_satker,
            // approver_satker, validator_wilayah, validator_pusat, dan admin;
            // frontend pun tidak pernah menyebut "pelaksana". Akibatnya langkah
            // satker pada alur ini tak terjangkau siapa pun: setiap "Ajukan"
            // ditolak "Aksi 'submit' tidak valid untuk status 'Input'". Tes
            // integrasi yang ada lolos hanya karena ia mengarang string peran
            // itu sendiri di header — peran yang tak akan pernah diterbitkan
            // IAM mana pun.
            //
            // `operator_satker` adalah peran yang benar-benar mengisi
            // formulirnya. `admin` TIDAK ikut: administrator sistem bukan
            // pelaksana satker, dan mengajukan atas nama satker berarti
            // membuat keterangan yang tak pernah ia buat.
            (AktivitasStatus::Input, "submit", "operator_satker") => {
                Ok(AktivitasStatus::SubmitToValidator.to_i32())
            }
            (AktivitasStatus::RevisiPelaksana, "submit", "operator_satker") => {
                Ok(AktivitasStatus::SubmitToValidator.to_i32())
            }

            // Validator wilayah approves/rejects
            (AktivitasStatus::SubmitToValidator, "approve", "validator_wilayah") => {
                Ok(AktivitasStatus::SubmitToPusat.to_i32())
            }
            (AktivitasStatus::SubmitToValidator, "reject", "validator_wilayah") => {
                Ok(AktivitasStatus::RevisiPelaksana.to_i32())
            }

            // Validator pusat approves/rejects
            (AktivitasStatus::SubmitToPusat, "approve", "validator_pusat") => {
                Ok(AktivitasStatus::Selesai.to_i32())
            }
            (AktivitasStatus::SubmitToPusat, "reject", "validator_pusat") => {
                Ok(AktivitasStatus::RevisiWilayah.to_i32())
            }

            // Pusat sent it back to Wilayah (1007). This state had NO way out:
            // no arm led away from it, `STATUS_DAPAT_DIUBAH` does not include
            // it, and the frontend offered no button on it — so every
            // "Kembalikan ke Wilayah" parked the satker there for good, and the
            // campaign could never reach 100% Selesai.
            //
            // Wilayah decides, exactly as it does on a fresh submission:
            // forward it again (the point Pusat raised is answered or does not
            // need the satker), or send it down to the operator, who is the
            // only role that may change the sizes (`require_role("operator_satker")`
            // on the pengisian endpoints) — a revision that needs different
            // data cannot be satisfied any other way. Mirrors Kebutuhan BMN,
            // where RevisiWilayah → SubmitPusat is Wilayah's move.
            (AktivitasStatus::RevisiWilayah, "approve", "validator_wilayah") => {
                Ok(AktivitasStatus::SubmitToPusat.to_i32())
            }
            (AktivitasStatus::RevisiWilayah, "reject", "validator_wilayah") => {
                Ok(AktivitasStatus::RevisiPelaksana.to_i32())
            }

            // Kejagung direct flow
            (AktivitasStatus::StartKejagung, "submit", "operator_satker") => {
                Ok(AktivitasStatus::SubmitToPusat.to_i32())
            }

            _ => Err(bad_request(&format!(
                "Aksi '{}' tidak valid untuk status '{}' dengan role '{}'",
                action,
                current.label(),
                role
            ))),
        }
    }

    // ============ Personal Uniform Sizes ============

    pub async fn get_personal_ukuran(&self, nip: &str) -> AppResult<Option<PegawaiPakaianDinas>> {
        self.repository.get_pegawai_pakaian_dinas(nip).await
    }

    pub async fn update_personal_ukuran(
        &self,
        request: UpdatePersonalUkuranRequest,
        nip: &str,
        nama: Option<&str>,
    ) -> AppResult<PegawaiPakaianDinas> {
        use validator::Validate;
        request
            .validate()
            .map_err(|e| bad_request(&e.to_string()))?;

        self.repository
            .upsert_pegawai_pakaian_dinas(&request, nip, nama)
            .await
    }

    /// Approve several satker in one request.
    ///
    /// Each id goes through [`Self::process_validator_action`] exactly as a
    /// single approval does: the scoped read, the role-and-status gate, the
    /// transition with its activity row, the audit event. Nothing about
    /// "bulk" loosens any of it, so a row outside the caller's scope or at the
    /// wrong stage is refused on its own and the rest still go through.
    pub async fn process_validator_action_bulk(
        &self,
        request: BulkValidatorActionRequest,
        aktor: &Aktor<'_>,
        user_roles: &[String],
        scope: &SatkerScope,
    ) -> AppResult<BulkActionResult> {
        if request.aksi != "approve" {
            return Err(bad_request(
                "Aksi massal hanya untuk menyetujui; pengembalian diisi satu per satu karena butuh catatan sendiri",
            ));
        }
        // Required: without it a bar labelled "Teruskan" can be read as the
        // pusat move for any row another validator already forwarded.
        let tahap = match request.tahap.as_deref() {
            Some(t @ ("wilayah" | "pusat")) => t.to_string(),
            Some(_) => {
                return Err(bad_request(
                    "Tahap aksi massal harus 'wilayah' atau 'pusat'",
                ));
            }
            None => {
                return Err(bad_request(
                    "Aksi massal harus menyebutkan tahap ('wilayah' atau 'pusat')",
                ));
            }
        };
        let mut seen = std::collections::HashSet::new();
        let ids: Vec<Uuid> = request
            .pengajuan_satker_ids
            .into_iter()
            .filter(|id| seen.insert(*id))
            .collect();
        if ids.is_empty() {
            return Err(bad_request("Pilih minimal satu satker"));
        }
        if ids.len() > BULK_ACTION_MAX {
            return Err(bad_request(&format!(
                "Terlalu banyak satker dalam satu permintaan (maksimal {BULK_ACTION_MAX})"
            )));
        }

        let mut result = BulkActionResult {
            berhasil: Vec::new(),
            gagal: Vec::new(),
        };
        for id in ids {
            let one = ValidatorActionRequest {
                pengajuan_satker_id: id,
                aksi: request.aksi.clone(),
                komentar: request.komentar.clone(),
                tahap: Some(tahap.clone()),
            };
            match self
                .process_validator_action(one, aktor, user_roles, scope)
                .await
            {
                Ok(item) => result.berhasil.push(BulkActionBerhasil {
                    pengajuan_satker_id: id,
                    satker_id: item.satker_id,
                    aktivitas_id: item.aktivitas_id,
                }),
                Err(e) => result.gagal.push(BulkActionGagal {
                    pengajuan_satker_id: id,
                    alasan: alasan_untuk_pengguna(&e),
                }),
            }
        }
        Ok(result)
    }

    // ============ MySIMKARI Integration ============

    pub async fn get_pegawai_by_satker(
        &self,
        satker_code: &str,
        scope: &SatkerScope,
    ) -> AppResult<Vec<MysimkariPegawai>> {
        self.repository
            .get_mysimkari_pegawai_by_satker(satker_code, scope)
            .await
    }

    /// Get employees with their existing uniform sizes
    pub async fn get_pegawai_with_sizes(
        &self,
        satker_code: &str,
        scope: &SatkerScope,
    ) -> AppResult<Vec<(MysimkariPegawai, Option<PegawaiPakaianDinas>)>> {
        let pegawai_list = self
            .repository
            .get_mysimkari_pegawai_by_satker(satker_code, scope)
            .await?;

        let mut result = Vec::with_capacity(pegawai_list.len());
        for pegawai in pegawai_list {
            let sizes = self
                .repository
                .get_pegawai_pakaian_dinas(&pegawai.nip)
                .await?;
            result.push((pegawai, sizes));
        }

        Ok(result)
    }

    // ============ Reports ============

    pub async fn get_laporan_rekap_ukuran(
        &self,
        pengajuan_id: Uuid,
        filter: LaporanFilter,
        scope: &SatkerScope,
    ) -> AppResult<Vec<LaporanRekapUkuran>> {
        self.repository
            .get_laporan_rekap_ukuran(pengajuan_id, &filter, scope)
            .await
    }

    pub async fn get_laporan_daftar_pegawai(
        &self,
        pengajuan_id: Uuid,
        filter: LaporanFilter,
        page: i32,
        per_page: i32,
        scope: &SatkerScope,
    ) -> AppResult<(Vec<LaporanDaftarPegawai>, i64)> {
        self.repository
            .get_laporan_daftar_pegawai(pengajuan_id, &filter, page, per_page, scope)
            .await
    }

    pub async fn get_laporan_daftar_kolom(
        &self,
        pengajuan_id: Uuid,
        filter: LaporanFilter,
    ) -> AppResult<Vec<String>> {
        self.repository
            .get_laporan_daftar_columns(pengajuan_id, &filter)
            .await
    }

    // ── Rich report view-models (shared by Excel & PDF exporters) ──

    /// Build the document header (judul/periode/filters) for a pengajuan's
    /// reports from its record and the applied filter.
    async fn build_report_header(
        &self,
        pengajuan_id: Uuid,
        filter: &LaporanFilter,
        scope: &SatkerScope,
        // From the same snapshot as the rows beneath the header (see `snapshot_laporan_*`).
        cakupan: super::repository::laporan::CakupanLaporan,
    ) -> AppResult<ReportHeader> {
        // A campaign outside the caller's scope must not produce a report
        // header (or the export audit row that follows a successful download).
        let pengajuan = self.get_pengajuan_by_id_scoped(pengajuan_id, scope).await?;
        let labels = self
            .repository
            .get_laporan_filter_labels(pengajuan_id, filter)
            .await?;
        let mut filters: Vec<(String, String)> = Vec::new();
        if let Some(satker) = labels.satker {
            filters.push(("Satker".to_string(), satker));
        }
        if let Some(wilayah) = labels.wilayah {
            filters.push(("Wilayah".to_string(), wilayah));
        }
        if let Some(jenis_pakaian) = labels.jenis_pakaian {
            filters.push(("Jenis Pakaian".to_string(), jenis_pakaian));
        }
        if let Some(jk) = &filter.jenis_kelamin {
            let label = match jk.as_str() {
                "L" => "Laki-laki",
                "P" => "Perempuan",
                other => other,
            };
            filters.push(("Jenis Kelamin".to_string(), label.to_string()));
        }
        if let Some(jenis) = &filter.jenis {
            let label = match jenis.as_str() {
                "0" => "Jaksa",
                "1" => "Tata Usaha",
                other => other,
            };
            filters.push(("Status".to_string(), label.to_string()));
        }
        if let Some(eselon) = &filter.eselon {
            filters.push(("Eselon".to_string(), label_eselon(eselon)));
        }
        // V018: the as-of date of the frozen employee roster, so an exported
        // report says which snapshot of the personnel list it reflects — the
        // same fact the on-screen roster shows to every role.
        if let Some(snapshot_at) = pengajuan.roster_snapshot_at {
            let tanggal = (snapshot_at + chrono::Duration::hours(7)).date_naive();
            filters.push((
                "Data Pegawai".to_string(),
                format!("per {}", tanggal_indo(Some(tanggal))),
            ));
        }
        // What the numbers cover, for the same scope and filter as the rows beneath. Printed on
        // every export (Excel and PDF share this header), because a file has no coverage banner
        // like the page does.
        filters.push(("Cakupan".to_string(), cakupan.pernyataan()));
        let inst_nama = self.repository.get_laporan_inst_nama(filter, scope).await?;
        Ok(ReportHeader {
            judul: pengajuan.nama,
            inst_nama,
            periode_mulai: pengajuan.tgl_mulai,
            periode_selesai: pengajuan.tgl_selesai,
            filters,
        })
    }

    /// Assemble the per-satker, dynamic-column daftar report.
    pub async fn build_daftar_report(
        &self,
        pengajuan_id: Uuid,
        filter: &LaporanFilter,
        scope: &SatkerScope,
    ) -> AppResult<DaftarReport> {
        let snapshot = self
            .repository
            .snapshot_laporan_daftar(pengajuan_id, filter, scope)
            .await?;
        let header = self
            .build_report_header(pengajuan_id, filter, scope, snapshot.cakupan)
            .await?;
        // Not scoped, deliberately: the column set comes from the CAMPAIGN's
        // clothing catalogue (`..._pakaian` keyed by pengajuan_id), which is the
        // same list for every satker taking part. It reveals nothing about who
        // ordered what — the rows below are what carry that, and those are
        // scoped.
        let columns = self
            .repository
            .get_laporan_daftar_columns(pengajuan_id, filter)
            .await?;
        Ok(build_daftar_report(
            header,
            columns,
            snapshot.satker_names,
            snapshot.rows,
        ))
    }

    /// Assemble the per-(pakaian × gender) rekap report with satker rows.
    pub async fn build_rekap_report(
        &self,
        pengajuan_id: Uuid,
        filter: &LaporanFilter,
        scope: &SatkerScope,
    ) -> AppResult<RekapReport> {
        let snapshot = self
            .repository
            .snapshot_laporan_rekap(pengajuan_id, filter, scope)
            .await?;
        let header = self
            .build_report_header(pengajuan_id, filter, scope, snapshot.cakupan)
            .await?;
        // Master ukuran ordering per group (by `urutan`).
        let mut ukuran_order: std::collections::HashMap<String, Vec<String>> =
            std::collections::HashMap::new();
        for u in self.repository.get_all_ukuran(None).await? {
            ukuran_order.entry(u.group).or_default().push(u.ukuran);
        }
        let pakaians = self
            .repository
            .get_laporan_rekap_pakaians(pengajuan_id, filter)
            .await?;
        Ok(build_rekap_report(
            header,
            &ukuran_order,
            pakaians,
            snapshot.satker_names,
            snapshot.rows,
        ))
    }

    // ============ Workflow Integration ============

    /// Submit pengajuan for approval (DRAFT -> SUBMITTED)
    pub async fn submit_pengajuan(
        &self,
        pengajuan_id: Uuid,
        user_id: Uuid,
        catatan: Option<String>,
    ) -> AppResult<PengajuanPakaianDinas> {
        // Get current pengajuan
        let pengajuan = self.repository.get_pengajuan_by_id(pengajuan_id).await?;

        // Verify current status is DRAFT
        let current_status = AktivitasStatus::from_i32(pengajuan.aktivitas_id)
            .ok_or_else(|| bad_request("Status aktivitas tidak valid"))?;

        if current_status != AktivitasStatus::Input {
            return Err(bad_request(&format!(
                "Pengajuan harus dalam status DRAFT untuk disubmit, status saat ini: {}",
                current_status.label()
            )));
        }

        // Update status to SUBMITTED (1001)
        let new_status = AktivitasStatus::SubmitToValidator;
        self.repository
            .update_pengajuan_status(pengajuan_id, new_status.to_i32(), user_id, catatan)
            .await?;

        // Return updated pengajuan
        self.repository.get_pengajuan_by_id(pengajuan_id).await
    }

    /// Approve pengajuan (SUBMITTED -> APPROVED)
    pub async fn approve_pengajuan(
        &self,
        pengajuan_id: Uuid,
        user_id: Uuid,
        catatan: Option<String>,
    ) -> AppResult<PengajuanPakaianDinas> {
        // Get current pengajuan
        let pengajuan = self.repository.get_pengajuan_by_id(pengajuan_id).await?;

        // Verify current status is SUBMITTED
        let current_status = AktivitasStatus::from_i32(pengajuan.aktivitas_id)
            .ok_or_else(|| bad_request("Status aktivitas tidak valid"))?;

        if current_status != AktivitasStatus::SubmitToValidator {
            return Err(bad_request(&format!(
                "Pengajuan harus dalam status SUBMITTED untuk diapprove, status saat ini: {}",
                current_status.label()
            )));
        }

        // Update status to APPROVED (1008 - Selesai)
        let new_status = AktivitasStatus::Selesai;
        self.repository
            .update_pengajuan_status(pengajuan_id, new_status.to_i32(), user_id, catatan)
            .await?;

        // Return updated pengajuan
        self.repository.get_pengajuan_by_id(pengajuan_id).await
    }

    /// Reject pengajuan (SUBMITTED -> REJECTED)
    pub async fn reject_pengajuan(
        &self,
        pengajuan_id: Uuid,
        user_id: Uuid,
        catatan: Option<String>,
    ) -> AppResult<PengajuanPakaianDinas> {
        // Get current pengajuan
        let pengajuan = self.repository.get_pengajuan_by_id(pengajuan_id).await?;

        // Verify current status is SUBMITTED
        let current_status = AktivitasStatus::from_i32(pengajuan.aktivitas_id)
            .ok_or_else(|| bad_request("Status aktivitas tidak valid"))?;

        if current_status != AktivitasStatus::SubmitToValidator {
            return Err(bad_request(&format!(
                "Pengajuan harus dalam status SUBMITTED untuk direject, status saat ini: {}",
                current_status.label()
            )));
        }

        // Update status to REJECTED (1006 - Ditolak)
        let new_status = AktivitasStatus::Ditolak;
        self.repository
            .update_pengajuan_status(pengajuan_id, new_status.to_i32(), user_id, catatan)
            .await?;

        // Return updated pengajuan
        self.repository.get_pengajuan_by_id(pengajuan_id).await
    }

    /// Complete pengajuan and generate rekapitulasi (APPROVED -> COMPLETED)
    /// This should be called after document generation
    pub async fn complete_pengajuan(
        &self,
        pengajuan_id: Uuid,
        _user_id: Uuid,
        document_id: Option<Uuid>,
        document_url: Option<String>,
    ) -> AppResult<PengajuanPakaianDinas> {
        // Get current pengajuan
        let pengajuan = self.repository.get_pengajuan_by_id(pengajuan_id).await?;

        // Verify current status is APPROVED
        let current_status = AktivitasStatus::from_i32(pengajuan.aktivitas_id)
            .ok_or_else(|| bad_request("Status aktivitas tidak valid"))?;

        if current_status != AktivitasStatus::Selesai {
            return Err(bad_request(&format!(
                "Pengajuan harus dalam status APPROVED untuk dicomplete, status saat ini: {}",
                current_status.label()
            )));
        }

        // Update status to COMPLETED (1008 - Selesai, but we'll keep it as is since it's already Selesai)
        // In a real implementation, you might have a separate COMPLETED status
        // For now, we'll just update the document metadata
        if let (Some(doc_id), Some(doc_url)) = (document_id, document_url) {
            self.repository
                .update_pengajuan_document(pengajuan_id, doc_id, doc_url)
                .await?;
        }

        // Return updated pengajuan
        self.repository.get_pengajuan_by_id(pengajuan_id).await
    }
}

// ============ Unit Tests ============

/// Most satker one bulk request may carry. A national campaign has a few hundred;
/// the cap keeps one request from holding a connection for minutes.
const BULK_ACTION_MAX: usize = 300;

/// The reason a single row was refused, in words the person can act on. Errors
/// that carry a message of their own pass it on; the rest (a database fault)
/// are not for the reader.
fn alasan_untuk_pengguna(e: &AppError) -> String {
    match e {
        AppError::BadRequest(m)
        | AppError::NotFound(m)
        | AppError::Conflict(m)
        | AppError::Authorization(m)
        | AppError::WorkflowError(m) => m.clone(),
        _ => "Terjadi kesalahan di server saat memproses satker ini".to_string(),
    }
}

// ============ Master: Grup Ukuran dan daftar ukuran (V019) ============
impl PakaianDinasService {
    /// Kode grup yang sah untuk sebuah spesifikasi: ada di `ms_ukuran_group` dan (bila
    /// `harus_aktif`) aktif. Mengembalikan kode kanoniknya.
    async fn grup_spesifikasi_sah(&self, kode: &str, harus_aktif: bool) -> AppResult<String> {
        let kode =
            super::validasi_ukuran::normalisasi_kode_grup(kode).map_err(|e| bad_request(&e))?;
        match self.repository.get_ukuran_grup(&kode).await? {
            Some(g) if g.is_active || !harus_aktif => Ok(g.kode),
            Some(_) => Err(bad_request(&format!("Grup ukuran \"{kode}\" tidak aktif"))),
            None => Err(bad_request(&format!(
                "Grup ukuran \"{kode}\" tidak ada; tambahkan dulu di referensi grup ukuran"
            ))),
        }
    }

    pub async fn get_all_ukuran_grup(&self, hanya_aktif: bool) -> AppResult<Vec<UkuranGrup>> {
        self.repository.get_all_ukuran_grup(hanya_aktif).await
    }

    pub async fn create_ukuran_grup(
        &self,
        request: CreateUkuranGrupRequest,
    ) -> AppResult<UkuranGrup> {
        use validator::Validate;
        request
            .validate()
            .map_err(|e| bad_request(&e.to_string()))?;
        let kode = super::validasi_ukuran::normalisasi_kode_grup(&request.kode)
            .map_err(|e| bad_request(&e))?;
        let tipe = request
            .tipe
            .as_deref()
            .map(|t| t.trim().to_uppercase())
            .unwrap_or_else(|| UkuranGrup::TIPE_PILIHAN.to_string());
        if tipe != UkuranGrup::TIPE_PILIHAN && tipe != UkuranGrup::TIPE_TEKS {
            return Err(bad_request("Tipe grup harus PILIHAN atau TEKS"));
        }
        let nama = request.nama.trim();
        if nama.is_empty() {
            return Err(bad_request("Nama harus diisi"));
        }
        self.repository
            .create_ukuran_grup(
                &kode,
                nama,
                &tipe,
                request.urutan,
                keterangan(request.deskripsi.as_deref()),
            )
            .await
    }

    pub async fn update_ukuran_grup(
        &self,
        kode: &str,
        request: UpdateUkuranGrupRequest,
    ) -> AppResult<UkuranGrup> {
        use validator::Validate;
        request
            .validate()
            .map_err(|e| bad_request(&e.to_string()))?;
        let kode =
            super::validasi_ukuran::normalisasi_kode_grup(kode).map_err(|e| bad_request(&e))?;
        let nama = request.nama.trim();
        if nama.is_empty() {
            return Err(bad_request("Nama harus diisi"));
        }
        // `None` = the request did not mention it: leave what is stored alone.
        let deskripsi = match &request.deskripsi {
            None => None,
            Some(teks) => {
                if teks
                    .as_deref()
                    .is_some_and(|t| t.trim().chars().count() > 500)
                {
                    return Err(bad_request("Deskripsi maksimal 500 karakter"));
                }
                Some(keterangan(teks.as_deref()))
            }
        };
        self.repository
            .update_ukuran_grup(&kode, nama, request.urutan, request.is_active, deskripsi)
            .await
    }

    pub async fn delete_ukuran_grup(&self, kode: &str) -> AppResult<()> {
        let kode =
            super::validasi_ukuran::normalisasi_kode_grup(kode).map_err(|e| bad_request(&e))?;
        self.repository.delete_ukuran_grup(&kode).await
    }

    pub async fn create_ukuran(&self, request: CreateUkuranRequest) -> AppResult<Ukuran> {
        use validator::Validate;
        request
            .validate()
            .map_err(|e| bad_request(&e.to_string()))?;
        let kode = super::validasi_ukuran::normalisasi_kode_grup(&request.group)
            .map_err(|e| bad_request(&e))?;
        let grup = self
            .repository
            .get_ukuran_grup(&kode)
            .await?
            .ok_or_else(|| bad_request(&format!("Grup ukuran \"{kode}\" tidak ada")))?;
        if grup.is_teks() {
            return Err(bad_request(&format!(
                "Grup \"{kode}\" bertipe TEKS: isiannya bebas, tak punya daftar ukuran"
            )));
        }
        // `validate()` memeriksa panjang SEBELUM dipangkas: "   " lolos, lalu menjadi string kosong,
        // dan ukuran kosong tak pernah bisa disimpan (dianggap penghapusan isian).
        let ukuran = request.ukuran.trim();
        if ukuran.is_empty() {
            return Err(bad_request("Ukuran harus diisi"));
        }
        self.repository
            .create_ukuran(
                &kode,
                ukuran,
                request.urutan,
                keterangan(request.deskripsi.as_deref()),
            )
            .await
    }

    pub async fn urutkan_ukuran(
        &self,
        kode: &str,
        request: UrutkanUkuranRequest,
    ) -> AppResult<Vec<Ukuran>> {
        let kode =
            super::validasi_ukuran::normalisasi_kode_grup(kode).map_err(|e| bad_request(&e))?;
        self.repository
            .get_ukuran_grup(&kode)
            .await?
            .ok_or_else(|| AppError::NotFound(format!("Grup ukuran \"{kode}\" tidak ada")))?;
        self.repository.urutkan_ukuran(&kode, &request.ukuran).await
    }

    pub async fn update_ukuran_urutan(
        &self,
        group: &str,
        ukuran: &str,
        request: UpdateUkuranUrutanRequest,
    ) -> AppResult<Ukuran> {
        self.repository
            .update_ukuran_urutan(group, ukuran, request.urutan)
            .await
    }

    pub async fn update_ukuran_deskripsi(
        &self,
        group: &str,
        ukuran: &str,
        request: UpdateUkuranDeskripsiRequest,
    ) -> AppResult<Ukuran> {
        use validator::Validate;
        request
            .validate()
            .map_err(|e| bad_request(&e.to_string()))?;
        self.repository
            .update_ukuran_deskripsi(group, ukuran, keterangan(request.deskripsi.as_deref()))
            .await
    }

    pub async fn delete_ukuran(&self, group: &str, ukuran: &str) -> AppResult<()> {
        self.repository.delete_ukuran(group, ukuran).await
    }
}

/// Keterangan yang disimpan: dipangkas, dan kosong menjadi `None` (dihapus), bukan string kosong
/// yang tampil sebagai kotak hampa di layar.
pub(crate) fn keterangan(teks: Option<&str>) -> Option<&str> {
    teks.map(str::trim).filter(|t| !t.is_empty())
}

/// Eselon seperti dicetak pada kepala laporan: "IV" menjadi "Eselon IV", dan kata kunci
/// `non_eselon` menjadi "Non Eselon" (bukan kata kuncinya).
pub(crate) fn label_eselon(nilai: &str) -> String {
    let nilai = nilai.trim();
    if nilai.eq_ignore_ascii_case(ESELON_NON) {
        "Non Eselon".to_string()
    } else {
        format!("Eselon {}", nilai.to_uppercase())
    }
}

#[cfg(test)]
mod label_eselon_tests {
    use super::*;

    #[test]
    fn a_level_is_printed_as_an_eselon() {
        assert_eq!(label_eselon("IV"), "Eselon IV");
        assert_eq!(label_eselon(" iii "), "Eselon III");
    }

    #[test]
    fn the_non_eselon_keyword_is_printed_as_words_not_as_the_keyword() {
        assert_eq!(label_eselon(ESELON_NON), "Non Eselon");
        assert_eq!(label_eselon("NON_ESELON"), "Non Eselon");
    }
}

#[cfg(test)]
mod keterangan_tests {
    use super::*;
    use crate::pakaian_dinas::models::UpdateUkuranGrupRequest;

    #[test]
    fn a_description_is_trimmed() {
        assert_eq!(keterangan(Some("  ukur dada  ")), Some("ukur dada"));
        assert_eq!(
            keterangan(Some("a\nb")),
            Some("a\nb"),
            "inner whitespace is kept"
        );
    }

    #[test]
    fn nothing_blank_or_missing_is_stored_as_a_description() {
        assert_eq!(keterangan(None), None);
        assert_eq!(keterangan(Some("")), None);
        assert_eq!(
            keterangan(Some("   \t\n ")),
            None,
            "blank clears, it is not stored as spaces"
        );
    }

    fn pembaruan(json: &str) -> UpdateUkuranGrupRequest {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn an_update_that_does_not_mention_the_description_leaves_it_alone() {
        // What a tab opened before the field existed sends: the old editor wrote `nama` and
        // `is_active`, nothing else.
        assert_eq!(
            pembaruan(r#"{"nama":"Baju","is_active":true}"#).deskripsi,
            None
        );
    }

    #[test]
    fn null_and_text_are_both_explicit_instructions() {
        assert_eq!(
            pembaruan(r#"{"nama":"Baju","deskripsi":null}"#).deskripsi,
            Some(None),
            "null = clear"
        );
        assert_eq!(
            pembaruan(r#"{"nama":"Baju","deskripsi":""}"#).deskripsi,
            Some(Some(String::new())),
            "empty text reaches the service, which stores it as no description"
        );
        assert_eq!(
            pembaruan(r#"{"nama":"Baju","deskripsi":"ukur dada"}"#).deskripsi,
            Some(Some("ukur dada".to_string()))
        );
    }
}

// ============ Impor profil ukuran awal ============
impl PakaianDinasService {
    /// Impor satu lot baris profil (lihat `impor_profil.rs`). Yang dicatat ke jejak audit hanya
    /// JUMLAH: tak ada NIP atau nama pada log atau audit.
    pub async fn impor_profil(
        &self,
        request: super::impor_profil::ImporProfilRequest,
        aktor: Option<(Uuid, String, String)>,
    ) -> AppResult<super::impor_profil::ImporProfilHasil> {
        use super::impor_profil::MAKS_BARIS;
        if request.baris.is_empty() {
            return Err(bad_request("Tidak ada baris untuk diimpor"));
        }
        if request.baris.len() > MAKS_BARIS {
            return Err(bad_request(&format!(
                "Satu permintaan paling banyak {MAKS_BARIS} baris (dikirim {}); bagi menjadi beberapa lot",
                request.baris.len()
            )));
        }
        let hasil = self
            .repository
            .impor_profil(&request.baris, request.dry_run)
            .await?;
        tracing::info!(
            dry_run = hasil.dry_run,
            diterima = hasil.diterima,
            dimuat = hasil.baris_dimuat,
            ditolak = hasil.ditolak.len(),
            ukuran_ditulis = hasil.ukuran_ditulis,
            "impor profil ukuran pakaian dinas"
        );
        if !hasil.dry_run
            && let Some(sink) = &self.audit_sink
        {
            let mut event = AuditEvent::new(
                "pakaian_dinas",
                AuditAction::Import,
                "pegawai_pakaian_dinas",
            )
            .action_name("pakaian_dinas.impor_profil")
            .message("Impor profil ukuran awal")
            .metadata(serde_json::json!({
                "diterima": hasil.diterima,
                "baris_dimuat": hasil.baris_dimuat,
                "profil_baru": hasil.profil_baru,
                "ukuran_ditulis": hasil.ukuran_ditulis,
                "ukuran_dilewati_sudah_diisi": hasil.ukuran_dilewati_sudah_diisi,
                "ditolak": hasil.ditolak.len(),
            }));
            if let Some((id, nama, role)) = aktor {
                event = event.actor(id, nama).role(role);
            }
            let _ = sink.log(event).await;
        }
        Ok(hasil)
    }
}

// ============ Profil ukuran per spesifikasi (V019) ============
impl PakaianDinasService {
    pub async fn get_ukuran_profil(&self, nip: &str) -> AppResult<Vec<UkuranProfilItem>> {
        self.repository.get_ukuran_profil(nip).await
    }

    pub async fn simpan_ukuran_profil(
        &self,
        nip: &str,
        nama: Option<&str>,
        request: SimpanUkuranProfilRequest,
    ) -> AppResult<Vec<UkuranProfilItem>> {
        self.repository
            .simpan_ukuran_profil(nip, nama, &request.ukuran, request.with_hijab)
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ─── Aktor::nama_audit ───────────────────────────────────────────

    fn aktor<'a>(nama: &'a str, nip: &'a str, username: &'a str) -> Aktor<'a> {
        Aktor {
            id: Uuid::nil(),
            nip,
            nama,
            username,
        }
    }

    #[test]
    fn nama_audit_prefers_the_persons_own_name() {
        assert_eq!(
            aktor("Budi", "198001", "budi").nama_audit(),
            "Budi (198001)"
        );
    }

    #[test]
    fn nama_audit_falls_back_to_nip_then_login_never_the_placeholder() {
        // The handlers hand over "unknown" when the token carries no name or NIP; that is a
        // placeholder, not a person, and must not reach the trail as one.
        assert_eq!(aktor("unknown", "198001", "budi").nama_audit(), "198001");
        assert_eq!(aktor("  ", "unknown", "budi").nama_audit(), "budi");
        assert_eq!(aktor("unknown", "unknown", "budi").nama_audit(), "budi");
    }

    // ─── Fase 1.8: validate_periode_pakaian_dinas ────────────────────

    #[test]
    fn periode_both_required() {
        assert!(validate_periode_pakaian_dinas(None, None).is_err());
        assert!(
            validate_periode_pakaian_dinas(
                Some(NaiveDate::from_ymd_opt(2027, 1, 1).unwrap()),
                None,
            )
            .is_err()
        );
        assert!(
            validate_periode_pakaian_dinas(
                None,
                Some(NaiveDate::from_ymd_opt(2027, 12, 31).unwrap()),
            )
            .is_err()
        );
    }

    #[test]
    fn periode_start_must_not_exceed_end() {
        let result = validate_periode_pakaian_dinas(
            Some(NaiveDate::from_ymd_opt(2027, 12, 31).unwrap()),
            Some(NaiveDate::from_ymd_opt(2027, 1, 1).unwrap()),
        );
        assert!(result.is_err());
    }

    #[test]
    fn periode_same_day_allowed() {
        let d = NaiveDate::from_ymd_opt(2027, 6, 15).unwrap();
        assert!(validate_periode_pakaian_dinas(Some(d), Some(d)).is_ok());
    }

    #[test]
    fn scope_all_and_semua_ok_without_extras() {
        assert!(validate_scope_satker("all", None, None).is_ok());
        assert!(validate_scope_satker("semua", None, None).is_ok());
    }

    #[test]
    fn scope_wilayah_accepts_one_or_several_wilayah() {
        let dua = vec!["02".to_string(), "10".to_string()];
        assert!(validate_scope_satker_banyak("wilayah", None, Some(&dua), None).is_ok());
        assert!(validate_scope_satker_banyak("wilayah", Some("02"), None, None).is_ok());
        assert!(validate_scope_satker_banyak("wilayah", None, Some(&[]), None).is_err());
        assert!(
            validate_scope_satker_banyak("wilayah", None, Some(&["  ".to_string()]), None).is_err()
        );
    }

    #[test]
    fn scope_wilayah_requires_wilayah_id() {
        assert!(validate_scope_satker("wilayah", None, None).is_err());
        assert!(validate_scope_satker("wilayah", Some("  "), None).is_err());
        assert!(validate_scope_satker("wilayah", Some("Kejati DKI"), None).is_ok());
    }

    #[test]
    fn scope_sebagian_requires_satker_ids() {
        assert!(validate_scope_satker("sebagian", None, None).is_err());
        assert!(validate_scope_satker("sebagian", None, Some(&[])).is_err());
        // MySIMKARI kode_satker, not a uuid (V006/#94).
        assert!(validate_scope_satker("sebagian", None, Some(&["0200010".to_string()])).is_ok());
    }

    #[test]
    fn scope_unknown_rejected() {
        assert!(validate_scope_satker("entah", None, None).is_err());
    }

    #[test]
    fn periode_normal_range_ok() {
        assert!(
            validate_periode_pakaian_dinas(
                Some(NaiveDate::from_ymd_opt(2027, 1, 1).unwrap()),
                Some(NaiveDate::from_ymd_opt(2027, 12, 31).unwrap()),
            )
            .is_ok()
        );
    }

    /// Every legal move, asserted against the real state machine (the test this
    /// replaces only checked that status labels were non-empty and never called
    /// `determine_next_status`, so it certified a table it did not read).
    #[test]
    fn determine_next_status_follows_the_approval_chain() {
        let legal = [
            // satker → wilayah
            (1000, "submit", "operator_satker", 1001),
            (1003, "submit", "operator_satker", 1001),
            // wilayah decides
            (1001, "approve", "validator_wilayah", 1004),
            (1001, "reject", "validator_wilayah", 1003),
            // pusat decides
            (1004, "approve", "validator_pusat", 1008),
            (1004, "reject", "validator_pusat", 1007),
            // pusat sent it back to wilayah: wilayah forwards again or sends it down
            (1007, "approve", "validator_wilayah", 1004),
            (1007, "reject", "validator_wilayah", 1003),
        ];
        for (from, aksi, role, to) in legal {
            assert_eq!(
                PakaianDinasService::determine_next_status(from, aksi, role, false).ok(),
                Some(to),
                "{role} {aksi} at {from} should lead to {to}"
            );
        }
    }

    /// A satker with no Kejati above it skips the wilayah step: its operator submits to pusat, and pusat sends
    /// a return to the operator. Everything else (pusat approving, other roles) is unchanged.
    #[test]
    fn a_satker_without_a_kejati_goes_straight_to_pusat() {
        let f = PakaianDinasService::determine_next_status;
        assert_eq!(f(1000, "submit", "operator_satker", true).ok(), Some(1004));
        assert_eq!(f(1003, "submit", "operator_satker", true).ok(), Some(1004));
        assert_eq!(f(1004, "approve", "validator_pusat", true).ok(), Some(1008));
        assert_eq!(f(1004, "reject", "validator_pusat", true).ok(), Some(1003));
        // The same moves for a satker WITH a Kejati keep the wilayah step.
        assert_eq!(f(1000, "submit", "operator_satker", false).ok(), Some(1001));
        assert_eq!(f(1004, "reject", "validator_pusat", false).ok(), Some(1007));
        // Skipping the step is not a way around the role: admin and the validators still cannot submit.
        for role in ["admin", "validator_wilayah", "validator_pusat"] {
            assert!(
                f(1000, "submit", role, true).is_err(),
                "{role} must not submit for a satker"
            );
        }
        // Pusat's reject must not be reachable by the wilayah validator through the shortcut.
        assert!(f(1004, "reject", "validator_wilayah", true).is_err());
    }

    /// No status may be a dead end unless it is final. A state with no legal move
    /// out for any role is a place a satker can be parked forever — 1007 was one.
    #[test]
    fn no_working_status_is_a_dead_end() {
        let roles = ["operator_satker", "validator_wilayah", "validator_pusat"];
        let actions = ["submit", "approve", "reject"];
        // 1008 (Selesai) is the end of the line; 1006 (Ditolak) is terminal by
        // definition; 1005/1009-1012 are the legacy simpelv1 codes no v2 path
        // enters (they are not reachable, so nothing can be parked in them).
        for code in [1000, 1001, 1003, 1004, 1007] {
            let has_exit = roles.iter().any(|r| {
                actions
                    .iter()
                    .any(|a| PakaianDinasService::determine_next_status(code, a, r, false).is_ok())
            });
            assert!(has_exit, "status {code} has no legal move out for any role");
        }
    }

    /// The new arms are Wilayah's alone: the operator cannot resubmit straight
    /// out of 1007 (skipping Wilayah), and Pusat cannot act on its own return.
    #[test]
    fn a_return_to_wilayah_can_only_be_answered_by_wilayah() {
        for (aksi, role) in [
            ("submit", "operator_satker"),
            ("approve", "validator_pusat"),
            ("reject", "validator_pusat"),
            ("approve", "admin"),
            ("approve", "operator_satker"),
        ] {
            assert!(
                PakaianDinasService::determine_next_status(1007, aksi, role, false).is_err(),
                "{role} {aksi} must not be allowed at 1007"
            );
        }
    }
}
