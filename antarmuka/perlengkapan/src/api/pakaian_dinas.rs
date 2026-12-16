#[allow(unused_imports)]
use super::common::*;

use serde::{Deserialize, Serialize};

// ============ PAKAIAN DINAS (Official Uniform) Models ============

/// Jenis Pakaian Dinas (Type of official uniform).
///
/// The description is `deskripsi` on both the entity and the create request.
/// Calling it `keterangan` here made it a round trip into nothing: the create
/// request's `keterangan` was an unknown key the backend dropped, and the list
/// read a `keterangan` the backend never sends, so it always rendered "-".
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct JenisPakaianDinas {
    pub id: String,
    pub nama: String,
    #[serde(default)]
    pub deskripsi: Option<String>,
    #[serde(default = "default_true")]
    pub is_active: bool,
    pub created_at: String,
    pub updated_at: String,
    /// Ada gambar untuk jenis ini bila terisi; berganti tiap gambar diganti (pemecah cache).
    #[serde(default)]
    pub gambar_versi: Option<String>,
    /// Tanda lama (V023), tak dipakai lagi: hijab kini hanya lewat kolom referensi ukuran (V030).
    #[serde(default)]
    pub ada_pilihan_hijab: bool,
}

fn default_true() -> bool {
    true
}

/// Mirrors backend `CreateJenisPakaianDinasRequest`. `is_active` is omitted on
/// purpose — the backend defaults it to true and this page has no deactivate
/// control, so sending a value would be inventing one.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CreateJenisPakaianDinasRequest {
    pub nama: String,
    pub deskripsi: Option<String>,
    /// `None` = tak disebut (selalu begitu dari layar: pilihan hijab kini lewat kolom referensi).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ada_pilihan_hijab: Option<bool>,
}

/// Spesifikasi Pakaian Dinas (Uniform specification).
///
/// `keterangan` was `deskripsi` upstream, and `foto` exists on neither the
/// entity nor the table — both were `Option`, so they read as empty forever
/// instead of failing. `gender`/`ukuran_group`/`is_active` are what the backend
/// actually carries, and `ukuran_group` is the key the reports group sizes by.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SpesifikasiPakaianDinas {
    pub id: String,
    pub jenis_pakaian_dinas_id: String,
    pub nama: String,
    pub gender: String,
    pub ukuran_group: String,
    #[serde(default)]
    pub deskripsi: Option<String>,
    #[serde(default = "default_true")]
    pub is_active: bool,
    #[serde(default)]
    pub jenis_pakaian_nama: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    /// Ada gambar untuk spesifikasi ini bila terisi (lihat `JenisPakaianDinas::gambar_versi`).
    #[serde(default)]
    pub gambar_versi: Option<String>,
}

/// Master Ukuran (Size master data).
///
/// Mirrors `layanan/perlengkapan/src/pakaian_dinas/models/entities.rs::Ukuran`,
/// which is a straight projection of `perlengkapan.ms_ukuran` — a three-column
/// table keyed on `(ukuran, "group")` with no surrogate id and no timestamps.
/// This DTO previously declared `id`/`size`/`created_at`/`updated_at`, none of
/// which the backend ever emits, so `resp.json()` failed on EVERY response and
/// the whole ukuran page fell into `ErrorState` (#117).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Ukuran {
    /// The size label itself ("M", "42", …) — also half of the primary key.
    pub ukuran: String,
    /// BAJU | CELANA | SEPATU.
    pub group: String,
    pub urutan: i32,
    /// Arti ukuran ini ("lingkar dada 98-102 cm"), ditulis admin atau validator pusat.
    #[serde(default)]
    pub deskripsi: Option<String>,
}

/// Pengajuan Pakaian Dinas (Uniform request/application) — mirrors backend
/// `pakaian_dinas::models::entities::PengajuanPakaianDinas`.
///
/// It did not. Five of the ten fields named here never existed on the wire:
/// `tgl_open`/`tgl_close` are `tgl_mulai`/`tgl_selesai`, `keterangan` is
/// `deskripsi`, `status` is `aktivitas_label`, and `is_open` was a method the
/// backend computed but did not serialise. `is_open` and `status` were not
/// `Option`, so serde rejected every response outright — which is why the
/// campaign list and the report page's period dropdown both rendered their
/// error arm no matter what the backend returned (a 200, in every case).
///
/// The joined/computed fields carry `#[serde(default)]`: they come from
/// subqueries that not every endpoint selects, and a missing one must leave the
/// field empty rather than sink the whole list again.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct PengajuanPakaianDinas {
    pub id: String,
    pub nama: String,
    pub tahun: i32,
    #[serde(default)]
    pub deskripsi: Option<String>,
    #[serde(default)]
    pub tgl_mulai: Option<String>,
    #[serde(default)]
    pub tgl_selesai: Option<String>,
    pub is_reguler: bool,
    pub pilihan_satker: String,
    #[serde(default)]
    pub dengan_unit_kerja: bool,
    #[serde(default)]
    pub jenis_pakaian_dinas_id: Option<String>,
    pub aktivitas_id: i32,
    pub created_at: String,
    pub updated_at: String,
    #[serde(default)]
    pub jenis_pakaian_nama: Option<String>,
    #[serde(default)]
    pub aktivitas_label: Option<String>,
    #[serde(default)]
    pub total_satker: Option<i64>,
    #[serde(default)]
    pub satker_selesai: Option<i64>,
    /// Satker yang sudah mengajukan ukurannya dan pengajuannya masih berlaku — yang dihitung
    /// laporan. `satker_selesai` adalah bagian dari mereka yang sudah disetujui pusat.
    #[serde(default)]
    pub satker_diajukan: Option<i64>,
    /// How far the campaign has got inside what the caller may see (stages, employees filled).
    #[serde(default)]
    pub progres: Option<crate::features::pakaian_dinas::api::ProgresRingkasan>,
    /// When the campaign's employee roster was frozen (V018, RFC3339). `None`
    /// for a campaign created before the freeze. Shown to every role as
    /// "data pegawai per <tanggal>".
    #[serde(default)]
    pub roster_snapshot_at: Option<String>,
    /// Angkatan (NIP digit 9-14, `YYYYMM`) yang wajib mengisi; kosong = semua pegawai.
    #[serde(default)]
    pub angkatan: Vec<String>,
    /// Kejaksaan Tinggi yang dipilih sebagai cakupan (kode satker); kosong = bukan cakupan per wilayah.
    #[serde(default)]
    pub wilayah_ids: Vec<String>,
    /// Kejaksaan Agung dan unit pusat dikecualikan dari kampanye.
    #[serde(default)]
    pub kecualikan_pusat: bool,
    /// Derived on the backend from `is_reguler` + `tgl_selesai`; see the entity.
    pub is_open: bool,
    /// `belum_dibuka` / `terbuka` / `ditutup`, from the backend (WIB). Empty from an
    /// older backend, which the badge treats as "use `is_open`".
    #[serde(default)]
    pub periode: String,
}

/// Create request — mirrors backend `pakaian_dinas::models::CreatePengajuanRequest`
/// exactly (#19). Dates are `YYYY-MM-DD` strings (serde → NaiveDate); IDs are
/// UUID strings (serde → Uuid). `pilihan_satker` ∈ {all, sebagian, wilayah};
/// `wilayah_id` wajib saat `wilayah`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CreatePengajuanPakaianDinasRequest {
    pub nama: String,
    #[serde(default)]
    pub deskripsi: Option<String>,
    #[serde(default)]
    pub tgl_mulai: Option<String>,
    #[serde(default)]
    pub tgl_selesai: Option<String>,
    pub is_reguler: bool,
    #[serde(default)]
    pub tahun: Option<i32>,
    pub pilihan_satker: String,
    #[serde(default)]
    pub dengan_unit_kerja: bool,
    #[serde(default)]
    pub jenis_pakaian_dinas_id: Option<String>,
    pub spesifikasi_ids: Vec<String>,
    #[serde(default)]
    pub satker_ids: Option<Vec<String>>,
    #[serde(default)]
    pub wilayah_id: Option<String>,
    /// Hanya pegawai berangkatan ini (NIP digit 9-14, `YYYYMM`) yang wajib mengisi. Kosong = semua.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub angkatan: Vec<String>,
    /// Satu atau lebih Kejaksaan Tinggi (kode satker) bila `pilihan_satker = "wilayah"`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub wilayah_ids: Vec<String>,
    /// Kecualikan Kejaksaan Agung dan unit pusat (satker di luar semua Kejaksaan Tinggi).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub kecualikan_pusat: bool,
}

