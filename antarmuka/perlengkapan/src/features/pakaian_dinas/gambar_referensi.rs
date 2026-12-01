//! Gambar referensi pakaian dinas: tampil di mana referensinya tampil, dan dikelola admin dan
//! validator pusat.
//!
//! Gambar disimpan di server per jenis pakaian dan per spesifikasi (V022) dan hanya bisa diambil
//! dengan `Authorization`, jadi `<img src>` langsung tak akan berfungsi: gambarnya diambil lewat
//! `fetch`, dijadikan URL blob, dan baru dipasang ke `<img>`. Daftar referensi membawa
//! `gambar_versi` (kosong = tak ada gambar), jadi tak ada permintaan sia-sia untuk yang tak punya
//! dan URL blob berganti sendiri saat gambar diganti.
//!
//! URL blob menahan byte gambarnya di memori sampai dilepas, jadi ia dimiliki oleh [`UrlBlob`]:
//! begitu cache menyingkirkan entrinya dan tak ada lagi yang memegangnya, URL itu dilepas.

use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_fetch::{QueryClient, QueryOptions, QueryScopeLocal};
use lib_ui::components::icon::AppIcon;
use phosphor_leptos::{IMAGE, TRASH, UPLOAD_SIMPLE};

use super::api::{fetch_gambar, hapus_gambar, unggah_gambar};
use crate::api::AppError;

/// Siapa pemilik sebuah gambar; menentukan segmen URL-nya.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PemilikGambar {
    Jenis,
    Spesifikasi,
}

impl PemilikGambar {
    pub fn segmen(self) -> &'static str {
        match self {
            Self::Jenis => "jenis",
            Self::Spesifikasi => "spesifikasi",
        }
    }
}

/// Batas ukuran, sama dengan server (1 MiB): ditolak di layar dengan kalimat yang jelas sebelum
/// diunggah, bukan sebagai galat jaringan.
const MAKS_BYTE: f64 = 1024.0 * 1024.0;

/// Batas gambar referensi dalam satu kalimat, untuk layar para pengelolanya. Ukuran berkas dan
/// jenisnya bisa diperiksa di layar; piksel hanya bisa dihitung server, yang menyebut angkanya saat
/// menolak. Harus sejalan dengan `layanan/perlengkapan/src/pakaian_dinas/gambar/mod.rs`.
pub const PETUNJUK_BATAS_GAMBAR: &str = "Gambar PNG atau JPEG, paling besar 1 MB, 4000 piksel per sisi, dan 4 juta piksel seluruhnya (mis. 2000×2000).";

/// Alasan sebuah berkas pilihan ditolak sebelum diunggah, atau `None` bila boleh dilanjutkan.
/// Server memeriksa ISI berkas; ini hanya pemeriksaan ramah di depan, dari nama dan ukuran.
pub fn tolak_gambar(nama: &str, ukuran_byte: f64) -> Option<String> {
    let nama = nama.to_lowercase();
    if ![".png", ".jpg", ".jpeg"]
        .iter()
        .any(|akhiran| nama.ends_with(akhiran))
    {
        return Some(
            "Pilih gambar PNG atau JPEG (bukan SVG, GIF, WebP, atau dokumen lain).".to_string(),
        );
    }
    if ukuran_byte <= 0.0 {
        return Some("Berkas kosong.".to_string());
    }
    if ukuran_byte > MAKS_BYTE {
        return Some(format!(
            "Gambar {:.1} MB melebihi batas 1 MB. Perkecil ukurannya lalu coba lagi.",
            ukuran_byte / MAKS_BYTE
        ));
    }
    None
}

/// Jenis isi dari tanda tangan berkas, untuk blob URL (peramban tak menebak dari byte mentah).
fn jenis_isi(byte: &[u8]) -> &'static str {
    if byte.starts_with(&[0x89, b'P', b'N', b'G']) {
        "image/png"
    } else if byte.starts_with(&[0xFF, 0xD8, 0xFF]) {
        "image/jpeg"
    } else {
        "application/octet-stream"
    }
}

