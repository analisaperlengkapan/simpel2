//! Pengisian ukuran pakaian dinas per satker.
//!
//! Sampai modul ini ada, TIDAK ADA satu pun jalur di aplikasi yang menulis
//! `pengajuan_pakaian_dinas_satker_pegawai` atau tabel ukurannya — keduanya
//! hanya pernah dibaca (laporan, dasbor) dan dihapus (cascade saat pengajuan
//! dibuang). Baris yang ada di staging datang dari seed e2e, bukan dari
//! aplikasi. Jadi alur pakaian dinas punya ekor persetujuan yang berfungsi
//! tanpa kepala pengisian: tidak ada yang bisa diisi untuk disetujui.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use uuid::Uuid;

use super::PakaianDinasRepository;
use super::pegawai::{aturan_grup, kunci_grup_bersama};
use crate::pakaian_dinas::impor_ukuran::{HasilImporUkuran, periksa_impor};
use crate::pakaian_dinas::models::*;
use crate::pakaian_dinas::validasi_ukuran::validasi_ukuran;
use crate::pakaian_dinas::xlsx_ukuran::{BarisLembar, Penanda};
use crate::shared::error::{AppError, AppResult, bad_request};
use crate::shared::pegawai_ref::{PEGAWAI_KODE_SATKER_SQL, PEGAWAI_SATKER_JOIN_SQL};
use crate::shared::satker_scope::SatkerScope;

/// Status satker yang masih boleh diubah operator: Input dan Dikembalikan.
/// Sama persis dengan dua baris `submit` pada tabel transisi di `services.rs`
/// — kalau daftar ini menyimpang, layar akan mengizinkan pengeditan yang lalu
/// ditolak server saat "Ajukan".
pub const STATUS_DAPAT_DIUBAH: [i32; 2] = [1000, 1003];

impl PakaianDinasRepository {
    /// Kolom ukuran yang diminta satu pengajuan.
    pub async fn list_pakaian_pengajuan(
        &self,
        pengajuan_id: Uuid,
    ) -> AppResult<Vec<PengajuanPakaianItem>> {
        let client = self
            .pool
            .get()
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        let rows = client
            .query(
                r#"
                SELECT pk.id, pk.jenis_pakaian_nama, pk.spesifikasi_id, pk.spesifikasi_nama,
                       pk.spesifikasi_ukuran_group, pk.subspesifikasi_id, pk.subspesifikasi_nama,
                       pk.subspesifikasi_gender, pk.jenis_ada_pilihan_hijab,
                       (SELECT left(g.checksum, 16) FROM perlengkapan.pakaian_dinas_gambar g
                        WHERE g.spesifikasi_id = pk.spesifikasi_id) AS gambar_versi
                FROM perlengkapan.pengajuan_pakaian_dinas_pakaian pk
                WHERE pk.pengajuan_id = $1
                ORDER BY pk.jenis_pakaian_nama, pk.spesifikasi_nama, pk.subspesifikasi_nama NULLS FIRST
                "#,
                &[&pengajuan_id],
            )
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        Ok(rows.iter().map(PengajuanPakaianItem::from_row).collect())
    }

    /// Baris satker pada satu pengajuan, dicari lewat kode satker.
    ///
    /// Di-scope seperti pembacaan satker lain: di luar lingkup menjawab
    /// NotFound, bukan Forbidden, supaya keberadaan baris satker lain tidak
    /// bisa disimpulkan dari kode status (#93).
    ///
    /// Kembarannya `roster_snapshot_at` ikut dibawa karena setiap pemakaian
    /// baris ini menentukan apakah daftar pegawai dibaca dari snapshot atau
    /// live (V018).
    async fn pengajuan_satker_row(
        &self,
        pengajuan_id: Uuid,
        satker_code: &str,
        scope: &SatkerScope,
    ) -> AppResult<SatkerRow> {
        if !self.satker_code_in_scope(scope, satker_code).await? {
            return Err(AppError::NotFound(format!(
                "Satker tidak ditemukan: {satker_code}"
            )));
        }
        let client = self
            .pool
            .get()
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        let row = client
            .query_opt(
                r#"
                SELECT ps.id, ps.aktivitas_id, s.nama_satker, p.nama AS pengajuan_nama,
                       p.roster_snapshot_at
                FROM perlengkapan.pengajuan_pakaian_dinas_satker ps
                JOIN perlengkapan.pengajuan_pakaian_dinas p ON p.id = ps.pengajuan_id
                LEFT JOIN integrasi.mysimkari_satker s ON ps.satker_id = s.kode_satker
                WHERE ps.pengajuan_id = $1 AND ps.satker_id = $2
                "#,
                &[&pengajuan_id, &satker_code],
            )
            .await
            .map_err(|e| bad_request(&e.to_string()))?
            .ok_or_else(|| {
                AppError::NotFound("Satker tidak terdaftar pada pengajuan ini".to_string())
            })?;
        Ok(SatkerRow {
            id: row.get("id"),
            aktivitas_id: row.get("aktivitas_id"),
            nama_satker: row.try_get("nama_satker").ok().flatten(),
            pengajuan_nama: row.get("pengajuan_nama"),
            roster_snapshot_at: row.try_get("roster_snapshot_at").ok().flatten(),
        })
    }