/// Pengajuan Satker (Work unit submission). Mirrors the backend DTO
/// `pakaian_dinas::models::PengajuanSatker` exactly — `aktivitas_id` is the
/// numeric workflow status code (see [`aktivitas_label`]).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct PengajuanSatker {
    pub id: String,
    pub pengajuan_id: String,
    pub satker_id: String,
    #[serde(default)]
    pub satker_pusat_id: Option<String>,
    // `id_kejati`/`id_kejari`/`id_cabjari` are columns on the table that the
    // entity does not project, so they were `None` in every response ever sent.
    // Nothing here read them.
    pub aktivitas_id: i32,
    #[serde(default)]
    pub created_by: Option<String>,
    #[serde(default)]
    pub updated_by: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    #[serde(default)]
    pub satker_nama: Option<String>,
    #[serde(default)]
    pub satker_kode: Option<String>,
    /// Kejaksaan Tinggi penaung; kosong untuk satker di luar semua Kejati (Kejagung dan unit pusat).
    #[serde(default)]
    pub wilayah_code: Option<String>,
    #[serde(default)]
    pub wilayah_nama: Option<String>,
    #[serde(default)]
    pub aktivitas_label: Option<String>,
    #[serde(default)]
    pub total_pegawai: Option<i64>,
    /// Employees the roster expects a size from (excluded people not counted).
    #[serde(default)]
    pub pegawai_roster: Option<i64>,
    /// Of those, how many have given a size.
    #[serde(default)]
    pub pegawai_terisi: Option<i64>,
}

/// One per-satker workflow activity row. Mirrors the backend
/// `PengajuanSatkerAktivitas`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct PengajuanSatkerAktivitas {
    pub id: String,
    pub pengajuan_satker_id: String,
    pub aktivitas_id: i32,
    #[serde(default)]
    pub komentar: Option<String>,
    #[serde(default)]
    pub nip: Option<String>,
    #[serde(default)]
    pub nama: Option<String>,
    #[serde(default)]
    pub pangkat: Option<String>,
    #[serde(default)]
    pub jabatan: Option<String>,
    #[serde(default)]
    pub role: Option<String>,
    pub created_at: String,
}

/// Human label for a workflow status code (mirrors backend
/// `AktivitasStatus::label`).
pub fn aktivitas_label(code: i32) -> &'static str {
    match code {
        1000 => "Penyiapan / Input",
        1001 | 1012 => "Diajukan ke Validator Wilayah",
        1003 => "Revisi Pelaksana",
        1004 | 1010 => "Diajukan ke Pusat",
        1007 => "Revisi Wilayah",
        1008 => "Selesai",
        _ => "Dalam Proses",
    }
}

/// True for terminal-rejection / revision states (rendered red in the timeline).
pub fn aktivitas_is_revisi(code: i32) -> bool {
    matches!(code, 1003 | 1007)
}

/// Workflow action request — body for `POST /pakaian-dinas/validator-action`.
/// Field names match the backend `ValidatorActionRequest` (`aksi`/`komentar`).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ValidatorActionRequest {
    pub pengajuan_satker_id: String,
    pub aksi: String,
    pub komentar: Option<String>,
    /// Gate the dialog was opened for (`satker` | `wilayah` | `pusat`). The
    /// server refuses the move if the row has since left that gate, so a
    /// "Teruskan" confirmation can never become a final approval.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tahap: Option<String>,
}

/// Report: Rekap Ukuran (Size summary)
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct LaporanRekapUkuran {
    pub pakaian_nama: String,
    pub ukuran_group: String,
    pub ukuran: String,
    pub jumlah_laki: i64,
    pub jumlah_perempuan: i64,
    pub jumlah_total: i64,
}

/// Satu ukuran pegawai pada satu kolom pakaian pengajuan.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct LaporanUkuranPegawai {
    pub pakaian_nama: String,
    pub ukuran: String,
}

/// Report: Daftar Pegawai (Employee list)
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct LaporanDaftarPegawai {
    pub nip: String,
    pub nama: String,
    pub satker_nama: String,
    pub jabatan: Option<String>,
    pub jenis_kelamin: Option<String>,
    pub gol_kd: Option<String>,
    pub jenis: Option<String>,
    pub eselon: Option<String>,
    /// Ukuran per kolom pakaian (bukan tiga grup tetap): baju dan kaos adalah kolom berbeda.
    #[serde(default)]
    pub ukuran: Vec<LaporanUkuranPegawai>,
    pub with_hijab: Option<bool>,
    /// Tahap pengajuan satker pegawai ini ("Diajukan ke Validator Wilayah", "Selesai", …): laporan
    /// memuat satker yang sudah diajukan, belum tentu yang sudah disetujui pusat.
    #[serde(default)]
    pub status_satker: String,
}

impl LaporanDaftarPegawai {
    /// Ukuran pegawai ini pada kolom `pakaian_nama`, atau `None` bila belum diisi.
    pub fn ukuran_untuk(&self, pakaian_nama: &str) -> Option<&str> {
        self.ukuran
            .iter()
            .find(|u| u.pakaian_nama == pakaian_nama)
            .map(|u| u.ukuran.as_str())
    }
}

/// Nama kolom pakaian sebuah pengajuan, urut seperti ekspor daftar: tabel berhalaman harus
/// berkolom sama di setiap halaman.
pub async fn fetch_laporan_daftar_kolom(
    pengajuan_id: String,
    jenis_pakaian_id: Option<String>,
) -> Result<Vec<String>, crate::api::AppError> {
    let mut url = format!("/pakaian-dinas/laporan/daftar-kolom?pengajuan_id={pengajuan_id}");
    if let Some(j) = jenis_pakaian_id {
        url.push_str(&format!("&jenis_pakaian_id={j}"));
    }
    let r: ApiResponse<Vec<String>> = crate::api::client::api_get(&url).await?;
    Ok(r.data)
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct LaporanQuery {
    pub pengajuan_id: Option<String>,
    pub satker_id: Option<String>,
    /// Kejati penaung (`wilayah_code`) atau `pusat`; mempersempit bersama `satker_id`.
    pub wilayah: Option<String>,
    pub jenis_pakaian_id: Option<String>,
    pub jenis_kelamin: Option<String>,
    /// `I`..`V` (tingkat) atau `non_eselon`.
    pub eselon: Option<String>,
    pub jenis: Option<String>,
}

/// Filter laporan sebagai `k=v&k=v` (tanpa `pengajuan_id`, yang dibawa tiap pemanggil dengan caranya
/// sendiri), isian kosong dilewati dan nilai di-encode. SATU tempat untuk ketiga permintaan laporan
/// (rekap, daftar, cetak): masing-masing dulu menyalin rangkaian `if let` yang sama, dan salinan
/// semacam itulah yang pernah membuat layar dan ekspor menjawab pertanyaan yang berbeda.
#[cfg(any(target_arch = "wasm32", test))]
pub fn laporan_filter_query(query: &LaporanQuery) -> String {
    let pasangan = [
        ("satker_id", &query.satker_id),
        ("wilayah", &query.wilayah),
        ("jenis_pakaian_id", &query.jenis_pakaian_id),
        ("jenis_kelamin", &query.jenis_kelamin),
        ("eselon", &query.eselon),
        ("jenis", &query.jenis),
    ];
    pasangan
        .iter()
        .filter_map(|(nama, nilai)| {
            let nilai = nilai.as_deref()?.trim();
            (!nilai.is_empty()).then(|| format!("{nama}={}", urlencoding::encode(nilai)))
        })
        .collect::<Vec<_>>()
        .join("&")
}

// ============ PAKAIAN DINAS API Functions ============

// --- Jenis Pakaian Dinas ---

#[cfg(target_arch = "wasm32")]
pub async fn fetch_jenis_pakaian_dinas(
    page: i32,
    per_page: i32,
) -> Result<PaginatedResponse<JenisPakaianDinas>, crate::api::AppError> {
    use crate::api::client::get_auth_token;
    use gloo_net::http::Request;

    let url = format!(
        "/api/v1/perlengkapan/pakaian-dinas/jenis?page={}&per_page={}",
        page, per_page
    );

    let token = get_auth_token().ok_or_else(|| {
        crate::api::AppError::network("No authentication token found".to_string())
    })?;
    let resp = Request::get(&url)
        .header("Authorization", &format!("Bearer {}", token))
        .send()
        .await?;

    if !resp.ok() {
        // The server's own words, by status — not "connection failed" for a
        // refusal that came back perfectly well.
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(crate::api::AppError::from_status(status, &body));
    }

    let result: PaginatedResponse<JenisPakaianDinas> = resp.json().await?;
    Ok(result)
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn fetch_jenis_pakaian_dinas(
    _page: i32,
    _per_page: i32,
) -> Result<PaginatedResponse<JenisPakaianDinas>, crate::api::AppError> {
    Ok(PaginatedResponse {
        success: true,
        data: vec![],
        total: 0,
        page: 1,
        per_page: 20,
        total_pages: 0,
        message: "Server-side stub".to_string(),
    })
}

/// Satu Kejaksaan Tinggi untuk dropdown "Scope satker = wilayah".
///
/// Cermin `layanan/perlengkapan/src/kebutuhan_bmn/models/responses.rs`.
/// `kode` yang dikirim balik sebagai `wilayah_id`, `nama` yang ditampilkan.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WilayahKejati {
    pub kode: String,
    pub nama: String,
}

/// Satu satker di pemilih "satuan kerja tertentu" (`GET /pakaian-dinas/satker-pilihan`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SatkerPilihan {
    /// Identitas satker (kode MySIMKARI): yang dikirim saat dipilih.
    pub kode: String,
    /// Kode satker Kemenkeu 6 digit: yang ditampilkan.
    #[serde(default)]
    pub kode_kemenkeu: Option<String>,
    pub nama: String,
    #[serde(default)]
    pub wilayah_kode: Option<String>,
    #[serde(default)]
    pub wilayah_nama: Option<String>,
    /// Kejaksaan Agung atau unit pusat (di luar semua Kejaksaan Tinggi).
    #[serde(default)]
    pub pusat: bool,
}

