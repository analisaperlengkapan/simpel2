//! Klien untuk grup ukuran sebagai DATA REFERENSI dan profil ukuran per spesifikasi (V019).
//!
//! Backend: `layanan/perlengkapan/src/pakaian_dinas/` (`/pakaian-dinas/ukuran-grup`,
//! `/pakaian-dinas/ukuran`, `/pakaian-dinas/ukuran-profil`). Nama tipe di sini sama dengan
//! kembarannya di backend, supaya `check-fe-be-dto-drift.py` memasangkan dan memeriksanya.
//!
//! Sengaja memakai `api_get`/`api_put`/… dari `client`, bukan pasangan `cfg(wasm32)` ganda
//! seperti berkas `pakaian_dinas.rs` yang lebih tua: satu salinan, satu jalur galat.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::api::client::{
    api_delete, api_delete_empty, api_get, api_get_binary, api_get_file, api_post, api_post_file,
    api_put, api_put_file,
};
use crate::api::error::AppResult;
use crate::api::pakaian_dinas::{RosterPegawai, RosterPengisian, Ukuran};

#[derive(Debug, Clone, Deserialize)]
struct Bungkus<T> {
    data: T,
}

/// Satu grup ukuran: `PILIHAN` (nilai harus salah satu dari daftarnya) atau `TEKS` (isian bebas).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct UkuranGrup {
    pub kode: String,
    pub nama: String,
    pub tipe: String,
    pub urutan: i32,
    pub is_active: bool,
    /// Penjelasan grup, ditulis admin atau validator pusat.
    #[serde(default)]
    pub deskripsi: Option<String>,
}

impl UkuranGrup {
    pub const TIPE_TEKS: &'static str = "TEKS";

    pub fn is_teks(&self) -> bool {
        self.tipe.eq_ignore_ascii_case(Self::TIPE_TEKS)
    }
}

/// Satu kolom pakaian yang ditawarkan di halaman Ukuran pegawai, dengan isiannya.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct UkuranProfilItem {
    pub spesifikasi_id: String,
    pub jenis_pakaian_nama: String,
    pub spesifikasi_nama: String,
    pub ukuran_group: String,
    pub tipe: String,
    pub gender: String,
    #[serde(default)]
    pub ukuran: Option<String>,
}