    /// Daftar pegawai satu satker pada satu pengajuan: dari snapshot beku
    /// (V018) bila kampanye punya `roster_snapshot_at`, selain itu live dari
    /// kepegawaian.
    ///
    /// Bentuk barisnya SENGAJA sama pada kedua cabang supaya pemanggil tak
    /// perlu tahu asalnya; hanya `roster_snapshot_at` yang membedakannya.
    async fn daftar_pegawai_satker(
        &self,
        client: &impl tokio_postgres::GenericClient,
        pengajuan_id: Uuid,
        satker_code: &str,
        snapshot_at: Option<DateTime<Utc>>,
    ) -> AppResult<Vec<tokio_postgres::Row>> {
        // "Keluarkan dari Pengajuan" deletes the participation row but not the
        // roster member; the exclusion table (V020) is what keeps the person out
        // of every readiness denominator. The row is still RETURNED, flagged, so
        // the operator can put the person back — hiding it here stranded them:
        // the only way to undo an exclusion was to save a size for a form the
        // list no longer offered.
        let rows = if snapshot_at.is_some() {
            // Snapshot beku: orangnya persis seperti saat kampanye dibuat.
            client
                .query(
                    r#"
                    SELECT snap.nip, snap.nama_pegawai AS nama, snap.jabatan,
                           snap.pangkat AS golpang, snap.gol_kd, snap.eselon,
                           snap.jenis_kelamin AS jk, snap.jenis AS jenis_jabatan_terakhir,
                           snap.foto,
                           EXISTS (
                               SELECT 1
                               FROM perlengkapan.pengajuan_pakaian_dinas_pegawai_dikeluarkan d
                               WHERE d.pengajuan_id = snap.pengajuan_id
                                 AND d.satker_id = snap.satker_id
                                 AND d.nip = snap.nip
                           ) AS dikeluarkan
                    FROM perlengkapan.pengajuan_pakaian_dinas_pegawai_snapshot snap
                    WHERE snap.pengajuan_id = $1 AND snap.satker_id = $2
                    ORDER BY snap.nama_pegawai ASC
                    "#,
                    &[&pengajuan_id, &satker_code],
                )
                .await
                .map_err(|e| bad_request(&e.to_string()))?
        } else {
            client
                .query(
                    &format!(
                        r#"
                        SELECT p.nip, p.nama, p.jabatan, p.golpang, p.gol_kd, p.eselon,
                               p.jk, p.jenis_jabatan_terakhir, p.foto,
                               EXISTS (
                                   SELECT 1
                                   FROM perlengkapan.pengajuan_pakaian_dinas_pegawai_dikeluarkan d
                                   WHERE d.pengajuan_id = $1
                                     AND d.satker_id = $2
                                     AND d.nip = p.nip
                               ) AS dikeluarkan
                        FROM integrasi.mysimkari_pegawai p
                        {join}
                        WHERE {kode_satker} = $2
                        ORDER BY p.nama ASC
                        "#,
                        join = PEGAWAI_SATKER_JOIN_SQL,
                        kode_satker = PEGAWAI_KODE_SATKER_SQL,
                    ),
                    &[&pengajuan_id, &satker_code],
                )
                .await
                .map_err(|e| bad_request(&e.to_string()))?
        };
        Ok(rows)
    }

    /// Daftar pengisian: kolom kampanye + seluruh pegawai satker + ukuran yang
    /// sudah tersimpan.
    pub async fn get_roster_pengisian(
        &self,
        pengajuan_id: Uuid,
        satker_code: &str,
        scope: &SatkerScope,
    ) -> AppResult<RosterPengisian> {
        let satker = self
            .pengajuan_satker_row(pengajuan_id, satker_code, scope)
            .await?;
        let pakaian = self.list_pakaian_pengajuan(pengajuan_id).await?;
        let client = self
            .pool
            .get()
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        self.muat_roster(&**client, pengajuan_id, satker_code, &satker, pakaian)
            .await
    }

    /// Bagian [`Self::get_roster_pengisian`] yang membaca keadaan yang BISA BERUBAH (ukuran
    /// tersimpan, pegawai dan pengecualiannya, profil), dari `client` yang diberikan pemanggil:
    /// koneksi biasa, atau TRANSAKSI. Penulis yang harus memeriksa terhadap keadaan sekarang (impor
    /// Excel) memanggilnya di dalam transaksi SESUDAH mengunci baris satker; dibaca sebelum
    /// menunggu kunci, pengecualian pegawai yang commit selama menunggu tak terlihat, dan impor
    /// menghidupkan kembali pegawai itu.
    async fn muat_roster(
        &self,
        client: &impl tokio_postgres::GenericClient,
        pengajuan_id: Uuid,
        satker_code: &str,
        satker: &SatkerRow,
        pakaian: Vec<PengajuanPakaianItem>,
    ) -> AppResult<RosterPengisian> {
        let pengajuan_satker_id = satker.id;
        let aktivitas_id = satker.aktivitas_id;

        // Ukuran yang sudah tersimpan, dikelompokkan per NIP. Diambil sekali
        // lalu dipetakan di memori: satu kueri per pegawai akan menjadi ratusan
        // kueri pada satker besar.
        let rows = client
            .query(
                r#"
                SELECT psp.nip, psp.with_hijab, pu.pakaian_id, pu.ukuran
                FROM perlengkapan.pengajuan_pakaian_dinas_satker_pegawai psp
                LEFT JOIN perlengkapan.pengajuan_pakaian_dinas_satker_pegawai_ukuran pu
                       ON pu.pegawai_id = psp.id
                WHERE psp.pengajuan_satker_id = $1
                "#,
                &[&pengajuan_satker_id],
            )
            .await
            .map_err(|e| bad_request(&e.to_string()))?;

        let mut tersimpan: HashMap<String, (bool, Vec<UkuranPegawaiItem>)> = HashMap::new();
        for row in &rows {
            let nip: String = row.get("nip");
            let with_hijab: bool = row.try_get("with_hijab").unwrap_or(false);
            let entry = tersimpan.entry(nip).or_insert((with_hijab, Vec::new()));
            entry.0 = with_hijab;
            if let (Ok(Some(pakaian_id)), Ok(Some(ukuran))) = (
                row.try_get::<_, Option<Uuid>>("pakaian_id"),
                row.try_get::<_, Option<String>>("ukuran"),
            ) {
                entry.1.push(UkuranPegawaiItem { pakaian_id, ukuran });
            }
        }

        // Orangnya: dari snapshot beku bila kampanye punya satu, selain itu
        // dari kepegawaian. Sebelum V018 ini SELALU live, jadi pegawai yang
        // mutasi masuk/keluar mengubah kampanye lama. Pegawai yang baru masuk
        // satker tetap muncul pada kampanye tanpa snapshot.
        let pegawai_rows = self
            .daftar_pegawai_satker(client, pengajuan_id, satker_code, satker.roster_snapshot_at)
            .await?;

        // Ukuran yang sudah tercatat di profil tiap pegawai (halaman Ukuran),
        // diambil sekali untuk seluruh satker. Operator tidak mengetik ulang data
        // yang sudah ada di database; ia memeriksa lalu menyimpan.
        let nips: Vec<String> = pegawai_rows.iter().map(|r| r.get("nip")).collect();
        // Ukuran profil DIBACA PER SPESIFIKASI (V019): sepatu PDH dan sepatu PDL, kaos dan
        // baju, masing-masing punya ukurannya sendiri. Sebelumnya hanya satu ukuran per grup,
        // jadi kolom-kolom dalam grup yang sama mendapat saran yang sama.
        let profil_rows = client
            .query(
                "SELECT nip, with_hijab \
                 FROM perlengkapan.pegawai_pakaian_dinas WHERE nip = ANY($1)",
                &[&nips],
            )
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        let ukuran_rows = client
            .query(
                "SELECT nip, spesifikasi_id, ukuran \
                 FROM perlengkapan.pegawai_pakaian_dinas_ukuran WHERE nip = ANY($1)",
                &[&nips],
            )
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        let mut profil: HashMap<String, ProfilUkuran> = profil_rows
            .iter()
            .map(|r| {
                (
                    r.get::<_, String>("nip"),
                    ProfilUkuran {
                        per_spesifikasi: HashMap::new(),
                        with_hijab: r.try_get("with_hijab").unwrap_or(false),
                    },
                )
            })
            .collect();
        for r in &ukuran_rows {
            if let Some(p) = profil.get_mut(r.get::<_, &str>("nip")) {
                p.per_spesifikasi
                    .insert(r.get("spesifikasi_id"), r.get("ukuran"));
            }
        }

        let pegawai = pegawai_rows
            .iter()
            .map(|row| {
                let nip: String = row.get("nip");
                let simpanan = tersimpan.get(&nip);
                // A saved EMPTY form creates the participation row but no sizes.
                // Counting the row as filled hid those people from the operator
                // dialog and from both readiness counts.
                let sudah_diisi = simpanan.is_some_and(|(_, ukuran)| !ukuran.is_empty());
                let (tersimpan_hijab, ukuran) = simpanan.cloned().unwrap_or((false, Vec::new()));
                // Saran hanya untuk yang belum diisi: yang sudah diisi memakai
                // isinya sendiri.
                let saran = profil
                    .get(&nip)
                    .filter(|_| !sudah_diisi)
                    .map(|p| p.saran_untuk(&pakaian))
                    .unwrap_or_default();
                // Hijab: pilihan yang SUDAH tersimpan pada pengajuan menang,
                // termasuk saat formulirnya masih kosong — operator bisa
                // menyimpan centang lebih dulu dan ukurannya menyusul. Profil
                // hanya menjadi nilai awal bila baris partisipasinya belum ada.
                let with_hijab = match simpanan {
                    Some(_) => tersimpan_hijab,
                    None => profil.get(&nip).is_some_and(|p| p.with_hijab),
                };
                RosterPegawai {
                    sudah_diisi,
                    dikeluarkan: row.get("dikeluarkan"),
                    saran,
                    nip,
                    nama: row.get("nama"),
                    jabatan: row.try_get("jabatan").ok().flatten(),
                    pangkat: row.try_get("golpang").ok().flatten(),
                    gol_kd: row.try_get("gol_kd").ok().flatten(),
                    eselon: row.try_get("eselon").ok().flatten(),
                    // Kolom `jk` NOT NULL di sumber, tapi CHECK pada tabel
                    // pengajuan hanya menerima L/P — nilai lain ditolak saat
                    // menyimpan, bukan didiamkan menjadi baris tanpa gender.
                    jenis_kelamin: row.try_get("jk").unwrap_or_else(|_| "L".to_string()),
                    jenis: row.try_get("jenis_jabatan_terakhir").ok().flatten(),
                    foto: row.try_get("foto").ok().flatten(),
                    with_hijab,
                    hijab_tersimpan: simpanan.is_some(),
                    ukuran,
                }
            })
            .collect();

        Ok(RosterPengisian {
            pengajuan_satker_id,
            pengajuan_nama: satker.pengajuan_nama.clone(),
            satker_kode: satker_code.to_string(),
            satker_nama: satker.nama_satker.clone(),
            aktivitas_id,
            dapat_diubah: STATUS_DAPAT_DIUBAH.contains(&aktivitas_id),
            jalur_pusat: Self::satker_jalur_pusat_dengan(client, satker_code).await?,
            roster_snapshot_at: satker.roster_snapshot_at,
            pakaian,
            pegawai,
        })
    }

