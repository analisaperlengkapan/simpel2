//! Excel untuk pengisian ukuran satu satker: unduh daftar pegawai, isi di luar aplikasi, unggah
//! kembali.
//!
//! Untuk satker dengan ratusan pegawai mengisi satu per satu lewat jendela terlalu lambat. Berkas
//! diperiksa SEKALIGUS di server dan diterapkan seluruhnya atau tidak sama sekali; bila ada yang
//! salah, jawabannya menyebut baris, NIP, dan kolom tiap kesalahan (paling banyak 100 ditampilkan,
//! jumlah sebenarnya tetap dinyatakan). Hasil unggahan disimpan di sinyal milik HALAMAN: unggahan
//! yang berhasil memuat ulang daftar, dan hasil yang tinggal di dalam daftar ikut terhapus bersamanya.
//!
//! Unduhan tak bisa berupa tautan biasa karena endpoint-nya menuntut `Authorization`: berkas
//! diambil lewat `fetch` lalu diserahkan ke peramban sebagai URL blob lewat jangkar `download`,
//! pola yang sama dengan unduhan laporan lain. (Berbeda dengan `<img src=blob:>`, ini bukan
//! pemuatan gambar, jadi `img-src` tak terlibat.)

use leptos::prelude::*;
use leptos::task::spawn_local;
use lib_ui::components::icon::AppIcon;
use phosphor_leptos::{CHECK_CIRCLE, DOWNLOAD_SIMPLE, UPLOAD_SIMPLE, X};

use crate::features::pakaian_dinas::api::{
    HasilImporUkuran, impor_ukuran_excel, unduh_template_ukuran,
};

/// Berkas diserahkan ke peramban lewat URL blob dan jangkar sintetis: unduhan tak bisa berupa
/// tautan biasa karena endpoint-nya menuntut `Authorization`.
#[cfg(target_arch = "wasm32")]
fn simpan_berkas(bytes: &[u8], mime: &str, nama: &str) {
    use wasm_bindgen::JsCast;
    use web_sys::{Blob, BlobPropertyBag, Url};

    let array = js_sys::Uint8Array::from(bytes);
    let parts = js_sys::Array::new();
    parts.push(&array);
    let opts = BlobPropertyBag::new();
    opts.set_type(mime);
    let Ok(blob) = Blob::new_with_u8_array_sequence_and_options(&parts, &opts) else {
        return;
    };
    let Ok(url) = Url::create_object_url_with_blob(&blob) else {
        return;
    };
    if let Some(doc) = web_sys::window().and_then(|w| w.document())
        && let Ok(a) = doc.create_element("a")
    {
        let a: web_sys::HtmlAnchorElement = a.unchecked_into();
        a.set_href(&url);
        a.set_download(nama);
        a.click();
    }
    let _ = Url::revoke_object_url(&url);
}

#[cfg(not(target_arch = "wasm32"))]
fn simpan_berkas(_bytes: &[u8], _mime: &str, _nama: &str) {}

/// Batas ukuran berkas unggahan, sama dengan batas server (2 MB): ditolak di layar dengan kalimat
/// yang jelas sebelum diunggah, bukan sebagai galat jaringan.
const MAKS_BYTE_UNGGAH: f64 = 2.0 * 1024.0 * 1024.0;

/// Alasan sebuah berkas pilihan ditolak sebelum diunggah, atau `None` bila boleh dilanjutkan.
fn tolak_berkas(nama: &str, ukuran_byte: f64) -> Option<String> {
    if !nama.to_lowercase().ends_with(".xlsx") {
        return Some(
            "Pilih berkas Excel berformat .xlsx (bukan .xls, .csv, atau .ods). Gunakan berkas hasil unduhan dari halaman ini."
                .to_string(),
        );
    }
    if ukuran_byte > MAKS_BYTE_UNGGAH {
        return Some(
            "Berkas lebih dari 2 MB. Kurangi isinya atau bagi menjadi beberapa berkas.".to_string(),
        );
    }
    None
}

/// Kalimat pengantar panel. Yang hanya membaca satker ini (validator, admin) tak ditawari unggahan,
/// jadi kalimatnya tak boleh menyuruh mereka mengunggah.
fn petunjuk_panel(dapat_diubah: bool) -> &'static str {
    if dapat_diubah {
        "Untuk satker besar: unduh daftar pegawai, isi ukurannya di Excel, lalu unggah kembali. Seluruh berkas diperiksa lebih dulu; bila ada satu saja yang salah, tidak ada yang disimpan dan Anda diberi tahu baris dan kolomnya."
    } else {
        "Unduh daftar pegawai beserta ukuran yang sudah tersimpan sebagai berkas Excel. Ukuran hanya diisi dan diajukan oleh operator satker."
    }
}