impl UkuranProfilItem {
    pub fn is_teks(&self) -> bool {
        self.tipe.eq_ignore_ascii_case(UkuranGrup::TIPE_TEKS)
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct CreateUkuranGrupRequest {
    pub kode: String,
    pub nama: String,
    pub tipe: Option<String>,
    pub urutan: Option<i32>,
    pub deskripsi: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct UpdateUkuranGrupRequest {
    pub nama: String,
    pub urutan: Option<i32>,
    pub is_active: bool,
    /// Kosong = hapus keterangan.
    pub deskripsi: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct CreateUkuranRequest {
    pub ukuran: String,
    pub group: String,
    pub urutan: Option<i32>,
    pub deskripsi: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct UbahUkuranDeskripsiRequest {
    /// Kosong = hapus keterangan.
    pub deskripsi: Option<String>,
}

/// Seluruh daftar ukuran sebuah grup dalam urutan baru: satu permintaan, satu transaksi di server.
#[derive(Clone, Debug, Serialize)]
pub struct UrutkanUkuranRequest {
    pub ukuran: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct UkuranProfilInput {
    pub spesifikasi_id: String,
    pub ukuran: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct SimpanUkuranProfilRequest {
    pub ukuran: Vec<UkuranProfilInput>,
    pub with_hijab: Option<bool>,
}

/// Pembungkus `{success,data,message}` yang dikembalikan pembuatan/pembaruan; isinya tak dipakai
/// pemanggil (daftar dimuat ulang), jadi tak perlu dibaca.
#[derive(Debug, Clone, Deserialize)]
struct Abaikan {}

/// Semua grup (urutan tampil). `hanya_aktif`: yang ditawarkan saat membuat spesifikasi baru.
pub async fn fetch_ukuran_grup(hanya_aktif: bool) -> AppResult<Vec<UkuranGrup>> {
    let jalan = if hanya_aktif {
        "/pakaian-dinas/ukuran-grup?aktif=true"
    } else {
        "/pakaian-dinas/ukuran-grup"
    };
    let r: Bungkus<Vec<UkuranGrup>> = api_get(jalan).await?;
    Ok(r.data)
}

pub async fn buat_ukuran_grup(request: &CreateUkuranGrupRequest) -> AppResult<()> {
    let _: Abaikan = api_post("/pakaian-dinas/ukuran-grup", request).await?;
    Ok(())
}

pub async fn ubah_ukuran_grup(kode: &str, request: &UpdateUkuranGrupRequest) -> AppResult<()> {
    let _: Abaikan = api_put(&format!("/pakaian-dinas/ukuran-grup/{kode}"), request).await?;
    Ok(())
}

pub async fn hapus_ukuran_grup(kode: &str) -> AppResult<()> {
    api_delete_empty(&format!("/pakaian-dinas/ukuran-grup/{kode}")).await
}

pub async fn buat_ukuran(request: &CreateUkuranRequest) -> AppResult<()> {
    let _: Abaikan = api_post("/pakaian-dinas/ukuran", request).await?;
    Ok(())
}

/// Susun ulang seluruh daftar ukuran sebuah grup. Ditolak utuh bila daftar di server sudah
/// berbeda dari yang dikirim (ukuran ditambah atau dihapus sejak layar memuatnya).
pub async fn urutkan_ukuran_grup(grup: &str, ukuran: Vec<String>) -> AppResult<()> {
    let _: Abaikan = api_put(
        &format!("/pakaian-dinas/ukuran-grup/{grup}/urutan-ukuran"),
        &UrutkanUkuranRequest { ukuran },
    )
    .await?;
    Ok(())
}

/// Ganti atau hapus keterangan sebuah ukuran. `ukuran` harus sudah di-encode sebagai segmen URL.
pub async fn ubah_ukuran_deskripsi(
    group: &str,
    ukuran: &str,
    deskripsi: Option<String>,
) -> AppResult<()> {
    let _: Abaikan = api_put(
        &format!("/pakaian-dinas/ukuran/{group}/{ukuran}/deskripsi"),
        &UbahUkuranDeskripsiRequest { deskripsi },
    )
    .await?;
    Ok(())
}

pub async fn hapus_ukuran(group: &str, ukuran: &str) -> AppResult<()> {
    api_delete_empty(&format!("/pakaian-dinas/ukuran/{group}/{ukuran}")).await
}

/// Jawaban pemasangan gambar referensi: versi barunya.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct GambarDipasang {
    pub gambar_versi: String,
}

/// Gambar jenis (`"jenis"`) atau spesifikasi (`"spesifikasi"`) sebagai byte. 404 bila belum
/// dipasang. Lewat `fetch` karena `<img src>` tak bisa membawa `Authorization`.
pub async fn fetch_gambar(segmen: &str, id: &str) -> AppResult<Vec<u8>> {
    api_get_binary(&format!("/pakaian-dinas/{segmen}/{id}/gambar")).await
}

/// Pasang atau ganti gambar. Server memeriksa isinya (PNG/JPEG/WebP, paling besar 1 MB) dan
/// hanya menerima admin dan validator pusat.
pub async fn unggah_gambar(segmen: &str, id: &str, berkas: &web_sys::File) -> AppResult<String> {
    let r: Bungkus<GambarDipasang> =
        api_put_file(&format!("/pakaian-dinas/{segmen}/{id}/gambar"), berkas).await?;
    Ok(r.data.gambar_versi)
}

pub async fn hapus_gambar(segmen: &str, id: &str) -> AppResult<()> {
    api_delete_empty(&format!("/pakaian-dinas/{segmen}/{id}/gambar")).await
}

/// Satu kesalahan pada berkas Excel yang diunggah, dengan tempatnya.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct GalatImpor {
    /// Nomor baris di Excel (dari 1); 0 = menyangkut seluruh berkas.
    pub baris: u32,
    #[serde(default)]
    pub nip: Option<String>,
    /// Judul kolom sebagaimana tertulis di berkas; kosong bila bukan soal satu kolom.
    pub kolom: String,
    pub pesan: String,
}

/// Jawaban unggah. `diterapkan = false` bukan kegagalan teknis: berkas diperiksa dan ditolak
/// utuh, dan `galat` menyebut tempat tiap kesalahan (paling banyak 100; `galat_total` yang benar).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct HasilImporUkuran {
    pub diterapkan: bool,
    pub baris_dibaca: usize,
    pub pegawai_diperbarui: usize,
    pub pegawai_tetap: usize,
    #[serde(default)]
    pub galat: Vec<GalatImpor>,
    pub galat_total: usize,
}

fn ukuran_excel_url(pengajuan_id: &str, satker_code: &str) -> String {
    format!("/pakaian-dinas/pengajuan/{pengajuan_id}/satker/{satker_code}/ukuran-excel")
}

/// Berkas Excel daftar pegawai satker ini, berisi ukuran yang sudah tersimpan, beserta nama yang
/// diberikan server (memuat nama kampanye dan satker, jadi dua kampanye tak bernama sama).
pub async fn unduh_template_ukuran(
    pengajuan_id: &str,
    satker_code: &str,
) -> AppResult<(Vec<u8>, Option<String>)> {
    api_get_file(&ukuran_excel_url(pengajuan_id, satker_code)).await
}

/// Unggah berkas Excel yang sudah diisi. Berkas yang sama sekali bukan Excel dijawab sebagai
/// galat; berkas Excel yang isinya salah dijawab sebagai hasil dengan `diterapkan = false`.
pub async fn impor_ukuran_excel(
    pengajuan_id: &str,
    satker_code: &str,
    berkas: &web_sys::File,
) -> AppResult<HasilImporUkuran> {
    let r: Bungkus<HasilImporUkuran> =
        api_post_file(&ukuran_excel_url(pengajuan_id, satker_code), berkas).await?;
    Ok(r.data)
}

/// Profil ukuran milik pemanggil (NIP dari klaim): satu entri per kolom pakaian aktif.
pub async fn fetch_ukuran_profil() -> AppResult<Vec<UkuranProfilItem>> {
    let r: Bungkus<Vec<UkuranProfilItem>> = api_get("/pakaian-dinas/ukuran-profil").await?;
    Ok(r.data)
}

/// Simpan profil; yang dikembalikan adalah keadaan terbaru seluruh kolom.
pub async fn simpan_ukuran_profil(
    request: &SimpanUkuranProfilRequest,
) -> AppResult<Vec<UkuranProfilItem>> {
    let r: Bungkus<Vec<UkuranProfilItem>> =
        api_put("/pakaian-dinas/ukuran-profil", request).await?;
    Ok(r.data)
}

/// Daftar ukuran per kode grup (huruf besar), terurut menurut `urutan`. Satu permintaan untuk
/// seluruh master (puluhan baris) mengalahkan satu permintaan per grup, dan grup baru dari
/// referensi ikut tanpa mengubah kode.
pub fn kelompokkan_ukuran(ukuran: &[Ukuran]) -> HashMap<String, Vec<String>> {
    let mut map: HashMap<String, Vec<(i32, String)>> = HashMap::new();
    for u in ukuran {
        map.entry(u.group.to_uppercase())
            .or_default()
            .push((u.urutan, u.ukuran.clone()));
    }
    map.into_iter()
        .map(|(k, mut v)| {
            v.sort_by_key(|(urutan, _)| *urutan);
            (k, v.into_iter().map(|(_, u)| u).collect())
        })
        .collect()
}

/// Keterangan tiap ukuran, kunci `(KODE_GRUP_HURUF_BESAR, ukuran)`. Hanya yang punya isi: ukuran
/// tanpa keterangan tidak ada di peta, jadi tak ada petunjuk kosong di layar.
pub fn keterangan_ukuran(ukuran: &[Ukuran]) -> HashMap<(String, String), String> {
    ukuran
        .iter()
        .filter_map(|u| {
            let d = u.deskripsi.as_deref()?.trim();
            (!d.is_empty()).then(|| ((u.group.to_uppercase(), u.ukuran.clone()), d.to_string()))
        })
        .collect()
}

/// Keterangan tiap grup, kunci kode grup huruf besar. Hanya yang punya isi.
pub fn keterangan_grup(grup: &[UkuranGrup]) -> HashMap<String, String> {
    grup.iter()
        .filter_map(|g| {
            let d = g.deskripsi.as_deref()?.trim();
            (!d.is_empty()).then(|| (g.kode.to_uppercase(), d.to_string()))
        })
        .collect()
}

/// Ikon (nama Font Awesome yang dikenal `icon_from_fa_class`) dan kelas warnanya untuk sebuah
/// grup. Grup baru dari referensi yang tak dikenal mendapat penggaris netral, bukan ikon tanda tanya.
pub fn ikon_grup(kode: &str) -> &'static str {
    match kode.to_uppercase().as_str() {
        "BAJU" => "fas fa-tshirt text-info-400",
        "CELANA" => "fas fa-male text-success-400",
        "SEPATU" => "fas fa-shoe-prints text-gold-400",
        "NAMA_DADA" => "fas fa-user-tag text-gold-400",
        _ => "fas fa-ruler text-slate-300",
    }
}

/// Pre-flight readiness for a workflow move. Mirrors backend
/// `pakaian_dinas::models::KesiapanPakaianDinas`; every count is advisory and the
/// person may still proceed.
///
/// What is filled depends on the scope of the action: `satker` (one satker)
/// fills `total` + `pegawai_belum_diisi`; `wilayah` / `pusat` (a bulk move)
/// fill the `fokus_*` group (the rows being moved) and, apart from it, the
/// satker left behind.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct KesiapanPakaianDinas {
    /// `satker` | `wilayah` | `pusat`.
    #[serde(default)]
    pub tahap: String,
    #[serde(default)]
    pub lengkap: bool,
    /// `satker`: employees in the roster. Bulk: the other satker in scope.
    #[serde(default)]
    pub total: i64,
    /// `satker` only: employees without a saved size.
    #[serde(default)]
    pub pegawai_belum_diisi: i64,
    /// Bulk: rows being moved.
    #[serde(default)]
    pub fokus_satker: i64,
    /// Bulk: of those, rows with at least one employee still without a size.
    #[serde(default)]
    pub fokus_belum_lengkap: i64,
    /// Bulk: employees without a size in the rows being moved.
    #[serde(default)]
    pub fokus_pegawai_belum: i64,
    /// Bulk: employees in the rows being moved.
    #[serde(default)]
    pub fokus_pegawai_total: i64,
    /// Bulk, outside the moved rows: satker that have not submitted.
    #[serde(default)]
    pub belum_mengajukan: i64,
    /// Bulk, outside the moved rows: satker waiting at the wilayah, not forwarded.
    #[serde(default)]
    pub belum_diteruskan: i64,
}

/// Figures shared by the campaign and by each wilayah. Mirrors backend
/// `pakaian_dinas::models::ProgresRingkasan`.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProgresRingkasan {
    #[serde(default)]
    pub satker_total: i64,
    #[serde(default)]
    pub tanpa_pegawai: i64,
    #[serde(default)]
    pub belum_mengajukan: i64,
    #[serde(default)]
    pub di_wilayah: i64,
    #[serde(default)]
    pub di_pusat: i64,
    #[serde(default)]
    pub selesai: i64,
    #[serde(default)]
    pub pegawai_total: i64,
    #[serde(default)]
    pub pegawai_terisi: i64,
}

/// One wilayah (Kejati); `None` code = satker that belong to no Kejati. Mirrors backend
/// `pakaian_dinas::models::ProgresWilayah`.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProgresWilayah {
    #[serde(default)]
    pub wilayah_code: Option<String>,
    #[serde(default)]
    pub wilayah_nama: Option<String>,
    #[serde(flatten)]
    pub ringkasan: ProgresRingkasan,
}