    /// Simpan ukuran satu pegawai.
    ///
    /// Satu transaksi: baris pegawai di-upsert, ukurannya diganti seluruhnya.
    /// Mengganti alih-alih menambah supaya menghapus pilihan benar-benar
    /// menghapusnya — kalau tidak, ukuran lama akan bertahan di laporan
    /// padahal operator sudah mengosongkannya di layar.
    pub async fn simpan_ukuran_pegawai(
        &self,
        pengajuan_id: Uuid,
        satker_code: &str,
        nip: &str,
        request: &SimpanUkuranPegawaiRequest,
        scope: &SatkerScope,
    ) -> AppResult<()> {
        let satker = self
            .pengajuan_satker_row(pengajuan_id, satker_code, scope)
            .await?;
        let pengajuan_satker_id = satker.id;
        self.pastikan_periode(pengajuan_id, true).await?;

        let mut client = self
            .pool
            .get()
            .await
            .map_err(|e| bad_request(&e.to_string()))?;

        // Identitas dibekukan dari SoT, bukan dari badan permintaan. Bila
        // kampanye punya snapshot (V018), identitasnya datang dari snapshot itu
        // supaya baris pengajuan sejalan dengan daftar yang sudah dibekukan —
        // bukan dari MySIMKARI yang mungkin sudah berubah sejak kampanye dibuat.
        let identitas = if satker.roster_snapshot_at.is_some() {
            client
                .query_opt(
                    r#"
                    SELECT nip, nama_pegawai AS nama, jabatan, pangkat AS golpang, gol_kd, eselon,
                           jenis_kelamin AS jk, jenis AS jenis_jabatan_terakhir
                    FROM perlengkapan.pengajuan_pakaian_dinas_pegawai_snapshot
                    WHERE pengajuan_id = $1 AND satker_id = $2 AND nip = $3
                    "#,
                    &[&pengajuan_id, &satker_code, &nip],
                )
                .await
                .map_err(|e| bad_request(&e.to_string()))?
        } else {
            client
                .query_opt(
                    &format!(
                        r#"
                        SELECT p.nip, p.nama, p.jabatan, p.golpang, p.gol_kd, p.eselon,
                               p.jk, p.jenis_jabatan_terakhir
                        FROM integrasi.mysimkari_pegawai p
                        {join}
                        WHERE {kode_satker} = $1 AND p.nip = $2
                        "#,
                        join = PEGAWAI_SATKER_JOIN_SQL,
                        kode_satker = PEGAWAI_KODE_SATKER_SQL,
                    ),
                    &[&satker_code, &nip],
                )
                .await
                .map_err(|e| bad_request(&e.to_string()))?
        }
        .ok_or_else(|| {
            AppError::NotFound(format!(
                "Pegawai {nip} tidak terdaftar pada satker {satker_code}"
            ))
        })?;

        let jk: String = identitas.try_get("jk").unwrap_or_else(|_| String::new());
        if jk != "L" && jk != "P" {
            return Err(bad_request(&format!(
                "Jenis kelamin pegawai {nip} tidak tercatat di data kepegawaian, \
                 sehingga ukurannya belum dapat disimpan"
            )));
        }

        let nama: String = identitas.get("nama");
        let jabatan: Option<String> = identitas.try_get("jabatan").ok().flatten();
        let pangkat: Option<String> = identitas.try_get("golpang").ok().flatten();
        let gol_kd: Option<String> = identitas.try_get("gol_kd").ok().flatten();
        let eselon: Option<String> = identitas.try_get("eselon").ok().flatten();
        let jenis: Option<String> = identitas.try_get("jenis_jabatan_terakhir").ok().flatten();

        let tx = client
            .transaction()
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        pastikan_dapat_diubah(
            kunci_baris_satker(&tx, pengajuan_satker_id).await?,
            "Pengajuan satker ini sudah diajukan, ukurannya tidak dapat diubah lagi",
        )?;
        // Pilihan hijab hanya tersimpan bila kampanye ini menawarkannya (V023): klien yang masih
        // mengirim `with_hijab: true` untuk kampanye tanpa pilihan itu tak membuat jawaban gaib.
        // Kampanye yang TIDAK lagi menawarkannya (V030 mematikan pertanyaan bawaan) tak boleh menimpa jawaban
        // yang sudah tersimpan: `None` = pertahankan nilai tersimpan pada pembaruan, `false` hanya untuk baris
        // baru. Menulis `false` di sini menghapus jawaban "Ya" pegawai tiap ukurannya diubah.
        let with_hijab: Option<bool> = if kampanye_punya_hijab(&tx, pengajuan_satker_id).await? {
            Some(request.with_hijab)
        } else {
            None
        };

        let pegawai_row = tx
            .query_opt(
                r#"
                SELECT id FROM perlengkapan.pengajuan_pakaian_dinas_satker_pegawai
                WHERE pengajuan_satker_id = $1 AND nip = $2
                "#,
                &[&pengajuan_satker_id, &nip],
            )
            .await
            .map_err(|e| bad_request(&e.to_string()))?;

        let pegawai_id: Uuid = match pegawai_row {
            Some(row) => {
                let id: Uuid = row.get("id");
                tx.execute(
                    r#"
                    UPDATE perlengkapan.pengajuan_pakaian_dinas_satker_pegawai
                    SET nama = $2, pangkat = $3, jabatan = $4, eselon = $5,
                        jenis_kelamin = $6, gol_kd = $7, jenis = $8,
                        with_hijab = COALESCE($9, with_hijab)
                    WHERE id = $1
                    "#,
                    &[
                        &id,
                        &nama,
                        &pangkat,
                        &jabatan,
                        &eselon,
                        &jk,
                        &gol_kd,
                        &jenis,
                        &with_hijab,
                    ],
                )
                .await
                .map_err(|e| bad_request(&e.to_string()))?;
                id
            }
            None => tx
                .query_one(
                    r#"
                    INSERT INTO perlengkapan.pengajuan_pakaian_dinas_satker_pegawai
                        (pengajuan_satker_id, nip, nama, pangkat, jabatan, eselon,
                         jenis_kelamin, gol_kd, jenis, with_hijab)
                    VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
                    RETURNING id
                    "#,
                    &[
                        &pengajuan_satker_id,
                        &nip,
                        &nama,
                        &pangkat,
                        &jabatan,
                        &eselon,
                        &jk,
                        &gol_kd,
                        &jenis,
                        &with_hijab.unwrap_or(false),
                    ],
                )
                .await
                .map_err(|e| bad_request(&e.to_string()))?
                .get("id"),
        };

        tx.execute(
            "DELETE FROM perlengkapan.pengajuan_pakaian_dinas_satker_pegawai_ukuran
             WHERE pegawai_id = $1",
            &[&pegawai_id],
        )
        .await
        .map_err(|e| bad_request(&e.to_string()))?;

        // Saving a size is the operator saying "this person IS in the
        // submission", so a previous "Keluarkan" no longer applies.
        tx.execute(
            "DELETE FROM perlengkapan.pengajuan_pakaian_dinas_pegawai_dikeluarkan
             WHERE pengajuan_id = $1 AND satker_id = $2 AND nip = $3",
            &[&pengajuan_id, &satker_code, &nip],
        )
        .await
        .map_err(|e| bad_request(&e.to_string()))?;

        // Aturan grup, dimuat sekali per grup yang muncul di permintaan ini.
        let mut aturan: HashMap<String, (UkuranGrup, Vec<String>)> = HashMap::new();

        for item in &request.ukuran {
            if item.ukuran.trim().is_empty() {
                continue;
            }
            // Kolom harus milik pengajuan ini. Tanpa penjagaan ini sebuah
            // `pakaian_id` dari kampanye lain akan tersimpan dan muncul di
            // laporan kampanye yang salah. Grup ukuran kolom itu (yang DISALIN ke kolom
            // kampanye saat dibuat) ikut dibaca di sini untuk memeriksa nilainya.
            let milik = tx
                .query_opt(
                    "SELECT spesifikasi_nama, spesifikasi_ukuran_group, subspesifikasi_gender
                     FROM perlengkapan.pengajuan_pakaian_dinas_pakaian
                     WHERE id = $1 AND pengajuan_id = $2",
                    &[&item.pakaian_id, &pengajuan_id],
                )
                .await
                .map_err(|e| bad_request(&e.to_string()))?
                .ok_or_else(|| {
                    bad_request("Ada ukuran yang menunjuk jenis pakaian di luar pengajuan ini")
                })?;
            let nama_kolom: String = milik.get("spesifikasi_nama");
            let grup_kolom: String = milik.get("spesifikasi_ukuran_group");
            // Kolom khusus satu gender (mis. Hijab) hanya berlaku untuk gender itu: aturan yang sama dengan
            // layar, impor Excel, dan laporan. Tanpa ini klien yang menyimpan langsung bisa menulis jawaban
            // untuk pegawai yang kolomnya tidak berlaku.
            let gender_kolom: Option<String> =
                milik.try_get("subspesifikasi_gender").ok().flatten();
            if let Some(g) = gender_kolom.as_deref()
                && matches!(g, "L" | "P")
                && g != jk
            {
                return Err(bad_request(&format!(
                    "{nama_kolom}: kolom ini tidak berlaku untuk pegawai {}",
                    if jk == "L" { "laki-laki" } else { "perempuan" }
                )));
            }
            // Aturan yang sama dengan profil: pilihan harus dari daftar grupnya, teks dibatasi
            // panjangnya. Grup yang sudah tak ada (kolom kampanye lama) dilewati, bukan ditolak:
            // kampanye itu sah ketika dibuat.
            if !aturan.contains_key(&grup_kolom) {
                // Kunci bersama sebelum daftar dibaca: lihat `kunci_grup_bersama`.
                kunci_grup_bersama(&tx, std::slice::from_ref(&grup_kolom)).await?;
                aturan.extend(aturan_grup(&tx, std::slice::from_ref(&grup_kolom)).await?);
            }
            let ukuran_sah = match aturan.get(&grup_kolom) {
                Some((grup, daftar)) => validasi_ukuran(grup, daftar, &item.ukuran)
                    .map_err(|e| bad_request(&format!("{nama_kolom}: {e}")))?,
                None => item.ukuran.trim().to_string(),
            };
            tx.execute(
                r#"
                INSERT INTO perlengkapan.pengajuan_pakaian_dinas_satker_pegawai_ukuran
                    (pengajuan_satker_id, pegawai_id, pakaian_id, ukuran)
                VALUES ($1, $2, $3, $4)
                "#,
                &[
                    &pengajuan_satker_id,
                    &pegawai_id,
                    &item.pakaian_id,
                    &ukuran_sah,
                ],
            )
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        }

        // Kegagalan COMMIT sendiri tak boleh 4xx: layar membaca 4xx pada endpoint ini sebagai "tak ada
        // yang tertulis", sedangkan commit yang terputus di tengah jalan bisa saja sudah mendarat.
        tx.commit()
            .await
            .map_err(|e| AppError::Internal(format!("commit ukuran pegawai gagal: {e}")))?;
        Ok(())
    }

