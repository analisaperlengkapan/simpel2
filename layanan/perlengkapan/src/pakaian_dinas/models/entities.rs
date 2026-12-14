use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use tokio_postgres::Row;
use uuid::Uuid;

use super::*;

// ============ Master Data Models ============

/// Master table: Jenis Pakaian Dinas (Uniform Types)
/// Example: PDH, PDL, Toga Jaksa
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JenisPakaianDinas {
    pub id: Uuid,
    pub nama: String,
    pub deskripsi: Option<String>,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    /// Ada gambar untuk jenis ini bila terisi; nilainya berganti tiap gambar diganti (pemecah cache).
    /// Gambarnya sendiri di `GET /pakaian-dinas/jenis/{id}/gambar`.
    #[serde(default)]
    pub gambar_versi: Option<String>,
    /// Jenis ini menawarkan pilihan hijab (Y/T) kepada pegawai perempuan (V023). Kolom Berhijab di
    /// layar pengisian dan di Excel muncul hanya bila kampanye memuat jenis bertanda ini.
    #[serde(default = "tanda_hijab_bawaan")]
    pub ada_pilihan_hijab: bool,
}

/// Bawaan sebelum V023: setiap jenis menawarkan pilihan hijab. Baris yang belum membawa kolomnya,
/// dan klien yang tak mengirimnya, berperilaku persis seperti dulu.
pub fn tanda_hijab_bawaan() -> bool {
    true
}
impl JenisPakaianDinas {
    pub fn from_row(row: &Row) -> Self {
        Self {
            id: row.get("id"),
            nama: row.get("nama"),
            deskripsi: row.try_get("deskripsi").ok(),
            is_active: row.try_get("is_active").unwrap_or(true),
            created_at: row.get("created_at"),
            updated_at: row.get("updated_at"),
            gambar_versi: row.try_get("gambar_versi").ok().flatten(),
            ada_pilihan_hijab: row.try_get("ada_pilihan_hijab").unwrap_or(false),
        }
    }
}
/// Master table: Spesifikasi Pakaian Dinas (Uniform Specifications)
/// Example: Kemeja PDH, Celana PDH, Sepatu Dinas
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpesifikasiPakaianDinas {
    pub id: Uuid,
    pub jenis_pakaian_dinas_id: Uuid,
    pub nama: String,
    pub gender: String,
    pub ukuran_group: String,
    pub deskripsi: Option<String>,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    // Joined fields
    pub jenis_pakaian_nama: Option<String>,
    /// Ada gambar untuk spesifikasi ini bila terisi (lihat `JenisPakaianDinas::gambar_versi`).
    #[serde(default)]
    pub gambar_versi: Option<String>,
}
impl SpesifikasiPakaianDinas {
    pub fn from_row(row: &Row) -> Self {
        Self {
            id: row.get("id"),
            jenis_pakaian_dinas_id: row.get("jenis_pakaian_dinas_id"),
            nama: row.get("nama"),
            gender: row.get("gender"),
            ukuran_group: row.get("ukuran_group"),
            deskripsi: row.try_get("deskripsi").ok(),
            is_active: row.try_get("is_active").unwrap_or(true),
            created_at: row.get("created_at"),
            updated_at: row.get("updated_at"),
            jenis_pakaian_nama: row.try_get("jenis_pakaian_nama").ok(),
            gambar_versi: row.try_get("gambar_versi").ok().flatten(),
        }
    }
}
/// Photo attachment for specification
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpesifikasiFoto {
    pub id: Uuid,
    pub spesifikasi_id: Uuid,
    pub path: String,
    pub filename: String,
    pub created_at: DateTime<Utc>,
}
impl SpesifikasiFoto {
    pub fn from_row(row: &Row) -> Self {
        Self {
            id: row.get("id"),
            spesifikasi_id: row.get("spesifikasi_id"),
            path: row.get("path"),
            filename: row.get("filename"),
            created_at: row.get("created_at"),
        }
    }
}
/// Master table: SubSpesifikasi Pakaian Dinas
/// Example: Kemeja Lengan Panjang, Kemeja Lengan Pendek
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubSpesifikasiPakaianDinas {
    pub id: Uuid,
    pub spesifikasi_id: Uuid,
    pub nama: String,
    pub gender: String,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    // Joined fields
    pub spesifikasi_nama: Option<String>,
}
impl SubSpesifikasiPakaianDinas {
    pub fn from_row(row: &Row) -> Self {
        Self {
            id: row.get("id"),
            spesifikasi_id: row.get("spesifikasi_id"),
            nama: row.get("nama"),
            gender: row.get("gender"),
            is_active: row.try_get("is_active").unwrap_or(true),
            created_at: row.get("created_at"),
            updated_at: row.get("updated_at"),
            spesifikasi_nama: row.try_get("spesifikasi_nama").ok(),
        }
    }
}
/// Master table: Ukuran (Sizes)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Ukuran {
    pub ukuran: String,
    pub group: String,
    pub urutan: i32,
    /// Arti ukuran ini ("lingkar dada 98-102 cm"), ditulis admin atau validator pusat. Tampil
    /// sebagai petunjuk saat operator memilih.
    #[serde(default)]
    pub deskripsi: Option<String>,
}
impl Ukuran {
    pub fn from_row(row: &Row) -> Self {
        Self {
            ukuran: row.get("ukuran"),
            group: row.get("group"),
            urutan: row.try_get("urutan").unwrap_or(0),
            deskripsi: row.try_get("deskripsi").ok().flatten(),
        }
    }
}