/// One satker in the "furthest behind" list. Mirrors backend
/// `pakaian_dinas::models::ProgresSatker`.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProgresSatker {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub satker_id: String,
    #[serde(default)]
    pub satker_nama: Option<String>,
    #[serde(default)]
    pub wilayah_nama: Option<String>,
    #[serde(default)]
    pub aktivitas_id: i32,
    #[serde(default)]
    pub pegawai_total: i64,
    #[serde(default)]
    pub pegawai_terisi: i64,
}

/// Progress of a campaign for monitoring. Mirrors backend
/// `pakaian_dinas::models::ProgresPakaianDinas`.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProgresPakaianDinas {
    #[serde(default)]
    pub ringkasan: ProgresRingkasan,
    #[serde(default)]
    pub per_wilayah: Vec<ProgresWilayah>,
    #[serde(default)]
    pub tertinggal: Vec<ProgresSatker>,
}

/// `GET /pakaian-dinas/pengajuan/{id}/progres`: where the campaign stands, per wilayah, and
/// the satker furthest behind, inside what the caller may see.
pub async fn fetch_progres_pakaian_dinas(pengajuan_id: &str) -> AppResult<ProgresPakaianDinas> {
    let r: Bungkus<ProgresPakaianDinas> =
        api_get(&format!("/pakaian-dinas/pengajuan/{pengajuan_id}/progres")).await?;
    Ok(r.data)
}