    /// Bahan templat Excel: roster (kolom dan pegawai dengan ukurannya) dan aturan tiap grup ukuran
    /// yang dipakai kolomnya. Dibaca dengan lingkup baca yang sama dengan layar pengisian.
    pub async fn siapkan_template_ukuran(
        &self,
        pengajuan_id: Uuid,
        satker_code: &str,
        scope: &SatkerScope,
    ) -> AppResult<(RosterPengisian, HashMap<String, (UkuranGrup, Vec<String>)>)> {
        let roster = self
            .get_roster_pengisian(pengajuan_id, satker_code, scope)
            .await?;
        let client = self
            .pool
            .get()
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        let aturan = aturan_grup(&client, &kode_grup_roster(&roster)).await?;
        Ok((roster, aturan))
    }

    /// Terapkan berkas Excel pengisian: SEMUA diperiksa lebih dulu, lalu ditulis dalam satu
    /// transaksi, atau tak satu pun ditulis (lihat `impor_ukuran`).
    ///
    /// Pemeriksaan terjadi DI DALAM transaksi, sesudah baris satker dikunci dan daftar ukuran
    /// dibaca di bawah kunci bersama grup — urutan yang sama dengan penyimpanan per pegawai, jadi
    /// tak ada ukuran yang lolos terhadap daftar yang sedang dihapus, dan tak ada tulisan yang
    /// mendarat pada pengajuan yang baru saja diajukan.
    pub async fn impor_ukuran(
        &self,
        pengajuan_id: Uuid,
        satker_code: &str,
        lembar: &[BarisLembar],
        penanda: Option<&Penanda>,
        scope: &SatkerScope,
    ) -> AppResult<HasilImporUkuran> {
        // Lingkup TULIS (`own_satker_from_claims`) sudah diterapkan pemanggil lewat `scope`. Di sini
        // hanya baris satkernya yang dicari (untuk ID-nya); roster DIBACA NANTI, di dalam transaksi.
        let satker = self
            .pengajuan_satker_row(pengajuan_id, satker_code, scope)
            .await?;
        self.pastikan_periode(pengajuan_id, true).await?;
        let pesan_terkunci =
            "Pengajuan satker ini sudah diajukan, ukurannya tidak dapat diubah lagi";
        let pakaian = self.list_pakaian_pengajuan(pengajuan_id).await?;

        let mut client = self
            .pool
            .get()
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        let tx = client
            .transaction()
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        // KUNCI dulu, baru baca. Roster yang dibaca sebelum menunggu kunci tidak melihat penulis
        // lain yang commit selama menunggu (mis. pengecualian pegawai, yang menghapus ukuran dan
        // baris partisipasinya lalu mencatat pengecualian): impor lalu memeriksa terhadap pegawai
        // yang menurutnya masih aktif dan menghidupkan kembali baris partisipasinya, sehingga
        // pengecualian dan partisipasi hidup berdampingan dan laporan pengadaan menghitungnya.
        // Setelah kunci dipegang, tak ada penulis lain yang dapat commit ke satker ini, jadi apa
        // yang dibaca di bawah ini adalah yang akan ditimpa.
        pastikan_dapat_diubah(kunci_baris_satker(&tx, satker.id).await?, pesan_terkunci)?;
        let roster = self
            .muat_roster(&*tx, pengajuan_id, satker_code, &satker, pakaian)
            .await?;
        let grup = kode_grup_roster(&roster);
        kunci_grup_bersama(&tx, &grup).await?;
        let aturan = aturan_grup(&tx, &grup).await?;

        let periksa = periksa_impor(lembar, penanda, &roster, &aturan);
        let hasil = |diterapkan: bool| HasilImporUkuran {
            diterapkan,
            baris_dibaca: periksa.baris_dibaca,
            pegawai_diperbarui: if diterapkan { periksa.diubah.len() } else { 0 },
            pegawai_tetap: periksa.tetap,
            galat: periksa.galat.clone(),
            galat_total: periksa.galat_total,
        };
        if periksa.galat_total > 0 {
            // `tx` dibuang tanpa commit: tak ada yang tertulis.
            return Ok(hasil(false));
        }

        let orang: HashMap<&str, &RosterPegawai> =
            roster.pegawai.iter().map(|p| (p.nip.as_str(), p)).collect();
        // `with_hijab` pada baris yang berubah bisa berasal dari saran profil (bukan dari berkas):
        // pada kampanye tanpa pilihan hijab ia tak boleh tertulis sebagai jawaban, dan jawaban yang sudah
        // tersimpan dipertahankan (`None`).
        let hijab_berlaku = ada_pilihan_hijab(&roster.pakaian);
        // Satu kelompok pernyataan SQL untuk SEMUA pegawai yang berubah, bukan beberapa pernyataan per pegawai:
        // Kejaksaan Agung punya 5.649 pegawai, dan sekitar enam putaran ke basis data untuk tiap orang berarti
        // puluhan ribu pernyataan di dalam satu transaksi yang memegang kunci satker (diukur: 19 detik di mesin
        // uji), sedangkan proksi menunggu jawabannya paling lama 60 detik.
        let mut perubahan: Vec<PerubahanUkuran<'_>> = Vec::new();
        for p in &periksa.diubah {
            let Some(identitas) = orang.get(p.nip.as_str()) else {
                continue; // tak mungkin: pemeriksa hanya meloloskan NIP dari roster ini
            };
            perubahan.push(PerubahanUkuran {
                pegawai: identitas,
                with_hijab: hijab_berlaku.then_some(p.with_hijab),
                ukuran: &p.ukuran,
            });
        }
        tulis_ukuran_banyak(&tx, roster.pengajuan_satker_id, &perubahan).await?;
        tx.commit().await.map_err(|e| bad_request(&e.to_string()))?;
        Ok(hasil(true))
    }

