//! Kebutuhan BMN Satker Detail Component
//!
//! Displays satker-specific view with goods list, workflow, and analysis.

use crate::api::bank_aset::KodefikasiBarang;
use crate::api::{
    AnalisisKelayakanResponse, CreateKebutuhanBmnBarangRequest, KebutuhanBmnStatus,
    KebutuhanValidatorWilayahActionRequest, PengajuanKebutuhanBmnAktivitas,
    PengajuanKebutuhanBmnBarang, PengajuanKebutuhanBmnSatker, SatkerWithBarangResponse,
    SubmitKebutuhanSatkerRequest, ValidatorPusatKeputusanRequest, create_kebutuhan_bmn_barang,
    delete_kebutuhan_bmn_barang, fetch_satker_aktivitas, fetch_satker_analisis,
    fetch_satker_with_barang, kebutuhan_validator_pusat_keputusan,
    kebutuhan_validator_wilayah_action, submit_kebutuhan_satker_to_wilayah,
};
use crate::components::kebutuhan_bmn_tabel::{
    KOLOM_ANALISIS, KOLOM_ANGKA_ANALISIS, KOLOM_ANGKA_BARANG, KOLOM_BARANG, baris_analisis,
    baris_barang,
};
use crate::components::layout::{
    FormField, InfoField, LoadingState, PageLayout, SectionCard, StatCard,
};
use crate::components::reference_picker::KodefikasiPicker;
use crate::components::workflow_ui::{StepStatus, WorkflowStep, WorkflowTimeline};
use crate::features::auth::AuthService;
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_router::hooks::use_params_map;
use lib_ui::components::charts::format_id;
use lib_ui::components::data_table::{BarisTabel, TableSearch, TableToolbar};
use lib_ui::components::icon::AppIcon;
use lib_ui::hooks::LatestOnly;
use lib_ui::utils::formatters::format_iso_local;
use phosphor_leptos::{
    ARROW_COUNTER_CLOCKWISE, ARROW_LEFT, CHECK, CHECK_CIRCLE, FAST_FORWARD, INFO, PAPER_PLANE_TILT,
    PLUS, TRASH, WARNING_CIRCLE, X, X_CIRCLE,
};

fn sync_state_badge_class(state: &str) -> &'static str {
    if state.contains("SUCCESS") {
        "lencana-baik"
    } else if state.contains("FAILED") {
        "lencana-bahaya"
    } else if state.contains("RUNNING") {
        "lencana-info"
    } else {
        ""
    }
}

fn sync_state_label(state: &str) -> &'static str {
    if state.contains("SUCCESS") {
        "Sinkron Berhasil"
    } else if state.contains("FAILED") {
        "Sinkron Gagal"
    } else if state.contains("RUNNING") {
        "Sinkron Berjalan"
    } else if state.contains("IDLE") {
        "Idle"
    } else {
        "Tidak Diketahui"
    }
}

fn sync_state_is_risky(state: &str, error_message: Option<&str>) -> bool {
    state.contains("FAILED") || error_message.is_some_and(|e| !e.trim().is_empty())
}

fn is_override_reason_valid(reason: &str) -> bool {
    reason.trim().len() >= 20
}

/// Rakit timeline tahapan workflow per-satker (Fase 2.5 rollout / #34) —
/// berbasis timestamp riil sehingga aman terhadap revisi/percabangan.
fn build_satker_timeline(s: &PengajuanKebutuhanBmnSatker) -> Vec<WorkflowStep> {
    let mut steps: Vec<WorkflowStep> = Vec::new();
    // Timestamps are formatted HERE, not stored raw: the backend sends RFC 3339
    // UTC (`2026-09-24T19:42:10.591175Z`) and the timeline renders whatever
    // string it is handed, so an unformatted value reaches the screen as machine
    // time no operator can read. `format_iso_local` also tolerates the empty
    // string that nullable columns produce.
    let ts_of = |raw: &str| format_iso_local(raw);
    steps.push(
        WorkflowStep::new("Pengajuan Dibuat", StepStatus::Done)
            .with_timestamp(ts_of(&s.created_at))
            .with_note(s.catatan_satker.clone()),
    );
    if let Some(ts) = &s.tanggal_submit_wilayah {
        steps.push(
            WorkflowStep::new("Diajukan ke Validator Wilayah", StepStatus::Done)
                .with_timestamp(ts_of(ts)),
        );
    }
    if let Some(ts) = &s.tanggal_submit_pusat {
        steps.push(
            WorkflowStep::new("Diteruskan ke Validator Pusat", StepStatus::Done)
                .with_timestamp(ts_of(ts))
                .with_note(s.catatan_validator_wilayah.clone()),
        );
    }
    match s.is_approved {
        Some(true) => steps.push(
            WorkflowStep::new("Disetujui", StepStatus::Done).with_note(
                s.catatan_validator_pusat
                    .clone()
                    .or_else(|| s.alasan_keputusan.clone()),
            ),
        ),
        Some(false) => steps.push(
            WorkflowStep::new("Ditolak", StepStatus::Rejected).with_note(
                s.alasan_keputusan
                    .clone()
                    .or_else(|| s.catatan_validator_pusat.clone()),
            ),
        ),
        None => {
            let label = KebutuhanBmnStatus::from_code(s.status_kode)
                .map(|st| st.label().to_string())
                .unwrap_or_else(|| "Dalam Proses".to_string());
            steps.push(WorkflowStep::new(label, StepStatus::Current));
        }
    }
    steps
}

/// Kondisi badge for SIMAN assets.
fn kondisi_badge_class(kondisi: &str) -> &'static str {
    match kondisi {
        "Baik" => "lencana-baik",
        "Rusak Ringan" => "lencana-awas",
        _ => "lencana-bahaya",
    }
}

/// Gap text color.
fn gap_class(gap: i32, jumlah: i32) -> &'static str {
    if gap <= 0 {
        "text-success-400"
    } else if gap < jumlah / 2 {
        "text-warning-400"
    } else {
        "text-danger-400"
    }
}