/// Whole-number percentage, or `None` for an empty denominator (nothing to be a share of).
pub fn persen(bagian: i64, total: i64) -> Option<i64> {
    (total > 0).then(|| (bagian * 100) / total)
}

/// "12 dari 15 pegawai sudah mengisi", or `None` while the list has not told us the roster
/// (an older answer): the caller falls back to its old wording.
pub fn teks_isian(terisi: Option<i64>, roster: Option<i64>) -> Option<String> {
    let (terisi, roster) = (terisi?, roster?);
    Some(if roster == 0 {
        "tidak ada pegawai di roster".to_string()
    } else {
        format!("{terisi} dari {roster} pegawai sudah mengisi")
    })
}

#[cfg(test)]
mod progres_tests {
    use super::{ProgresPakaianDinas, persen, teks_isian};

    #[test]
    fn a_share_of_nothing_is_not_zero_percent() {
        assert_eq!(persen(0, 0), None);
        assert_eq!(persen(3, 4), Some(75));
        assert_eq!(persen(1, 3), Some(33));
    }

    #[test]
    fn the_card_text_names_the_denominator_or_falls_back() {
        assert_eq!(
            teks_isian(Some(12), Some(15)).as_deref(),
            Some("12 dari 15 pegawai sudah mengisi")
        );
        assert_eq!(
            teks_isian(Some(0), Some(0)).as_deref(),
            Some("tidak ada pegawai di roster")
        );
        assert_eq!(teks_isian(None, Some(5)), None);
    }