    /// Keluarkan satu pegawai dari pengajuan.
    ///
    /// Untuk yang memang tidak memerlukan pakaian dinas. Barisnya dihapus, bukan
    /// ditandai, supaya laporan tidak perlu tahu soal penanda dan tidak ada
    /// pegawai berukuran kosong yang ikut terhitung.
    pub async fn hapus_pegawai_dari_pengajuan(
        &self,
        pengajuan_id: Uuid,
        satker_code: &str,
        nip: &str,
        scope: &SatkerScope,
    ) -> AppResult<()> {
        self.hapus_pegawai_dari_pengajuan_dengan_jeda(
            pengajuan_id,
            satker_code,
            nip,
            scope,
            std::future::ready(()),
        )
        .await
    }

    /// [`Self::hapus_pegawai_dari_pengajuan`] dengan celah uji: `jeda` berjalan sesudah SEMUA
    /// tulisan dan sebelum commit, saat kunci baris satker masih dipegang. Tes memakainya untuk
    /// membuktikan apa yang dilihat penulis lain (impor Excel) yang menunggu kunci itu: ia harus
    /// membaca keadaan SESUDAH commit ini, bukan keadaan yang dibacanya sebelum menunggu.
    pub async fn hapus_pegawai_dari_pengajuan_dengan_jeda(
        &self,
        pengajuan_id: Uuid,
        satker_code: &str,
        nip: &str,
        scope: &SatkerScope,
        jeda: impl std::future::Future<Output = ()>,
    ) -> AppResult<()> {
        let satker = self
            .pengajuan_satker_row(pengajuan_id, satker_code, scope)
            .await?;
        let pengajuan_satker_id = satker.id;
        self.pastikan_periode(pengajuan_id, true).await?;
        let mut client = self
            .pool
            .get()
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        let tx = client
            .transaction()
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        pastikan_dapat_diubah(
            kunci_baris_satker(&tx, pengajuan_satker_id).await?,
            "Pengajuan satker ini sudah diajukan, isinya tidak dapat diubah lagi",
        )?;
        tx.execute(
            r#"
            DELETE FROM perlengkapan.pengajuan_pakaian_dinas_satker_pegawai_ukuran
            WHERE pegawai_id IN (
                SELECT id FROM perlengkapan.pengajuan_pakaian_dinas_satker_pegawai
                WHERE pengajuan_satker_id = $1 AND nip = $2
            )
            "#,
            &[&pengajuan_satker_id, &nip],
        )
        .await
        .map_err(|e| bad_request(&e.to_string()))?;
        tx.execute(
            "DELETE FROM perlengkapan.pengajuan_pakaian_dinas_satker_pegawai
             WHERE pengajuan_satker_id = $1 AND nip = $2",
            &[&pengajuan_satker_id, &nip],
        )
        .await
        .map_err(|e| bad_request(&e.to_string()))?;
        // The roster (frozen or live) still names this person. Record the
        // exclusion so readiness stops counting them as "belum mengisi" and the
        // roster list stops offering them.
        tx.execute(
            "INSERT INTO perlengkapan.pengajuan_pakaian_dinas_pegawai_dikeluarkan
                 (pengajuan_id, satker_id, nip)
             VALUES ($1, $2, $3)
             ON CONFLICT (pengajuan_id, satker_id, nip) DO NOTHING",
            &[&pengajuan_id, &satker_code, &nip],
        )
        .await
        .map_err(|e| bad_request(&e.to_string()))?;
        jeda.await;
        tx.commit().await.map_err(|e| bad_request(&e.to_string()))?;
        Ok(())
    }