/// Alasan unggahan ditahan selagi tabel masih menyimpan.
const PESAN_TERTAHAN: &str =
    "Tunggu sampai semua perubahan di tabel tersimpan, lalu unggah berkasnya.";

/// Tombol unduh/unggah Excel di atas daftar, dan hasil unggahan terakhir.
///
/// `tertahan`: selama ada baris tabel yang belum tersimpan, unggahan menunggu. Yang masih dikirim
/// akan tiba SESUDAH impor dan menimpanya dengan isi lama baris itu.
///
/// `mengunggah`: gerbang bersama dengan tabel. Dinyalakan begitu unggahan yang sah dimulai, supaya
/// baris tabel menolak suntingan baru (yang membawa nilai SEBELUM impor dan, bila impor sudah
/// menulis lebih dulu, menimpanya lagi). Dilepas bila unggahan gagal atau tak diterapkan; bila
/// diterapkan ia bertahan sampai daftar yang dimuat ulang menggantikan yang lama.
#[component]
pub fn ExcelPengisian(
    pengajuan_id: String,
    satker_kode: String,
    dapat_diubah: bool,
    refresh: RwSignal<i32>,
    hasil: RwSignal<Option<HasilImporUkuran>>,
    #[prop(optional, into)] tertahan: Option<Signal<bool>>,
    #[prop(optional)] mengunggah: Option<RwSignal<bool>>,
) -> impl IntoView {
    let galat = RwSignal::new(Option::<String>::None);
    let sibuk_unduh = RwSignal::new(false);
    let sibuk_unggah = RwSignal::new(false);
    let input_ref = NodeRef::<leptos::html::Input>::new();
    let petunjuk = petunjuk_panel(dapat_diubah);
    let tertahan_tampil = move || tertahan.is_some_and(|t| t.get());
    let tertahan_sekarang = move || tertahan.is_some_and(|t| t.get_untracked());

    let unduh = {
        let (pengajuan_id, satker_kode) = (pengajuan_id.clone(), satker_kode.clone());
        move |_| {
            sibuk_unduh.set(true);
            galat.set(None);
            let (pid, kode) = (pengajuan_id.clone(), satker_kode.clone());
            spawn_local(async move {
                match unduh_template_ukuran(&pid, &kode).await {
                    Ok((bytes, nama)) => simpan_berkas(
                        &bytes,
                        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
                        &nama.unwrap_or_else(|| format!("Ukuran_Pakaian_Dinas_{kode}.xlsx")),
                    ),
                    Err(e) => galat.set(Some(format!("Unduh gagal: {}", e.user_message()))),
                }
                sibuk_unduh.set(false);
            });
        }
    };

    let pilih_berkas = {
        let (pengajuan_id, satker_kode) = (pengajuan_id.clone(), satker_kode.clone());
        move |_: leptos::ev::Event| {
            let Some(el) = input_ref.get() else {
                return;
            };
            let Some(berkas) = el.files().and_then(|f| f.get(0)) else {
                return;
            };
            // Kosongkan pilihan: memilih berkas yang SAMA lagi (setelah memperbaikinya) tidak
            // memicu `change` bila nilainya tetap.
            el.set_value("");
            if tertahan_sekarang() {
                hasil.set(None);
                galat.set(Some(PESAN_TERTAHAN.to_string()));
                return;
            }
            if let Some(alasan) = tolak_berkas(&berkas.name(), berkas.size()) {
                hasil.set(None);
                galat.set(Some(alasan));
                return;
            }
            hasil.set(None);
            galat.set(None);
            sibuk_unggah.set(true);
            if let Some(gerbang) = mengunggah {
                gerbang.set(true);
            }
            let (pid, kode) = (pengajuan_id.clone(), satker_kode.clone());
            spawn_local(async move {
                match impor_ukuran_excel(&pid, &kode, &berkas).await {
                    Ok(h) => {
                        let diterapkan = h.diterapkan;
                        hasil.set(Some(h));
                        if diterapkan {
                            refresh.update(|v| *v += 1);
                        } else if let Some(gerbang) = mengunggah {
                            gerbang.set(false);
                        }
                    }
                    Err(e) => {
                        galat.set(Some(e.user_message()));
                        if let Some(gerbang) = mengunggah {
                            gerbang.set(false);
                        }
                    }
                }
                sibuk_unggah.set(false);
            });
        }
    };

    view! {
        <div class="mb-4 rounded-xl border border-tinta/[0.06] bg-tinta/[0.02] px-4 py-3">
            <div class="flex flex-wrap items-center justify-between gap-3">
                <p class="max-w-xl text-xs text-slate-400">{petunjuk}</p>
                <div class="flex flex-wrap gap-2">
                    <button
                        type="button"
                        data-testid="unduh-excel"
                        class="inline-flex items-center gap-2 rounded-lg border border-tinta/10 bg-tinta/[0.04] px-3 py-2 text-sm text-slate-200 transition hover:bg-tinta/[0.08] disabled:opacity-50"
                        prop:disabled=move || sibuk_unduh.get()
                        on:click=unduh
                    >
                        <AppIcon icon=DOWNLOAD_SIMPLE size=16 />
                        {move || if sibuk_unduh.get() { "Menyiapkan…" } else { "Unduh Excel" }}
                    </button>
                    <Show when=move || dapat_diubah>
                        <button
                            type="button"
                            data-testid="unggah-excel"
                            class="inline-flex items-center gap-2 rounded-lg border border-gold-500/40 bg-gold-500/[0.08] px-3 py-2 text-sm text-gold-200 transition hover:bg-gold-500/[0.14] disabled:opacity-50"
                            prop:disabled=move || sibuk_unggah.get() || tertahan_tampil()
                            title=move || tertahan_tampil().then_some(PESAN_TERTAHAN)
                            on:click=move |_| {
                                if let Some(el) = input_ref.get() {
                                    el.click();
                                }
                            }
                        >
                            <AppIcon icon=UPLOAD_SIMPLE size=16 />
                            {move || if sibuk_unggah.get() { "Memeriksa…" } else { "Unggah Excel" }}
                        </button>
                    </Show>
                    <input
                        node_ref=input_ref
                        type="file"
                        data-testid="berkas-excel"
                        class="hidden"
                        tabindex="-1"
                        accept=".xlsx,application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
                        on:change=pilih_berkas
                    />
                </div>
            </div>

            <Show when=move || galat.get().is_some()>
                <p
                    data-testid="excel-galat-umum"
                    role="alert"
                    class="mt-3 rounded-lg border border-danger-500/20 bg-danger-500/10 px-3 py-2 text-sm text-danger-300"
                >
                    {move || galat.get()}
                </p>
            </Show>

            {move || {
                hasil
                    .get()
                    .map(|h| {
                        if h.diterapkan {
                            view! {
                                <p
                                    data-testid="excel-hasil"
                                    data-diterapkan="true"
                                    role="status"
                                    class="mt-3 flex items-start gap-2 rounded-lg border border-success-500/20 bg-success-500/10 px-3 py-2 text-sm text-success-300"
                                >
                                    <AppIcon icon=CHECK_CIRCLE />
                                    {format!(
                                        "Berkas diterapkan: {} pegawai diperbarui, {} tidak berubah.",
                                        h.pegawai_diperbarui,
                                        h.pegawai_tetap,
                                    )}
                                </p>
                            }
                                .into_any()
                        } else {
                            let terpotong = h.galat_total > h.galat.len();
                            view! {
                                <div
                                    data-testid="excel-hasil"
                                    data-diterapkan="false"
                                    role="alert"
                                    class="mt-3 rounded-lg border border-danger-500/20 bg-danger-500/10 px-3 py-3 text-sm text-danger-200"
                                >
                                    <div class="flex items-start justify-between gap-3">
                                        <p class="font-semibold">
                                            {format!(
                                                "Berkas tidak disimpan: {} kesalahan ditemukan. Perbaiki lalu unggah ulang.",
                                                h.galat_total,
                                            )}
                                        </p>
                                        <button
                                            type="button"
                                            aria-label="Tutup"
                                            class="text-danger-300 hover:text-danger-100"
                                            on:click=move |_| hasil.set(None)
                                        >
                                            <AppIcon icon=X size=14 />
                                        </button>
                                    </div>
                                    <div class="mt-2 max-h-80 overflow-auto rounded-lg border border-danger-500/20">
                                        <div class="sticky top-0 hidden bg-surface-panel px-3 py-2 text-xs font-semibold text-slate-300 sm:grid sm:grid-cols-[3.5rem_11rem_9rem_minmax(0,1fr)] sm:gap-x-3">
                                            <span>"Baris"</span>
                                            <span>"NIP"</span>
                                            <span>"Kolom"</span>
                                            <span>"Masalah"</span>
                                        </div>
                                        <ul class="divide-y divide-tinta/[0.06] text-xs">
                                            {h
                                                .galat
                                                .into_iter()
                                                .map(|g| {
                                                    view! {
                                                        <li
                                                            data-testid="excel-galat"
                                                            class="grid gap-x-3 gap-y-0.5 px-3 py-2 sm:grid-cols-[3.5rem_11rem_9rem_minmax(0,1fr)]"
                                                        >
                                                            <span class="font-mono">
                                                                <span class="text-danger-300 sm:hidden">"Baris "</span>
                                                                <span data-testid="excel-galat-baris">
                                                                    {if g.baris == 0 {
                                                                        "—".to_string()
                                                                    } else {
                                                                        g.baris.to_string()
                                                                    }}
                                                                </span>
                                                            </span>
                                                            <span class="break-all font-mono">
                                                                <span class="text-danger-300 sm:hidden">"NIP "</span>
                                                                {g.nip.unwrap_or_else(|| "—".to_string())}
                                                            </span>
                                                            <span>
                                                                <span class="text-danger-300 sm:hidden">"Kolom: "</span>
                                                                {if g.kolom.is_empty() {
                                                                    "—".to_string()
                                                                } else {
                                                                    g.kolom
                                                                }}
                                                            </span>
                                                            <span class="text-danger-100">{g.pesan}</span>
                                                        </li>
                                                    }
                                                })
                                                .collect_view()}
                                        </ul>
                                    </div>
                                    {terpotong
                                        .then(|| {
                                            view! {
                                                <p class="mt-2 text-xs text-danger-300">
                                                    {format!(
                                                        "Menampilkan {} kesalahan pertama dari {}. Perbaiki ini dulu; sisanya akan muncul bila masih ada.",
                                                        h.galat_total.min(100),
                                                        h.galat_total,
                                                    )}
                                                </p>
                                            }
                                        })}
                                </div>
                            }
                                .into_any()
                        }
                    })
            }}
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_intro_never_tells_a_reader_to_upload() {
        assert!(petunjuk_panel(true).contains("unggah kembali"));
        assert!(!petunjuk_panel(false).contains("unggah"));
    }

    #[test]
    fn the_download_name_comes_from_the_server_and_only_when_it_is_safe() {
        use crate::api::client::nama_dari_content_disposition as nama;
        assert_eq!(
            nama(r#"attachment; filename="Ukuran_PDH_2026_0200010_ab12cd34.xlsx""#).as_deref(),
            Some("Ukuran_PDH_2026_0200010_ab12cd34.xlsx")
        );
        assert_eq!(
            nama("attachment; filename=laporan.xlsx").as_deref(),
            Some("laporan.xlsx")
        );
        for buruk in [
            "attachment",
            r#"attachment; filename="""#,
            r#"attachment; filename="../../etc/passwd""#,
            r#"attachment; filename="a\\b.xlsx""#,
            "attachment; filename=\"a\nb.xlsx\"",
        ] {
            assert_eq!(nama(buruk), None, "{buruk:?}");
        }
        let panjang = format!(r#"attachment; filename="{}.xlsx""#, "A".repeat(200));
        assert_eq!(nama(&panjang), None, "terlalu panjang");
    }

    #[test]
    fn only_a_small_xlsx_file_is_accepted_for_upload() {
        assert_eq!(
            tolak_berkas("Ukuran_Pakaian_Dinas_SKR001.xlsx", 20_000.0),
            None
        );
        assert_eq!(
            tolak_berkas("ISI.XLSX", 1.0),
            None,
            "huruf besar tak jadi soal"
        );
        for buruk in ["data.xls", "data.csv", "data.ods", "data", "data.xlsx.exe"] {
            assert!(tolak_berkas(buruk, 100.0).is_some(), "{buruk}");
        }
        assert!(
            tolak_berkas("besar.xlsx", MAKS_BYTE_UNGGAH + 1.0)
                .unwrap()
                .contains("2 MB")
        );
        assert_eq!(
            tolak_berkas("pas.xlsx", MAKS_BYTE_UNGGAH),
            None,
            "tepat di batas masih boleh"
        );
    }
}