/// Master table: Grup Ukuran (V019). Satu grup = satu daftar ukuran yang bisa dipakai
/// beberapa spesifikasi (BAJU dipakai baju dan kaos), atau satu isian teks bebas.
///
/// `tipe`: `PILIHAN` (nilainya harus salah satu dari `ms_ukuran` untuk grup ini) atau
/// `TEKS` (isian bebas, mis. nama dada). Grup baru adalah DATA: tak perlu migrasi.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UkuranGrup {
    pub kode: String,
    pub nama: String,
    pub tipe: String,
    pub urutan: i32,
    pub is_active: bool,
    /// Penjelasan grup ("ukur lingkar dada, dalam cm"), ditulis admin atau validator pusat.
    #[serde(default)]
    pub deskripsi: Option<String>,
}
impl UkuranGrup {
    pub const TIPE_PILIHAN: &'static str = "PILIHAN";
    pub const TIPE_TEKS: &'static str = "TEKS";

    pub fn from_row(row: &Row) -> Self {
        Self {
            kode: row.get("kode"),
            nama: row.get("nama"),
            tipe: row.get("tipe"),
            urutan: row.try_get("urutan").unwrap_or(0),
            is_active: row.try_get("is_active").unwrap_or(true),
            deskripsi: row.try_get("deskripsi").ok().flatten(),
        }
    }

    pub fn is_teks(&self) -> bool {
        self.tipe == Self::TIPE_TEKS
    }
}

/// Satu kolom pakaian pada profil ukuran seorang pegawai (V019): spesifikasinya dan
/// ukuran yang tercatat untuknya, kosong bila belum pernah diisi.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UkuranProfilItem {
    pub spesifikasi_id: Uuid,
    pub jenis_pakaian_nama: String,
    pub spesifikasi_nama: String,
    pub ukuran_group: String,
    /// `PILIHAN` atau `TEKS`, dari grupnya: menentukan apakah layar menampilkan
    /// pilihan atau kotak teks.
    pub tipe: String,
    pub gender: String,
    pub ukuran: Option<String>,
}
impl UkuranProfilItem {
    pub fn from_row(row: &Row) -> Self {
        Self {
            spesifikasi_id: row.get("spesifikasi_id"),
            jenis_pakaian_nama: row.get("jenis_pakaian_nama"),
            spesifikasi_nama: row.get("spesifikasi_nama"),
            ukuran_group: row.get("ukuran_group"),
            tipe: row.get("tipe"),
            gender: row.get("gender"),
            ukuran: row.try_get("ukuran").ok().flatten(),
        }
    }
}
// ============ Transaction Models ============