    /// Masukkan kembali pegawai yang sebelumnya dikeluarkan. Hanya pengecualian
    /// yang dihapus: ukurannya tetap kosong sampai operator mengisinya, jadi
    /// orang itu kembali muncul sebagai "belum mengisi" — persis seperti
    /// sebelum ia dikeluarkan.
    pub async fn masukkan_kembali_pegawai(
        &self,
        pengajuan_id: Uuid,
        satker_code: &str,
        nip: &str,
        scope: &SatkerScope,
    ) -> AppResult<()> {
        let satker = self
            .pengajuan_satker_row(pengajuan_id, satker_code, scope)
            .await?;
        let pengajuan_satker_id = satker.id;
        self.pastikan_periode(pengajuan_id, true).await?;
        let mut client = self
            .pool
            .get()
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        let tx = client
            .transaction()
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        pastikan_dapat_diubah(
            kunci_baris_satker(&tx, pengajuan_satker_id).await?,
            "Pengajuan satker ini sudah diajukan, isinya tidak dapat diubah lagi",
        )?;
        let kembali = tx
            .execute(
                "DELETE FROM perlengkapan.pengajuan_pakaian_dinas_pegawai_dikeluarkan
                 WHERE pengajuan_id = $1 AND satker_id = $2 AND nip = $3",
                &[&pengajuan_id, &satker_code, &nip],
            )
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        if kembali == 0 {
            return Err(AppError::NotFound(format!(
                "Pegawai {nip} tidak sedang dikeluarkan dari pengajuan ini"
            )));
        }
        tx.commit().await.map_err(|e| bad_request(&e.to_string()))?;
        Ok(())
    }
}

