//! Mencari satu pegawai MySIMKARI dengan NIP, lalu memperlihatkan siapa dia.
//!
//! Dipakai saat membuat akun dan saat menghubungkan akun lama ke pegawainya. Tak ada isian lain:
//! nama, jabatan, satker, email, dan telepon akun dibaca server dari MySIMKARI. Yang tampil di
//! sini hanya supaya admin yakin orangnya benar sebelum menekan tombolnya.

use crate::utils::app_state::use_api_client;
use crate::utils::authenc_api::PegawaiLookup;
use leptos::prelude::*;
use leptos::task::spawn_local;
use lib_ui::components::{Avatar, AvatarSize, foto_pegawai_url};
use lib_ui::hooks::use_latest::LatestOnly;

/// Mengapa pegawai ini belum dapat dipakai, dan akun mana yang perlu dibuka karenanya.
#[derive(Debug, PartialEq)]
pub(crate) struct Halangan {
    pub pesan: String,
    pub akun: Vec<String>,
}

/// Halangan pertama yang perlu dibereskan, atau `None` bila datanya dapat dipakai.
///
/// `akun` = akun yang sedang dihubungkan; `None` saat membuat akun baru. Server memeriksa hal yang
/// sama sekali lagi; di sini gunanya menjelaskan lebih dulu, bukan menjaga.
pub(crate) fn halangan(p: &PegawaiLookup, akun: Option<&str>) -> Option<Halangan> {
    let kendala = |pesan: &str, akun: Vec<String>| {
        Some(Halangan {
            pesan: pesan.to_string(),
            akun,
        })
    };
    if p.nip_account_count > 1 {
        return kendala(
            &format!(
                "NIP ini dipakai {} akun. Bereskan duplikatnya dulu.",
                p.nip_account_count
            ),
            p.user_id.iter().cloned().collect(),
        );
    }
    if p.sudah_terdaftar && p.user_id.as_deref() != akun {
        return kendala(
            "Pegawai ini sudah memiliki akun.",
            p.user_id.iter().cloned().collect(),
        );
    }
    // Hanya untuk akun baru: menghubungkan akun lama tidak mengubah nama penggunanya.
    if akun.is_none() && p.username_taken {
        return kendala(
            "NIP ini dipakai sebagai nama pengguna akun yang belum terhubung ke pegawai ini. \
             Hubungkan akun itu lewat halaman detailnya.",
            p.username_owner_id
                .iter()
                .chain(p.user_id.iter())
                .take(1)
                .cloned()
                .collect(),
        );
    }
    if !aktif(&p.status) {
        return kendala(
            "Pegawai ini berstatus tidak aktif di MySIMKARI, jadi tidak dapat memiliki akun.",
            vec![],
        );
    }
    if p.nama.trim().is_empty() {
        return kendala(
            "Nama pegawai ini kosong di MySIMKARI. Perbaiki datanya di MySIMKARI, lalu coba lagi \
             setelah sinkronisasi.",
            vec![],
        );
    }
    if p.satker_code.trim().is_empty() {
        return kendala(
            "Satker pegawai ini belum terpetakan. Perbaiki datanya di MySIMKARI, lalu coba lagi \
             setelah sinkronisasi.",
            vec![],
        );
    }
    None
}

/// MySIMKARI kadang tak mengisi status; itu bukan berarti tidak aktif.
fn aktif(status: &str) -> bool {
    matches!(status.trim().to_ascii_lowercase().as_str(), "" | "aktif")
}

/// Nama satker beserta kodenya, atau yang ada saja.
pub(crate) fn label_satker(nama: &str, kode: &str) -> String {
    // "UNKNOWN" is what the server stores for an account that has no work unit.
    let kode = kode.trim();
    let kode = if kode == "UNKNOWN" { "" } else { kode };
    match (nama.trim(), kode) {
        ("", "") => "Belum terpetakan".to_string(),
        (nama, "") => nama.to_string(),
        ("", kode) => kode.to_string(),
        (nama, kode) => format!("{nama} ({kode})"),
    }
}

/// "Penata / III/c", atau yang ada saja.
fn label_pangkat(pangkat: &str, golongan: &str) -> String {
    [pangkat.trim(), golongan.trim()]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" / ")
}

/// `parse_response` membungkus jawaban galat sebagai `HTTP <status>: <json>`. Yang ditampilkan
/// adalah `message` di dalamnya, kalimat yang ditulis server untuk dibaca orang.
pub(crate) fn pesan_server(mentah: &str) -> String {
    if let Some((_, isi)) = mentah.split_once(": ")
        && let Ok(nilai) = serde_json::from_str::<serde_json::Value>(isi)
        && let Some(pesan) = nilai.get("message").and_then(|m| m.as_str())
    {
        return pesan.to_string();
    }
    mentah.to_string()
}