/// Main request header for uniform procurement
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PengajuanPakaianDinas {
    pub id: Uuid,
    pub nama: String,
    pub deskripsi: Option<String>,
    pub tgl_mulai: Option<NaiveDate>,
    pub tgl_selesai: Option<NaiveDate>,
    pub is_reguler: bool,
    pub tahun: i32,
    pub pilihan_satker: String, // "all" or "sebagian"
    pub dengan_unit_kerja: bool,
    pub jenis_pakaian_dinas_id: Option<Uuid>,
    pub aktivitas_id: i32,
    pub created_by: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    // Joined/computed fields
    pub jenis_pakaian_nama: Option<String>,
    pub aktivitas_label: Option<String>,
    pub total_satker: Option<i64>,
    pub satker_selesai: Option<i64>,
    /// Satker that have submitted their sizes and whose submission stands (waiting at a validator,
    /// or already approved): the satker the laporan counts. `satker_selesai` is the approved
    /// subset of these.
    pub satker_diajukan: Option<i64>,
    /// Progress of the campaign inside the caller's scope (stages and employees filled).
    /// Filled in by the list service for the rows of one page, not by the row query;
    /// `None` when the campaign has no satker the caller may see.
    pub progres: Option<crate::pakaian_dinas::models::ProgresRingkasan>,
    /// When this campaign's employee roster was frozen (V018). `None` for a
    /// campaign created before the freeze existed, or one still reading the
    /// live MySIMKARI list. Every role displays it as "data pegawai per …".
    pub roster_snapshot_at: Option<DateTime<Utc>>,
    /// Angkatan (NIP digit 9-14, `YYYYMM`) yang wajib mengisi; kosong = semua pegawai.
    pub angkatan: Vec<String>,
    /// Kejaksaan Tinggi yang dipilih sebagai cakupan (kode satker); kosong = bukan cakupan per wilayah.
    pub wilayah_ids: Vec<String>,
    /// Kejaksaan Agung dan unit pusat dikecualikan dari kampanye.
    pub kecualikan_pusat: bool,
    /// Derived from `is_reguler` + `tgl_selesai`, not stored. Serialised so the
    /// period rule stays here: the campaign list renders an open/closed badge,
    /// and the rule was previously only reachable through `is_open()`, which no
    /// response carried — so the frontend asked for a field that was never sent
    /// and failed to deserialise the entire list.
    pub is_open: bool,
    /// Where the campaign stands against its dates today (WIB): `belum_dibuka`,
    /// `terbuka` or `ditutup`. The badge needs the three-way answer that
    /// `is_open` cannot give.
    pub periode: String,
}
impl PengajuanPakaianDinas {
    pub fn from_row(row: &Row) -> Self {
        let is_reguler = row.try_get("is_reguler").unwrap_or(true);
        let tgl_mulai: Option<NaiveDate> = row.try_get("tgl_mulai").ok();
        let tgl_selesai: Option<NaiveDate> = row.try_get("tgl_selesai").ok();
        Self {
            id: row.get("id"),
            nama: row.get("nama"),
            deskripsi: row.try_get("deskripsi").ok(),
            tgl_mulai,
            tgl_selesai,
            is_reguler,
            tahun: row.get("tahun"),
            pilihan_satker: row.get("pilihan_satker"),
            dengan_unit_kerja: row.try_get("dengan_unit_kerja").unwrap_or(false),
            jenis_pakaian_dinas_id: row.try_get("jenis_pakaian_dinas_id").ok(),
            aktivitas_id: row.get("aktivitas_id"),
            created_by: row.try_get("created_by").ok(),
            created_at: row.get("created_at"),
            updated_at: row.get("updated_at"),
            jenis_pakaian_nama: row.try_get("jenis_pakaian_nama").ok(),
            aktivitas_label: row.try_get("aktivitas_label").ok(),
            total_satker: row.try_get("total_satker").ok(),
            satker_selesai: row.try_get("satker_selesai").ok(),
            satker_diajukan: row.try_get("satker_diajukan").ok(),
            progres: None,
            roster_snapshot_at: row.try_get("roster_snapshot_at").ok().flatten(),
            angkatan: row
                .try_get::<_, Option<Vec<String>>>("angkatan")
                .ok()
                .flatten()
                .unwrap_or_default(),
            wilayah_ids: row
                .try_get::<_, Option<Vec<String>>>("wilayah_ids")
                .ok()
                .flatten()
                .unwrap_or_default(),
            kecualikan_pusat: row.try_get("kecualikan_pusat").unwrap_or(false),
            is_open: Self::period_is_open(is_reguler, tgl_mulai, tgl_selesai),
            periode: Self::periode_label(is_reguler, tgl_mulai, tgl_selesai),
        }
    }

    /// The period rule, in one place. `from_row` stamps it onto the serialised
    /// field and [`Self::is_open`] reads it for callers holding an entity.
    fn period_is_open(
        is_reguler: bool,
        tgl_mulai: Option<NaiveDate>,
        tgl_selesai: Option<NaiveDate>,
    ) -> bool {
        status_periode(is_reguler, tgl_mulai, tgl_selesai, hari_ini_wib()) == Periode::Terbuka
    }

    fn periode_label(
        is_reguler: bool,
        tgl_mulai: Option<NaiveDate>,
        tgl_selesai: Option<NaiveDate>,
    ) -> String {
        match status_periode(is_reguler, tgl_mulai, tgl_selesai, hari_ini_wib()) {
            Periode::BelumDibuka(_) => "belum_dibuka",
            Periode::Terbuka => "terbuka",
            Periode::Ditutup(_) => "ditutup",
        }
        .to_string()
    }

    /// Check if the submission period is open today (inside its dates).
    pub fn is_open(&self) -> bool {
        Self::period_is_open(self.is_reguler, self.tgl_mulai, self.tgl_selesai)
    }
}