/// Serialise everything that writes one satker's roster (saving a size,
/// excluding an employee, putting them back) and return the stage read **under
/// that lock**. Without it a save and an exclusion for the same NIP can both
/// commit — leaving a size row AND an exclusion, so the person is hidden from
/// the roster yet still counted in the procurement recap.
///
/// The stage comes from the locked row, not from the caller's earlier read:
/// a submit that commits while this request waits for the lock would otherwise
/// let the write land on a roster that is already frozen.
async fn kunci_baris_satker(
    tx: &tokio_postgres::Transaction<'_>,
    pengajuan_satker_id: Uuid,
) -> AppResult<i32> {
    tx.query_opt(
        "SELECT aktivitas_id FROM perlengkapan.pengajuan_pakaian_dinas_satker
         WHERE id = $1 FOR UPDATE",
        &[&pengajuan_satker_id],
    )
    .await
    .map_err(|e| bad_request(&e.to_string()))?
    .map(|row| row.get("aktivitas_id"))
    .ok_or_else(|| AppError::NotFound("Pengajuan satker tidak ditemukan".to_string()))
}

/// Kampanye pengajuan-satker ini memuat setidaknya satu pakaian dari jenis yang menawarkan pilihan
/// hijab (V023). Dibaca dari salinan di pakaian kampanye, bukan dari referensi yang bisa berubah.
async fn kampanye_punya_hijab(
    tx: &tokio_postgres::Transaction<'_>,
    pengajuan_satker_id: Uuid,
) -> AppResult<bool> {
    let row = tx
        .query_one(
            "SELECT EXISTS (
                 SELECT 1
                 FROM perlengkapan.pengajuan_pakaian_dinas_pakaian pk
                 JOIN perlengkapan.pengajuan_pakaian_dinas_satker ps ON ps.pengajuan_id = pk.pengajuan_id
                 WHERE ps.id = $1 AND pk.jenis_ada_pilihan_hijab
             ) AS ada",
            &[&pengajuan_satker_id],
        )
        .await
        .map_err(|e| bad_request(&e.to_string()))?;
    Ok(row.get("ada"))
}

/// Refuse a roster write once the satker's stage has moved past editing.
///
/// Called with the stage [`kunci_baris_satker`] just read, inside the same
/// transaction as the write it guards.
fn pastikan_dapat_diubah(aktivitas_id: i32, pesan: &str) -> AppResult<()> {
    if STATUS_DAPAT_DIUBAH.contains(&aktivitas_id) {
        Ok(())
    } else {
        Err(bad_request(pesan))
    }
}

/// Kode grup ukuran yang dipakai kolom-kolom roster (huruf besar, tanpa kembar).
fn kode_grup_roster(roster: &RosterPengisian) -> Vec<String> {
    let mut kode: Vec<String> = roster
        .pakaian
        .iter()
        .map(|p| p.spesifikasi_ukuran_group.to_uppercase())
        .collect();
    kode.sort();
    kode.dedup();
    kode
}

/// Satu pegawai yang berubah menurut berkas: identitasnya dari roster, `with_hijab` yang akan ditulis (`None` =
/// pertahankan yang tersimpan), dan ukuran barunya per pakaian.
struct PerubahanUkuran<'a> {
    pegawai: &'a RosterPegawai,
    with_hijab: Option<bool>,
    ukuran: &'a [(Uuid, String)],
}