/// URL blob sebuah gambar, dan pemiliknya. Pembuatan `URL.createObjectURL` menahan byte gambar di
/// memori sampai `revokeObjectURL` dipanggil (atau halaman ditutup), dan cache menyimpan nilai
/// sebagai teks tanpa pemilik yang tahu kapan harus melepasnya: gambar yang diganti atau entri
/// yang disingkirkan meninggalkan blob lamanya sampai halaman ditutup. Kini URL-nya dibungkus
/// di sini dan DILEPAS ketika pemegang terakhirnya (entri cache dan komponen yang menampilkannya)
/// sudah dilepas.
#[derive(Clone, Debug)]
pub struct UrlBlob(std::sync::Arc<IsiUrlBlob>);

#[derive(Debug)]
struct IsiUrlBlob(String);

impl UrlBlob {
    pub fn url(&self) -> &str {
        &(self.0).0
    }
}

impl Drop for IsiUrlBlob {
    fn drop(&mut self) {
        lepas_url(&self.0);
    }
}

#[cfg(target_arch = "wasm32")]
fn lepas_url(url: &str) {
    let _ = web_sys::Url::revoke_object_url(url);
}

#[cfg(not(target_arch = "wasm32"))]
fn lepas_url(_url: &str) {}

#[cfg(target_arch = "wasm32")]
fn url_blob(byte: &[u8]) -> Result<UrlBlob, AppError> {
    use web_sys::{Blob, BlobPropertyBag, Url};

    let array = js_sys::Uint8Array::from(byte);
    let bagian = js_sys::Array::new();
    bagian.push(&array);
    let opsi = BlobPropertyBag::new();
    opsi.set_type(jenis_isi(byte));
    let blob = Blob::new_with_u8_array_sequence_and_options(&bagian, &opsi)
        .map_err(|_| AppError::Network("Gambar tidak dapat dibuka".to_string()))?;
    Url::create_object_url_with_blob(&blob)
        .map(|url| UrlBlob(std::sync::Arc::new(IsiUrlBlob(url))))
        .map_err(|_| AppError::Network("Gambar tidak dapat dibuka".to_string()))
}

#[cfg(not(target_arch = "wasm32"))]
fn url_blob(byte: &[u8]) -> Result<UrlBlob, AppError> {
    let _ = jenis_isi(byte);
    Err(AppError::Network(
        "Gambar hanya dapat dibuka di peramban".to_string(),
    ))
}

/// leptos-fetch: kuncinya memuat `versi`, jadi gambar yang diganti diambil ulang dan yang sama
/// dipakai bersama oleh semua tempat yang menampilkannya (satu permintaan per gambar).
async fn query_gambar(kunci: (PemilikGambar, String, String)) -> Result<UrlBlob, AppError> {
    let (pemilik, id, _versi) = kunci;
    let byte = fetch_gambar(pemilik.segmen(), &id).await?;
    url_blob(&byte)
}

/// Berapa lama sebuah gambar yang sudah diambil dianggap segar dan disimpan tanpa pengamat. Isi di
/// bawah satu kunci tak pernah berubah (versinya bagian dari kunci), jadi tak perlu diambil ulang
/// tiap tampil; yang lama disingkirkan, dan URL blob-nya dilepas, setelah jeda ini.
const UMUR_CACHE: std::time::Duration = std::time::Duration::from_secs(600);