/// Isian NIP, tombol Cari, dan data pegawai yang ditemukan.
#[component]
pub fn CariPegawai(
    /// Pegawai yang ditemukan. Kembali `None` begitu NIP-nya diubah, supaya data pegawai A tak
    /// pernah berdampingan dengan NIP pegawai B.
    pilihan: RwSignal<Option<PegawaiLookup>>,
    /// Akun yang akan dihubungkan; `None` saat membuat akun baru.
    #[prop(optional, into)]
    akun: Signal<Option<String>>,
    /// Letakkan kursor di isian NIP begitu tampil (dialog yang baru dibuka).
    #[prop(optional)]
    fokus: bool,
) -> impl IntoView {
    let api = use_api_client();
    let isian = NodeRef::<leptos::html::Input>::new();
    if fokus {
        Effect::new(move || {
            if let Some(el) = isian.get() {
                let _ = el.focus();
            }
        });
    }
    let nip = RwSignal::new(String::new());
    let mencari = RwSignal::new(false);
    let galat = RwSignal::new(Option::<String>::None);
    // Jawaban pencarian dapat datang sesudah NIP-nya diubah; hanya tiket terbaru yang boleh tampil.
    let terbaru = LatestOnly::new();

    let cari = move || {
        let dicari = nip.get_untracked().trim().to_string();
        pilihan.set(None);
        galat.set(None);
        if dicari.is_empty() {
            galat.set(Some("Isi NIP pegawainya dulu.".to_string()));
            return;
        }
        let tiket = terbaru.ticket();
        let api = api.clone();
        mencari.set(true);
        spawn_local(async move {
            let hasil = api.iam_lookup_pegawai(&dicari).await;
            if !terbaru.is_current(tiket) {
                return;
            }
            match hasil {
                Ok(p) => pilihan.set(Some(p)),
                Err(e) => galat.set(Some(pesan_server(&e))),
            }
            mencari.set(false);
        });
    };
    let cari_tombol = cari.clone();

    view! {
        <div>
            <label class="label-isian" for="cari-nip">
                "NIP pegawai"
            </label>
            <div class="mt-1 flex gap-2">
                <input
                    node_ref=isian
                    id="cari-nip"
                    type="text"
                    inputmode="numeric"
                    autocomplete="off"
                    data-testid="new-user-nip"
                    aria-describedby="cari-nip-petunjuk"
                    prop:value=nip
                    on:input=move |ev| {
                        nip.set(event_target_value(&ev));
                        terbaru.ticket();
                        mencari.set(false);
                        galat.set(None);
                        pilihan.set(None);
                    }
                    on:keydown=move |ev: web_sys::KeyboardEvent| {
                        // Enter mencari; ia tidak mengirim formulir yang membungkusnya.
                        if ev.key() == "Enter" {
                            ev.prevent_default();
                            cari();
                        }
                    }
                    class="isian min-w-0 flex-1 tabular-nums"
                />
                <button
                    type="button"
                    data-testid="lookup-pegawai"
                    on:click=move |_| cari_tombol()
                    disabled=mencari
                    class="tombol tombol-garis"
                >
                    {move || if mencari.get() { "Mencari…" } else { "Cari" }}
                </button>
            </div>
            <p id="cari-nip-petunjuk" class="petunjuk-isian mt-1">
                "Data akun diambil dari MySIMKARI."
            </p>
        </div>
        {move || {
            galat
                .get()
                .map(|pesan| view! { <p class="pesan pesan-bahaya" role="alert">{pesan}</p> })
        }}
        {move || pilihan.get().map(|p| view! { <KartuPegawai pegawai=p akun=akun.get() /> })}
    }
}