    #[test]
    fn the_answer_reads_the_shape_the_server_sends() {
        let json = r#"{
            "ringkasan": {"satker_total": 3, "tanpa_pegawai": 0, "belum_mengajukan": 1,
                          "di_wilayah": 1, "di_pusat": 0, "selesai": 1,
                          "pegawai_total": 10, "pegawai_terisi": 7},
            "per_wilayah": [{"wilayah_code": "W1", "wilayah_nama": "Kejati A",
                             "satker_total": 3, "tanpa_pegawai": 0, "belum_mengajukan": 1,
                             "di_wilayah": 1, "di_pusat": 0, "selesai": 1,
                             "pegawai_total": 10, "pegawai_terisi": 7}],
            "tertinggal": [{"id": "x", "satker_id": "S1", "satker_nama": "Kejari 1",
                            "wilayah_nama": "Kejati A", "aktivitas_id": 1000,
                            "pegawai_total": 4, "pegawai_terisi": 1}]
        }"#;
        let p: ProgresPakaianDinas = serde_json::from_str(json).unwrap();
        assert_eq!(
            persen(p.ringkasan.pegawai_terisi, p.ringkasan.pegawai_total),
            Some(70)
        );
        assert_eq!(p.per_wilayah[0].ringkasan.selesai, 1);
        assert_eq!(p.per_wilayah[0].wilayah_nama.as_deref(), Some("Kejati A"));
        assert_eq!(p.tertinggal[0].pegawai_terisi, 1);
    }
}