/// Today in Jakarta (WIB, UTC+7, no daylight saving): the calendar the campaign
/// dates are written in. The server clock is UTC, so `Local::now()` would call
/// 05:00 on the 1st "still the 31st".
pub fn hari_ini_wib() -> NaiveDate {
    (Utc::now() + chrono::Duration::hours(7)).date_naive()
}

/// Where a campaign stands against its dates on a given day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Periode {
    /// Opens on this date.
    BelumDibuka(NaiveDate),
    Terbuka,
    /// Closed after this date.
    Ditutup(NaiveDate),
}

/// The period rule as a pure function of the day. A non-regular (incidental)
/// campaign has no window and is always open; a regular one is open from
/// `tgl_mulai` to `tgl_selesai` inclusive, and a missing date leaves that side
/// unbounded.
pub fn status_periode(
    is_reguler: bool,
    tgl_mulai: Option<NaiveDate>,
    tgl_selesai: Option<NaiveDate>,
    hari: NaiveDate,
) -> Periode {
    if !is_reguler {
        return Periode::Terbuka;
    }
    if let Some(mulai) = tgl_mulai
        && hari < mulai
    {
        return Periode::BelumDibuka(mulai);
    }
    if let Some(selesai) = tgl_selesai
        && hari > selesai
    {
        return Periode::Ditutup(selesai);
    }
    Periode::Terbuka
}
/// Selected satkers for a pengajuan
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PengajuanSatkerTerpilih {
    pub pengajuan_id: Uuid,
    /// MySIMKARI `kode_satker` — SoT `integrasi.mysimkari_satker.kode_satker`.
    /// NOT the bigint surrogate `id` (reassigned on re-sync). See V006 / #94.
    pub satker_id: String,
    pub satker_pusat_id: Option<String>,
    pub is_show_in_form: bool,
    // Joined fields
    pub satker_nama: Option<String>,
    pub satker_kode: Option<String>,
}
impl PengajuanSatkerTerpilih {
    pub fn from_row(row: &Row) -> Self {
        Self {
            pengajuan_id: row.get("pengajuan_id"),
            satker_id: row.get("satker_id"),
            satker_pusat_id: row.try_get("satker_pusat_id").ok(),
            is_show_in_form: row.try_get("is_show_in_form").unwrap_or(true),
            satker_nama: row.try_get("satker_nama").ok(),
            satker_kode: row.try_get("satker_kode").ok(),
        }
    }
}
/// Clothing items selected for a pengajuan
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PengajuanPakaian {
    pub id: Uuid,
    pub pengajuan_id: Uuid,
    pub jenis_pakaian_id: Uuid,
    pub jenis_pakaian_nama: String,
    pub spesifikasi_id: Uuid,
    pub spesifikasi_nama: String,
    pub spesifikasi_ukuran_group: String,
    pub subspesifikasi_id: Option<Uuid>,
    pub subspesifikasi_nama: Option<String>,
    pub subspesifikasi_gender: Option<String>,
}
impl PengajuanPakaian {
    pub fn from_row(row: &Row) -> Self {
        Self {
            id: row.get("id"),
            pengajuan_id: row.get("pengajuan_id"),
            jenis_pakaian_id: row.get("jenis_pakaian_id"),
            jenis_pakaian_nama: row.get("jenis_pakaian_nama"),
            spesifikasi_id: row.get("spesifikasi_id"),
            spesifikasi_nama: row.get("spesifikasi_nama"),
            spesifikasi_ukuran_group: row.get("spesifikasi_ukuran_group"),
            subspesifikasi_id: row.try_get("subspesifikasi_id").ok(),
            subspesifikasi_nama: row.try_get("subspesifikasi_nama").ok(),
            subspesifikasi_gender: row.try_get("subspesifikasi_gender").ok(),
        }
    }
}
/// Per-satker submission
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PengajuanSatker {
    pub id: Uuid,
    pub pengajuan_id: Uuid,
    /// MySIMKARI `kode_satker` — SoT `integrasi.mysimkari_satker.kode_satker`.
    /// NOT the bigint surrogate `id` (reassigned on re-sync). See V006 / #94.
    pub satker_id: String,
    pub satker_pusat_id: Option<String>,
    pub aktivitas_id: i32,
    pub created_by: Option<Uuid>,
    pub updated_by: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    // Joined fields
    pub satker_nama: Option<String>,
    pub satker_kode: Option<String>,
    /// Kejaksaan Tinggi penaung (`integrasi.v_satker_wilayah`); kosong untuk satker di luar semua Kejati
    /// (Kejagung dan unit pusat). Dipakai filter berjenjang Wilayah, lalu Satker, di laporan.
    pub wilayah_code: Option<String>,
    pub wilayah_nama: Option<String>,
    pub aktivitas_label: Option<String>,
    pub total_pegawai: Option<i64>,
    /// Employees the roster expects a size from (excluded people not counted).
    /// Filled in by the list service, not by the row query.
    pub pegawai_roster: Option<i64>,
    /// Of those, how many have given a size.
    pub pegawai_terisi: Option<i64>,
}
impl PengajuanSatker {
    pub fn from_row(row: &Row) -> Self {
        Self {
            id: row.get("id"),
            pengajuan_id: row.get("pengajuan_id"),
            satker_id: row.get("satker_id"),
            satker_pusat_id: row.try_get("satker_pusat_id").ok(),
            aktivitas_id: row.get("aktivitas_id"),
            created_by: row.try_get("created_by").ok(),
            updated_by: row.try_get("updated_by").ok(),
            created_at: row.get("created_at"),
            updated_at: row.get("updated_at"),
            satker_nama: row.try_get("satker_nama").ok(),
            satker_kode: row.try_get("satker_kode").ok(),
            wilayah_code: row.try_get("wilayah_code").ok(),
            wilayah_nama: row.try_get("wilayah_nama").ok(),
            aktivitas_label: row.try_get("aktivitas_label").ok(),
            total_pegawai: row.try_get("total_pegawai").ok(),
            pegawai_roster: None,
            pegawai_terisi: None,
        }
    }
}
/// Employee data within a satker submission
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PengajuanSatkerPegawai {
    pub id: Uuid,
    pub pengajuan_satker_id: Uuid,
    pub nip: String,
    pub nama: String,
    pub pangkat: Option<String>,
    pub jabatan: Option<String>,
    pub eselon: Option<String>,
    pub jenis_kelamin: String,
    pub gol_kd: Option<String>,
    pub jenis: Option<String>, // Jaksa/TU/etc
    pub with_hijab: bool,
    pub created_at: DateTime<Utc>,
}
impl PengajuanSatkerPegawai {
    pub fn from_row(row: &Row) -> Self {
        Self {
            id: row.get("id"),
            pengajuan_satker_id: row.get("pengajuan_satker_id"),
            nip: row.get("nip"),
            nama: row.get("nama"),
            pangkat: row.try_get("pangkat").ok(),
            jabatan: row.try_get("jabatan").ok(),
            eselon: row.try_get("eselon").ok(),
            jenis_kelamin: row.get("jenis_kelamin"),
            gol_kd: row.try_get("gol_kd").ok(),
            jenis: row.try_get("jenis").ok(),
            with_hijab: row.try_get("with_hijab").unwrap_or(false),
            created_at: row.get("created_at"),
        }
    }
}
/// Employee's clothing size within a submission
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PengajuanSatkerPegawaiUkuran {
    pub pengajuan_satker_id: Uuid,
    pub pegawai_id: Uuid,
    pub pakaian_id: Uuid,
    pub ukuran: String,
    // Joined fields
    pub pakaian_nama: Option<String>,
    pub ukuran_group: Option<String>,
}
impl PengajuanSatkerPegawaiUkuran {
    pub fn from_row(row: &Row) -> Self {
        Self {
            pengajuan_satker_id: row.get("pengajuan_satker_id"),
            pegawai_id: row.get("pegawai_id"),
            pakaian_id: row.get("pakaian_id"),
            ukuran: row.get("ukuran"),
            pakaian_nama: row.try_get("pakaian_nama").ok(),
            ukuran_group: row.try_get("ukuran_group").ok(),
        }
    }
}
/// Workflow activity history
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PengajuanSatkerAktivitas {
    pub id: Uuid,
    pub pengajuan_satker_id: Uuid,
    pub aktivitas_id: i32,
    pub komentar: Option<String>,
    pub nip: Option<String>,
    pub nama: Option<String>,
    pub pangkat: Option<String>,
    pub jabatan: Option<String>,
    pub role: Option<String>,
    pub created_at: DateTime<Utc>,
}
impl PengajuanSatkerAktivitas {
    pub fn from_row(row: &Row) -> Self {
        Self {
            id: row.get("id"),
            pengajuan_satker_id: row.get("pengajuan_satker_id"),
            aktivitas_id: row.get("aktivitas_id"),
            komentar: row.try_get("komentar").ok(),
            nip: row.try_get("nip").ok(),
            nama: row.try_get("nama").ok(),
            pangkat: row.try_get("pangkat").ok(),
            jabatan: row.try_get("jabatan").ok(),
            role: row.try_get("role").ok(),
            created_at: row.get("created_at"),
        }
    }
}
// ============ Persistent Employee Size Models ============

