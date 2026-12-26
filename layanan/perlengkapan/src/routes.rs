//! # API Routes
//!
//! Route definitions for the Perlengkapan service

use axum::{
    Router,
    routing::{delete, get, post, put},
};

use crate::export::handlers::{download_export_job, export_to_excel, get_export_job_status};
use crate::{AppState, dashboard, kebutuhan_bmn, pakaian_dinas, pemakaian_bmn, roadmap_sarpras};

pub fn create_routes(state: AppState) -> Router {
    Router::new()
        // Dashboard.
        //
        // `/dashboard/stats` used to sit here: a SECOND aggregate over
        // `integrasi.siman_aset` whose payload was a strict subset of
        // `/bank-aset/dashboard` (total/nilai/satker/kondisi/kategori), computed
        // by its own query. Two queries, one table, one of them scoped and one
        // not — the home page now reads the scoped superset instead.
        .route(
            "/dashboard/perlengkapan",
            get(dashboard::handlers::get_perlengkapan_dashboard_metrics),
        )
        .route(
            "/dashboard/ws",
            get(dashboard::websocket::dashboard_websocket_handler),
        )
        .route(
            "/dashboard/perlengkapan/export/excel",
            get(dashboard::handlers::export_dashboard_excel),
        )
        .route(
            "/dashboard/perlengkapan/export/pdf",
            get(dashboard::handlers::export_dashboard_pdf),
        )
        // Bank Aset (unified SIMAN façade)
        .route("/bank-aset", get(crate::bank_aset::list_bank_aset))
        .route("/bank-aset/lookup", get(crate::bank_aset::lookup_bank_aset))
        // Must be registered BEFORE `/bank-aset/{id}`: axum matches literal
        // segments ahead of parameters, but keeping them adjacent in source
        // order is what makes that visible to the next reader.
        .route(
            "/bank-aset/kodefikasi",
            get(crate::bank_aset::get_bank_aset_kodefikasi),
        )
        .route(
            "/bank-aset/dashboard",
            get(crate::bank_aset::get_bank_aset_dashboard),
        )
        .route(
            "/bank-aset/sebaran",
            get(crate::bank_aset::get_bank_aset_sebaran),
        )
        .route(
            "/bank-aset/last-sync",
            get(crate::bank_aset::get_bank_aset_last_sync),
        )
        .route(
            "/bank-aset/filter-options",
            get(crate::bank_aset::get_bank_aset_filter_options),
        )
        .route(
            "/bank-aset/{id}",
            get(crate::bank_aset::get_bank_aset_detail),
        )
        // Analisis Kebutuhan
        .route(
            "/analisis",
            get(crate::analisis::get_all_analisis).post(crate::analisis::create_analisis),
        )
        .route("/analisis/{id}", get(crate::analisis::get_analisis_by_id))
        // Penghapusan BMN (Workflow-enabled)
        .route(
            "/penghapusan-bmn",
            get(crate::penghapusan_bmn::list_penghapusan_bmn)
                .post(crate::penghapusan_bmn::create_penghapusan_bmn),
        )
        .route(
            "/penghapusan-bmn/{id}",
            get(crate::penghapusan_bmn::get_penghapusan_bmn)
                .put(crate::penghapusan_bmn::update_penghapusan_bmn)
                .delete(crate::penghapusan_bmn::delete_penghapusan_bmn),
        )
        .route(
            "/penghapusan-bmn/{id}/detail",
            get(crate::penghapusan_bmn::get_penghapusan_bmn_detail),
        )
        .route(
            "/penghapusan-bmn/{id}/verifikasi-siman",
            get(crate::penghapusan_bmn::verify_penghapusan_asset_siman),
        )
        .route(
            "/penghapusan-bmn/{id}/transition",
            post(crate::penghapusan_bmn::transition_penghapusan_bmn),
        )
        .route(
            "/penghapusan-bmn/{id}/submit-wilayah",
            post(crate::penghapusan_bmn::submit_to_wilayah),
        )
        .route(
            "/penghapusan-bmn/{id}/validator-wilayah",
            post(crate::penghapusan_bmn::validator_wilayah_action),
        )
        .route(
            "/penghapusan-bmn/{id}/forward-pusat",
            post(crate::penghapusan_bmn::forward_to_pusat),
        )
        .route(
            "/penghapusan-bmn/{id}/verifikasi-pusat",
            post(crate::penghapusan_bmn::verifikasi_pusat),
        )
        .route(
            "/penghapusan-bmn/{id}/return-operator",
            post(crate::penghapusan_bmn::return_to_operator),
        )
        .route(
            "/penghapusan-bmn/{id}/generate-sk",
            post(crate::penghapusan_bmn::generate_konsep_sk),
        )
        .route(
            "/penghapusan-bmn/{id}/generate-konsep-sk",
            post(crate::penghapusan_bmn::generate_konsep_sk),
        )
        // Stream the konsep SK in either DOCX (editable) or PDF (final) form.
        // {format} = "docx" | "pdf".
        .route(
            "/penghapusan-bmn/{id}/konsep-sk.{format}",
            get(crate::penghapusan_bmn::serve_konsep_sk),
        )
        .route(
            "/penghapusan-bmn/{id}/upload-signed-sk",
            post(crate::penghapusan_bmn::upload_signed_sk),
        )
        // V029 (Fase 1.9): SK Wilayah endpoints — Validator Wilayah
        // (mewakili Kepala Kejaksaan Tinggi) untuk kewenangan WILAYAH.
        .route(
            "/penghapusan-bmn/{id}/generate-sk-wilayah",
            post(crate::penghapusan_bmn::generate_konsep_sk_wilayah),
        )
        .route(
            "/penghapusan-bmn/{id}/upload-signed-sk-wilayah",
            post(crate::penghapusan_bmn::upload_signed_sk_wilayah),
        )
        .route(
            "/penghapusan-bmn/{id}/document",
            get(crate::penghapusan_bmn::get_penghapusan_document),
        )
        // File upload (Fase 0.6): Surat Usulan + Lampiran[]
        .route(
            "/penghapusan-bmn/{id}/lampiran",
            get(crate::penghapusan_bmn::list_lampiran)
                .post(crate::penghapusan_bmn::upload_lampiran),
        )
        // ============ Pemakaian BMN cek (Fase 1.11) ============
        .route(
            "/pemakaian-bmn/cek-pegawai/{nip}",
            get(crate::pemakaian_bmn::cek_pegawai),
        )
        .route("/pemakaian-bmn/cek-bmn", get(crate::pemakaian_bmn::cek_bmn))
        // ============ Pakaian Dinas Routes ============
        // Master: Jenis Pakaian Dinas
        .route(
            "/pakaian-dinas/jenis",
            get(pakaian_dinas::get_all_jenis_pakaian).post(pakaian_dinas::create_jenis_pakaian),
        )
        .route(
            "/pakaian-dinas/jenis/{id}",
            get(pakaian_dinas::get_jenis_pakaian_by_id)
                .put(pakaian_dinas::update_jenis_pakaian)
                .delete(pakaian_dinas::delete_jenis_pakaian),
        )
        // Saklar pilihan hijab di daftar jenis: hanya tandanya (V023), admin.
        .route(
            "/pakaian-dinas/jenis/{id}/pilihan-hijab",
            put(pakaian_dinas::set_pilihan_hijab_jenis),
        )
        // Gambar jenis dan spesifikasi (V022): dibaca semua peran, dipasang admin dan validator pusat.
        .route(
            "/pakaian-dinas/jenis/{id}/gambar",
            get(pakaian_dinas::get_gambar_jenis)
                .put(pakaian_dinas::pasang_gambar_jenis)
                .delete(pakaian_dinas::hapus_gambar_jenis),
        )
        .route(
            "/pakaian-dinas/spesifikasi/{id}/gambar",
            get(pakaian_dinas::get_gambar_spesifikasi)
                .put(pakaian_dinas::pasang_gambar_spesifikasi)
                .delete(pakaian_dinas::hapus_gambar_spesifikasi),
        )
        // Master: Spesifikasi Pakaian Dinas
        .route(
            "/pakaian-dinas/spesifikasi",
            get(pakaian_dinas::get_all_spesifikasi).post(pakaian_dinas::create_spesifikasi),
        )
        .route(
            "/pakaian-dinas/spesifikasi/{id}",
            get(pakaian_dinas::get_spesifikasi_by_id)
                .put(pakaian_dinas::update_spesifikasi)
                .delete(pakaian_dinas::delete_spesifikasi_handler),
        )
        // Master: SubSpesifikasi Pakaian Dinas
        .route(
            "/pakaian-dinas/subspesifikasi",
            get(pakaian_dinas::get_all_subspesifikasi).post(pakaian_dinas::create_subspesifikasi),
        )
        .route(
            "/pakaian-dinas/subspesifikasi/{id}",
            get(pakaian_dinas::get_subspesifikasi_by_id)
                .delete(pakaian_dinas::delete_subspesifikasi_handler),
        )
        // Master: Grup Ukuran + daftar ukuran per grup (V019). Dibaca semua peran, diubah admin dan
        // validator pusat (dijaga di handler; jenis dan spesifikasi tetap admin saja).
        .route(
            "/pakaian-dinas/ukuran-grup",
            get(pakaian_dinas::get_all_ukuran_grup).post(pakaian_dinas::create_ukuran_grup),
        )
        .route(
            "/pakaian-dinas/ukuran-grup/{kode}",
            put(pakaian_dinas::update_ukuran_grup).delete(pakaian_dinas::delete_ukuran_grup),
        )
        .route(
            "/pakaian-dinas/ukuran-grup/{kode}/urutan-ukuran",
            put(pakaian_dinas::urutkan_ukuran),
        )
        .route(
            "/pakaian-dinas/impor-profil",
            post(pakaian_dinas::impor_profil),
        )
        .route(
            "/pakaian-dinas/ukuran",
            get(pakaian_dinas::get_all_ukuran).post(pakaian_dinas::create_ukuran),
        )
        .route(
            "/pakaian-dinas/ukuran/{group}/{ukuran}",
            put(pakaian_dinas::update_ukuran_urutan).delete(pakaian_dinas::delete_ukuran),
        )
        .route(
            "/pakaian-dinas/ukuran/{group}/{ukuran}/deskripsi",
            put(pakaian_dinas::update_ukuran_deskripsi),
        )
        // Pengajuan Pakaian Dinas
        .route(
            "/pakaian-dinas/pengajuan",
            get(pakaian_dinas::get_all_pengajuan_pakaian)
                .post(pakaian_dinas::create_pengajuan_pakaian),
        )
        .route(
            "/pakaian-dinas/pengajuan/{id}",
            get(pakaian_dinas::get_pengajuan_pakaian_by_id)
                .put(pakaian_dinas::update_pengajuan_pakaian)
                .delete(pakaian_dinas::delete_pengajuan_pakaian),
        )
        // Pemilih satker di form kampanye ("satuan kerja tertentu").
        .route(
            "/pakaian-dinas/satker-pilihan",
            get(pakaian_dinas::list_satker_pilihan),
        )
        // Wilayah hukum di form kampanye: setiap Kejaksaan Tinggi dan "KEJAKSAAN AGUNG".
        .route(
            "/pakaian-dinas/wilayah-pilihan",
            get(pakaian_dinas::list_wilayah_pilihan),
        )
        // Pengajuan Satker
        .route(
            "/pakaian-dinas/pengajuan/{pengajuan_id}/satker",
            get(pakaian_dinas::get_pengajuan_satker_list),
        )
        // Pengisian ukuran per satker. Rute literal `pegawai` didaftarkan
        // pada segmen yang sama dengan `{satker_code}`, jadi urutannya
        // mengikuti pola yang sudah dipakai di berkas ini: yang lebih spesifik
        // lebih dulu.
        .route(
            "/pakaian-dinas/pengajuan/{pengajuan_id}/satker/{satker_code}/pegawai",
            get(pakaian_dinas::get_roster_pengisian),
        )
        .route(
            "/pakaian-dinas/pengajuan/{pengajuan_id}/satker/{satker_code}/pegawai/{nip}",
            put(pakaian_dinas::simpan_ukuran_pegawai)
                .delete(pakaian_dinas::hapus_pegawai_dari_pengajuan),
        )
        .route(
            "/pakaian-dinas/pengajuan/{pengajuan_id}/satker/{satker_code}/pegawai/{nip}/keluarkan",
            delete(pakaian_dinas::masukkan_kembali_pegawai),
        )
        // Ekspor roster dibuat di browser; endpoint ini hanya mencatatnya.
        .route(
            "/pakaian-dinas/pengajuan/{pengajuan_id}/satker/{satker_code}/ekspor",
            post(pakaian_dinas::catat_ekspor_roster),
        )
        // Pengisian lewat Excel: unduh daftar pegawai, unggah kembali yang sudah diisi.
        .route(
            "/pakaian-dinas/pengajuan/{pengajuan_id}/satker/{satker_code}/ukuran-excel",
            get(pakaian_dinas::unduh_template_ukuran)
                .post(pakaian_dinas::impor_ukuran_excel)
                .layer(axum::extract::DefaultBodyLimit::max(
                    pakaian_dinas::MAKS_BYTE_EXCEL + pakaian_dinas::RUANG_BINGKAI_MULTIPART,
                )),
        )
        .route(
            "/pakaian-dinas/satker/{id}",
            get(pakaian_dinas::get_pengajuan_satker_by_id),
        )
        .route(
            "/pakaian-dinas/satker/{id}/aktivitas",
            get(pakaian_dinas::get_pengajuan_satker_aktivitas),
        )
        // Workflow Actions
        .route(
            "/pakaian-dinas/validator-action",
            post(pakaian_dinas::process_validator_action),
        )
        .route(
            "/pakaian-dinas/validator-action/bulk",
            post(pakaian_dinas::process_validator_action_bulk),
        )
        .route(
            "/pakaian-dinas/menunggu",
            get(pakaian_dinas::get_menunggu_pakaian_dinas),
        )
        // Pre-flight readiness for the confirmation dialogs before a level
        // advances (operator submit / wilayah forward / pusat finalise).
        .route(
            "/pakaian-dinas/pengajuan/{pengajuan_id}/kesiapan",
            get(pakaian_dinas::get_kesiapan_pakaian_dinas),
        )
        // Monitoring: progress per level (campaign, wilayah, satker) of one campaign.
        .route(
            "/pakaian-dinas/pengajuan/{pengajuan_id}/progres",
            get(pakaian_dinas::get_progres_pakaian_dinas),
        )
        // Ekspor tabel progres dibuat di browser; endpoint ini hanya mencatatnya.
        .route(
            "/pakaian-dinas/pengajuan/{pengajuan_id}/progres/ekspor",
            post(pakaian_dinas::catat_ekspor_progres),
        )
        // Personal Uniform Sizes
        .route(
            "/pakaian-dinas/ukuran-pakaian-pegawai",
            get(pakaian_dinas::get_personal_ukuran).post(pakaian_dinas::update_personal_ukuran),
        )
        // Profil ukuran per spesifikasi (V019): pengganti tiga kolom tetap di atas.
        .route(
            "/pakaian-dinas/ukuran-profil",
            get(pakaian_dinas::get_ukuran_profil).put(pakaian_dinas::simpan_ukuran_profil),
        )
        // Pegawai Profile (reporting fields + sizes)
        .route(
            "/pakaian-dinas/pegawai-profile",
            post(pakaian_dinas::upsert_pegawai_profile),
        )
        .route(
            "/pakaian-dinas/pegawai-profile/bulk",
            post(pakaian_dinas::bulk_upsert_pegawai_profiles),
        )
        // Spesifikasi by Jenis (sub-resource)
        .route(
            "/pakaian-dinas/jenis/{jenis_id}/spesifikasi",
            get(pakaian_dinas::get_spesifikasi_by_jenis),
        )
        // Ekspor daftar spesifikasi dibuat di browser; endpoint ini hanya mencatatnya.
        .route(
            "/pakaian-dinas/jenis/{jenis_id}/spesifikasi/ekspor",
            post(pakaian_dinas::catat_ekspor_spesifikasi),
        )
        // MySIMKARI Integration
        .route(
            "/pakaian-dinas/pegawai-satker/{satker_id}",
            get(pakaian_dinas::get_pegawai_by_satker),
        )
        .route(
            "/pakaian-dinas/pegawai-satker/{satker_id}/with-sizes",
            get(pakaian_dinas::get_pegawai_with_sizes),
        )
        .route(
            "/pakaian-dinas/pegawai-satker/{satker_id}/roster",
            get(pakaian_dinas::get_pegawai_roster_with_sync),
        )
        // Reports
        .route(
            "/pakaian-dinas/laporan/rekap-ukuran",
            get(pakaian_dinas::get_laporan_rekap_ukuran),
        )
        .route(
            "/pakaian-dinas/laporan/daftar-pegawai",
            get(pakaian_dinas::get_laporan_daftar_pegawai),
        )
        .route(
            "/pakaian-dinas/laporan/daftar-kolom",
            get(pakaian_dinas::get_laporan_daftar_kolom),
        )
        .route(
            "/pakaian-dinas/laporan/cetak",
            get(pakaian_dinas::cetak_laporan),
        )
        // Workflow Transitions
        .route(
            "/pakaian-dinas/pengajuan/{id}/submit",
            post(pakaian_dinas::submit_pengajuan_handler),
        )
        .route(
            "/pakaian-dinas/pengajuan/{id}/approve",
            post(pakaian_dinas::approve_pengajuan_handler),
        )
        .route(
            "/pakaian-dinas/pengajuan/{id}/reject",
            post(pakaian_dinas::reject_pengajuan_handler),
        )
        .route(
            "/pakaian-dinas/pengajuan/{id}/rekapitulasi",
            get(pakaian_dinas::download_rekapitulasi_handler),
        )
        // ============ Kebutuhan BMN Routes ============
        //
        // `/kebutuhan-bmn/dashboard` used to sit here. It had no caller in
        // either frontend and no e2e — a third counting of kebutuhan campaigns
        // beside `/dashboard/perlengkapan` and `/kebutuhan-bmn/laporan/rekap`,
        // each with its own definition. Removed rather than given a fourth
        // scope to maintain.
        // Laporan rekap (E-5) — cross-campaign recap + XLSX/PDF export.
        // Registered before `/kebutuhan-bmn/pengajuan/{id}` style paths so the
        // literal segment is never shadowed by a param route.
        .route(
            "/kebutuhan-bmn/laporan/rekap",
            get(kebutuhan_bmn::get_rekap_laporan),
        )
        .route(
            "/kebutuhan-bmn/laporan/rekap/export",
            get(kebutuhan_bmn::export_rekap_laporan),
        )
        // Feeds the laporan status filter. Registered next to the recap it
        // filters so the two stay visibly paired.
        .route(
            "/kebutuhan-bmn/laporan/status-options",
            get(kebutuhan_bmn::get_laporan_status_options),
        )
        // Pengajuan CRUD
        .route(
            "/kebutuhan-bmn/pengajuan",
            get(kebutuhan_bmn::get_all_pengajuan).post(kebutuhan_bmn::create_pengajuan),
        )
        .route(
            "/kebutuhan-bmn/pengajuan/{id}",
            get(kebutuhan_bmn::get_pengajuan_by_id)
                .put(kebutuhan_bmn::update_pengajuan)
                .delete(kebutuhan_bmn::delete_pengajuan),
        )
        // Pengajuan Workflow
        .route(
            "/kebutuhan-bmn/pengajuan/{id}/transition",
            post(kebutuhan_bmn::transition_pengajuan_status),
        )
        .route(
            "/kebutuhan-bmn/pengajuan/{id}/export",
            get(kebutuhan_bmn::export_pengajuan),
        )
        // V029 (Fase 1.7): Daftar wilayah Kejaksaan Tinggi utk dropdown FE
        // saat user pilih pilihan_satker = wilayah.
        .route(
            "/kebutuhan-bmn/wilayah",
            get(kebutuhan_bmn::list_wilayah_kejati),
        )
        // Pengajuan Satker
        .route(
            "/kebutuhan-bmn/pengajuan/{id}/satker",
            get(kebutuhan_bmn::get_pengajuan_satkers).post(kebutuhan_bmn::add_satker_to_pengajuan),
        )
        // V029 (Fase 1.6): Daftar allowed-list BMN utk pengajuan
        .route(
            "/kebutuhan-bmn/pengajuan/{id}/bmn-referensi",
            get(kebutuhan_bmn::list_bmn_referensi_handler),
        )
        // Satker Operations
        .route(
            "/kebutuhan-bmn/satker/{id}",
            get(kebutuhan_bmn::get_satker_detail),
        )
        .route(
            "/kebutuhan-bmn/satker/{id}/transition",
            post(kebutuhan_bmn::transition_satker_status),
        )
        .route(
            "/kebutuhan-bmn/satker/{id}/aktivitas",
            get(kebutuhan_bmn::get_satker_aktivitas),
        )
        .route(
            "/kebutuhan-bmn/satker/{id}/analisis",
            get(kebutuhan_bmn::get_analisis_kelayakan),
        )
        // Laporan Hasil Analisis Kebutuhan BMN (Fase 0.8): preview inline (PDF
        // di-iframe FE) + download attachment (PDF; DOCX follow-up).
        .route(
            "/kebutuhan-bmn/satker/{id}/laporan/preview",
            get(kebutuhan_bmn::preview_laporan_analisis),
        )
        .route(
            "/kebutuhan-bmn/satker/{id}/laporan/download",
            get(kebutuhan_bmn::download_laporan_analisis),
        )
        // Satker Workflow Actions (Validator Wilayah & Pusat)
        .route(
            "/kebutuhan-bmn/satker/{id}/submit-wilayah",
            post(kebutuhan_bmn::submit_satker_to_wilayah),
        )
        .route(
            "/kebutuhan-bmn/satker/{id}/validator-wilayah",
            post(kebutuhan_bmn::validator_wilayah_action),
        )
        .route(
            "/kebutuhan-bmn/satker/{id}/keputusan-pusat",
            post(kebutuhan_bmn::validator_pusat_keputusan),
        )
        .route(
            "/kebutuhan-bmn/satker/{id}/validator-pusat",
            post(kebutuhan_bmn::validator_pusat_keputusan),
        )
        // Barang Operations
        .route(
            "/kebutuhan-bmn/satker/{id}/barang",
            post(kebutuhan_bmn::create_barang),
        )
        .route(
            "/kebutuhan-bmn/barang/{id}/approval",
            put(kebutuhan_bmn::update_barang_approval),
        )
        .route(
            "/kebutuhan-bmn/barang/{id}",
            delete(kebutuhan_bmn::delete_barang),
        )
        // Priority Setting
        .route(
            "/kebutuhan-bmn/prioritas",
            post(kebutuhan_bmn::set_barang_prioritas),
        )
        // SIMAN Integration
        // Advanced Search
        .route(
            "/kebutuhan-bmn/search",
            get(kebutuhan_bmn::search_kebutuhan),
        )
        .route(
            "/kebutuhan-bmn/search/suggestions",
            get(kebutuhan_bmn::get_search_suggestions),
        )
        // Batch Operations
        .route(
            "/kebutuhan-bmn/batch/approve",
            post(kebutuhan_bmn::batch_approve_kebutuhan),
        )
        .route(
            "/kebutuhan-bmn/batch/reject",
            post(kebutuhan_bmn::batch_reject_kebutuhan),
        )
        .route(
            "/kebutuhan-bmn/batch/update-status",
            post(kebutuhan_bmn::batch_update_status),
        )
        // ============ Export Routes ============
        .route("/export/excel", get(export_to_excel))
        .route("/export/jobs/{id}/status", get(get_export_job_status))
        .route("/export/jobs/{id}/download", get(download_export_job))
        // ============ Predictive Analytics (Forecast) Routes ============
        .route("/forecast", get(roadmap_sarpras::get_forecast))
        .route(
            "/forecast/summary",
            get(roadmap_sarpras::get_forecast_summary),
        )
        .route(
            "/forecast/compare",
            get(roadmap_sarpras::get_forecast_compare),
        )
        .route("/forecast/export", get(roadmap_sarpras::export_forecast))
        // ============ Pemakaian BMN Routes ============
        // Permit CRUD
        .route(
            "/pemakaian-bmn",
            get(pemakaian_bmn::list_permits).post(pemakaian_bmn::create_permit),
        )
        .route(
            "/pemakaian-bmn/{id}",
            get(pemakaian_bmn::get_permit_by_id).put(pemakaian_bmn::update_permit),
        )
        // Workflow Actions
        .route(
            "/pemakaian-bmn/{id}/transition",
            post(pemakaian_bmn::transition_permit_status),
        )
        .route(
            "/pemakaian-bmn/{id}/activate",
            post(pemakaian_bmn::activate_permit),
        )
        // V035 (Fase 1.5): Alur internal-satker 3-step approval.
        .route(
            "/pemakaian-bmn/{id}/validator-satker-action",
            post(pemakaian_bmn::validator_satker_action),
        )
        .route(
            "/pemakaian-bmn/{id}/approver-satker-action",
            post(pemakaian_bmn::approver_satker_action),
        )
        .route(
            "/pemakaian-bmn/{id}/resubmit",
            post(pemakaian_bmn::operator_resubmit),
        )
        .route(
            "/pemakaian-bmn/{id}/document",
            get(pemakaian_bmn::get_permit_document),
        )
        // Document Generation & Upload
        .route(
            "/pemakaian-bmn/{id}/generate-konsep-surat",
            post(pemakaian_bmn::generate_konsep_surat),
        )
        // Stream the konsep surat in either DOCX (editable) or PDF (final)
        // form. {format} = "docx" | "pdf".
        .route(
            "/pemakaian-bmn/{id}/konsep-surat.{format}",
            get(pemakaian_bmn::serve_konsep_surat),
        )
        // Fase 1.10: SK Izin Pemakaian BMN 2-halaman PDF (info pegawai +
        // daftar BMN). Stream inline.
        .route(
            "/pemakaian-bmn/{id}/sk-izin.pdf",
            get(pemakaian_bmn::serve_sk_izin_pdf),
        )
        .route(
            "/pemakaian-bmn/{id}/upload-signed-pdf",
            post(pemakaian_bmn::upload_signed_pdf),
        )
        .route(
            "/pemakaian-bmn/{id}/revoke",
            post(pemakaian_bmn::revoke_permit),
        )
        .route(
            "/pemakaian-bmn/{id}/renew",
            post(pemakaian_bmn::renew_permit),
        )
        // BMN Availability & History
        .route(
            "/pemakaian-bmn/bmn/{bmn_nup}/availability",
            get(pemakaian_bmn::check_bmn_availability),
        )
        .route(
            "/pemakaian-bmn/bmn/{bmn_nup}/history",
            get(pemakaian_bmn::get_bmn_usage_history),
        )
        // Pegawai History
        .route(
            "/pemakaian-bmn/pegawai/{pegawai_nip}/history",
            get(pemakaian_bmn::get_pegawai_usage_history),
        )
        // Expiry Management
        .route(
            "/pemakaian-bmn/expiring",
            get(pemakaian_bmn::get_expiring_permits),
        )
        .route(
            "/pemakaian-bmn/auto-expire",
            post(pemakaian_bmn::auto_expire_permits),
        )
        // Monitoring Dashboard (read-only — Validator Wilayah & Pusat)
        .route(
            "/pemakaian-bmn/monitoring/summary",
            get(pemakaian_bmn::get_monitoring_summary),
        )
        .route(
            "/pemakaian-bmn/monitoring/active-usage",
            get(pemakaian_bmn::get_active_usage_dashboard),
        )
        // Daftar per-izin: satker, nama barang, NUP, pegawai, jangka waktu.
        .route(
            "/pemakaian-bmn/monitoring/pemakaian",
            get(pemakaian_bmn::list_pemakaian_monitoring),
        )
        // ============ Workflow Definition Routes ============
        .route(
            // Read-only: the four workflows are defined in Rust
            // (`WorkflowConfig::default_*`) and the engine is constructed from
            // them at boot. There is deliberately no write path — see
            // `workflow/definition_handlers.rs`.
            "/workflow/definitions",
            get(crate::workflow::definition_handlers::get_workflow_definitions),
        )
        .route(
            "/workflow/definitions/{name}",
            get(crate::workflow::definition_handlers::get_workflow_definition_by_name),
        )
        // ============ Workflow Monitoring Routes ============
        .route(
            "/workflow/monitoring/metrics",
            get(crate::workflow::handlers::get_workflow_metrics),
        )
        .route(
            "/workflow/monitoring/active",
            get(crate::workflow::handlers::get_active_workflows),
        )
        .route(
            "/workflow/monitoring/sla-breaches",
            get(crate::workflow::handlers::get_sla_breaches),
        )
        .route(
            "/workflow/monitoring/bottlenecks",
            get(crate::workflow::handlers::get_bottlenecks),
        )
        // ============ Integrasi circuit-breaker status (FE banner) ============
        // Auth'd, lightweight view of SIMAN/MySIMKARI/MonSAKTI breaker state.
        .route(
            "/integrasi/circuit-status",
            get(crate::shared::health::integrasi_circuit_status),
        )
        // ============ Profil pemanggil ============
        // The profile menu's photo. Kepegawaian data, read through this service
        // (the microfrontend may not call Authenc); the NIP comes from the token.
        .route("/profil/foto", get(crate::profil::get_foto_profil))
        // ============ Cross-module audit trail (BPK-ready) ============
        // Reads perlengkapan.audit_log (every module's AuditSink events). Pull a
        // single record's full history via ?entity=<type>&resource_id=<id>.
        // `/audit/facets` lists the values that actually occur in the trail, so a
        // filter dropdown can never offer a value nothing was ever logged under.
        .route("/audit", get(crate::audit::list_audit_trail))
        .route("/audit/facets", get(crate::audit::list_audit_facets))
        // Self-service: every authenticated user may read their OWN trail. Scoped
        // server-side to the token's user id; cross-satker audit stays `/audit`.
        .route("/audit/saya", get(crate::audit::list_my_audit_trail))
        .route(
            "/audit/saya/facets",
            get(crate::audit::list_my_audit_facets),
        )
        // ============ Feature/menu authorization (per role) ============
        // The sidebar and route guards ask which surfaces the caller may see.
        // Overrides are edited by administrators below; this read endpoint is
        // available to every authenticated caller because it only describes
        // the caller's own token.
        .route("/authz/features", get(crate::admin::get_my_features))
        // ============ Admin Routes (master data + templates) ============
        // Audited emergency override (reason mandatory, logged before acting) and
        // its review log — see `admin::break_glass`.
        .route("/admin/break-glass", get(crate::admin::list_break_glass))
        .route(
            "/admin/break-glass/{module}/{id}/transition",
            post(crate::admin::break_glass_transition),
        )
        // Outcome of every master-data sync run (`integrasi.sync_status`, written by
        // integrasi's scheduler) — see `admin::sync_status`.
        .route(
            "/admin/status-sinkronisasi",
            get(crate::admin::list_sync_status),
        )
        .route("/admin/master", get(crate::admin::list_master_sources))
        .route(
            "/admin/master/{source}",
            get(crate::admin::list_master_records).post(crate::admin::create_master_record),
        )
        .route(
            "/admin/master/{source}/{id}",
            put(crate::admin::update_master_record).delete(crate::admin::delete_master_record),
        )
        // Dynamic feature/menu authorization per role (V024). DELETE drops the
        // override and returns the role to its built-in default.
        .route("/admin/rbac", get(crate::admin::get_rbac_matrix))
        .route(
            "/admin/rbac/{role}",
            put(crate::admin::update_rbac_role).delete(crate::admin::reset_rbac_role),
        )
        // ============ Notifikasi Inbox ============
        // Per-user inbox surfaced from `notifikasi.in_app_notifications`.
        // `NotifikasiService::send` is the canonical writer; these endpoints
        // are the reader half.
        .route(
            "/notifikasi/unread-count",
            get(crate::notifikasi::api::unread_count),
        )
        .route("/notifikasi", get(crate::notifikasi::api::list_notifikasi))
        .route(
            "/notifikasi/{id}/read",
            axum::routing::patch(crate::notifikasi::api::mark_read),
        )
        .route(
            "/notifikasi/read-all",
            post(crate::notifikasi::api::mark_all_read),
        )
        // ============ Bantuan / Helpdesk ============
        // Backs /bantuan/helpdesk. Reads are scoped by the caller's claims
        // (own tickets; everything for admin/helpdesk staff) — see
        // `bantuan::ticket::TicketActor`. /bantuan/faq + /bantuan/panduan are
        // static FE pages and intentionally have no endpoint.
        .route(
            "/bantuan/tiket",
            get(crate::bantuan::handlers::list_tickets)
                .post(crate::bantuan::handlers::create_ticket),
        )
        .route(
            "/bantuan/tiket/{id}",
            get(crate::bantuan::handlers::get_ticket),
        )
        .route(
            "/bantuan/tiket/{id}/status",
            put(crate::bantuan::handlers::update_ticket_status),
        )
        .route(
            "/bantuan/tiket/{id}/komentar",
            get(crate::bantuan::handlers::list_ticket_comments)
                .post(crate::bantuan::handlers::add_ticket_comment),
        )
        .route("/admin/templates", get(crate::admin::list_templates))
        .route("/admin/templates/{id}", get(crate::admin::get_template))
        // POST renders a live preview of the template without persisting.
        // `?format=pdf|docx|xlsx|html|csv`; body `{ "data": {...} }` overrides
        // the template's stored sample_data.
        .route(
            "/admin/templates/{id}/preview",
            post(crate::admin::preview_template),
        )
        // ============ IAM admin console (forwarded to authenc) ============
        // The portal may not call authenc itself (#1214). Authenc decides who is an
        // administrator and writes the audit row; see `iam_admin`. Keep every such
        // route under `/iam`: the gateway allowlist matches that prefix.
        .route("/iam/users", post(crate::iam_admin::create_user))
        .route(
            "/iam/users/{id}/mysimkari",
            post(crate::iam_admin::sync_user),
        )
        .route(
            "/iam/pegawai/lookup",
            post(crate::iam_admin::lookup_pegawai),
        )
        // NOTE: no `/admin/users*` routes. They queried relations no migration
        // creates, and user/role administration belongs to authenc (SSoT) —
        // see the note in `admin/mod.rs`. `/iam/*` above only forwards.
        .with_state(state)
}