/// Gambar referensi, atau kotak kosong bila belum ada (`versi` kosong). Mengeklik gambar
/// membukanya utuh di tab baru.
#[component]
pub fn GambarReferensi(
    pemilik: PemilikGambar,
    #[prop(into)] id: String,
    /// `gambar_versi` dari daftar referensi; `None` = belum ada gambar.
    versi: Option<String>,
    #[prop(into)] alt: String,
    /// Kelas Tailwind ukuran kotak; bawaannya 48 px.
    #[prop(optional, into)]
    ukuran: Option<String>,
) -> impl IntoView {
    let ukuran = ukuran.unwrap_or_else(|| "h-12 w-12".to_string());
    let kotak = format!(
        "{ukuran} shrink-0 overflow-hidden rounded-lg border border-white/10 bg-white/[0.03]"
    );
    let Some(versi) = versi else {
        return view! {
            <span
                data-testid="gambar-kosong"
                class=format!("{kotak} flex items-center justify-center text-slate-600")
                title="Belum ada gambar"
            >
                <AppIcon icon=IMAGE size=18 />
            </span>
        }
        .into_any();
    };
    let client: QueryClient = expect_context();
    let kunci = (pemilik, id, versi);
    let lingkup = QueryScopeLocal::new(query_gambar).with_options(
        QueryOptions::new()
            .with_stale_time(UMUR_CACHE)
            .with_gc_time(UMUR_CACHE),
    );
    let hasil = client.local_resource(lingkup, move || kunci.clone());
    view! {
        <span class=kotak.clone()>
            {move || match hasil.get() {
                None => {
                    view! { <span class="block h-full w-full animate-pulse bg-white/[0.04]"></span> }
                        .into_any()
                }
                Some(Ok(blob)) => {
                    let sumber = blob.url().to_string();
                    let (tautan, alt) = (sumber.clone(), alt.clone());
                    view! {
                        <a href=tautan target="_blank" rel="noopener" title="Buka gambar utuh">
                            <img
                                data-testid="gambar-referensi"
                                src=sumber
                                alt=alt
                                class="h-full w-full object-contain"
                            />
                        </a>
                    }
                        .into_any()
                }
                Some(Err(_)) => {
                    view! {
                        <span
                            data-testid="gambar-gagal"
                            class="flex h-full w-full items-center justify-center text-warning-400"
                            title="Gambar tidak dapat dimuat"
                        >
                            <AppIcon icon=IMAGE size=18 />
                        </span>
                    }
                        .into_any()
                }
            }}
        </span>
    }
    .into_any()
}

/// Satu baris petunjuk batas gambar, dipasang SEKALI di atas tabel yang kolom gambarnya bisa diubah
/// (bukan di tiap baris), hanya bagi yang boleh mengunggah.
#[component]
pub fn PetunjukGambar() -> impl IntoView {
    view! {
        <p data-testid="gambar-petunjuk" class="mb-3 text-xs text-slate-400">
            {PETUNJUK_BATAS_GAMBAR}
        </p>
    }
}