/// Persistent per-employee profile for pakaian dinas. Stores the uniform
/// sizes *and* the reporting-relevant attributes (eselon, jenis kelamin,
/// jenis pegawai, mapped unit kerja, kode satker) that the MySIMKARI API
/// does not expose. Updated by the pakaian dinas wizard and by approved
/// pengajuan, not by MySIMKARI sync.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PegawaiPakaianDinas {
    pub nip: String,
    pub nama: Option<String>,
    pub ukuran_baju: Option<String>,
    pub ukuran_celana: Option<String>,
    pub ukuran_sepatu: Option<String>,
    pub with_hijab: bool,
    pub pangkat: Option<String>,
    pub jabatan: Option<String>,
    pub status: Option<String>,
    pub eselon: Option<String>,
    pub jenis_kelamin: Option<String>,
    pub jenis_pegawai: Option<String>,
    pub mapped_unit_kerja: Option<String>,
    pub kode_satker: Option<String>,
    pub last_pengajuan_satker_pegawai_id: Option<Uuid>,
    pub updated_at: DateTime<Utc>,
}
impl PegawaiPakaianDinas {
    pub fn from_row(row: &Row) -> Self {
        Self {
            nip: row.get("nip"),
            nama: row.try_get("nama").ok(),
            ukuran_baju: row.try_get("ukuran_baju").ok(),
            ukuran_celana: row.try_get("ukuran_celana").ok(),
            ukuran_sepatu: row.try_get("ukuran_sepatu").ok(),
            with_hijab: row.try_get("with_hijab").unwrap_or(false),
            pangkat: row.try_get("pangkat").ok(),
            jabatan: row.try_get("jabatan").ok(),
            status: row.try_get("status").ok(),
            eselon: row.try_get("eselon").ok(),
            jenis_kelamin: row.try_get("jenis_kelamin").ok(),
            jenis_pegawai: row.try_get("jenis_pegawai").ok(),
            mapped_unit_kerja: row.try_get("mapped_unit_kerja").ok(),
            kode_satker: row.try_get("kode_satker").ok(),
            last_pengajuan_satker_pegawai_id: row.try_get("last_pengajuan_satker_pegawai_id").ok(),
            updated_at: row.get("updated_at"),
        }
    }
}
// ============ MySIMKARI Integration Models ============