#[component]
pub fn KebutuhanBmnSatkerDetail() -> impl IntoView {
    // Di tingkat komponen: halaman dimuat ulang tiap tambah, hapus, atau perpindahan status; kueri bertahan.
    let pencarian_barang = TableSearch::new();
    let pencarian_analisis = TableSearch::new();
    let params = use_params_map();
    let satker_id = Memo::new(move |_| params.read().get("satker_id").clone().unwrap_or_default());

    // Data state
    let (loading, set_loading) = signal(true);
    let (error, set_error) = signal::<Option<String>>(None);
    let (satker_data, set_satker_data) = signal::<Option<SatkerWithBarangResponse>>(None);
    let (aktivitas, set_aktivitas) = signal::<Vec<PengajuanKebutuhanBmnAktivitas>>(vec![]);
    let (analisis, set_analisis) = signal::<Option<AnalisisKelayakanResponse>>(None);
    // Analisis basi sejak satker diubah sampai jawaban segar tiba. Isi lamanya TIDAK dikosongkan:
    // penjaga keputusan validator (`is_validator_decision_blocked`) membacanya, dan mengosongkannya sesaat
    // akan membuka penjaga itu. Tabnya menampilkan "memuat" atau galatnya, jadi tak ada ekspor yang basi.
    let analisis_basi = RwSignal::new(false);
    let analisis_galat = RwSignal::new(None::<String>);
    // Jawaban yang datang terlambat tak boleh menimpa yang lebih baru (dua perubahan beruntun), dan tak boleh
    // menyentuh halaman yang sudah ditinggalkan. `LatestOnly` melakukan keduanya: pada penjaga yang sudah
    // dibuang (halaman ditinggalkan) tiketnya tak pernah berlaku. Jangan membaca sinyal dengan `get` atau
    // `get_untracked` sesudah `await`: sinyal komponen ini sudah dibuang bila halaman ditinggalkan, dan membacanya
    // menghentikan program; `set` pada sinyal yang dibuang diam saja.
    let terbaru_data = LatestOnly::new();
    let terbaru_analisis = LatestOnly::new();

    // UI state
    let (active_tab, set_active_tab) = signal("barang");
    let (show_add_barang, set_show_add_barang) = signal(false);
    let (submitting, set_submitting) = signal(false);

    // New barang form state.
    //
    // Nama dan kode tidak lagi diketik: keduanya datang dari kodefikasi SIMAN
    // lewat `KodefikasiPicker`, karena keduanya sudah punya rujukan di
    // database. Yang diketik hanyalah yang memang belum ada rujukannya —
    // jumlah, satuan, alasan.
    let (new_nama, set_new_nama) = signal(String::new());
    let (new_kode_barang, set_new_kode_barang) = signal::<Option<String>>(None);

    let on_pick_kodefikasi = Callback::new(move |picked: Option<KodefikasiBarang>| match picked {
        Some(item) => {
            set_new_nama.set(item.nama_barang.clone());
            set_new_kode_barang.set(Some(item.kode_barang.clone()));
        }
        None => {
            set_new_nama.set(String::new());
            set_new_kode_barang.set(None);
        }
    });

    // Jalan manual untuk barang yang belum tercatat di register mana pun.
    // Kode kosong disimpan sebagai `None`, bukan sebagai string kosong: kolom
    // itu nullable, dan "" akan terbaca sebagai kode yang tidak cocok dengan
    // apa pun alih-alih sebagai ketiadaan kode.
    let on_manual_kodefikasi = Callback::new(move |(nama, kode): (String, String)| {
        set_new_nama.set(nama);
        let kode = kode.trim().to_string();
        set_new_kode_barang.set(if kode.is_empty() { None } else { Some(kode) });
    });
    let (new_jumlah, set_new_jumlah) = signal(1i32);
    let (new_satuan, set_new_satuan) = signal("Unit".to_string());
    let (new_alasan, set_new_alasan) = signal::<Option<String>>(None);

    // Load satker data
    let load_data = move |sid: String| {
        let tiket = terbaru_data.ticket();
        // Halaman sudah ditinggalkan (mis. simpan selesai sesudah pindah halaman): tak ada yang perlu dimuat.
        if !terbaru_data.is_current(tiket) {
            return;
        }
        set_loading.set(true);
        set_error.set(None);

        spawn_local(async move {
            let hasil = fetch_satker_with_barang(&sid).await;
            if !terbaru_data.is_current(tiket) {
                return;
            }
            match hasil {
                Ok(response) => {
                    set_satker_data.set(Some(response.data));
                }
                Err(e) => {
                    set_error.set(Some(e.user_message()));
                }
            }
            set_loading.set(false);
        });
    };

    // Load aktivitas
    let load_aktivitas = move |sid: String| {
        spawn_local(async move {
            if let Ok(response) = fetch_satker_aktivitas(&sid).await {
                set_aktivitas.set(response.data);
            }
        });
    };

    // Load analisis
    let load_analisis = move |sid: String| {
        let tiket = terbaru_analisis.ticket();
        if !terbaru_analisis.is_current(tiket) {
            return;
        }
        analisis_basi.set(true);
        analisis_galat.set(None);
        spawn_local(async move {
            let hasil = fetch_satker_analisis(&sid).await;
            if !terbaru_analisis.is_current(tiket) {
                return;
            }
            match hasil {
                Ok(response) => {
                    set_analisis.set(Some(response.data));
                    analisis_basi.set(false);
                }
                Err(e) => analisis_galat.set(Some(e.user_message())),
            }
        });
    };

    // Semua yang tampil di halaman ini berasal dari satker yang sama: tiap perubahan (tambah atau hapus
    // barang, perpindahan status) memuat ulang ketiganya. Memuat ulang hanya sebagian membuat tab
    // analisis, dan berkas ekspornya, memuat barang yang sudah dihapus atau melewatkan yang baru.
    let muat_ulang = move |sid: String| {
        load_data(sid.clone());
        load_aktivitas(sid.clone());
        load_analisis(sid);
    };

    // Initial load
    Effect::new(move || {
        let sid = satker_id.get();
        if !sid.is_empty() {
            muat_ulang(sid);
        }
    });

    // Handle add barang
    let handle_add_barang = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        set_submitting.set(true);

        let sid = satker_id.get();
        let request = CreateKebutuhanBmnBarangRequest {
            nama: new_nama.get(),
            kode_barang: new_kode_barang.get(),
            jumlah: new_jumlah.get(),
            satuan: new_satuan.get(),
            alasan: new_alasan.get(),
            keterangan: None,
            file_pendukung: vec![],
        };

        spawn_local(async move {
            match create_kebutuhan_bmn_barang(&sid, request).await {
                Ok(_) => {
                    set_new_nama.set(String::new());
                    set_new_kode_barang.set(None);
                    set_new_jumlah.set(1);
                    set_new_alasan.set(None);
                    set_show_add_barang.set(false);
                    muat_ulang(sid);
                }
                Err(e) => {
                    set_error.set(Some(e.user_message()));
                }
            }
            set_submitting.set(false);
        });
    };

    // Handle delete barang
    let handle_delete_barang = move |barang_id: String| {
        let sid = satker_id.get();
        spawn_local(async move {
            match delete_kebutuhan_bmn_barang(&barang_id).await {
                Ok(_) => muat_ulang(sid),
                Err(e) => set_error.set(Some(e.user_message())),
            }
        });
    };

    // Workflow action signals
    let (show_return_modal, set_show_return_modal) = signal(false);
    let (show_reject_modal, set_show_reject_modal) = signal(false);
    let (return_catatan, set_return_catatan) = signal(String::new());
    let (reject_alasan, set_reject_alasan) = signal(String::new());
    let (action_loading, set_action_loading) = signal(false);
    let (override_enabled, set_override_enabled) = signal(false);
    let (override_reason, set_override_reason) = signal(String::new());

    let is_validator_decision_blocked = move || {
        analisis
            .get()
            .and_then(|a| a.integrasi_sync)
            .map(|sync| {
                sync_state_is_risky(
                    &sync.mysimkari.state,
                    sync.mysimkari.error_message.as_deref(),
                ) || sync_state_is_risky(&sync.siman.state, sync.siman.error_message.as_deref())
            })
            .unwrap_or(false)
    };

    // The sync-failure lock is a data-quality guard on the Validator Pusat's own
    // decision, so waiving it is theirs (with a written reason). It used to be
    // `admin`, whom the workflow engine no longer lets take that decision — the
    // override could never complete.
    let is_override_allowed = move || {
        AuthService::load_session()
            .map(|session| session.is_validator_pusat())
            .unwrap_or(false)
    };

    let can_validator_decide = move || {
        !is_validator_decision_blocked()
            || (is_override_allowed()
                && override_enabled.get()
                && is_override_reason_valid(&override_reason.get()))
    };

    // Submit satker to wilayah
    let handle_submit_to_wilayah = move |_| {
        let sid = satker_id.get();
        set_action_loading.set(true);
        spawn_local(async move {
            let request = SubmitKebutuhanSatkerRequest {
                catatan_satker: None,
                lampiran_surat_permohonan: String::new(),
                lampiran_pendukung: vec![],
            };
            match submit_kebutuhan_satker_to_wilayah(&sid, request).await {
                Ok(_) => {
                    muat_ulang(sid);
                }
                Err(e) => set_error.set(Some(e.user_message())),
            }
            set_action_loading.set(false);
        });
    };

    // Validator wilayah: forward to pusat
    let handle_forward_to_pusat = move |_| {
        let sid = satker_id.get();
        set_action_loading.set(true);
        spawn_local(async move {
            let request = KebutuhanValidatorWilayahActionRequest {
                aksi: "forward".to_string(),
                catatan: None,
            };
            match kebutuhan_validator_wilayah_action(&sid, request).await {
                Ok(_) => {
                    muat_ulang(sid);
                }
                Err(e) => set_error.set(Some(e.user_message())),
            }
            set_action_loading.set(false);
        });
    };

    // Validator wilayah: return to operator
    let handle_return_to_operator = move |_: leptos::ev::SubmitEvent| {
        let sid = satker_id.get();
        set_action_loading.set(true);
        spawn_local(async move {
            let request = KebutuhanValidatorWilayahActionRequest {
                aksi: "return".to_string(),
                catatan: Some(return_catatan.get()),
            };
            match kebutuhan_validator_wilayah_action(&sid, request).await {
                Ok(_) => {
                    set_show_return_modal.set(false);
                    set_return_catatan.set(String::new());
                    muat_ulang(sid);
                }
                Err(e) => set_error.set(Some(e.user_message())),
            }
            set_action_loading.set(false);
        });
    };

    // Validator pusat: approve
    let handle_approve = move |_| {
        if !can_validator_decide() {
            set_error.set(Some(
                "Keputusan Validator Pusat dikunci sementara. Aktifkan override darurat (khusus admin) dan isi alasan minimal 20 karakter."
                    .to_string(),
            ));
            return;
        }

        let use_override =
            is_validator_decision_blocked() && is_override_allowed() && override_enabled.get();
        let override_reason_text = override_reason.get().trim().to_string();
        let sid = satker_id.get();
        set_action_loading.set(true);
        spawn_local(async move {
            let request = ValidatorPusatKeputusanRequest {
                is_approved: true,
                alasan: None,
                override_darurat: Some(use_override),
                override_reason: if use_override {
                    Some(override_reason_text)
                } else {
                    None
                },
            };
            match kebutuhan_validator_pusat_keputusan(&sid, request).await {
                Ok(_) => {
                    set_override_enabled.set(false);
                    set_override_reason.set(String::new());
                    muat_ulang(sid);
                }
                Err(e) => set_error.set(Some(e.user_message())),
            }
            set_action_loading.set(false);
        });
    };

    // Validator pusat: reject
    let handle_reject = move |_: leptos::ev::SubmitEvent| {
        if !can_validator_decide() {
            set_error.set(Some(
                "Keputusan Validator Pusat dikunci sementara. Aktifkan override darurat (khusus admin) dan isi alasan minimal 20 karakter."
                    .to_string(),
            ));
            return;
        }

        let use_override =
            is_validator_decision_blocked() && is_override_allowed() && override_enabled.get();
        let override_reason_text = override_reason.get().trim().to_string();
        let reject_reason = reject_alasan.get();

        let sid = satker_id.get();
        set_action_loading.set(true);
        spawn_local(async move {
            let request = ValidatorPusatKeputusanRequest {
                is_approved: false,
                alasan: Some(reject_reason),
                override_darurat: Some(use_override),
                override_reason: if use_override {
                    Some(override_reason_text)
                } else {
                    None
                },
            };
            match kebutuhan_validator_pusat_keputusan(&sid, request).await {
                Ok(_) => {
                    set_show_reject_modal.set(false);
                    set_reject_alasan.set(String::new());
                    set_override_enabled.set(false);
                    set_override_reason.set(String::new());
                    muat_ulang(sid);
                }
                Err(e) => set_error.set(Some(e.user_message())),
            }
            set_action_loading.set(false);
        });
    };

    view! {
        <PageLayout
            title="Kebutuhan BMN satker"
            description="Barang yang diajukan, hasil analisis, dan riwayat satu satuan kerja"
            actions=Box::new(move || {
                view! {
                    <button onclick="history.back()" class="tombol tombol-garis tombol-kecil">
                        <AppIcon icon=ARROW_LEFT />
                        "Kembali"
                    </button>
                }
                    .into_any()
            })
        >

            // Error banner
            <Show when=move || error.get().is_some()>
                <div class="pesan pesan-bahaya">
                    <AppIcon icon=WARNING_CIRCLE />
                    {move || error.get().unwrap_or_default()}
                </div>
            </Show>

            // Main content: loading / data
            {move || {
                if loading.get() {
                    return view! { <LoadingState message="Memuat data satker…".to_string() /> }
                        .into_any();
                }
                let Some(data) = satker_data.get() else {
                    return view! {
                        <div class="py-8 text-center text-sm text-slate-500">
                            "Data tidak tersedia"
                        </div>
                    }
                        .into_any();
                };
                let satker = data.satker.clone();
                let barang_list = data.barang_list.clone();
                let has_barang = !barang_list.is_empty();
                let baris_barang_store = StoredValue::new(
                    barang_list.iter().map(baris_barang).collect::<Vec<BarisTabel>>(),
                );
                let barang_list_store = StoredValue::new(barang_list);
                let status = KebutuhanBmnStatus::from_code(satker.status_kode);
                let badge_class = status
                    .map(|s| s.badge_class())
                    .unwrap_or("");
                let status_label = status.map(|s| s.label()).unwrap_or("Unknown");
                let sk = satker.status_kode;

                view! {
                    <div class="space-y-5">
                        // Header
                        <div class="flex flex-col items-start justify-between gap-4 lg:flex-row lg:items-center">
                            <div>
                                <h2 class="text-xl font-semibold text-slate-100">
                                    {satker
                                        .satker_nama
                                        .clone()
                                        .unwrap_or_else(|| satker.satker_id.clone())}
                                </h2>
                                <p class="mt-1 text-sm text-slate-400">
                                    "Kode satker: "
                                    <span class="tabular-nums text-slate-300">
                                        {satker.satker_id.clone()}
                                    </span>
                                </p>
                            </div>
                            <span class=format!(
                                "lencana {}",
                                badge_class,
                            )>{status_label}</span>
                        </div>

                        <dl class="kartu rincian p-5 sm:grid-cols-3">
                            <InfoField label="Jenis barang" value=format_id(data.total_barang as f64) />
                            <InfoField label="Jumlah diminta" value=format_id(data.total_jumlah as f64) />
                            <InfoField label="Prioritas" value=satker.prioritas.to_string() />
                        </dl>

                        // Riwayat Proses (Fase 2.5 rollout — WorkflowTimeline reusable, tema gelap)
                        <SectionCard title="Riwayat proses">
                            <WorkflowTimeline steps=build_satker_timeline(&satker) />
                        </SectionCard>

                        // ── Workflow Action Panels ──

                        // Operator: Submit to Wilayah (Draft=2000 or RevisiSatker=2001)
                        <Show when=move || sk == 2000 || sk == 2001>
                            <div class="kartu flex flex-wrap items-center justify-between gap-3 p-4">
                                <div>
                                    <p class="text-sm font-medium text-slate-50">
                                        "Siap diajukan?"
                                    </p>
                                    <p class="text-sm text-slate-400">
                                        "Kirim pengajuan ke Validator Wilayah untuk verifikasi."
                                    </p>
                                </div>
                                <button
                                    class="tombol tombol-utama"
                                    on:click=handle_submit_to_wilayah
                                    prop:disabled=move || action_loading.get()
                                >
                                    <AppIcon icon=PAPER_PLANE_TILT />
                                    "Ajukan ke wilayah"
                                </button>
                            </div>
                        </Show>

                        // Validator Wilayah: Forward/Return (SubmitWilayah=2002)
                        <Show when=move || sk == 2002>
                            <SectionCard title="Tindakan validator wilayah">
                                <div class="flex flex-wrap gap-3">
                                    <button
                                        class="tombol tombol-utama"
                                        on:click=handle_forward_to_pusat
                                        prop:disabled=move || action_loading.get()
                                    >
                                        <AppIcon icon=FAST_FORWARD />
                                        "Teruskan ke pusat"
                                    </button>
                                    <button
                                        class="tombol tombol-garis"
                                        on:click=move |_| set_show_return_modal.set(true)
                                        prop:disabled=move || action_loading.get()
                                    >
                                        <AppIcon icon=ARROW_COUNTER_CLOCKWISE />
                                        "Kembalikan ke operator"
                                    </button>
                                </div>
                            </SectionCard>
                        </Show>

                        // Validator Pusat: Approve/Reject (AnalisisKelayakan=2005)
                        <Show when=move || sk == 2005>
                            <SectionCard title="Keputusan validator pusat">
                                // Blocked warning
                                <Show when=move || is_validator_decision_blocked()>
                                    <div class="pesan pesan-bahaya mb-4">
                                        <div class="font-medium">
                                            "Aksi dikunci: kualitas data integrasi belum aman"
                                        </div>
                                        <div class="mt-1 text-xs text-danger-400/70">
                                            {move || {
                                                analisis
                                                    .get()
                                                    .and_then(|a| a.integrasi_sync)
                                                    .map(|sync| {
                                                        let mut failed: Vec<&str> = vec![];
                                                        if sync_state_is_risky(
                                                            &sync.mysimkari.state,
                                                            sync.mysimkari.error_message.as_deref(),
                                                        ) {
                                                            failed.push("MySIMKARI");
                                                        }
                                                        if sync_state_is_risky(
                                                            &sync.siman.state,
                                                            sync.siman.error_message.as_deref(),
                                                        ) {
                                                            failed.push("SIMAN");
                                                        }
                                                        if failed.is_empty() {
                                                            "Periksa status sinkronisasi sebelum melanjutkan."
                                                                .to_string()
                                                        } else {
                                                            format!(
                                                                "Sumber bermasalah: {}. Lakukan sinkronisasi ulang atau verifikasi manual.",
                                                                failed.join(", "),
                                                            )
                                                        }
                                                    })
                                                    .unwrap_or_else(|| {
                                                        "Status sinkronisasi belum tersedia.".to_string()
                                                    })
                                            }}
                                        </div>

                                        // Override darurat (admin only)
                                        <Show when=move || is_override_allowed()>
                                            <div class="kartu mt-3 p-3">
                                                <label class="flex items-start gap-2 text-sm font-medium text-slate-200">
                                                    <input
                                                        type="checkbox"
                                                        class="mt-0.5"
                                                        checked=move || override_enabled.get()
                                                        on:change=move |ev| {
                                                            set_override_enabled.set(event_target_checked(&ev))
                                                        }
                                                    />
                                                    <span>"Setujui meski sinkronisasi bermasalah (khusus administrator)"</span>
                                                </label>
                                                <textarea
                                                    rows="3"
                                                    class="isian mt-2 w-full"
                                                    placeholder="Wajib diisi minimal 20 karakter. Contoh: keputusan mendesak karena tenggat operasional…"
                                                    on:input=move |ev| {
                                                        set_override_reason.set(event_target_value(&ev))
                                                    }
                                                    prop:value=move || override_reason.get()
                                                ></textarea>
                                                <div class="mt-1 text-xs text-slate-500">
                                                    {move || {
                                                        format!(
                                                            "Panjang alasan: {} karakter",
                                                            override_reason.get().trim().len(),
                                                        )
                                                    }}
                                                </div>
                                                <Show when=move || {
                                                    override_enabled.get()
                                                        && !is_override_reason_valid(&override_reason.get())
                                                }>
                                                    <div class="mt-1 text-xs text-danger-400">
                                                        "Alasan minimal 20 karakter."
                                                    </div>
                                                </Show>
                                            </div>
                                        </Show>
                                    </div>
                                </Show>
                                <div class="flex flex-wrap gap-3">
                                    <button
                                        class="tombol tombol-utama"
                                        on:click=handle_approve
                                        prop:disabled=move || {
                                            action_loading.get() || !can_validator_decide()
                                        }
                                    >
                                        <AppIcon icon=CHECK />
                                        "Setujui"
                                    </button>
                                    <button
                                        class="tombol tombol-bahaya"
                                        on:click=move |_| set_show_reject_modal.set(true)
                                        prop:disabled=move || {
                                            action_loading.get() || !can_validator_decide()
                                        }
                                    >
                                        <AppIcon icon=X />
                                        "Tolak"
                                    </button>
                                </div>
                            </SectionCard>
                        </Show>

                        // Completed / Rejected banners
                        <Show when=move || sk == 2006>
                            <div class="pesan pesan-baik">
                                <AppIcon icon=CHECK_CIRCLE />
                                "Pengajuan kebutuhan BMN ini sudah disetujui Validator Pusat."
                            </div>
                        </Show>
                        <Show when=move || sk == 2007>
                            <div class="pesan pesan-bahaya">
                                <AppIcon icon=X_CIRCLE />
                                "Pengajuan kebutuhan BMN ini ditolak Validator Pusat."
                            </div>
                        </Show>

                        // ── Tabs ──
                        <div class="border-b border-garis">
                            <nav class="flex flex-wrap gap-x-5" aria-label="Bagian">
                                {["barang", "analisis", "aktivitas"]
                                    .into_iter()
                                    .map(|tab| {
                                        let label = match tab {
                                            "barang" => "Daftar barang",
                                            "analisis" => "Analisis kelayakan",
                                            _ => "Riwayat aktivitas",
                                        };
                                        view! {
                                            <button
                                                type="button"
                                                class=move || {
                                                    if active_tab.get() == tab { "tab tab-aktif" } else { "tab" }
                                                }
                                                on:click=move |_| set_active_tab.set(tab)
                                            >
                                                {label}
                                            </button>
                                        }
                                    })
                                    .collect_view()}
                            </nav>
                        </div>

                        // ── Tab: Barang ──
                        <Show when=move || active_tab.get() == "barang">
                            <div>
                                <div class="mb-4 flex items-center justify-between">
                                    <h3 class="text-base font-semibold text-slate-50">
                                        "Daftar barang"
                                    </h3>
                                    <button
                                        class="tombol tombol-garis tombol-kecil"
                                        on:click=move |_| set_show_add_barang.set(true)
                                    >
                                        <AppIcon icon=PLUS />
                                        "Tambah barang"
                                    </button>
                                </div>

                                <Show
                                    when=move || has_barang
                                    fallback=|| {
                                        view! {
                                            <p class="py-8 text-center text-sm text-slate-500">
                                                "Belum ada barang yang ditambahkan"
                                            </p>
                                        }
                                    }
                                >
                                    <div class="mb-4">
                                        <TableToolbar
                                            search=pencarian_barang
                                            judul="Daftar barang kebutuhan satker"
                                            kolom=KOLOM_BARANG.map(str::to_string).to_vec()
                                            kolom_angka=KOLOM_ANGKA_BARANG.to_vec()
                                            baris=baris_barang_store.get_value()
                                            placeholder="Cari barang"
                                            noun="barang"
                                            testid_cari="kebutuhan-barang-cari"
                                            testid_ekspor="kebutuhan-barang-ekspor"
                                        />
                                    </div>
                                    <div class="overflow-hidden rounded-xl border border-garis">
                                        <div class="overflow-x-auto">
                                            <table class="tabel">
                                                <thead>
                                                    <tr>
                                                        <th>
                                                            "Nama barang"
                                                        </th>
                                                        <th>
                                                            "Kode"
                                                        </th>
                                                        <th class="text-center">
                                                            "Jumlah"
                                                        </th>
                                                        <th class="text-center">
                                                            "Disetujui"
                                                        </th>
                                                        <th class="text-center">
                                                            "Prioritas"
                                                        </th>
                                                        <th>
                                                            "Alasan"
                                                        </th>
                                                        <th class="text-center">
                                                            "Aksi"
                                                        </th>
                                                    </tr>
                                                </thead>
                                                <tbody>
                                                    <For
                                                        each=move || barang_list_store.get_value().into_iter()
                                                        key=|b| b.id.clone()
                                                        children=move |barang: PengajuanKebutuhanBmnBarang| {
                                                            let barang_id = barang.id.clone();
                                                            let cocok = pencarian_barang
                                                                .row_matches(baris_barang(&barang).bahan);
                                                            view! {
                                                                <tr
                                                                    class:hidden=move || !cocok.get()
                                                                >
                                                                    <td class="font-medium">
                                                                        {barang.nama.clone()}
                                                                    </td>
                                                                    <td class="tabular-nums text-slate-400">
                                                                        {barang.kode_barang.clone().unwrap_or("-".into())}
                                                                    </td>
                                                                    <td class="text-center">
                                                                        {format!("{} {}", barang.jumlah, barang.satuan)}
                                                                    </td>
                                                                    <td class="text-center font-medium text-success-400">
                                                                        {barang.jml_setuju}
                                                                    </td>
                                                                    <td class="text-center">
                                                                        <span class="lencana lencana-info">
                                                                            {barang.prioritas}
                                                                        </span>
                                                                    </td>
                                                                    <td class="max-w-xs truncate text-slate-400">
                                                                        {barang.alasan.clone().unwrap_or("-".into())}
                                                                    </td>
                                                                    <td class="text-center">
                                                                        <button
                                                                            class="tombol tombol-hantu tombol-ikon text-danger-300"
                                                                            title="Hapus"
                                                                            aria-label="Hapus"
                                                                            on:click=move |_| handle_delete_barang(barang_id.clone())
                                                                        >
                                                                            <AppIcon icon=TRASH />
                                                                        </button>
                                                                    </td>
                                                                </tr>
                                                            }
                                                        }
                                                    />
                                                </tbody>
                                            </table>
                                        </div>
                                    </div>
                                </Show>
                            </div>
                        </Show>

                        // ── Tab: Analisis ──
                        <Show when=move || active_tab.get() == "analisis">
                            <div>
                                {move || {
                                    if analisis_basi.get() {
                                        return match analisis_galat.get() {
                                            Some(pesan) => {
                                                view! {
                                                    <p
                                                        role="alert"
                                                        data-testid="analisis-galat"
                                                        class="py-8 text-center text-sm text-danger-300"
                                                    >
                                                        {format!("Analisis tidak dapat dimuat: {pesan}. Muat ulang halaman untuk mencoba lagi.")}
                                                    </p>
                                                }
                                                    .into_any()
                                            }
                                            None => {
                                                view! {
                                                    <div data-testid="analisis-memuat">
                                                        <LoadingState message="Memuat analisis…".to_string() />
                                                    </div>
                                                }
                                                    .into_any()
                                            }
                                        };
                                    }
                                    analisis
                                        .get()
                                        .map(|a| {
                                            let sync_data = a.integrasi_sync.clone();
                                            let baris_analisis_store = StoredValue::new(
                                                a.barang_list.iter().map(baris_analisis).collect::<Vec<BarisTabel>>(),
                                            );
                                            let barang_items = StoredValue::new(a.barang_list.clone());
                                            let is_snapshot = a.is_snapshot;
                                            let snapshot_at = a.snapshot_at.clone();
                                            let kelayakan = format!("{:.1}%", a.summary.kelayakan_persen).replace('.', ",");

                                            view! {
                                                <div class="space-y-5">
                                                    // #24: indikator data konsisten (snapshot saat submit)
                                                    {is_snapshot
                                                        .then(|| {
                                                            let waktu = snapshot_at
                                                                .as_deref()
                                                                .map(format_iso_local)
                                                                .unwrap_or_default();
                                                            view! {
                                                                <div class="pesan pesan-info">
                                                                    <span>
                                                                        {format!(
                                                                            "Data analisis dibekukan saat operator satker mengajukan{}, jadi isinya sama dengan yang dilihat operator.",
                                                                            if waktu.is_empty() {
                                                                                String::new()
                                                                            } else {
                                                                                format!(" pada {waktu}")
                                                                            },
                                                                        )}
                                                                    </span>
                                                                </div>
                                                            }
                                                        })} // Summary stats
                                                    <div class="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-4">
                                                        <StatCard label="Jumlah diminta" value=format_id(a.summary.total_diminta as f64) />
                                                        <StatCard label="Sudah ada di SIMAN" value=format_id(a.summary.total_existing as f64) />
                                                        <StatCard label="Selisih" value=format_id(a.summary.total_gap as f64) />
                                                        <StatCard label="Kelayakan" value=kelayakan />
                                                    </div>
                                                    {sync_data
                                                        .map(|sync| {
                                                            let mysimkari = sync.mysimkari;
                                                            let siman = sync.siman;
                                                            let my_badge = sync_state_badge_class(&mysimkari.state);
                                                            let si_badge = sync_state_badge_class(&siman.state);
                                                            let my_label = sync_state_label(&mysimkari.state);
                                                            let si_label = sync_state_label(&siman.state);
                                                            let my_last = mysimkari
                                                                .last_sync_at
                                                                .as_deref()
                                                                .map(format_iso_local)
                                                                .unwrap_or_else(|| "Belum tersedia".to_string());
                                                            let si_last = siman
                                                                .last_sync_at
                                                                .as_deref()
                                                                .map(format_iso_local)
                                                                .unwrap_or_else(|| "Belum tersedia".to_string());
                                                            let my_err = mysimkari.error_message.clone();
                                                            let my_has_err = my_err.is_some();
                                                            let my_err_text = my_err.unwrap_or_default();
                                                            let si_err = siman.error_message.clone();
                                                            let si_has_err = si_err.is_some();
                                                            let si_err_text = si_err.unwrap_or_default();

                                                            view! {
                                                                <div class="grid grid-cols-1 gap-4 sm:grid-cols-2">
                                                                    // MySIMKARI sync card
                                                                    <div class="kartu p-4">
                                                                        <div class="flex items-start justify-between gap-3">
                                                                            <div>
                                                                                <div class="text-sm font-medium text-slate-200">
                                                                                    "Sinkronisasi MySIMKARI"
                                                                                </div>
                                                                                <div class="mt-1 text-xs text-slate-400">
                                                                                    {format!(
                                                                                        "Data tersinkron: {}",
                                                                                        mysimkari.records_synced,
                                                                                    )}
                                                                                </div>
                                                                            </div>
                                                                            <span class=format!(
                                                                                "lencana {}",
                                                                                my_badge,
                                                                            )>{my_label}</span>
                                                                        </div>
                                                                        <div class="mt-3 space-y-1 text-xs text-slate-500">
                                                                            <div>
                                                                                <span class="font-medium">"Sinkron terakhir:"</span>
                                                                                " "
                                                                                {my_last}
                                                                            </div>
                                                                            <Show when=move || my_has_err>
                                                                                <div class="text-danger-400">
                                                                                    <span class="font-medium">"Galat:"</span>
                                                                                    " "
                                                                                    {my_err_text.clone()}
                                                                                </div>
                                                                            </Show>
                                                                        </div>
                                                                    </div>
                                                                    // SIMAN sync card
                                                                    <div class="kartu p-4">
                                                                        <div class="flex items-start justify-between gap-3">
                                                                            <div>
                                                                                <div class="text-sm font-medium text-slate-200">
                                                                                    "Sinkronisasi SIMAN"
                                                                                </div>
                                                                                <div class="mt-1 text-xs text-slate-400">
                                                                                    {format!("Data tersinkron: {}", siman.records_synced)}
                                                                                </div>
                                                                            </div>
                                                                            <span class=format!(
                                                                                "lencana {}",
                                                                                si_badge,
                                                                            )>{si_label}</span>
                                                                        </div>
                                                                        <div class="mt-3 space-y-1 text-xs text-slate-500">
                                                                            <div>
                                                                                <span class="font-medium">"Sinkron terakhir:"</span>
                                                                                " "
                                                                                {si_last}
                                                                            </div>
                                                                            <Show when=move || si_has_err>
                                                                                <div class="text-danger-400">
                                                                                    <span class="font-medium">"Galat:"</span>
                                                                                    " "
                                                                                    {si_err_text.clone()}
                                                                                </div>
                                                                            </Show>
                                                                        </div>
                                                                    </div>
                                                                </div>
                                                            }
                                                        })} // Gap analysis table
                                                    <SectionCard title="Detail analisis per barang">
                                                        <div class="mb-4">
                                                            <TableToolbar
                                                                search=pencarian_analisis
                                                                judul="Analisis kebutuhan per barang"
                                                                kolom=KOLOM_ANALISIS.map(str::to_string).to_vec()
                                                                kolom_angka=KOLOM_ANGKA_ANALISIS.to_vec()
                                                                baris=baris_analisis_store.get_value()
                                                                placeholder="Cari barang"
                                                                noun="barang"
                                                                testid_cari="kebutuhan-analisis-cari"
                                                                testid_ekspor="kebutuhan-analisis-ekspor"
                                                            />
                                                        </div>
                                                        <div class="overflow-hidden rounded-xl border border-garis">
                                                            <div class="overflow-x-auto">
                                                                <table class="tabel">
                                                                    <thead>
                                                                        <tr>
                                                                            <th>
                                                                                "Nama barang"
                                                                            </th>
                                                                            <th class="text-center">
                                                                                "Diminta"
                                                                            </th>
                                                                            <th class="text-center">
                                                                                "Sudah ada di SIMAN"
                                                                            </th>
                                                                            <th class="text-center">
                                                                                "Selisih"
                                                                            </th>
                                                                            <th>
                                                                                "Rekomendasi"
                                                                            </th>
                                                                        </tr>
                                                                    </thead>
                                                                    <tbody>
                                                                        <For
                                                                            each=move || barang_items.get_value()
                                                                            key=|b| b.barang.id.clone()
                                                                            children=move |item| {
                                                                                let item_store = StoredValue::new(item.clone());
                                                                                let gc = gap_class(item.gap, item.barang.jumlah);
                                                                                let existing_count = item.existing_assets.len();
                                                                                let has_existing = existing_count > 0;
                                                                                let cocok = pencarian_analisis
                                                                                    .row_matches(baris_analisis(&item).bahan);

                                                                                view! {
                                                                                    <tr
                                                                                        class:hidden=move || !cocok.get()
                                                                                    >
                                                                                        <td>
                                                                                            <div class="text-sm font-medium text-slate-200">
                                                                                                {item.barang.nama.clone()}
                                                                                            </div>
                                                                                            <Show when=move || has_existing>
                                                                                                <div class="mt-0.5 text-xs text-slate-500">
                                                                                                    {format!("{} aset ditemukan di SIMAN", existing_count)}
                                                                                                </div>
                                                                                            </Show>
                                                                                        </td>
                                                                                        <td class="text-center font-medium">
                                                                                            {item.barang.jumlah}
                                                                                        </td>
                                                                                        <td class="text-center font-medium">
                                                                                            {existing_count as i32}
                                                                                        </td>
                                                                                        <td class=format!(
                                                                                            "px-4 py-3 text-center text-sm font-bold {}",
                                                                                            gc,
                                                                                        )>
                                                                                            {if item.gap > 0 {
                                                                                                format!("+{}", item.gap)
                                                                                            } else {
                                                                                                item.gap.to_string()
                                                                                            }}
                                                                                        </td>
                                                                                        <td>
                                                                                            {item.recommendation.clone()}
                                                                                        </td>
                                                                                    </tr>
                                                                                    // Expandable existing assets
                                                                                    <Show when=move || {
                                                                                        !item_store.with_value(|i| i.existing_assets.is_empty())
                                                                                    }>
                                                                                        <tr
                                                                                            class:hidden=move || !cocok.get()
                                                                                        >
                                                                                            <td colspan="5">
                                                                                                <details class="cursor-pointer">
                                                                                                    <summary class="tautan text-xs font-medium">
                                                                                                        "Lihat aset yang sudah ada di SIMAN"
                                                                                                    </summary>
                                                                                                    <div class="mt-2 max-h-40 space-y-1 overflow-y-auto">
                                                                                                        <For
                                                                                                            each=move || item_store.get_value().existing_assets
                                                                                                            key=|ea| ea.no_aset.clone()
                                                                                                            children=move |ea| {
                                                                                                                let kc = kondisi_badge_class(&ea.kondisi);
                                                                                                                view! {
                                                                                                                    <div class="flex items-center justify-between rounded-lg bg-surface-muted px-2 py-1 text-xs">
                                                                                                                        <div>
                                                                                                                            <span class="tabular-nums text-slate-500">
                                                                                                                                {ea.no_aset.clone()}
                                                                                                                            </span>
                                                                                                                            " - "
                                                                                                                            <span class="font-medium text-slate-300">
                                                                                                                                {ea.nama_aset.clone()}
                                                                                                                            </span>
                                                                                                                        </div>
                                                                                                                        <span class=format!(
                                                                                                                            "lencana {}",
                                                                                                                            kc,
                                                                                                                        )>{ea.kondisi.clone()}</span>
                                                                                                                    </div>
                                                                                                                }
                                                                                                            }
                                                                                                        />
                                                                                                    </div>
                                                                                                </details>
                                                                                            </td>
                                                                                        </tr>
                                                                                    </Show>
                                                                                }
                                                                            }
                                                                        />
                                                                    </tbody>
                                                                </table>
                                                            </div>
                                                        </div>

                                                        // SIMAN note
                                                        <div class="pesan pesan-info mt-4">
                                                            <AppIcon icon=INFO />
                                                            "Aset yang sudah ada diambil dari SIMAN. Selisih adalah jumlah yang diminta dikurangi aset sejenis."
                                                        </div>
                                                    // Pegawai data (MySIMKARI)
                                                    </SectionCard>
                                                    {a
                                                        .data_pegawai
                                                        .clone()
                                                        .map(|dp| {
                                                            let total_pegawai = dp.total_pegawai;
                                                            let rekap_eselon_empty = dp.rekap_eselon.is_empty();
                                                            let rekap_eselon_data = StoredValue::new(dp.rekap_eselon);
                                                            let rekap_non_eselon_empty = dp.rekap_non_eselon.is_empty();
                                                            let rekap_non_eselon_data = StoredValue::new(
                                                                dp.rekap_non_eselon,
                                                            );
                                                            view! {
                                                                <SectionCard title="Rekap data pegawai (MySIMKARI)">
                                                                    <dl class="rincian mb-4">
                                                                        <InfoField label="Jumlah pegawai" value=total_pegawai.to_string() />
                                                                        <InfoField label="Sumber data" value="MySIMKARI (kepegawaian)" />
                                                                    </dl>

                                                                    // Eselon table
                                                                    <Show when=move || !rekap_eselon_empty>
                                                                        <div class="mb-4">
                                                                            <h5 class="mb-2 text-xs font-medium text-slate-400">
                                                                                "Rekap per eselon"
                                                                            </h5>
                                                                            <div class="overflow-hidden rounded-lg border border-garis">
                                                                                <table class="tabel">
                                                                                    <thead>
                                                                                        <tr>
                                                                                            <th>
                                                                                                "Eselon"
                                                                                            </th>
                                                                                            <th class="text-center">
                                                                                                "Jumlah"
                                                                                            </th>
                                                                                        </tr>
                                                                                    </thead>
                                                                                    <tbody>
                                                                                        <For
                                                                                            each=move || rekap_eselon_data.get_value()
                                                                                            key=|e| e.tingkat_eselon.clone()
                                                                                            children=move |item| {
                                                                                                view! {
                                                                                                    <tr>
                                                                                                        <td>
                                                                                                            {item.tingkat_eselon}
                                                                                                        </td>
                                                                                                        <td class="text-center font-medium">
                                                                                                            {item.jumlah}
                                                                                                        </td>
                                                                                                    </tr>
                                                                                                }
                                                                                            }
                                                                                        />
                                                                                    </tbody>
                                                                                </table>
                                                                            </div>
                                                                        </div>
                                                                    </Show>

                                                                    // Non-eselon table
                                                                    <Show when=move || !rekap_non_eselon_empty>
                                                                        <div>
                                                                            <h5 class="mb-2 text-xs font-medium text-slate-400">
                                                                                "Rekap per golongan (non-eselon)"
                                                                            </h5>
                                                                            <div class="overflow-hidden rounded-lg border border-garis">
                                                                                <table class="tabel">
                                                                                    <thead>
                                                                                        <tr>
                                                                                            <th>
                                                                                                "Golongan"
                                                                                            </th>
                                                                                            <th class="text-center">
                                                                                                "Jumlah"
                                                                                            </th>
                                                                                        </tr>
                                                                                    </thead>
                                                                                    <tbody>
                                                                                        <For
                                                                                            each=move || rekap_non_eselon_data.get_value()
                                                                                            key=|e| e.golongan.clone()
                                                                                            children=move |item| {
                                                                                                view! {
                                                                                                    <tr>
                                                                                                        <td>{item.golongan}</td>
                                                                                                        <td class="text-center font-medium">
                                                                                                            {item.jumlah}
                                                                                                        </td>
                                                                                                    </tr>
                                                                                                }
                                                                                            }
                                                                                        />
                                                                                    </tbody>
                                                                                </table>
                                                                            </div>
                                                                        </div>
                                                                    </Show>
                                                                </SectionCard>
                                                            }
                                                                .into_any()
                                                        })
                                                        .unwrap_or_else(|| view! { <div></div> }.into_any())}
                                                </div>
                                            }
                                                .into_any()
                                        })
                                        .unwrap_or_else(|| {
                                            view! {
                                                <div class="py-8 text-center text-sm text-slate-500">
                                                    "Data analisis belum tersedia"
                                                </div>
                                            }
                                                .into_any()
                                        })
                                }}
                            </div>
                        </Show>

                        // ── Tab: Aktivitas ──
                        <Show when=move || active_tab.get() == "aktivitas">
                            <div>
                                <Show
                                    when=move || !aktivitas.get().is_empty()
                                    fallback=|| {
                                        view! {
                                            <div class="py-8 text-center text-sm text-slate-500">
                                                "Belum ada aktivitas"
                                            </div>
                                        }
                                    }
                                >
                                    <div class="space-y-3">
                                        <For
                                            each=move || aktivitas.get()
                                            key=|a| a.id.clone()
                                            children=move |akt| {
                                                let to_status = KebutuhanBmnStatus::from_code(
                                                    akt.to_status_kode,
                                                );
                                                let has_komentar = akt.komentar.is_some();
                                                let komentar_text = akt
                                                    .komentar
                                                    .clone()
                                                    .unwrap_or_default();
                                                view! {
                                                    <div class="kartu flex items-start gap-4 p-4">
                                                        <div class="flex-1">
                                                            <div class="text-sm font-medium text-slate-200">
                                                                {akt.aksi.clone()}
                                                            </div>
                                                            <div class="mt-1 text-xs text-slate-400">
                                                                "Ke status: "
                                                                {to_status.map(|s| s.label()).unwrap_or("Unknown")}
                                                            </div>
                                                            <Show when=move || has_komentar>
                                                                <div class="mt-2 text-xs text-slate-400">
                                                                    "\"" {komentar_text.clone()} "\""
                                                                </div>
                                                            </Show>
                                                            <div class="mt-2 text-xs tabular-nums text-slate-500">
                                                                {format!(
                                                                    "{} — {}",
                                                                    akt.nama.clone().unwrap_or("System".into()),
                                                                    format_iso_local(&akt.created_at),
                                                                )}
                                                            </div>
                                                        </div>
                                                    </div>
                                                }
                                            }
                                        />
                                    </div>
                                </Show>
                            </div>
                        </Show>
                    </div>
                }
                    .into_any()
            }}

            // ── Modals ──

            // Add barang modal
            <Show when=move || show_add_barang.get()>
                <div class="tirai">
                    <div class="dialog max-w-lg">
                        <h3 class="mb-4 text-lg font-semibold text-slate-100">"Tambah barang"</h3>
                        <form on:submit=handle_add_barang class="flex flex-col gap-4">
                            <KodefikasiPicker
                                on_pick=on_pick_kodefikasi
                                on_manual=on_manual_kodefikasi
                            />
                            <div class="grid grid-cols-2 gap-4">
                                <FormField label="Jumlah" required=true>
                                    <input
                                        type="number"
                                        min="1"
                                        required
                                        class="isian w-full"
                                        on:input=move |ev| {
                                            if let Ok(v) = event_target_value(&ev).parse() {
                                                set_new_jumlah.set(v);
                                            }
                                        }
                                        prop:value=move || new_jumlah.get()
                                    />
                                </FormField>
                                <FormField label="Satuan">
                                    <input
                                        type="text"
                                        class="isian w-full"
                                        on:input=move |ev| {
                                            set_new_satuan.set(event_target_value(&ev))
                                        }
                                        prop:value=move || new_satuan.get()
                                    />
                                </FormField>
                            </div>
                            <FormField label="Alasan / justifikasi">
                                <textarea
                                    rows="2"
                                    class="isian w-full"
                                    on:input=move |ev| {
                                        let v = event_target_value(&ev);
                                        set_new_alasan
                                            .set(if v.is_empty() { None } else { Some(v) });
                                    }
                                ></textarea>
                            </FormField>
                            <div class="flex justify-end gap-3 border-t border-garis pt-4">
                                <button
                                    type="button"
                                    class="tombol tombol-garis"
                                    on:click=move |_| set_show_add_barang.set(false)
                                >
                                    "Batal"
                                </button>
                                // `required` pindah dari atribut input ke sini.
                                // Nama barang tidak lagi punya <input> sendiri
                                // — ia hasil pilihan — jadi validasi HTML tak
                                // bisa lagi menahannya, dan tanpa penjaga ini
                                // form akan mengirim nama kosong.
                                <button
                                    type="submit"
                                    data-testid="barang-simpan"
                                    class="tombol tombol-utama"
                                    disabled=move || {
                                        submitting.get() || new_nama.get().trim().is_empty()
                                    }
                                >
                                    {move || {
                                        if submitting.get() { "Menyimpan…" } else { "Simpan" }
                                    }}
                                </button>
                            </div>
                        </form>
                    </div>
                </div>
            </Show>

            // Return to operator modal
            <Show when=move || show_return_modal.get()>
                <div class="tirai">
                    <div class="dialog max-w-lg">
                        <h3 class="mb-4 text-lg font-semibold text-slate-100">
                            "Kembalikan ke operator"
                        </h3>
                        <form on:submit=handle_return_to_operator class="flex flex-col gap-4">
                            <FormField label="Catatan / alasan pengembalian" required=true>
                                <textarea
                                    rows="3"
                                    required
                                    class="isian w-full"
                                    placeholder="Jelaskan alasan pengembalian…"
                                    on:input=move |ev| {
                                        set_return_catatan.set(event_target_value(&ev))
                                    }
                                    prop:value=move || return_catatan.get()
                                ></textarea>
                            </FormField>
                            <div class="flex justify-end gap-3 border-t border-garis pt-4">
                                <button
                                    type="button"
                                    class="tombol tombol-garis"
                                    on:click=move |_| set_show_return_modal.set(false)
                                >
                                    "Batal"
                                </button>
                                <button
                                    type="submit"
                                    class="tombol tombol-garis"
                                    disabled=move || action_loading.get()
                                >
                                    "Kembalikan"
                                </button>
                            </div>
                        </form>
                    </div>
                </div>
            </Show>

            // Reject modal
            <Show when=move || show_reject_modal.get()>
                <div class="tirai">
                    <div class="dialog max-w-lg">
                        <h3 class="mb-4 text-lg font-semibold text-slate-100">"Tolak pengajuan"</h3>
                        <form on:submit=handle_reject class="flex flex-col gap-4">
                            <FormField label="Alasan penolakan" required=true>
                                <textarea
                                    rows="3"
                                    required
                                    class="isian w-full"
                                    placeholder="Jelaskan alasan penolakan…"
                                    on:input=move |ev| {
                                        set_reject_alasan.set(event_target_value(&ev))
                                    }
                                    prop:value=move || reject_alasan.get()
                                ></textarea>
                            </FormField>
                            <div class="flex justify-end gap-3 border-t border-garis pt-4">
                                <button
                                    type="button"
                                    class="tombol tombol-garis"
                                    on:click=move |_| set_show_reject_modal.set(false)
                                >
                                    "Batal"
                                </button>
                                <button
                                    type="submit"
                                    class="tombol tombol-bahaya"
                                    disabled=move || action_loading.get()
                                >
                                    "Tolak"
                                </button>
                            </div>
                        </form>
                    </div>
                </div>
            </Show>
        </PageLayout>
    }
}