/// `DELETE /pakaian-dinas/pengajuan/{id}/satker/{kode}/pegawai/{nip}/keluarkan`
/// — undo "Keluarkan dari Pengajuan". The person goes back to "belum mengisi":
/// their sizes are not restored, because they never had any when excluded.
pub async fn masukkan_kembali_pegawai(
    pengajuan_id: &str,
    satker_code: &str,
    nip: &str,
) -> AppResult<RosterPengisian> {
    let r: Bungkus<RosterPengisian> = api_delete(&format!(
        "/pakaian-dinas/pengajuan/{pengajuan_id}/satker/{satker_code}/pegawai/{nip}/keluarkan"
    ))
    .await?;
    Ok(r.data)
}

/// `GET /pakaian-dinas/pengajuan/{id}/kesiapan` — counts for the confirmation
/// dialog, scoped to the action:
///
/// * `tahap = "satker"` with `satker_code`: ONE satker (the operator submitting,
///   or a validator moving a single row on);
/// * `tahap = "wilayah" | "pusat"` with `terpilih`: a BULK move of those rows,
///   reported apart from the satker left behind.
pub async fn fetch_kesiapan_pakaian_dinas(
    pengajuan_id: &str,
    tahap: &str,
    satker_code: Option<&str>,
    terpilih: &[String],
) -> AppResult<KesiapanPakaianDinas> {
    let mut jalan = format!("/pakaian-dinas/pengajuan/{pengajuan_id}/kesiapan?tahap={tahap}");
    if let Some(kode) = satker_code.filter(|k| !k.trim().is_empty()) {
        jalan.push_str(&format!("&satker_code={kode}"));
    }
    let terpilih = terpilih
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(",");
    if !terpilih.is_empty() {
        jalan.push_str(&format!("&terpilih={terpilih}"));
    }
    let r: Bungkus<KesiapanPakaianDinas> = api_get(&jalan).await?;
    Ok(r.data)
}

/// How many people owe a size and how many have given one.
///
/// People the operator excluded ("Keluarkan dari Pengajuan") are out of BOTH
/// numbers: they owe nothing, so counting them would raise a shortfall warning
/// that does not exist — the server's `kesiapan` does not count them either.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HitungPengisian {
    pub total: usize,
    pub terisi: usize,
}

impl HitungPengisian {
    /// People who still owe a size.
    pub fn belum(&self) -> usize {
        self.total.saturating_sub(self.terisi)
    }
}

/// NIP → "sudah diisi" untuk orang yang MASIH wajib mengisi. Yang dikeluarkan tak ada di peta sama
/// sekali, jadi tak bisa masuk ke salah satu angka. Peta (bukan hitungan jadi) karena halaman
/// pengisian memperbaruinya per baris tiap penyimpanan otomatis berhasil.
pub fn peta_pengisian(pegawai: &[RosterPegawai]) -> HashMap<String, bool> {
    pegawai
        .iter()
        .filter(|p| !p.dikeluarkan)
        .map(|p| (p.nip.clone(), p.sudah_diisi))
        .collect()
}

/// Hitungan dari [`peta_pengisian`].
pub fn hitung_pengisian(peta: &HashMap<String, bool>) -> HitungPengisian {
    HitungPengisian {
        total: peta.len(),
        terisi: peta.values().filter(|diisi| **diisi).count(),
    }
}

/// Warning for the confirmation dialog, or `None` when there is nothing outstanding
/// to mention. Pure, so the wording is testable.
///
/// The wording follows the scope of the action: ONE satker says only what is
/// missing in that satker; a bulk move says how complete the rows being moved
/// are, then who is left behind.
pub fn ringkasan_kesiapan(k: &KesiapanPakaianDinas) -> Option<String> {
    if k.tahap == "satker" {
        ringkasan_satker(k)
    } else {
        ringkasan_massal(k)
    }
}

/// One satker: employees of THAT satker who still owe a size.
fn ringkasan_satker(k: &KesiapanPakaianDinas) -> Option<String> {
    if k.pegawai_belum_diisi <= 0 {
        return None;
    }
    Some(if k.pegawai_belum_diisi >= k.total {
        "Belum ada pegawai satker ini yang mengisi ukuran.".to_string()
    } else {
        format!(
            "{} dari {} pegawai satker ini belum mengisi ukuran.",
            k.pegawai_belum_diisi, k.total
        )
    })
}