/// Kendali admin dan validator pusat untuk satu gambar: unggah, ganti, hapus. Server menegakkan
/// perannya; komponen ini hanya dipasang untuk peran itu.
///
/// `on_ubah` dipanggil sesudah berhasil, supaya daftar induknya dimuat ulang dan membawa versi baru.
#[component]
pub fn PengelolaGambar(
    pemilik: PemilikGambar,
    #[prop(into)] id: String,
    /// Sudah ada gambar? Menentukan "Unggah" atau "Ganti", dan apakah "Hapus" ada.
    ada: bool,
    on_ubah: Callback<()>,
) -> impl IntoView {
    let input_ref = NodeRef::<leptos::html::Input>::new();
    let sibuk = RwSignal::new(false);
    let galat = RwSignal::new(Option::<String>::None);
    let konfirmasi_hapus = RwSignal::new(false);
    let segmen = pemilik.segmen();

    let pilih = {
        let id = id.clone();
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
            if let Some(alasan) = tolak_gambar(&berkas.name(), berkas.size()) {
                galat.set(Some(alasan));
                return;
            }
            galat.set(None);
            sibuk.set(true);
            let id = id.clone();
            spawn_local(async move {
                match unggah_gambar(segmen, &id, &berkas).await {
                    Ok(_) => on_ubah.run(()),
                    Err(e) => galat.set(Some(e.user_message())),
                }
                sibuk.set(false);
            });
        }
    };

    let hapus = {
        let id = id.clone();
        move |_| {
            if !konfirmasi_hapus.get_untracked() {
                konfirmasi_hapus.set(true);
                return;
            }
            konfirmasi_hapus.set(false);
            galat.set(None);
            sibuk.set(true);
            let id = id.clone();
            spawn_local(async move {
                match hapus_gambar(segmen, &id).await {
                    Ok(()) => on_ubah.run(()),
                    Err(e) => galat.set(Some(e.user_message())),
                }
                sibuk.set(false);
            });
        }
    };

    view! {
        <div class="flex flex-col gap-1 text-xs">
            <div class="flex flex-wrap items-center gap-2">
                <button
                    type="button"
                    data-testid="gambar-pilih"
                    title=PETUNJUK_BATAS_GAMBAR
                    class="inline-flex items-center gap-1 rounded-md border border-white/10 bg-white/[0.04] px-2 py-1 text-slate-200 transition hover:bg-white/[0.08] disabled:opacity-50"
                    prop:disabled=move || sibuk.get()
                    on:click=move |_| {
                        if let Some(el) = input_ref.get() {
                            el.click();
                        }
                    }
                >
                    <AppIcon icon=UPLOAD_SIMPLE size=12 />
                    {move || {
                        if sibuk.get() {
                            "Memproses…"
                        } else if ada {
                            "Ganti gambar"
                        } else {
                            "Unggah gambar"
                        }
                    }}
                </button>
                {ada
                    .then(|| {
                        view! {
                            <button
                                type="button"
                                data-testid="gambar-hapus"
                                class="inline-flex items-center gap-1 rounded-md border border-danger-500/30 px-2 py-1 text-danger-300 transition hover:bg-danger-500/10 disabled:opacity-50"
                                prop:disabled=move || sibuk.get()
                                on:click=hapus.clone()
                            >
                                <AppIcon icon=TRASH size=12 />
                                {move || {
                                    if konfirmasi_hapus.get() { "Yakin hapus?" } else { "Hapus" }
                                }}
                            </button>
                        }
                    })}
                <input
                    node_ref=input_ref
                    type="file"
                    data-testid="gambar-berkas"
                    class="hidden"
                    tabindex="-1"
                    accept="image/png,image/jpeg,.png,.jpg,.jpeg"
                    on:change=pilih
                />
            </div>
            <Show when=move || galat.get().is_some()>
                <p data-testid="gambar-galat" role="alert" class="max-w-[16rem] text-danger-300">
                    {move || galat.get()}
                </p>
            </Show>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_png_and_jpeg_by_name_are_offered_to_the_server() {
        for baik in ["a.png", "A.PNG", "foto.jpg", "foto.JPEG"] {
            assert_eq!(tolak_gambar(baik, 1000.0), None, "{baik}");
        }
        for buruk in [
            "a.svg",
            "a.gif",
            "a.webp",
            "a.pdf",
            "a",
            "a.png.exe",
            "a.html",
        ] {
            assert!(tolak_gambar(buruk, 1000.0).is_some(), "{buruk}");
        }
    }

    #[test]
    fn an_empty_or_oversized_file_is_refused_with_a_reason() {
        assert!(tolak_gambar("a.png", 0.0).unwrap().contains("kosong"));
        assert!(
            tolak_gambar("a.png", MAKS_BYTE + 1.0)
                .unwrap()
                .contains("1 MB")
        );
        assert_eq!(
            tolak_gambar("a.png", MAKS_BYTE),
            None,
            "tepat di batas masih boleh"
        );
    }

    #[test]
    fn the_blob_type_comes_from_the_content() {
        assert_eq!(jenis_isi(&[0x89, b'P', b'N', b'G', 0, 0]), "image/png");
        assert_eq!(jenis_isi(&[0xFF, 0xD8, 0xFF, 0xE0]), "image/jpeg");
        assert_eq!(
            jenis_isi(b"RIFF\0\0\0\0WEBPVP8 "),
            "application/octet-stream"
        );
        assert_eq!(jenis_isi(b"<svg>"), "application/octet-stream");
    }

    #[test]
    fn each_owner_has_its_own_url_segment() {
        assert_eq!(PemilikGambar::Jenis.segmen(), "jenis");
        assert_eq!(PemilikGambar::Spesifikasi.segmen(), "spesifikasi");
    }
}