/// Employee data from MySIMKARI integration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MysimkariPegawai {
    /// `integrasi.mysimkari_pegawai.id` is BIGSERIAL (int8). This was `i32`,
    /// and `row.get::<_, i32>` on an int8 column PANICS — so every roster read
    /// 500'd on the first row even once the query itself was fixed (#94).
    pub id: i64,
    pub nama: String,
    pub nip: String,
    pub no_hp: Option<String>,
    pub email_dinas: Option<String>,
    pub bidang: Option<String>,
    pub foto: Option<String>,
    pub jk: String,
    pub agama: Option<String>,
    pub nrp: Option<String>,
    pub jabatan: Option<String>,
    pub golpang: Option<String>,
    pub jenis_jabatan_terakhir: Option<String>,
    pub jabat_tmt: Option<String>,
    pub eselon: Option<String>,
    pub nama_satker: Option<String>,
    pub gol_kd: Option<String>,
    /// MySIMKARI `kode_satker` — the column is TEXT. This was `Option<Uuid>`
    /// read via `try_get(..).ok()`, so the type error was swallowed and the
    /// field silently deserialized to `None` on EVERY row (#94).
    pub satker_id: Option<String>,
}
impl MysimkariPegawai {
    pub fn from_row(row: &Row) -> Self {
        Self {
            id: row.get("id"),
            nama: row.get("nama"),
            nip: row.get("nip"),
            no_hp: row.try_get("no_hp").ok(),
            email_dinas: row.try_get("email_dinas").ok(),
            bidang: row.try_get("bidang").ok(),
            foto: row.try_get("foto").ok(),
            jk: row.try_get("jk").unwrap_or_else(|_| "L".to_string()),
            agama: row.try_get("agama").ok(),
            nrp: row.try_get("nrp").ok(),
            jabatan: row.try_get("jabatan").ok(),
            golpang: row.try_get("golpang").ok(),
            jenis_jabatan_terakhir: row.try_get("jenis_jabatan_terakhir").ok(),
            jabat_tmt: row.try_get("jabat_tmt").ok(),
            eselon: row.try_get("eselon").ok(),
            nama_satker: row.try_get("nama_satker").ok(),
            gol_kd: row.try_get("gol_kd").ok(),
            satker_id: row.try_get("satker_id").ok(),
        }
    }