/// Satker untuk pemilih; `q` mencari pada nama dan kode. Dibatasi 100 baris dari server.
#[cfg(target_arch = "wasm32")]
pub async fn fetch_satker_pilihan(q: String) -> Result<Vec<SatkerPilihan>, crate::api::AppError> {
    use crate::api::client::auth_get_json;
    let mut url = "/api/v1/perlengkapan/pakaian-dinas/satker-pilihan?limit=100".to_string();
    let q = q.trim();
    if !q.is_empty() {
        url.push_str(&format!(
            "&q={}",
            String::from(js_sys::encode_uri_component(q))
        ));
    }
    let resp: ApiResponse<Vec<SatkerPilihan>> = auth_get_json(&url).await?;
    Ok(resp.data)
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn fetch_satker_pilihan(_q: String) -> Result<Vec<SatkerPilihan>, crate::api::AppError> {
    Ok(vec![])
}

/// `GET /pakaian-dinas/wilayah-pilihan` — wilayah hukum untuk form kampanye: setiap Kejaksaan Tinggi
/// (sumber `integrasi.v_satker_wilayah`) dan "KEJAKSAAN AGUNG" (kode `pusat`), yaitu satker yang tak berada
/// di bawah Kejaksaan Tinggi mana pun.
#[cfg(target_arch = "wasm32")]
pub async fn fetch_wilayah_kejati() -> Result<Vec<WilayahKejati>, crate::api::AppError> {
    use crate::api::client::auth_get_json;
    let resp: ApiResponse<Vec<WilayahKejati>> =
        auth_get_json("/api/v1/perlengkapan/pakaian-dinas/wilayah-pilihan").await?;
    Ok(resp.data)
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn fetch_wilayah_kejati() -> Result<Vec<WilayahKejati>, crate::api::AppError> {
    Ok(vec![])
}

#[cfg(target_arch = "wasm32")]
pub async fn create_jenis_pakaian_dinas(
    request: CreateJenisPakaianDinasRequest,
) -> Result<ApiResponse<JenisPakaianDinas>, crate::api::AppError> {
    use crate::api::client::get_auth_token;
    use gloo_net::http::Request;

    let url = "/api/v1/perlengkapan/pakaian-dinas/jenis";
    let token = get_auth_token().ok_or_else(|| {
        crate::api::AppError::network("No authentication token found".to_string())
    })?;

    let resp = Request::post(url)
        .header("Authorization", &format!("Bearer {}", token))
        .json(&request)?
        .send()
        .await?;

    if !resp.ok() {
        // The server's own words, by status — not "connection failed" for a
        // refusal that came back perfectly well.
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(crate::api::AppError::from_status(status, &body));
    }

    let result: ApiResponse<JenisPakaianDinas> = resp.json().await?;
    Ok(result)
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn create_jenis_pakaian_dinas(
    _request: CreateJenisPakaianDinasRequest,
) -> Result<ApiResponse<JenisPakaianDinas>, crate::api::AppError> {
    Err(crate::api::AppError::Unknown(
        "Server-side stub".to_string(),
    ))
}

#[cfg(target_arch = "wasm32")]
pub async fn delete_jenis_pakaian_dinas(
    id: String,
) -> Result<ApiResponse<()>, crate::api::AppError> {
    use crate::api::client::get_auth_token;
    use gloo_net::http::Request;

    let url = format!("/api/v1/perlengkapan/pakaian-dinas/jenis/{}", id);
    let token = get_auth_token().ok_or_else(|| {
        crate::api::AppError::network("No authentication token found".to_string())
    })?;

    let resp = Request::delete(&url)
        .header("Authorization", &format!("Bearer {}", token))
        .send()
        .await?;

    if !resp.ok() {
        // The server's own words, by status — not "connection failed" for a
        // refusal that came back perfectly well.
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(crate::api::AppError::from_status(status, &body));
    }

    let result: ApiResponse<()> = resp.json().await?;
    Ok(result)
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn delete_jenis_pakaian_dinas(
    _id: String,
) -> Result<ApiResponse<()>, crate::api::AppError> {
    Err(crate::api::AppError::Unknown(
        "Server-side stub".to_string(),
    ))
}

// --- Spesifikasi ---

/// Request DTO for creating a spesifikasi.
///
/// Mirrors `layanan/perlengkapan/.../requests.rs::CreateSpesifikasiRequest`.
/// `gender` is `L`, `P`, or `SEMUA`; `ukuran_group` is `BAJU`, `CELANA`, or
/// `SEPATU` — the server rejects anything else, so the form offers exactly
/// those and nothing is typed by hand.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateSpesifikasiRequest {
    pub jenis_pakaian_dinas_id: String,
    pub nama: String,
    pub gender: String,
    pub ukuran_group: String,
    pub deskripsi: Option<String>,
    pub is_active: bool,
}

/// Subspesifikasi — a gendered variant under one spesifikasi
/// ("Lengan Pendek - L", "Celana Wanita").
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SubSpesifikasiPakaianDinas {
    pub id: String,
    pub spesifikasi_id: String,
    pub nama: String,
    pub gender: String,
    #[serde(default = "default_true")]
    pub is_active: bool,
    #[serde(default)]
    pub spesifikasi_nama: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

/// Request DTO for creating a subspesifikasi.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateSubSpesifikasiRequest {
    pub spesifikasi_id: String,
    pub nama: String,
    pub gender: String,
    pub is_active: bool,
}

#[cfg(target_arch = "wasm32")]
pub async fn fetch_spesifikasi_pakaian(
    page: i32,
    per_page: i32,
    jenis_id: Option<String>,
) -> Result<PaginatedResponse<SpesifikasiPakaianDinas>, crate::api::AppError> {
    use crate::api::client::get_auth_token;
    use gloo_net::http::Request;

    let mut url = format!(
        "/api/v1/perlengkapan/pakaian-dinas/spesifikasi?page={}&per_page={}",
        page, per_page
    );
    if let Some(jid) = jenis_id {
        url.push_str(&format!("&jenis_pakaian_dinas_id={}", jid));
    }

    let token = get_auth_token().ok_or_else(|| {
        crate::api::AppError::network("No authentication token found".to_string())
    })?;
    let resp = Request::get(&url)
        .header("Authorization", &format!("Bearer {}", token))
        .send()
        .await?;

    if !resp.ok() {
        // The server's own words, by status — not "connection failed" for a
        // refusal that came back perfectly well.
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(crate::api::AppError::from_status(status, &body));
    }

    let result: PaginatedResponse<SpesifikasiPakaianDinas> = resp.json().await?;
    Ok(result)
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn fetch_spesifikasi_pakaian(
    _page: i32,
    _per_page: i32,
    _jenis_id: Option<String>,
) -> Result<PaginatedResponse<SpesifikasiPakaianDinas>, crate::api::AppError> {
    Ok(PaginatedResponse {
        success: true,
        data: vec![],
        total: 0,
        page: 1,
        per_page: 20,
        total_pages: 0,
        message: "Server-side stub".to_string(),
    })
}

// --- Sub-Spesifikasi ---

// --- Master Ukuran ---

#[cfg(target_arch = "wasm32")]
pub async fn fetch_master_ukuran(
    group: Option<String>,
) -> Result<ApiResponse<Vec<Ukuran>>, crate::api::AppError> {
    use crate::api::client::get_auth_token;
    use gloo_net::http::Request;

    let mut url = "/api/v1/perlengkapan/pakaian-dinas/ukuran".to_string();
    if let Some(g) = group {
        url.push_str(&format!("?group={}", g));
    }

    let token = get_auth_token().ok_or_else(|| {
        crate::api::AppError::network("No authentication token found".to_string())
    })?;
    let resp = Request::get(&url)
        .header("Authorization", &format!("Bearer {}", token))
        .send()
        .await?;

    if !resp.ok() {
        // The server's own words, by status — not "connection failed" for a
        // refusal that came back perfectly well.
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(crate::api::AppError::from_status(status, &body));
    }

    let result: ApiResponse<Vec<Ukuran>> = resp.json().await?;
    Ok(result)
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn fetch_master_ukuran(
    _group: Option<String>,
) -> Result<ApiResponse<Vec<Ukuran>>, crate::api::AppError> {
    Ok(ApiResponse {
        success: true,
        data: vec![],
        message: "Server-side stub".to_string(),
    })
}

// --- Pengajuan Pakaian Dinas ---

#[cfg(target_arch = "wasm32")]
pub async fn fetch_pengajuan_pakaian_dinas(
    page: i32,
    per_page: i32,
    tahun: Option<i32>,
) -> Result<PaginatedResponse<PengajuanPakaianDinas>, crate::api::AppError> {
    use crate::api::client::get_auth_token;
    use gloo_net::http::Request;

    let mut url = format!(
        "/api/v1/perlengkapan/pakaian-dinas/pengajuan?page={}&per_page={}",
        page, per_page
    );
    if let Some(t) = tahun {
        url.push_str(&format!("&tahun={}", t));
    }

    let token = get_auth_token().ok_or_else(|| {
        crate::api::AppError::network("No authentication token found".to_string())
    })?;
    let resp = Request::get(&url)
        .header("Authorization", &format!("Bearer {}", token))
        .send()
        .await?;

    if !resp.ok() {
        // The server's own words, by status — not "connection failed" for a
        // refusal that came back perfectly well.
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(crate::api::AppError::from_status(status, &body));
    }

    let result: PaginatedResponse<PengajuanPakaianDinas> = resp.json().await?;
    Ok(result)
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn fetch_pengajuan_pakaian_dinas(
    _page: i32,
    _per_page: i32,
    _tahun: Option<i32>,
) -> Result<PaginatedResponse<PengajuanPakaianDinas>, crate::api::AppError> {
    Ok(PaginatedResponse {
        success: true,
        data: vec![],
        total: 0,
        page: 1,
        per_page: 20,
        total_pages: 0,
        message: "Server-side stub".to_string(),
    })
}

#[cfg(target_arch = "wasm32")]
pub async fn create_pengajuan_pakaian_dinas(
    request: CreatePengajuanPakaianDinasRequest,
) -> Result<ApiResponse<PengajuanPakaianDinas>, crate::api::AppError> {
    use crate::api::client::get_auth_token;
    use gloo_net::http::Request;

    let url = "/api/v1/perlengkapan/pakaian-dinas/pengajuan";
    let token = get_auth_token().ok_or_else(|| {
        crate::api::AppError::network("No authentication token found".to_string())
    })?;

    let resp = Request::post(url)
        .header("Authorization", &format!("Bearer {}", token))
        .json(&request)?
        .send()
        .await?;

    if !resp.ok() {
        // The server's own words, by status — not "connection failed" for a
        // refusal that came back perfectly well.
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(crate::api::AppError::from_status(status, &body));
    }

    let result: ApiResponse<PengajuanPakaianDinas> = resp.json().await?;
    Ok(result)
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn create_pengajuan_pakaian_dinas(
    _request: CreatePengajuanPakaianDinasRequest,
) -> Result<ApiResponse<PengajuanPakaianDinas>, crate::api::AppError> {
    Err(crate::api::AppError::Unknown(
        "Server-side stub".to_string(),
    ))
}

/// Edit request — mirrors backend `UpdatePengajuanRequest`. Every field is
/// optional and an absent one stays as it is; mainly how a closed campaign is
/// extended, since the dates are enforced.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct UpdatePengajuanPakaianDinasRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nama: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deskripsi: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tgl_mulai: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tgl_selesai: Option<String>,
}

#[cfg(target_arch = "wasm32")]
pub async fn update_pengajuan_pakaian_dinas(
    id: String,
    request: UpdatePengajuanPakaianDinasRequest,
) -> Result<ApiResponse<PengajuanPakaianDinas>, crate::api::AppError> {
    use crate::api::client::get_auth_token;
    use gloo_net::http::Request;

    let url = format!("/api/v1/perlengkapan/pakaian-dinas/pengajuan/{}", id);
    let token = get_auth_token().ok_or_else(|| {
        crate::api::AppError::network("No authentication token found".to_string())
    })?;

    let resp = Request::put(&url)
        .header("Authorization", &format!("Bearer {}", token))
        .json(&request)?
        .send()
        .await?;

    if !resp.ok() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(crate::api::AppError::from_status(status, &body));
    }

    let result: ApiResponse<PengajuanPakaianDinas> = resp.json().await?;
    Ok(result)
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn update_pengajuan_pakaian_dinas(
    _id: String,
    _request: UpdatePengajuanPakaianDinasRequest,
) -> Result<ApiResponse<PengajuanPakaianDinas>, crate::api::AppError> {
    Err(crate::api::AppError::Unknown(
        "Server-side stub".to_string(),
    ))
}

#[cfg(target_arch = "wasm32")]
pub async fn delete_pengajuan_pakaian_dinas(
    id: String,
) -> Result<ApiResponse<()>, crate::api::AppError> {
    use crate::api::client::get_auth_token;
    use gloo_net::http::Request;

    let url = format!("/api/v1/perlengkapan/pakaian-dinas/pengajuan/{}", id);
    let token = get_auth_token().ok_or_else(|| {
        crate::api::AppError::network("No authentication token found".to_string())
    })?;

    let resp = Request::delete(&url)
        .header("Authorization", &format!("Bearer {}", token))
        .send()
        .await?;

    if !resp.ok() {
        // The server's own words, by status — not "connection failed" for a
        // refusal that came back perfectly well.
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(crate::api::AppError::from_status(status, &body));
    }

    let result: ApiResponse<()> = resp.json().await?;
    Ok(result)
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn delete_pengajuan_pakaian_dinas(
    _id: String,
) -> Result<ApiResponse<()>, crate::api::AppError> {
    Err(crate::api::AppError::Unknown(
        "Server-side stub".to_string(),
    ))
}

// --- Pengajuan Satker ---

/// One page of a pengajuan's satker, no narrowing. Callers that want the whole list in
/// one go (the laporan's satker dropdown) use this; the validator screen pages and filters
/// through [`fetch_pengajuan_satker_terfilter`].
pub async fn fetch_pengajuan_satker(
    pengajuan_id: String,
    page: i32,
    per_page: i32,
) -> Result<PaginatedResponse<PengajuanSatker>, crate::api::AppError> {
    fetch_pengajuan_satker_terfilter(pengajuan_id, page, per_page, String::new(), String::new())
        .await
}

/// The query string of [`fetch_pengajuan_satker_terfilter`], blank filters omitted. Pure, so
/// what reaches the server is checked without a browser. Only the browser build calls it; the
/// host build keeps it for the tests below instead of carrying a dead function.
#[cfg(any(target_arch = "wasm32", test))]
pub fn satker_list_query(page: i32, per_page: i32, q: &str, status: &str) -> String {
    let mut qs = format!("page={page}&per_page={per_page}");
    let q = q.trim();
    if !q.is_empty() {
        qs.push_str("&q=");
        qs.push_str(&urlencoding::encode(q));
    }
    let status = status.trim();
    if !status.is_empty() {
        qs.push_str("&status=");
        qs.push_str(&urlencoding::encode(status));
    }
    qs
}

/// `GET /pakaian-dinas/pengajuan/{id}/satker` with paging, a name/code search and a comma
/// list of workflow statuses.
#[cfg(target_arch = "wasm32")]
pub async fn fetch_pengajuan_satker_terfilter(
    pengajuan_id: String,
    page: i32,
    per_page: i32,
    q: String,
    status: String,
) -> Result<PaginatedResponse<PengajuanSatker>, crate::api::AppError> {
    use crate::api::client::get_auth_token;
    use gloo_net::http::Request;

    let url = format!(
        "/api/v1/perlengkapan/pakaian-dinas/pengajuan/{}/satker?{}",
        pengajuan_id,
        satker_list_query(page, per_page, &q, &status)
    );

    let token = get_auth_token().ok_or_else(|| {
        crate::api::AppError::network("No authentication token found".to_string())
    })?;
    let resp = Request::get(&url)
        .header("Authorization", &format!("Bearer {}", token))
        .send()
        .await?;

    if !resp.ok() {
        // The server's own words, by status — not "connection failed" for a
        // refusal that came back perfectly well.
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(crate::api::AppError::from_status(status, &body));
    }

    let result: PaginatedResponse<PengajuanSatker> = resp.json().await?;
    Ok(result)
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn fetch_pengajuan_satker_terfilter(
    _pengajuan_id: String,
    _page: i32,
    _per_page: i32,
    _q: String,
    _status: String,
) -> Result<PaginatedResponse<PengajuanSatker>, crate::api::AppError> {
    Ok(PaginatedResponse {
        success: true,
        data: vec![],
        total: 0,
        page: 1,
        per_page: 20,
        total_pages: 0,
        message: "Server-side stub".to_string(),
    })
}

/// `GET /pakaian-dinas/satker/{id}/aktivitas` — per-satker workflow history (#40).
#[cfg(target_arch = "wasm32")]
pub async fn fetch_pakaian_satker_aktivitas(
    satker_id: String,
) -> Result<Vec<PengajuanSatkerAktivitas>, crate::api::AppError> {
    use crate::api::client::get_auth_token;
    use gloo_net::http::Request;

    let url = format!(
        "/api/v1/perlengkapan/pakaian-dinas/satker/{}/aktivitas",
        satker_id
    );
    let token = get_auth_token().ok_or_else(|| {
        crate::api::AppError::network("No authentication token found".to_string())
    })?;
    let resp = Request::get(&url)
        .header("Authorization", &format!("Bearer {}", token))
        .send()
        .await?;

    if !resp.ok() {
        // The server's own words, by status — not "connection failed" for a
        // refusal that came back perfectly well.
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(crate::api::AppError::from_status(status, &body));
    }

    let result: ApiResponse<Vec<PengajuanSatkerAktivitas>> = resp.json().await?;
    Ok(result.data)
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn fetch_pakaian_satker_aktivitas(
    _satker_id: String,
) -> Result<Vec<PengajuanSatkerAktivitas>, crate::api::AppError> {
    Ok(vec![])
}

#[cfg(target_arch = "wasm32")]
pub async fn process_validator_action(
    request: ValidatorActionRequest,
) -> Result<ApiResponse<PengajuanSatker>, crate::api::AppError> {
    use crate::api::client::get_auth_token;
    use gloo_net::http::Request;

    let url = "/api/v1/perlengkapan/pakaian-dinas/validator-action";
    let token = get_auth_token().ok_or_else(|| {
        crate::api::AppError::network("No authentication token found".to_string())
    })?;

    let resp = Request::post(url)
        .header("Authorization", &format!("Bearer {}", token))
        .json(&request)?
        .send()
        .await?;

    if !resp.ok() {
        // The server's own words, by status — not "connection failed" for a
        // refusal that came back perfectly well.
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(crate::api::AppError::from_status(status, &body));
    }

    let result: ApiResponse<PengajuanSatker> = resp.json().await?;
    Ok(result)
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn process_validator_action(
    _request: ValidatorActionRequest,
) -> Result<ApiResponse<PengajuanSatker>, crate::api::AppError> {
    Err(crate::api::AppError::Unknown(
        "Server-side stub".to_string(),
    ))
}

/// Approve several satker at once — mirrors backend `BulkValidatorActionRequest`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BulkValidatorActionRequest {
    pub pengajuan_satker_ids: Vec<String>,
    pub aksi: String,
    #[serde(default)]
    pub komentar: Option<String>,
    /// Required by the server: the gate every selected row must still be at.
    /// Rows that moved on come back as failures instead of being re-read as
    /// the next role's move.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tahap: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct BulkActionBerhasil {
    pub pengajuan_satker_id: String,
    pub satker_id: String,
    pub aktivitas_id: i32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct BulkActionGagal {
    pub pengajuan_satker_id: String,
    pub alasan: String,
}

/// What came of a bulk approval. A partial result is a normal answer: some rows
/// may be at the wrong stage, and each says why.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct BulkActionResult {
    pub berhasil: Vec<BulkActionBerhasil>,
    pub gagal: Vec<BulkActionGagal>,
}

#[cfg(target_arch = "wasm32")]
pub async fn process_validator_action_bulk(
    request: BulkValidatorActionRequest,
) -> Result<ApiResponse<BulkActionResult>, crate::api::AppError> {
    use crate::api::client::get_auth_token;
    use gloo_net::http::Request;

    let url = "/api/v1/perlengkapan/pakaian-dinas/validator-action/bulk";
    let token = get_auth_token().ok_or_else(|| {
        crate::api::AppError::network("No authentication token found".to_string())
    })?;

    let resp = Request::post(url)
        .header("Authorization", &format!("Bearer {}", token))
        .json(&request)?
        .send()
        .await?;

    if !resp.ok() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(crate::api::AppError::from_status(status, &body));
    }

    let result: ApiResponse<BulkActionResult> = resp.json().await?;
    Ok(result)
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn process_validator_action_bulk(
    _request: BulkValidatorActionRequest,
) -> Result<ApiResponse<BulkActionResult>, crate::api::AppError> {
    Err(crate::api::AppError::Unknown(
        "Server-side stub".to_string(),
    ))
}

// --- Pegawai by Satker (from MySIMKARI) ---

// --- Laporan (Reports) ---

#[cfg(target_arch = "wasm32")]
pub async fn fetch_laporan_rekap_ukuran(
    query: LaporanQuery,
) -> Result<ApiResponse<Vec<LaporanRekapUkuran>>, crate::api::AppError> {
    use crate::api::client::get_auth_token;
    use gloo_net::http::Request;

    let mut url = "/api/v1/perlengkapan/pakaian-dinas/laporan/rekap-ukuran".to_string();
    let mut params = vec![];
    if let Some(ref pid) = query.pengajuan_id {
        params.push(format!("pengajuan_id={}", pid));
    }
    let filter = laporan_filter_query(&query);
    if !filter.is_empty() {
        params.push(filter);
    }
    if !params.is_empty() {
        url.push_str(&format!("?{}", params.join("&")));
    }

    let token = get_auth_token().ok_or_else(|| {
        crate::api::AppError::network("No authentication token found".to_string())
    })?;
    let resp = Request::get(&url)
        .header("Authorization", &format!("Bearer {}", token))
        .send()
        .await?;

    if !resp.ok() {
        // The server's own words, by status — not "connection failed" for a
        // refusal that came back perfectly well.
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(crate::api::AppError::from_status(status, &body));
    }

    let result: ApiResponse<Vec<LaporanRekapUkuran>> = resp.json().await?;
    Ok(result)
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn fetch_laporan_rekap_ukuran(
    _query: LaporanQuery,
) -> Result<ApiResponse<Vec<LaporanRekapUkuran>>, crate::api::AppError> {
    Ok(ApiResponse {
        success: true,
        data: vec![],
        message: "Server-side stub".to_string(),
    })
}

#[cfg(target_arch = "wasm32")]
pub async fn fetch_laporan_daftar_pegawai(
    query: LaporanQuery,
    page: i32,
    per_page: i32,
) -> Result<PaginatedResponse<LaporanDaftarPegawai>, crate::api::AppError> {
    use crate::api::client::get_auth_token;
    use gloo_net::http::Request;

    let mut url = format!(
        "/api/v1/perlengkapan/pakaian-dinas/laporan/daftar-pegawai?page={}&per_page={}",
        page, per_page
    );
    if let Some(ref pid) = query.pengajuan_id {
        url.push_str(&format!("&pengajuan_id={}", pid));
    }
    let filter = laporan_filter_query(&query);
    if !filter.is_empty() {
        url.push('&');
        url.push_str(&filter);
    }

    let token = get_auth_token().ok_or_else(|| {
        crate::api::AppError::network("No authentication token found".to_string())
    })?;
    let resp = Request::get(&url)
        .header("Authorization", &format!("Bearer {}", token))
        .send()
        .await?;

    if !resp.ok() {
        // The server's own words, by status — not "connection failed" for a
        // refusal that came back perfectly well.
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(crate::api::AppError::from_status(status, &body));
    }

    let result: PaginatedResponse<LaporanDaftarPegawai> = resp.json().await?;
    Ok(result)
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn fetch_laporan_daftar_pegawai(
    _query: LaporanQuery,
    _page: i32,
    _per_page: i32,
) -> Result<PaginatedResponse<LaporanDaftarPegawai>, crate::api::AppError> {
    Ok(PaginatedResponse {
        success: true,
        data: vec![],
        total: 0,
        page: 1,
        per_page: 20,
        total_pages: 0,
        message: "Server-side stub".to_string(),
    })
}

/// Fetch a laporan export as bytes.
///
/// `/laporan/cetak` is `Claims`-guarded like every other endpoint, so it needs
/// an `Authorization` header — a `window.open` navigation carries none and can
/// only ever 401. `laporan_kebutuhan_bmn.rs` already spells this out for its
/// own export ("endpoint needs the JWT, so a plain `<a href>` cannot be used");
/// this is the same shape for pakaian dinas.
///
/// `jenis_laporan` = "rekap" | "daftar", `jenis_file` = "excel" | "pdf" — the
/// backend 400s on anything else. `pengajuan_id` is required, not optional.
#[cfg(target_arch = "wasm32")]
pub async fn export_laporan_pakaian_dinas(
    jenis_laporan: &str,
    jenis_file: &str,
    pengajuan_id: &str,
    query: &LaporanQuery,
) -> Result<Vec<u8>, crate::api::AppError> {
    use crate::api::client::auth_get_binary;

    let mut url = format!(
        "/api/v1/perlengkapan/pakaian-dinas/laporan/cetak?jenis_laporan={}&jenis_file={}&pengajuan_id={}",
        jenis_laporan, jenis_file, pengajuan_id
    );
    // Every filter, from the SAME function the on-screen queries use, or the export silently widens:
    // the table would be narrowed to one clothing type (or one wilayah) while the spreadsheet beside
    // it covers all of them.
    let filter = laporan_filter_query(query);
    if !filter.is_empty() {
        url.push('&');
        url.push_str(&filter);
    }
    auth_get_binary(&url).await
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn export_laporan_pakaian_dinas(
    _jenis_laporan: &str,
    _jenis_file: &str,
    _pengajuan_id: &str,
    _query: &LaporanQuery,
) -> Result<Vec<u8>, crate::api::AppError> {
    Err(crate::api::AppError::Unknown(
        "Server-side stub".to_string(),
    ))
}

#[cfg(target_arch = "wasm32")]
pub async fn create_spesifikasi_pakaian(
    request: CreateSpesifikasiRequest,
) -> Result<ApiResponse<SpesifikasiPakaianDinas>, crate::api::AppError> {
    use crate::api::client::get_auth_token;
    use gloo_net::http::Request;

    let token = get_auth_token().ok_or_else(|| {
        crate::api::AppError::network("No authentication token found".to_string())
    })?;
    let resp = Request::post("/api/v1/perlengkapan/pakaian-dinas/spesifikasi")
        .header("Authorization", &format!("Bearer {}", token))
        .json(&request)?
        .send()
        .await?;

    if !resp.ok() {
        // The server's own words, by status — not "connection failed" for a
        // refusal that came back perfectly well.
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(crate::api::AppError::from_status(status, &body));
    }

    let result: ApiResponse<SpesifikasiPakaianDinas> = resp.json().await?;
    Ok(result)
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn create_spesifikasi_pakaian(
    _request: CreateSpesifikasiRequest,
) -> Result<ApiResponse<SpesifikasiPakaianDinas>, crate::api::AppError> {
    Err(crate::api::AppError::Unknown(
        "Server-side stub".to_string(),
    ))
}

#[cfg(target_arch = "wasm32")]
pub async fn delete_spesifikasi_pakaian(
    id: String,
) -> Result<ApiResponse<()>, crate::api::AppError> {
    use crate::api::client::get_auth_token;
    use gloo_net::http::Request;

    let token = get_auth_token().ok_or_else(|| {
        crate::api::AppError::network("No authentication token found".to_string())
    })?;
    let resp = Request::delete(&format!(
        "/api/v1/perlengkapan/pakaian-dinas/spesifikasi/{}",
        id
    ))
    .header("Authorization", &format!("Bearer {}", token))
    .send()
    .await?;

    if !resp.ok() {
        // The server's own words, by status — not "connection failed" for a
        // refusal that came back perfectly well.
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(crate::api::AppError::from_status(status, &body));
    }

    let result: ApiResponse<()> = resp.json().await?;
    Ok(result)
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn delete_spesifikasi_pakaian(
    _id: String,
) -> Result<ApiResponse<()>, crate::api::AppError> {
    Err(crate::api::AppError::Unknown(
        "Server-side stub".to_string(),
    ))
}

#[cfg(target_arch = "wasm32")]
pub async fn fetch_subspesifikasi(
    spesifikasi_id: Option<String>,
) -> Result<PaginatedResponse<SubSpesifikasiPakaianDinas>, crate::api::AppError> {
    use crate::api::client::get_auth_token;
    use gloo_net::http::Request;

    let mut url =
        "/api/v1/perlengkapan/pakaian-dinas/subspesifikasi?page=1&per_page=100".to_string();
    if let Some(sid) = spesifikasi_id {
        url.push_str(&format!("&spesifikasi_id={}", sid));
    }
    let token = get_auth_token().ok_or_else(|| {
        crate::api::AppError::network("No authentication token found".to_string())
    })?;
    let resp = Request::get(&url)
        .header("Authorization", &format!("Bearer {}", token))
        .send()
        .await?;

    if !resp.ok() {
        // The server's own words, by status — not "connection failed" for a
        // refusal that came back perfectly well.
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(crate::api::AppError::from_status(status, &body));
    }

    let result: PaginatedResponse<SubSpesifikasiPakaianDinas> = resp.json().await?;
    Ok(result)
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn fetch_subspesifikasi(
    _spesifikasi_id: Option<String>,
) -> Result<PaginatedResponse<SubSpesifikasiPakaianDinas>, crate::api::AppError> {
    Err(crate::api::AppError::Unknown(
        "Server-side stub".to_string(),
    ))
}

#[cfg(target_arch = "wasm32")]
pub async fn create_subspesifikasi(
    request: CreateSubSpesifikasiRequest,
) -> Result<ApiResponse<SubSpesifikasiPakaianDinas>, crate::api::AppError> {
    use crate::api::client::get_auth_token;
    use gloo_net::http::Request;

    let token = get_auth_token().ok_or_else(|| {
        crate::api::AppError::network("No authentication token found".to_string())
    })?;
    let resp = Request::post("/api/v1/perlengkapan/pakaian-dinas/subspesifikasi")
        .header("Authorization", &format!("Bearer {}", token))
        .json(&request)?
        .send()
        .await?;

    if !resp.ok() {
        // The server's own words, by status — not "connection failed" for a
        // refusal that came back perfectly well.
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(crate::api::AppError::from_status(status, &body));
    }

    let result: ApiResponse<SubSpesifikasiPakaianDinas> = resp.json().await?;
    Ok(result)
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn create_subspesifikasi(
    _request: CreateSubSpesifikasiRequest,
) -> Result<ApiResponse<SubSpesifikasiPakaianDinas>, crate::api::AppError> {
    Err(crate::api::AppError::Unknown(
        "Server-side stub".to_string(),
    ))
}

#[cfg(target_arch = "wasm32")]
pub async fn delete_subspesifikasi(id: String) -> Result<ApiResponse<()>, crate::api::AppError> {
    use crate::api::client::get_auth_token;
    use gloo_net::http::Request;

    let token = get_auth_token().ok_or_else(|| {
        crate::api::AppError::network("No authentication token found".to_string())
    })?;
    let resp = Request::delete(&format!(
        "/api/v1/perlengkapan/pakaian-dinas/subspesifikasi/{}",
        id
    ))
    .header("Authorization", &format!("Bearer {}", token))
    .send()
    .await?;

    if !resp.ok() {
        // The server's own words, by status — not "connection failed" for a
        // refusal that came back perfectly well.
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(crate::api::AppError::from_status(status, &body));
    }

    let result: ApiResponse<()> = resp.json().await?;
    Ok(result)
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn delete_subspesifikasi(_id: String) -> Result<ApiResponse<()>, crate::api::AppError> {
    Err(crate::api::AppError::Unknown(
        "Server-side stub".to_string(),
    ))
}

// --- Pengisian ukuran per satker ---

/// Satu kolom ukuran pada satu pengajuan. Cerminan
/// `pakaian_dinas::models::entities::PengajuanPakaianItem`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PengajuanPakaianItem {
    pub id: String,
    pub jenis_pakaian_nama: String,
    pub spesifikasi_id: String,
    pub spesifikasi_nama: String,
    pub spesifikasi_ukuran_group: String,
    #[serde(default)]
    pub subspesifikasi_id: Option<String>,
    #[serde(default)]
    pub subspesifikasi_nama: Option<String>,
    #[serde(default)]
    pub subspesifikasi_gender: Option<String>,
    /// Ada gambar untuk spesifikasi kolom ini bila terisi (lihat `GambarReferensi`).
    #[serde(default)]
    pub gambar_versi: Option<String>,
    /// Tanda lama dari referensi jenis (V023), dibekukan saat kampanye dibuat. Tak dipakai lagi oleh
    /// layar: hijab kini hanya lewat kolom referensi ukuran (V030 mematikan tandanya).
    #[serde(default)]
    pub jenis_ada_pilihan_hijab: bool,
}

impl PengajuanPakaianItem {
    /// Judul kolom: nama subspesifikasi bila ada, karena itulah yang membedakan
    /// dua baris di bawah spesifikasi yang sama.
    pub fn judul(&self) -> String {
        match &self.subspesifikasi_nama {
            Some(n) if !n.trim().is_empty() => n.clone(),
            _ => self.spesifikasi_nama.clone(),
        }
    }

    /// Berlaku untuk pegawai ber-gender `jk`?
    ///
    /// Kolom tanpa gender, atau ber-gender `SEMUA`, berlaku untuk semua orang.
    pub fn berlaku_untuk(&self, jk: &str) -> bool {
        match self.subspesifikasi_gender.as_deref() {
            None | Some("") | Some("SEMUA") => true,
            Some(g) => g.eq_ignore_ascii_case(jk),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct UkuranPegawaiItem {
    pub pakaian_id: String,
    pub ukuran: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RosterPegawai {
    pub nip: String,
    pub nama: String,
    #[serde(default)]
    pub jabatan: Option<String>,
    #[serde(default)]
    pub pangkat: Option<String>,
    #[serde(default)]
    pub gol_kd: Option<String>,
    #[serde(default)]
    pub eselon: Option<String>,
    pub jenis_kelamin: String,
    #[serde(default)]
    pub jenis: Option<String>,
    #[serde(default)]
    pub foto: Option<String>,
    #[serde(default)]
    pub with_hijab: bool,
    #[serde(default)]
    pub sudah_diisi: bool,
    /// Excluded from the pengajuan by the operator ("Keluarkan dari Pengajuan").
    /// Still listed so it can be put back; never counted as a person to fill.
    #[serde(default)]
    pub dikeluarkan: bool,
    #[serde(default)]
    pub ukuran: Vec<UkuranPegawaiItem>,
    /// What the pegawai's own profile already records, mapped to the campaign's
    /// columns. Only for a pegawai not yet filled in on this pengajuan.
    #[serde(default)]
    pub saran: Vec<UkuranPegawaiItem>,
}

impl RosterPegawai {
    pub fn saran_untuk(&self, pakaian_id: &str) -> Option<&str> {
        self.saran
            .iter()
            .find(|u| u.pakaian_id == pakaian_id)
            .map(|u| u.ukuran.as_str())
    }

    pub fn ukuran_untuk(&self, pakaian_id: &str) -> Option<&str> {
        self.ukuran
            .iter()
            .find(|u| u.pakaian_id == pakaian_id)
            .map(|u| u.ukuran.as_str())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RosterPengisian {
    pub pengajuan_satker_id: String,
    pub pengajuan_nama: String,
    pub satker_kode: String,
    #[serde(default)]
    pub satker_nama: Option<String>,
    pub aktivitas_id: i32,
    pub dapat_diubah: bool,
    /// No Kejati above this satker: its submission goes straight to the pusat validator.
    #[serde(default)]
    pub jalur_pusat: bool,
    /// When the campaign's employee list was frozen (V018, RFC3339). `None`
    /// when the roster is read live (a campaign from before the freeze).
    #[serde(default)]
    pub roster_snapshot_at: Option<String>,
    #[serde(default)]
    pub pakaian: Vec<PengajuanPakaianItem>,
    #[serde(default)]
    pub pegawai: Vec<RosterPegawai>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SimpanUkuranPegawaiRequest {
    pub with_hijab: bool,
    pub ukuran: Vec<UkuranPegawaiItem>,
}

fn roster_url(pengajuan_id: &str, satker_code: &str) -> String {
    format!(
        "/api/v1/perlengkapan/pakaian-dinas/pengajuan/{}/satker/{}/pegawai",
        pengajuan_id, satker_code
    )
}

#[cfg(target_arch = "wasm32")]
#[derive(Serialize)]
struct CatatEksporTabelRequest {
    format: String,
    search: Option<String>,
}

#[cfg(target_arch = "wasm32")]
async fn post_ekspor_tabel(
    path: &str,
    format: String,
    search: Option<String>,
) -> Result<(), crate::api::AppError> {
    let body = CatatEksporTabelRequest { format, search };
    let _: ApiResponse<serde_json::Value> = crate::api::client::api_post(path, &body).await?;
    Ok(())
}

/// Record a roster export the browser generated from the rows on screen.
///
/// The file is built locally, so the server cannot observe the download. This
/// posts the same identifying context (campaign, satker, format, search) to the
/// audit endpoint; the backend still enforces the caller's satker scope.
/// `format` is `excel`, `csv`, or `print`: the PDF button opens the browser
/// print dialog, and canceling it creates no file.
#[cfg(target_arch = "wasm32")]
pub async fn catat_ekspor_roster(
    pengajuan_id: String,
    satker_code: String,
    format: String,
    search: Option<String>,
) -> Result<(), crate::api::AppError> {
    let path = format!("/pakaian-dinas/pengajuan/{pengajuan_id}/satker/{satker_code}/ekspor");
    post_ekspor_tabel(&path, format, search).await
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn catat_ekspor_roster(
    _pengajuan_id: String,
    _satker_code: String,
    _format: String,
    _search: Option<String>,
) -> Result<(), crate::api::AppError> {
    Ok(())
}

/// Record a campaign-progress export the browser generated locally. The server
/// re-reads the progress with the caller's satker scope before accepting it.
#[cfg(target_arch = "wasm32")]
pub async fn catat_ekspor_progres(
    pengajuan_id: String,
    format: String,
    search: Option<String>,
) -> Result<(), crate::api::AppError> {
    let path = format!("/pakaian-dinas/pengajuan/{pengajuan_id}/progres/ekspor");
    post_ekspor_tabel(&path, format, search).await
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn catat_ekspor_progres(
    _pengajuan_id: String,
    _format: String,
    _search: Option<String>,
) -> Result<(), crate::api::AppError> {
    Ok(())
}

/// Record a specification-list export the browser generated locally.
#[cfg(target_arch = "wasm32")]
pub async fn catat_ekspor_spesifikasi(
    jenis_id: String,
    format: String,
    search: Option<String>,
) -> Result<(), crate::api::AppError> {
    let path = format!("/pakaian-dinas/jenis/{jenis_id}/spesifikasi/ekspor");
    post_ekspor_tabel(&path, format, search).await
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn catat_ekspor_spesifikasi(
    _jenis_id: String,
    _format: String,
    _search: Option<String>,
) -> Result<(), crate::api::AppError> {
    Ok(())
}

#[cfg(target_arch = "wasm32")]
pub async fn fetch_roster_pengisian(
    pengajuan_id: String,
    satker_code: String,
) -> Result<RosterPengisian, crate::api::AppError> {
    use crate::api::client::get_auth_token;
    use gloo_net::http::Request;

    let token = get_auth_token().ok_or_else(|| {
        crate::api::AppError::network("No authentication token found".to_string())
    })?;
    let resp = Request::get(&roster_url(&pengajuan_id, &satker_code))
        .header("Authorization", &format!("Bearer {}", token))
        .send()
        .await?;
    if !resp.ok() {
        // The server's own words, by status — not "connection failed" for a
        // refusal that came back perfectly well.
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(crate::api::AppError::from_status(status, &body));
    }
    let result: ApiResponse<RosterPengisian> = resp.json().await?;
    Ok(result.data)
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn fetch_roster_pengisian(
    _pengajuan_id: String,
    _satker_code: String,
) -> Result<RosterPengisian, crate::api::AppError> {
    Err(crate::api::AppError::Unknown(
        "Server-side stub".to_string(),
    ))
}

/// Batas waktu satu permintaan simpan baris. Penyimpan baris menunggu tiap permintaan selesai sebelum
/// mengirim suntingan berikutnya, dan membuka ulang roster yang sama menunggu penyimpanan yang masih
/// terbang; permintaan yang menggantung tanpa batas akan menahan keduanya selamanya.
#[cfg(target_arch = "wasm32")]
const BATAS_SIMPAN_MS: u32 = 30_000;

#[cfg(target_arch = "wasm32")]
pub async fn simpan_ukuran_pegawai(
    pengajuan_id: String,
    satker_code: String,
    nip: String,
    request: SimpanUkuranPegawaiRequest,
) -> Result<RosterPengisian, crate::api::AppError> {
    use crate::api::client::get_auth_token;
    use gloo_net::http::Request;

    let token = get_auth_token().ok_or_else(|| {
        crate::api::AppError::network("No authentication token found".to_string())
    })?;
    // Dibatalkan sendiri bila server tak menjawab dalam batas waktu. Pewaktunya hidup sampai fungsi ini
    // selesai (membaca badan jawaban pun bisa menggantung); menjatuhkannya membatalkan pewaktu.
    let pengendali = web_sys::AbortController::new()
        .map_err(|_| crate::api::AppError::network("AbortController tak tersedia".to_string()))?;
    let sinyal = pengendali.signal();
    let _batas = gloo_timers::callback::Timeout::new(BATAS_SIMPAN_MS, {
        let pengendali = pengendali.clone();
        move || pengendali.abort()
    });
    let lewat_batas = || {
        crate::api::AppError::Unknown(
            "Server tidak menjawab dalam 30 detik, jadi perubahan ini mungkin belum tersimpan."
                .to_string(),
        )
    };
    let resp = Request::put(&format!(
        "{}/{}",
        roster_url(&pengajuan_id, &satker_code),
        nip
    ))
    .header("Authorization", &format!("Bearer {}", token))
    .abort_signal(Some(&sinyal))
    .json(&request)?
    .send()
    .await
    .map_err(|e| {
        if sinyal.aborted() {
            lewat_batas()
        } else {
            e.into()
        }
    })?;
    if !resp.ok() {
        // The server's own words, by status — not "connection failed" for a
        // refusal that came back perfectly well.
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(crate::api::AppError::from_status(status, &body));
    }
    let result: ApiResponse<RosterPengisian> = resp.json().await.map_err(|e| {
        if sinyal.aborted() {
            lewat_batas()
        } else {
            e.into()
        }
    })?;
    Ok(result.data)
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn simpan_ukuran_pegawai(
    _pengajuan_id: String,
    _satker_code: String,
    _nip: String,
    _request: SimpanUkuranPegawaiRequest,
) -> Result<RosterPengisian, crate::api::AppError> {
    Err(crate::api::AppError::Unknown(
        "Server-side stub".to_string(),
    ))
}

#[cfg(target_arch = "wasm32")]
pub async fn keluarkan_pegawai_dari_pengajuan(
    pengajuan_id: String,
    satker_code: String,
    nip: String,
) -> Result<RosterPengisian, crate::api::AppError> {
    use crate::api::client::get_auth_token;
    use gloo_net::http::Request;

    let token = get_auth_token().ok_or_else(|| {
        crate::api::AppError::network("No authentication token found".to_string())
    })?;
    let resp = Request::delete(&format!(
        "{}/{}",
        roster_url(&pengajuan_id, &satker_code),
        nip
    ))
    .header("Authorization", &format!("Bearer {}", token))
    .send()
    .await?;
    if !resp.ok() {
        // The server's own words, by status — not "connection failed" for a
        // refusal that came back perfectly well.
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(crate::api::AppError::from_status(status, &body));
    }
    let result: ApiResponse<RosterPengisian> = resp.json().await?;
    Ok(result.data)
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn keluarkan_pegawai_dari_pengajuan(
    _pengajuan_id: String,
    _satker_code: String,
    _nip: String,
) -> Result<RosterPengisian, crate::api::AppError> {
    Err(crate::api::AppError::Unknown(
        "Server-side stub".to_string(),
    ))
}

#[cfg(test)]
mod satker_list_query_tests {
    use super::satker_list_query;

    #[test]
    fn blank_filters_are_left_out_of_the_query() {
        assert_eq!(satker_list_query(1, 30, "", ""), "page=1&per_page=30");
        assert_eq!(satker_list_query(2, 30, "   ", " "), "page=2&per_page=30");
    }

    #[test]
    fn what_was_typed_is_encoded_not_interpreted() {
        // `&` and `=` typed into the box must not become parameters of their own, and a
        // space must not end the value.
        assert_eq!(
            satker_list_query(1, 30, "Jakarta Pusat&status=1008", "1001,1007"),
            "page=1&per_page=30&q=Jakarta%20Pusat%26status%3D1008&status=1001%2C1007"
        );
    }
}

#[cfg(test)]
mod laporan_filter_query_tests {
    use super::{LaporanQuery, laporan_filter_query};

    fn kosong() -> LaporanQuery {
        LaporanQuery {
            pengajuan_id: Some("p-1".to_string()),
            satker_id: None,
            wilayah: None,
            jenis_pakaian_id: None,
            jenis_kelamin: None,
            eselon: None,
            jenis: None,
        }
    }

    #[test]
    fn no_filter_means_an_empty_query_and_the_period_is_not_part_of_it() {
        assert_eq!(laporan_filter_query(&kosong()), "");
    }

    #[test]
    fn every_filter_reaches_the_query_including_the_wilayah() {
        let q = LaporanQuery {
            satker_id: Some("10.07".to_string()),
            wilayah: Some("10".to_string()),
            jenis_pakaian_id: Some("jp-1".to_string()),
            jenis_kelamin: Some("L".to_string()),
            eselon: Some("non_eselon".to_string()),
            jenis: Some("0".to_string()),
            ..kosong()
        };
        let qs = laporan_filter_query(&q);
        for bagian in [
            "satker_id=10.07",
            "wilayah=10",
            "jenis_pakaian_id=jp-1",
            "jenis_kelamin=L",
            "eselon=non_eselon",
            "jenis=0",
        ] {
            assert!(
                qs.split('&').any(|p| p == bagian),
                "{bagian} hilang dari: {qs}"
            );
        }
    }

    #[test]
    fn what_was_picked_is_encoded_not_interpreted() {
        let q = LaporanQuery {
            wilayah: Some("a&satker_id=x".to_string()),
            ..kosong()
        };
        assert_eq!(laporan_filter_query(&q), "wilayah=a%26satker_id%3Dx");
    }

    #[test]
    fn a_blank_pick_is_left_out() {
        let q = LaporanQuery {
            wilayah: Some("  ".to_string()),
            eselon: Some(String::new()),
            ..kosong()
        };
        assert_eq!(laporan_filter_query(&q), "");
    }
}