/// A bulk move: first the rows being moved, then the satker left behind.
fn ringkasan_massal(k: &KesiapanPakaianDinas) -> Option<String> {
    let mut bagian = Vec::new();
    if k.fokus_belum_lengkap > 0 {
        bagian.push(format!(
            "{} dari {} satker yang dipilih belum lengkap ({} dari {} pegawainya belum mengisi ukuran)",
            k.fokus_belum_lengkap, k.fokus_satker, k.fokus_pegawai_belum, k.fokus_pegawai_total
        ));
    }
    if k.belum_mengajukan > 0 {
        bagian.push(format!(
            "{} satker lain belum mengajukan ke validator wilayah",
            k.belum_mengajukan
        ));
    }
    if k.tahap == "pusat" && k.belum_diteruskan > 0 {
        bagian.push(format!(
            "{} satker lain belum diteruskan ke validator pusat",
            k.belum_diteruskan
        ));
    }
    if bagian.is_empty() {
        None
    } else {
        Some(format!("{}.", bagian.join("; ")))
    }
}

#[cfg(test)]
mod kesiapan_ringkasan_tests {
    use super::{KesiapanPakaianDinas, ringkasan_kesiapan};

    fn satker(belum: i64, total: i64) -> KesiapanPakaianDinas {
        KesiapanPakaianDinas {
            tahap: "satker".to_string(),
            lengkap: belum == 0,
            total,
            pegawai_belum_diisi: belum,
            // Whatever the other satker are doing is none of this action's business.
            belum_mengajukan: 9,
            belum_diteruskan: 9,
            ..Default::default()
        }
    }

    fn massal(tahap: &str) -> KesiapanPakaianDinas {
        KesiapanPakaianDinas {
            tahap: tahap.to_string(),
            lengkap: false,
            ..Default::default()
        }
    }

    #[test]
    fn a_complete_move_has_nothing_to_warn_about() {
        assert_eq!(ringkasan_kesiapan(&satker(0, 40)), None);
        assert_eq!(ringkasan_kesiapan(&massal("wilayah")), None);
        assert_eq!(ringkasan_kesiapan(&massal("pusat")), None);
    }

    #[test]
    fn one_satker_names_only_its_own_unfilled_employees() {
        let teks = ringkasan_kesiapan(&satker(3, 40)).unwrap();
        assert_eq!(teks, "3 dari 40 pegawai satker ini belum mengisi ukuran.");
        // The counts about OTHER satker are present in the data and must not leak in.
        assert!(!teks.contains("belum mengajukan"), "{teks}");
        assert!(!teks.contains("diteruskan"), "{teks}");
    }

    #[test]
    fn one_satker_where_nobody_has_filled_says_so() {
        let teks = ringkasan_kesiapan(&satker(12, 12)).unwrap();
        assert_eq!(teks, "Belum ada pegawai satker ini yang mengisi ukuran.");
    }

    #[test]
    fn a_bulk_move_reports_the_moved_rows_first_and_then_who_is_left_behind() {
        let k = KesiapanPakaianDinas {
            fokus_satker: 5,
            fokus_belum_lengkap: 2,
            fokus_pegawai_belum: 9,
            fokus_pegawai_total: 60,
            belum_mengajukan: 3,
            // At the wilayah step "not yet forwarded" is the validator's own queue.
            belum_diteruskan: 4,
            ..massal("wilayah")
        };
        let teks = ringkasan_kesiapan(&k).unwrap();
        assert!(
            teks.starts_with("2 dari 5 satker yang dipilih belum lengkap (9 dari 60 pegawainya"),
            "{teks}"
        );
        assert!(teks.contains("3 satker lain belum mengajukan"), "{teks}");
        assert!(!teks.contains("diteruskan"), "{teks}");
    }

    #[test]
    fn a_bulk_move_of_complete_rows_still_names_who_is_left_behind() {
        let k = KesiapanPakaianDinas {
            fokus_satker: 4,
            belum_mengajukan: 2,
            ..massal("wilayah")
        };
        let teks = ringkasan_kesiapan(&k).unwrap();
        assert_eq!(teks, "2 satker lain belum mengajukan ke validator wilayah.");
    }