    /// Convert to pegawai for pengajuan submission
    pub fn to_pengajuan_pegawai(
        &self,
        existing_sizes: Option<&PegawaiPakaianDinas>,
    ) -> CreatePegawaiUkuranRequest {
        CreatePegawaiUkuranRequest {
            nip: self.nip.clone(),
            nama: self.nama.clone(),
            pangkat: self.golpang.clone(),
            jabatan: self.jabatan.clone(),
            eselon: self.eselon.clone(),
            jenis_kelamin: self.jk.clone(),
            gol_kd: self.gol_kd.clone(),
            jenis: self.jenis_jabatan_terakhir.clone(),
            with_hijab: existing_sizes.map(|s| s.with_hijab).unwrap_or(false),
            ukuran: vec![], // Will be filled from existing sizes or user input
        }
    }
}

// ============================================================================
// Pengisian ukuran per satker
// ============================================================================

/// Satu kolom ukuran pada satu pengajuan.
///
/// Kampanye memilih spesifikasi mana yang diminta saat dibuat, dan pilihan itu
/// dibekukan di `pengajuan_pakaian_dinas_pakaian` — nama dan grup ukurannya
/// ikut disalin. Jadi kolom yang diisi satker adalah kolom kampanye ITU, bukan
/// tiga kolom baju/celana/sepatu yang ditulis mati: kampanye PDH memunculkan
/// Pakaian Dinas, Celana, dan Sepatu Dinas; kampanye lain memunculkan miliknya
/// sendiri.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PengajuanPakaianItem {
    pub id: Uuid,
    pub jenis_pakaian_nama: String,
    pub spesifikasi_id: Uuid,
    pub spesifikasi_nama: String,
    pub spesifikasi_ukuran_group: String,
    pub subspesifikasi_id: Option<Uuid>,
    pub subspesifikasi_nama: Option<String>,
    /// `L`, `P`, atau kosong/`SEMUA`. Kolom ber-gender hanya ditawarkan kepada
    /// pegawai yang cocok, supaya operator tidak diminta mengisi ukuran yang
    /// memang tidak berlaku.
    pub subspesifikasi_gender: Option<String>,
    /// Ada gambar untuk spesifikasinya bila terisi: operator melihat apa yang dimaksud kolom ini.
    #[serde(default)]
    pub gambar_versi: Option<String>,
    /// Jenis pakaian ini menawarkan pilihan hijab (V023), disalin saat kampanye dibuat. Kolom
    /// Berhijab muncul hanya bila setidaknya satu pakaian kampanye bertanda ini ([`ada_pilihan_hijab`]).
    #[serde(default = "tanda_hijab_bawaan")]
    pub jenis_ada_pilihan_hijab: bool,
}

/// Kampanye menawarkan pilihan hijab (Y/T) bila setidaknya satu pakaiannya berasal dari jenis yang
/// bertanda itu. Satu-satunya tempat aturan ini ditulis: layar pengisian, templat Excel, pembaca
/// Excel, dan penyimpanan memakainya, supaya tak ada yang berselisih tentang kolom itu ada atau tidak.
pub fn ada_pilihan_hijab(pakaian: &[PengajuanPakaianItem]) -> bool {
    pakaian.iter().any(|p| p.jenis_ada_pilihan_hijab)
}
impl PengajuanPakaianItem {
    pub fn from_row(row: &Row) -> Self {
        Self {
            id: row.get("id"),
            jenis_pakaian_nama: row.get("jenis_pakaian_nama"),
            spesifikasi_id: row.get("spesifikasi_id"),
            spesifikasi_nama: row.get("spesifikasi_nama"),
            spesifikasi_ukuran_group: row.get("spesifikasi_ukuran_group"),
            subspesifikasi_id: row.try_get("subspesifikasi_id").ok().flatten(),
            subspesifikasi_nama: row.try_get("subspesifikasi_nama").ok().flatten(),
            subspesifikasi_gender: row.try_get("subspesifikasi_gender").ok().flatten(),
            gambar_versi: row.try_get("gambar_versi").ok().flatten(),
            jenis_ada_pilihan_hijab: row.try_get("jenis_ada_pilihan_hijab").unwrap_or(false),
        }
    }
}

/// Ukuran satu pegawai untuk satu kolom.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UkuranPegawaiItem {
    pub pakaian_id: Uuid,
    pub ukuran: String,
}