/// Tulis ukuran banyak pegawai sekaligus (impor Excel): baris pegawai diperbarui bila sudah ada pada satker ini
/// dan dibuat bila belum, dan ukuran lama orang itu diganti seluruhnya, dalam beberapa pernyataan SQL berapa pun
/// jumlah orangnya.
///
/// Per kelompok `KELOMPOK` orang: satu UPDATE atas yang sudah ada, satu INSERT untuk yang belum, satu DELETE
/// ukuran lama, satu INSERT ukuran baru. NIP yang muncul dua kali dalam satu panggilan dipakai sekali (yang
/// terakhir menang), karena pemeriksa tak pernah meloloskannya dan UPDATE ... FROM tak menentukan mana yang dipakai.
async fn tulis_ukuran_banyak(
    tx: &tokio_postgres::Transaction<'_>,
    pengajuan_satker_id: Uuid,
    perubahan: &[PerubahanUkuran<'_>],
) -> AppResult<()> {
    const KELOMPOK: usize = 2_000;
    let mut terakhir: HashMap<&str, usize> = HashMap::new();
    for (i, p) in perubahan.iter().enumerate() {
        terakhir.insert(p.pegawai.nip.as_str(), i);
    }
    let unik: Vec<&PerubahanUkuran<'_>> = perubahan
        .iter()
        .enumerate()
        .filter(|(i, p)| terakhir.get(p.pegawai.nip.as_str()) == Some(i))
        .map(|(_, x)| x)
        .collect();

    for kelompok in unik.chunks(KELOMPOK) {
        let nip: Vec<&str> = kelompok.iter().map(|k| k.pegawai.nip.as_str()).collect();
        let nama: Vec<&str> = kelompok.iter().map(|k| k.pegawai.nama.as_str()).collect();
        let pangkat: Vec<Option<&str>> = kelompok
            .iter()
            .map(|k| k.pegawai.pangkat.as_deref())
            .collect();
        let jabatan: Vec<Option<&str>> = kelompok
            .iter()
            .map(|k| k.pegawai.jabatan.as_deref())
            .collect();
        let eselon: Vec<Option<&str>> = kelompok
            .iter()
            .map(|k| k.pegawai.eselon.as_deref())
            .collect();
        let jk: Vec<String> = kelompok
            .iter()
            .map(|k| k.pegawai.jenis_kelamin.to_uppercase())
            .collect();
        let gol: Vec<Option<&str>> = kelompok
            .iter()
            .map(|k| k.pegawai.gol_kd.as_deref())
            .collect();
        let jenis: Vec<Option<&str>> = kelompok
            .iter()
            .map(|k| k.pegawai.jenis.as_deref())
            .collect();
        let hijab: Vec<Option<bool>> = kelompok.iter().map(|k| k.with_hijab).collect();

        // Yang sudah punya baris pada satker ini: diperbarui, dan id-nya dikembalikan.
        let ada = tx
            .query(
                "UPDATE perlengkapan.pengajuan_pakaian_dinas_satker_pegawai psp
                    SET nama = t.nama, pangkat = t.pangkat, jabatan = t.jabatan, eselon = t.eselon,
                        jenis_kelamin = t.jk, gol_kd = t.gol, jenis = t.jenis,
                        with_hijab = COALESCE(t.hijab, psp.with_hijab)
                   FROM unnest($2::text[], $3::text[], $4::text[], $5::text[], $6::text[], $7::text[], $8::text[],
                               $9::text[], $10::bool[])
                        AS t(nip, nama, pangkat, jabatan, eselon, jk, gol, jenis, hijab)
                  WHERE psp.pengajuan_satker_id = $1 AND psp.nip = t.nip
              RETURNING psp.nip, psp.id",
                &[&pengajuan_satker_id, &nip, &nama, &pangkat, &jabatan, &eselon, &jk, &gol, &jenis, &hijab],
            )
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        let mut id_pegawai: HashMap<String, Uuid> = ada
            .iter()
            .map(|r| (r.get::<_, String>("nip"), r.get::<_, Uuid>("id")))
            .collect();

        // Yang belum: dibuat (with_hijab dari berkas, atau false bila kampanye tak menawarkannya).
        let belum: Vec<usize> = (0..kelompok.len())
            .filter(|i| !id_pegawai.contains_key(nip[*i]))
            .collect();
        if !belum.is_empty() {
            let pilih = |f: &dyn Fn(usize) -> Option<String>| -> Vec<Option<String>> {
                belum.iter().map(|i| f(*i)).collect()
            };
            let n_nip: Vec<&str> = belum.iter().map(|i| nip[*i]).collect();
            let n_nama: Vec<&str> = belum.iter().map(|i| nama[*i]).collect();
            let n_pangkat = pilih(&|i| pangkat[i].map(str::to_string));
            let n_jabatan = pilih(&|i| jabatan[i].map(str::to_string));
            let n_eselon = pilih(&|i| eselon[i].map(str::to_string));
            let n_jk: Vec<&str> = belum.iter().map(|i| jk[*i].as_str()).collect();
            let n_gol = pilih(&|i| gol[i].map(str::to_string));
            let n_jenis = pilih(&|i| jenis[i].map(str::to_string));
            let n_hijab: Vec<bool> = belum.iter().map(|i| hijab[*i].unwrap_or(false)).collect();
            let baru = tx
                .query(
                    "INSERT INTO perlengkapan.pengajuan_pakaian_dinas_satker_pegawai
                         (pengajuan_satker_id, nip, nama, pangkat, jabatan, eselon, jenis_kelamin, gol_kd, jenis, with_hijab)
                     SELECT $1, t.nip, t.nama, t.pangkat, t.jabatan, t.eselon, t.jk, t.gol, t.jenis, t.hijab
                       FROM unnest($2::text[], $3::text[], $4::text[], $5::text[], $6::text[], $7::text[], $8::text[],
                                   $9::text[], $10::bool[])
                            AS t(nip, nama, pangkat, jabatan, eselon, jk, gol, jenis, hijab)
                 RETURNING nip, id",
                    &[&pengajuan_satker_id, &n_nip, &n_nama, &n_pangkat, &n_jabatan, &n_eselon, &n_jk, &n_gol, &n_jenis, &n_hijab],
                )
                .await
                .map_err(|e| bad_request(&e.to_string()))?;
            for r in &baru {
                id_pegawai.insert(r.get::<_, String>("nip"), r.get::<_, Uuid>("id"));
            }
        }

        // Ukuran lama semua orang di kelompok ini diganti seluruhnya (yang tak diisi berkas tak lagi tersimpan,
        // sama dengan yang dilakukan per pegawai).
        let semua_id: Vec<Uuid> = nip
            .iter()
            .filter_map(|n| id_pegawai.get(*n).copied())
            .collect();
        tx.execute(
            "DELETE FROM perlengkapan.pengajuan_pakaian_dinas_satker_pegawai_ukuran WHERE pegawai_id = ANY($1::uuid[])",
            &[&semua_id],
        )
        .await
        .map_err(|e| bad_request(&e.to_string()))?;
        let mut u_pegawai: Vec<Uuid> = Vec::new();
        let mut u_pakaian: Vec<Uuid> = Vec::new();
        let mut u_ukuran: Vec<&str> = Vec::new();
        for (i, k) in kelompok.iter().enumerate() {
            let Some(id) = id_pegawai.get(nip[i]) else {
                continue;
            };
            for (pakaian_id, nilai) in k.ukuran.iter() {
                u_pegawai.push(*id);
                u_pakaian.push(*pakaian_id);
                u_ukuran.push(nilai.as_str());
            }
        }
        if !u_pegawai.is_empty() {
            tx.execute(
                "INSERT INTO perlengkapan.pengajuan_pakaian_dinas_satker_pegawai_ukuran
                     (pengajuan_satker_id, pegawai_id, pakaian_id, ukuran)
                 SELECT $1, t.pegawai_id, t.pakaian_id, t.ukuran
                   FROM unnest($2::uuid[], $3::uuid[], $4::text[]) AS t(pegawai_id, pakaian_id, ukuran)",
                &[&pengajuan_satker_id, &u_pegawai, &u_pakaian, &u_ukuran],
            )
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        }
    }
    Ok(())
}

/// Baris satker satu pengajuan, apa yang dibutuhkan pemanggilnya.
///
/// `roster_snapshot_at` menentukan dari mana daftar pegawai dibaca (V018):
/// `Some` = snapshot beku kampanye, `None` = live dari MySIMKARI.
struct SatkerRow {
    id: Uuid,
    aktivitas_id: i32,
    nama_satker: Option<String>,
    pengajuan_nama: String,
    roster_snapshot_at: Option<DateTime<Utc>>,
}

/// What a pegawai's own profile (the Ukuran page) already says about their sizes: one size
/// per pakaian SPESIFIKASI (V019), not one per size group.
struct ProfilUkuran {
    per_spesifikasi: HashMap<Uuid, String>,
    with_hijab: bool,
}

impl ProfilUkuran {
    /// The profile's size for each campaign column, by the column's spesifikasi. A column whose
    /// spesifikasi the profile has no size for gets no suggestion, and so does an empty size.
    fn saran_untuk(&self, kolom: &[PengajuanPakaianItem]) -> Vec<UkuranPegawaiItem> {
        kolom
            .iter()
            .filter_map(|item| {
                let ukuran = self.per_spesifikasi.get(&item.spesifikasi_id)?.trim();
                (!ukuran.is_empty()).then(|| UkuranPegawaiItem {
                    pakaian_id: item.id,
                    ukuran: ukuran.to_string(),
                })
            })
            .collect()
    }
}