    #[test]
    fn the_pusat_bulk_move_also_names_satker_the_wilayah_has_not_forwarded() {
        let k = KesiapanPakaianDinas {
            fokus_satker: 1,
            belum_mengajukan: 3,
            belum_diteruskan: 7,
            ..massal("pusat")
        };
        let teks = ringkasan_kesiapan(&k).unwrap();
        assert!(teks.contains("3 satker lain belum mengajukan"), "{teks}");
        assert!(teks.contains("7 satker lain belum diteruskan"), "{teks}");
    }
}

#[cfg(test)]
mod hitung_pengisian_tests {
    use super::{HitungPengisian, hitung_pengisian, peta_pengisian};
    use crate::api::pakaian_dinas::RosterPegawai;

    fn hitung(roster: &[RosterPegawai]) -> HitungPengisian {
        hitung_pengisian(&peta_pengisian(roster))
    }

    fn orang(nip: &str, sudah_diisi: bool, dikeluarkan: bool) -> RosterPegawai {
        RosterPegawai {
            nip: nip.to_string(),
            nama: nip.to_string(),
            jabatan: None,
            pangkat: None,
            gol_kd: None,
            eselon: None,
            jenis_kelamin: "L".to_string(),
            jenis: None,
            foto: None,
            with_hijab: false,
            sudah_diisi,
            dikeluarkan,
            ukuran: Vec::new(),
            saran: Vec::new(),
        }
    }

    #[test]
    fn excluded_people_are_out_of_both_numbers() {
        let roster = vec![orang("1", true, false), orang("2", false, true)];
        assert_eq!(
            hitung(&roster),
            HitungPengisian {
                total: 1,
                terisi: 1
            },
            "satu-satunya yang wajib mengisi sudah mengisi: tidak ada peringatan"
        );
        assert_eq!(hitung(&roster).belum(), 0);
    }

    #[test]
    fn an_active_person_who_has_not_filled_is_still_counted() {
        let roster = vec![
            orang("1", true, false),
            orang("2", false, false),
            orang("3", false, true),
        ];
        let h = hitung(&roster);
        assert_eq!((h.total, h.terisi, h.belum()), (2, 1, 1));
    }

    #[test]
    fn an_empty_roster_owes_nothing() {
        assert_eq!(hitung(&[]).belum(), 0);
    }
}

#[cfg(test)]
mod keterangan_tests {
    use super::*;

    fn ukuran(grup: &str, nilai: &str, deskripsi: Option<&str>) -> Ukuran {
        Ukuran {
            ukuran: nilai.to_string(),
            group: grup.to_string(),
            urutan: 1,
            deskripsi: deskripsi.map(str::to_string),
        }
    }

    fn grup(kode: &str, deskripsi: Option<&str>) -> UkuranGrup {
        UkuranGrup {
            kode: kode.to_string(),
            nama: kode.to_string(),
            tipe: "PILIHAN".to_string(),
            urutan: 1,
            is_active: true,
            deskripsi: deskripsi.map(str::to_string),
        }
    }

    #[test]
    fn only_sizes_with_a_description_are_in_the_map_keyed_by_upper_case_group() {
        let m = keterangan_ukuran(&[
            ukuran("baju", "M", Some("  lingkar dada 98-102 cm ")),
            ukuran("BAJU", "L", None),
            ukuran("BAJU", "XL", Some("   ")),
        ]);
        assert_eq!(m.len(), 1);
        assert_eq!(
            m.get(&("BAJU".to_string(), "M".to_string()))
                .map(String::as_str),
            Some("lingkar dada 98-102 cm")
        );
    }

    #[test]
    fn only_groups_with_a_description_are_in_the_map() {
        let m = keterangan_grup(&[
            grup("baju", Some("Ukur bagian dada yang terlebar")),
            grup("CELANA", None),
            grup("TOPI", Some("")),
        ]);
        assert_eq!(m.len(), 1);
        assert_eq!(
            m.get("BAJU").map(String::as_str),
            Some("Ukur bagian dada yang terlebar")
        );
    }
}