/// Satu baris pada daftar pengisian.
///
/// Identitasnya datang dari `integrasi.mysimkari_pegawai` — daftar kepegawaian
/// satker itu apa adanya, bukan daftar yang diketik ulang. `sudah_diisi`
/// menandai pegawai yang barisnya sudah tersimpan di pengajuan ini.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RosterPegawai {
    pub nip: String,
    pub nama: String,
    pub jabatan: Option<String>,
    pub pangkat: Option<String>,
    pub gol_kd: Option<String>,
    pub eselon: Option<String>,
    /// `L` atau `P`.
    pub jenis_kelamin: String,
    pub jenis: Option<String>,
    pub foto: Option<String>,
    pub with_hijab: bool,
    /// `with_hijab` adalah pilihan yang SUDAH tersimpan pada pengajuan ini (ada baris
    /// partisipasinya), bukan nilai awal dari profil pegawai. Tidak ikut kontrak JSON: dipakai di
    /// dalam layanan, mis. templat Excel yang tak boleh menampilkan saran profil sebagai pilihan.
    #[serde(skip)]
    pub hijab_tersimpan: bool,
    pub sudah_diisi: bool,
    /// Pegawai ini sengaja dikeluarkan operator dari pengajuan (tidak
    /// memerlukan pakaian dinas). Tidak dihitung di kesiapan dan tidak
    /// ditampilkan bersama pegawai yang harus diisi, tetapi tetap dikirim
    /// supaya operator bisa memasukkannya kembali.
    #[serde(default)]
    pub dikeluarkan: bool,
    pub ukuran: Vec<UkuranPegawaiItem>,
    /// Ukuran yang sudah tercatat untuk pegawai ini di profilnya (halaman
    /// Ukuran), dipetakan ke kolom kampanye menurut kelompoknya (baju, celana,
    /// sepatu). Hanya untuk pegawai yang BELUM diisi pada pengajuan ini: operator
    /// tidak perlu mengetik ulang data yang sudah ada, cukup memeriksa.
    #[serde(default)]
    pub saran: Vec<UkuranPegawaiItem>,
}

/// Isi halaman pengisian: kolomnya, orangnya, dan boleh-tidaknya diubah.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RosterPengisian {
    pub pengajuan_satker_id: Uuid,
    pub pengajuan_nama: String,
    pub satker_kode: String,
    pub satker_nama: Option<String>,
    pub aktivitas_id: i32,
    /// Benar hanya saat statusnya Input (1000) atau Dikembalikan (1003) —
    /// dua status yang sama yang mengizinkan operator menekan "Ajukan"
    /// (`services.rs` transition table).
    pub dapat_diubah: bool,
    /// Satker ini tak punya Kejati di atasnya, jadi pengajuannya langsung ke validator pusat
    /// (`satker_jalur_pusat`). Hanya untuk teks tombol "Ajukan"; keputusan alurnya tetap di server.
    #[serde(default)]
    pub jalur_pusat: bool,
    /// Kapan daftar pegawai kampanye ini dibekukan (V018). `None` berarti
    /// daftar dibaca live dari MySIMKARI (kampanye lama). Ditampilkan ke semua
    /// role sebagai "data pegawai per <tanggal>".
    pub roster_snapshot_at: Option<DateTime<Utc>>,
    pub pakaian: Vec<PengajuanPakaianItem>,
    pub pegawai: Vec<RosterPegawai>,
}

#[cfg(test)]
mod periode_tests {
    use super::*;

    fn d(m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, m, day).unwrap()
    }

    #[test]
    fn the_window_is_inclusive_at_both_ends() {
        let (mulai, selesai) = (Some(d(11, 1)), Some(d(12, 31)));
        assert_eq!(
            status_periode(true, mulai, selesai, d(10, 31)),
            Periode::BelumDibuka(d(11, 1))
        );
        assert_eq!(
            status_periode(true, mulai, selesai, d(11, 1)),
            Periode::Terbuka
        );
        assert_eq!(
            status_periode(true, mulai, selesai, d(12, 31)),
            Periode::Terbuka
        );
        let new_year = NaiveDate::from_ymd_opt(2027, 1, 1).unwrap();
        assert_eq!(
            status_periode(true, mulai, selesai, new_year),
            Periode::Ditutup(d(12, 31))
        );
    }

    #[test]
    fn a_missing_date_leaves_that_side_open() {
        assert_eq!(
            status_periode(true, None, Some(d(12, 31)), d(1, 1)),
            Periode::Terbuka
        );
        assert_eq!(
            status_periode(true, Some(d(11, 1)), None, d(12, 31)),
            Periode::Terbuka
        );
        assert_eq!(status_periode(true, None, None, d(6, 1)), Periode::Terbuka);
    }

    #[test]
    fn an_incidental_campaign_has_no_window() {
        assert_eq!(
            status_periode(false, Some(d(11, 1)), Some(d(11, 2)), d(12, 31)),
            Periode::Terbuka
        );
    }
}