/// Satu pegawai seperti yang tercatat di MySIMKARI, dan halangannya bila ada.
#[component]
fn KartuPegawai(pegawai: PegawaiLookup, akun: Option<String>) -> impl IntoView {
    let kendala = halangan(&pegawai, akun.as_deref());
    let p = pegawai;
    let satker = label_satker(&p.nama_satker, &p.satker_code);
    let pangkat = label_pangkat(&p.pangkat, &p.golongan);
    // Saat menghubungkan akun, email yang ada dipertahankan bila MySIMKARI tak punya penggantinya.
    let tampilkan_email = p.email_from_roster || akun.is_none();
    let isi = |nilai: &str| {
        let nilai = nilai.trim();
        if nilai.is_empty() {
            "Belum ada".to_string()
        } else {
            nilai.to_string()
        }
    };
    view! {
        <div class="kartu p-4" data-testid="pegawai-preview">
            <div class="flex items-center gap-3">
                <Avatar
                    src=foto_pegawai_url(p.foto.as_deref()).unwrap_or_default()
                    name=p.nama.clone()
                    size=AvatarSize::Large
                />
                <div class="min-w-0 flex-1">
                    <p class="break-words font-semibold text-slate-50">{isi(&p.nama)}</p>
                    <p class="break-words text-sm text-slate-300">{isi(&p.jabatan)}</p>
                </div>
            </div>
            <dl class="rincian mt-4 lg:grid-cols-2">
                <div class="sm:col-span-2">
                    <dt>"Satuan kerja"</dt>
                    <dd>{satker}</dd>
                </div>
                <div>
                    <dt>"Pangkat dan golongan"</dt>
                    <dd>{isi(&pangkat)}</dd>
                </div>
                <div>
                    <dt>"Status pegawai"</dt>
                    <dd>{if aktif(&p.status) { "Aktif".to_string() } else { "Tidak aktif".to_string() }}</dd>
                </div>
                {tampilkan_email
                    .then(|| {
                        view! {
                            <div class="sm:col-span-2">
                                <dt>"Email"</dt>
                                <dd>{p.email.clone()}</dd>
                                {(!p.email_from_roster)
                                    .then(|| {
                                        view! {
                                            <p class="petunjuk-isian" data-testid="email-pengganti">
                                                "Alamat dinas dari NIP, karena email di MySIMKARI kosong atau dipakai akun lain."
                                            </p>
                                        }
                                    })}
                            </div>
                        }
                    })}
                <div>
                    <dt>"Telepon"</dt>
                    <dd class="tabular-nums">{isi(&p.telepon)}</dd>
                </div>
            </dl>
            {kendala
                .map(|k| {
                    view! {
                        <div class="pesan pesan-awas mt-4" role="alert" data-testid="pegawai-halangan">
                            <p>
                                {k.pesan} " "
                                {k
                                    .akun
                                    .into_iter()
                                    .map(|id| {
                                        view! {
                                            <a href=format!("/portal/admin/users/{id}") class="tautan">
                                                "Buka detail pengguna"
                                            </a>
                                        }
                                    })
                                    .collect_view()}
                            </p>
                        </div>
                    }
                })}
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pegawai() -> PegawaiLookup {
        serde_json::from_value(serde_json::json!({
            "nip": "200000000000000009", "nama": "E2E Pegawai", "jabatan": "Arsiparis",
            "pangkat": "Penata", "golongan": "III/c", "satker_code": "0300010",
            "nama_satker": "KEJAKSAAN NEGERI BANDUNG", "email": "a@kejaksaan.go.id",
            "telepon": "", "status": "aktif", "sudah_terdaftar": false, "user_id": null,
        }))
        .unwrap()
    }

    fn pesan(p: &PegawaiLookup, akun: Option<&str>) -> String {
        halangan(p, akun).map(|h| h.pesan).unwrap_or_default()
    }

    #[test]
    fn an_active_employee_with_a_satker_and_no_account_can_be_used() {
        assert_eq!(halangan(&pegawai(), None), None);
        // MySIMKARI kadang tak mengisi statusnya.
        let mut p = pegawai();
        p.status = " ".into();
        assert_eq!(halangan(&p, None), None);
    }

    #[test]
    fn each_gap_in_the_roster_says_what_to_fix() {
        let mut p = pegawai();
        p.status = "nonaktif".into();
        assert!(pesan(&p, None).contains("tidak aktif"));
        let mut p = pegawai();
        p.nama = " ".into();
        assert!(pesan(&p, None).contains("Nama pegawai"));
        let mut p = pegawai();
        p.satker_code = String::new();
        assert!(pesan(&p, None).contains("Satker pegawai"));
    }

    #[test]
    fn an_employee_with_an_account_leads_to_that_account() {
        let mut p = pegawai();
        p.sudah_terdaftar = true;
        p.nip_account_count = 1;
        p.user_id = Some("u1".into());
        assert_eq!(halangan(&p, None).unwrap().akun, ["u1"]);
        assert!(halangan(&p, Some("u2")).is_some(), "milik akun lain");
        assert_eq!(halangan(&p, Some("u1")), None, "akun itu sendiri");
        p.nip_account_count = 2;
        assert!(pesan(&p, Some("u1")).contains("2 akun"));
    }

    #[test]
    fn a_taken_username_blocks_a_new_account_but_not_linking() {
        let mut p = pegawai();
        p.username_taken = true;
        p.username_owner_id = Some("u9".into());
        assert_eq!(halangan(&p, None).unwrap().akun, ["u9"]);
        assert_eq!(halangan(&p, Some("u9")), None);
    }

    #[test]
    fn what_the_roster_lacks_leaves_no_loose_punctuation() {
        assert_eq!(label_satker("KEJARI X", "01"), "KEJARI X (01)");
        assert_eq!(label_satker("", "01"), "01");
        assert_eq!(label_satker("KEJARI X", " "), "KEJARI X");
        assert_eq!(label_satker("", ""), "Belum terpetakan");
        assert_eq!(label_satker("", "UNKNOWN"), "Belum terpetakan");
        assert_eq!(label_pangkat("Penata", "III/c"), "Penata / III/c");
        assert_eq!(label_pangkat("", "III/c"), "III/c");
    }

    #[test]
    fn a_backend_message_is_shown_instead_of_the_http_envelope() {
        let mentah =
            r#"HTTP 404: {"error":"NotFound","message":"NIP 1 tidak ditemukan di MySIMKARI."}"#;
        assert_eq!(pesan_server(mentah), "NIP 1 tidak ditemukan di MySIMKARI.");
        assert_eq!(pesan_server("jaringan putus"), "jaringan putus");
    }
}
