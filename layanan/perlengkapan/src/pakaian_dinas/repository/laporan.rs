use super::PakaianDinasRepository;
use crate::pakaian_dinas::models::*;
use crate::shared::error::{AppResult, bad_request};
use crate::shared::satker_scope::SatkerScope;
use tokio_postgres::types::ToSql;
use uuid::Uuid;

/// Satker whose submission has reached `Selesai`: approved by the Validator Pusat, the end of
/// the chain. The campaign list reports how many satker are there (`satker_selesai`) next to how
/// many have submitted (`satker_diajukan`), so the page can say how final the numbers are.
pub(crate) const AKTIVITAS_SELESAI: i32 = AktivitasStatus::Selesai as i32;

/// The participation statuses a laporan counts: a satker whose operator has SUBMITTED its sizes
/// and whose submission still stands — waiting at a validator or already approved.
///
/// Every laporan query used to count only `Selesai`. That was a deliberate guard (a recap is a
/// procurement figure; sizes still being revised should not be ordered against), but it hid
/// everything until the very last approval: for most of a campaign's life the recap and the
/// employee list came back small or empty, and the people whose job is to read them could not see
/// the data they had asked the satker to enter. The rule is now: **submitted counts**. Two
/// things keep the old guard's intent:
///
/// * what is NOT counted is what is still in flux — `Input` (not submitted yet), the three
///   `Revisi*` states and `Ditolak` (a validator sent it back, so the operator is changing it);
/// * the page says how final the figures are — the campaign carries `satker_diajukan` and
///   `satker_selesai` out of `total_satker`, and every employee row carries its satker's status.
pub(crate) const AKTIVITAS_DIAJUKAN: [i32; 5] = [
    AktivitasStatus::SubmitToValidator as i32,
    AktivitasStatus::SubmitToValidatorWilayah as i32,
    AktivitasStatus::SubmitToPusat as i32,
    AktivitasStatus::SubmitToPusatFromWilayah as i32,
    AktivitasStatus::Selesai as i32,
];

/// [`AKTIVITAS_DIAJUKAN`] as the inside of an SQL `IN (…)` list. The values are integer constants
/// from [`AktivitasStatus`], never request input, so interpolating them is not an injection
/// surface; they are interpolated rather than bound because the same list is spelled in several
/// query strings, each with its own parameter numbering.
pub(crate) fn aktivitas_diajukan_sql() -> String {
    AKTIVITAS_DIAJUKAN
        .iter()
        .map(i32::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

/// A satker's name for a REPORT block, with the stage its submission is at whenever the numbers in
/// the block are not final. An export is a file that leaves the application: "KEJARI X" printed
/// over figures still waiting for a validator reads exactly like one printed over approved
/// figures, so the heading itself says which it is.
///
/// * approved (`Selesai`): the plain name, as before;
/// * submitted but not approved yet: `NAME — <stage> (belum disetujui)`;
/// * not counted at all (not submitted, or sent back): `NAME — <stage> (belum mengajukan, tidak
///   dihitung)`.
pub(crate) fn nama_dengan_tahap(nama: &str, aktivitas_id: i32) -> String {
    if aktivitas_id == AKTIVITAS_SELESAI {
        return nama.to_string();
    }
    let tahap = AktivitasStatus::from_i32(aktivitas_id)
        .map(|s| s.label().to_string())
        .unwrap_or_else(|| aktivitas_id.to_string());
    if AKTIVITAS_DIAJUKAN.contains(&aktivitas_id) {
        format!("{nama} — {tahap} (belum disetujui)")
    } else {
        format!("{nama} — {tahap} (belum mengajukan, tidak dihitung)")
    }
}

/// What a Daftar export reads that depends on the workflow stage: the coverage, the satker blocks
/// (with their stage in the name) and the employee rows — all from ONE view of the database.
#[derive(Debug)]
pub struct SnapshotDaftar {
    pub cakupan: CakupanLaporan,
    pub satker_names: Vec<String>,
    pub rows: Vec<DaftarLongRow>,
}

/// The same for a Rekap export.
#[derive(Debug)]
pub struct SnapshotRekap {
    pub cakupan: CakupanLaporan,
    pub satker_names: Vec<String>,
    pub rows: Vec<RekapLongRow>,
}

/// How much of a campaign a report covers (see `get_laporan_cakupan`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CakupanLaporan {
    pub total: i64,
    pub diajukan: i64,
    pub selesai: i64,
}

impl CakupanLaporan {
    /// The sentence printed in an export's header. Always printed, final or not, so a reader never
    /// has to infer from its absence that the numbers are complete.
    pub fn pernyataan(&self) -> String {
        if self.total == 0 {
            return "belum ada satker yang ditetapkan untuk pengajuan ini".to_string();
        }
        if self.selesai == self.total {
            return format!(
                "seluruh {} satker sudah Selesai (disetujui Validator Pusat); angka ini final",
                self.total
            );
        }
        format!(
            "{} dari {} satker sudah mengajukan, {} di antaranya sudah disetujui Validator Pusat. \
             ANGKA BELUM FINAL: satker yang belum mengajukan atau sedang direvisi tidak terhitung, \
             dan yang belum disetujui masih bisa berubah",
            self.diajukan, self.total, self.selesai
        )
    }
}

/// MySIMKARI code of the Kejaksaan Agung, the heading of a national report.
const PUSAT_SATKER_CODE: &str = "0100000";

/// How a `jenis_pakaian_id` predicate has to be written, which depends on
/// whether the clothing-item tables are in scope for the query being built.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum JenisPakaianPredicate {
    /// The query INNER JOINs `..._pakaian pp`, so the column is addressable
    /// directly and the predicate also narrows what is aggregated.
    Column,
    /// The query either does not join the item tables at all — the daftar
    /// COUNT joins only `psp`/`ps` — or LEFT JOINs them. A `pp.` predicate
    /// would be an unknown identifier in the first case, and in the second it
    /// would silently turn the LEFT JOIN into an inner one. Match on the
    /// pegawai row instead, which is valid in both.
    ExistsOnPegawai,
}

/// Resolved names for the id-shaped laporan filters, shown in the header of an
/// exported report so the reader can tell what it was narrowed by.
#[derive(Debug, Default, Clone)]
pub struct LaporanFilterLabels {
    pub satker: Option<String>,
    pub jenis_pakaian: Option<String>,
    /// Nama Kejaksaan Tinggi penaung (atau "Di luar Kejati (pusat)").
    pub wilayah: Option<String>,
}

/// What [`push_laporan_filters`] bound, for callers that need to reference a
/// value a second time.
pub(crate) struct LaporanFilterSql {
    /// Next free placeholder index.
    pub next_idx: usize,
    /// Placeholder carrying `jenis_pakaian_id`, when the filter set it. The
    /// daftar queries reuse it in their `LEFT JOIN … pp` ON clause so the
    /// per-group size columns show the selected clothing type only.
    pub jenis_pakaian_idx: Option<usize>,
}

/// Predikat tingkat SATKER KERJA atas baris `ps` (`pengajuan_pakaian_dinas_satker`), dan hanya itu: lingkup
/// peran pemanggil, lalu `satker_id`, lalu `wilayah` (Kejati penaung, atau `pusat`). Semuanya MEMPERSEMPIT;
/// lingkup dipasang lebih dulu dan tak bisa diperluas oleh dua yang lain.
///
/// Dipakai TIGA kueri: baris pegawai (lewat [`push_laporan_filters`]), daftar satker (judul blok dan baris
/// rekap), dan cakupan di kepala ekspor. Tiga kueri itu harus menjawab tentang satker yang SAMA; ketika dua
/// di antaranya hanya mengenal lingkup dan `satker_id`, mengekspor satu wilayah dengan "Semua Satker"
/// mencetak satker wilayah lain sebagai kosong dan menghitungnya dalam kalimat cakupan (temuan review
/// #1205). Sengaja TANPA predikat tingkat pegawai (eselon, jenis kelamin, ...): satker yang belum punya
/// pegawai yang cocok tetap satker pengajuan, dan kueri daftar satker dan cakupan tak membaca `psp`.
pub(crate) fn push_filter_satker(
    sql: &mut String,
    params: &mut Vec<Box<dyn ToSql + Sync + Send>>,
    filter: &LaporanFilter,
    scope: &SatkerScope,
) {
    if let Some(cond) = scope.push_condition("ps.satker_id", params) {
        sql.push_str(&format!(" AND {cond}"));
    }
    if let Some(ref satker_id) = filter.satker_id {
        params.push(Box::new(satker_id.clone()));
        sql.push_str(&format!(" AND ps.satker_id = ${}", params.len()));
    }
    // Wilayah (Kejati penaung) memakai definisi lingkup yang sama dengan `scope`, jadi satu sumber
    // kebenaran untuk "satker ini di bawah Kejati mana".
    if let Some(ref wilayah) = filter.wilayah {
        let wilayah = wilayah.trim();
        if wilayah.eq_ignore_ascii_case(WILAYAH_PUSAT) {
            sql.push_str(
                " AND NOT EXISTS (SELECT 1 FROM integrasi.v_satker_wilayah vw \
                 WHERE vw.kode_satker = ps.satker_id)",
            );
        } else if let Some(cond) =
            SatkerScope::WilayahKode(wilayah.to_string()).push_condition("ps.satker_id", params)
        {
            sql.push_str(&format!(" AND {cond}"));
        }
    }
}

/// Nama untuk ditampilkan: namanya bila ada dan tidak kosong, selain itu kodenya. `nama_satker` dan
/// `wilayah_nama` boleh NULL (MySIMKARI mengirim satker tanpa nama, dan view menurunkan nama wilayah dari
/// baris Kejati itu). Membacanya sebagai `String` membuat proses MATI (profil rilis `panic = "abort"`)
/// pada ekspor wilayah yang pilihannya sengaja dibuat berlabel kode di layar (temuan review #1205).
pub(crate) fn nama_atau_kode(nama: Option<String>, kode: &str) -> String {
    nama.map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| kode.to_string())
}

/// Nama Kejati menurut `wilayah_code`, atau kodenya bila namanya tak ada. SATU tempat untuk label filter
/// dan judul laporan, supaya keduanya tak bisa berselisih.
pub(crate) async fn nama_wilayah<C: deadpool_postgres::GenericClient>(
    client: &C,
    kode: &str,
) -> AppResult<String> {
    let row = client
        .query_opt(
            "SELECT wilayah_nama FROM integrasi.v_satker_wilayah \
             WHERE wilayah_code = $1 LIMIT 1",
            &[&kode],
        )
        .await
        .map_err(|e| bad_request(&e.to_string()))?;
    Ok(nama_atau_kode(
        row.and_then(|r| r.get::<_, Option<String>>("wilayah_nama")),
        kode,
    ))
}

/// Appends the shared laporan filters to `sql` as bound parameters.
///
/// Every laporan query goes through here on purpose. When each call site kept
/// its own copy they drifted: `get_laporan_rekap_ukuran` never applied
/// `satker_id` while `get_laporan_rekap_long` — built from the same
/// `LaporanFilter` — did, so one filter produced a national table on screen and
/// a single-satker spreadsheet from the export button next to it.
pub(crate) fn push_laporan_filters(
    sql: &mut String,
    params: &mut Vec<Box<dyn ToSql + Sync + Send>>,
    filter: &LaporanFilter,
    jenis_pakaian: JenisPakaianPredicate,
    scope: &SatkerScope,
) -> LaporanFilterSql {
    // The caller's scope, ALWAYS, before any client-supplied narrowing. The
    // `satker_id` filter below is a convenience the client chooses; this is
    // not. Together they mean a client filter can only narrow what the scope
    // already allows, never widen it — the laporan surfaces used to return the
    // national table to a satker operator, measured on staging.
    //
    // `scope` is in this signature rather than at the six query sites for the
    // same reason `filter` is: this function exists because those sites had
    // already drifted apart once.
    // Predikat tingkat SATKER KERJA (lingkup, `satker_id`, `wilayah`) dipasang SATU helper, yang juga dipakai
    // daftar satker dan cakupan di kepala ekspor: dulu keduanya hanya mengenal lingkup dan `satker_id`, jadi
    // mengekspor satu wilayah mencetak satker wilayah lain sebagai kosong dan menghitungnya dalam cakupan.
    push_filter_satker(sql, params, filter, scope);
    // Penomoran placeholder dilanjutkan dari parameter yang SUDAH terikat (pemanggil tak perlu menghitungnya).
    let mut idx = params.len() + 1;
    if let Some(ref jk) = filter.jenis_kelamin {
        sql.push_str(&format!(" AND psp.jenis_kelamin = ${idx}"));
        params.push(Box::new(jk.clone()));
        idx += 1;
    }
    // Eselon dibandingkan menurut TINGKAT. MySIMKARI menyimpan "IV/a", "III/b", dan seterusnya, serta
    // kosong atau NULL untuk yang bukan pejabat struktural; kesamaan teks `= 'IV'` tak pernah cocok dengan
    // "IV/a". "Non Eselon" tak mengikat nilai: ia syarat, bukan isian.
    if let Some(ref eselon) = filter.eselon {
        let eselon = eselon.trim();
        if eselon.eq_ignore_ascii_case(ESELON_NON) {
            sql.push_str(" AND COALESCE(btrim(psp.eselon), '') = ''");
        } else {
            sql.push_str(&format!(
                " AND upper(split_part(btrim(psp.eselon), '/', 1)) = upper(${idx})"
            ));
            params.push(Box::new(eselon.to_string()));
            idx += 1;
        }
    }
    if let Some(ref jenis) = filter.jenis {
        sql.push_str(&format!(" AND psp.jenis = ${idx}"));
        params.push(Box::new(jenis.clone()));
        idx += 1;
    }

    let mut jenis_pakaian_idx = None;
    if let Some(jenis_pakaian_id) = filter.jenis_pakaian_id {
        match jenis_pakaian {
            JenisPakaianPredicate::Column => {
                sql.push_str(&format!(" AND pp.jenis_pakaian_id = ${idx}"));
            }
            JenisPakaianPredicate::ExistsOnPegawai => {
                sql.push_str(&format!(
                    " AND EXISTS (SELECT 1 \
                     FROM perlengkapan.pengajuan_pakaian_dinas_satker_pegawai_ukuran pux \
                     JOIN perlengkapan.pengajuan_pakaian_dinas_pakaian ppx \
                       ON pux.pakaian_id = ppx.id \
                     WHERE pux.pegawai_id = psp.id AND ppx.jenis_pakaian_id = ${idx})"
                ));
            }
        }
        params.push(Box::new(jenis_pakaian_id));
        jenis_pakaian_idx = Some(idx);
        idx += 1;
    }

    LaporanFilterSql {
        next_idx: idx,
        jenis_pakaian_idx,
    }
}

/// Grup yang isiannya daftar ukuran. Rekap menghitung orang per ukuran, jadi hanya grup ini yang
/// punya arti di sana: isian TEKS (nama dada) tak punya daftar, dan setiap nama berbeda akan
/// menjadi satu kolom (ratusan kolom, satu orang tiap kolom). Isian teks tampil di daftar pegawai.
const GRUP_PILIHAN: &str = "SELECT kode FROM perlengkapan.ms_ukuran_group WHERE tipe = 'PILIHAN'";

impl PakaianDinasRepository {
    pub async fn get_laporan_rekap_ukuran(
        &self,
        pengajuan_id: Uuid,
        filter: &LaporanFilter,
        scope: &SatkerScope,
    ) -> AppResult<Vec<LaporanRekapUkuran>> {
        let client = self
            .pool
            .get()
            .await
            .map_err(|e| bad_request(&e.to_string()))?;

        let diajukan = aktivitas_diajukan_sql();
        let mut query = format!(
            r#"
            SELECT
                pp.spesifikasi_nama as pakaian_nama,
                pp.spesifikasi_ukuran_group as ukuran_group,
                pu.ukuran,
                SUM(CASE WHEN psp.jenis_kelamin = 'L' THEN 1 ELSE 0 END) as jumlah_laki,
                SUM(CASE WHEN psp.jenis_kelamin = 'P' THEN 1 ELSE 0 END) as jumlah_perempuan,
                COUNT(*) as jumlah_total
            FROM perlengkapan.pengajuan_pakaian_dinas_satker_pegawai_ukuran pu
            JOIN perlengkapan.pengajuan_pakaian_dinas_satker_pegawai psp ON pu.pegawai_id = psp.id
            JOIN perlengkapan.pengajuan_pakaian_dinas_satker ps ON psp.pengajuan_satker_id = ps.id
            JOIN perlengkapan.pengajuan_pakaian_dinas_pakaian pp ON pu.pakaian_id = pp.id
            WHERE ps.pengajuan_id = $1
              AND ps.aktivitas_id IN ({diajukan})
              AND pp.spesifikasi_ukuran_group IN ({GRUP_PILIHAN})
        "#
        );

        let mut params: Vec<Box<dyn ToSql + Sync + Send>> = vec![Box::new(pengajuan_id)];
        push_laporan_filters(
            &mut query,
            &mut params,
            filter,
            JenisPakaianPredicate::Column,
            scope,
        );

        query.push_str(" GROUP BY pp.spesifikasi_nama, pp.spesifikasi_ukuran_group, pu.ukuran ORDER BY pp.spesifikasi_nama, pu.ukuran");

        let param_refs: Vec<&(dyn ToSql + Sync)> =
            params.iter().map(|b| &**b as &(dyn ToSql + Sync)).collect();
        let rows = client
            .query(&query, &param_refs[..])
            .await
            .map_err(|e| bad_request(&e.to_string()))?;

        Ok(rows.iter().map(LaporanRekapUkuran::from_row).collect())
    }

    pub async fn get_laporan_daftar_pegawai(
        &self,
        pengajuan_id: Uuid,
        filter: &LaporanFilter,
        page: i32,
        per_page: i32,
        scope: &SatkerScope,
    ) -> AppResult<(Vec<LaporanDaftarPegawai>, i64)> {
        let client = self
            .pool
            .get()
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        let offset = (page - 1) * per_page;

        // Build dynamic filter with parameter binding
        let diajukan = aktivitas_diajukan_sql();
        let mut where_clause =
            format!("WHERE ps.pengajuan_id = $1 AND ps.aktivitas_id IN ({diajukan})");
        let mut params: Vec<Box<dyn ToSql + Sync + Send>> = vec![Box::new(pengajuan_id)];
        let built = push_laporan_filters(
            &mut where_clause,
            &mut params,
            filter,
            JenisPakaianPredicate::ExistsOnPegawai,
            scope,
        );
        let idx = built.next_idx;
        // The page of pegawai is selected WITHOUT the size tables: the clothing-type filter is
        // an EXISTS, so neither the COUNT nor the page query joins `pu` or `pp`. The sizes of
        // the people on the page come from one second query below, per garment column.

        let count_query = format!(
            r#"
            SELECT COUNT(*) as total
            FROM perlengkapan.pengajuan_pakaian_dinas_satker_pegawai psp
            JOIN perlengkapan.pengajuan_pakaian_dinas_satker ps ON psp.pengajuan_satker_id = ps.id
            {}
            "#,
            where_clause
        );

        let count_refs: Vec<&(dyn ToSql + Sync)> =
            params.iter().map(|b| &**b as &(dyn ToSql + Sync)).collect();
        let count_row = client
            .query_one(&count_query, &count_refs[..])
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        let total: i64 = count_row.get("total");

        // LIMIT/OFFSET placeholders take the next two indices after the filter params.
        let limit_idx = idx;
        let offset_idx = idx + 1;
        let data_query = format!(
            r#"
            SELECT
                psp.id AS pegawai_row_id,
                psp.nip, psp.nama, COALESCE(s.nama_satker, ps.satker_id) AS satker_nama,
                psp.jabatan, psp.pangkat,
                psp.jenis_kelamin, psp.gol_kd, psp.jenis, psp.eselon, psp.with_hijab,
                ps.aktivitas_id AS satker_aktivitas_id
            FROM perlengkapan.pengajuan_pakaian_dinas_satker_pegawai psp
            JOIN perlengkapan.pengajuan_pakaian_dinas_satker ps ON psp.pengajuan_satker_id = ps.id
            LEFT JOIN integrasi.mysimkari_satker s ON ps.satker_id = s.kode_satker
            {}
            ORDER BY COALESCE(s.nama_satker, ps.satker_id), psp.nama, psp.id
            LIMIT ${} OFFSET ${}
            "#,
            where_clause, limit_idx, offset_idx
        );

        params.push(Box::new(per_page as i64));
        params.push(Box::new(offset as i64));
        let data_refs: Vec<&(dyn ToSql + Sync)> =
            params.iter().map(|b| &**b as &(dyn ToSql + Sync)).collect();
        let rows = client
            .query(&data_query, &data_refs[..])
            .await
            .map_err(|e| bad_request(&e.to_string()))?;

        let mut items: Vec<LaporanDaftarPegawai> =
            rows.iter().map(LaporanDaftarPegawai::from_row).collect();

        // Ukuran per KOLOM pakaian untuk orang-orang di halaman ini, satu kueri. Sebelumnya
        // `MAX(CASE WHEN group = 'BAJU' …)` mengumpulkan per grup: baju dan kaos (sama-sama
        // BAJU) saling menimpa dengan nilai terbesar menurut abjad, dan topi serta nama dada
        // (grup lain) tak pernah tampil.
        let ids: Vec<Uuid> = rows.iter().map(|r| r.get("pegawai_row_id")).collect();
        let mut sql = String::from(
            "SELECT pu.pegawai_id, pp.spesifikasi_nama AS pakaian_nama, pu.ukuran \
             FROM perlengkapan.pengajuan_pakaian_dinas_satker_pegawai_ukuran pu \
             JOIN perlengkapan.pengajuan_pakaian_dinas_pakaian pp ON pu.pakaian_id = pp.id \
             WHERE pu.pegawai_id = ANY($1)",
        );
        let mut ukuran_params: Vec<Box<dyn ToSql + Sync + Send>> = vec![Box::new(ids)];
        if let Some(jenis_pakaian_id) = filter.jenis_pakaian_id {
            sql.push_str(" AND pp.jenis_pakaian_id = $2");
            ukuran_params.push(Box::new(jenis_pakaian_id));
        }
        sql.push_str(" ORDER BY pp.spesifikasi_nama, pu.pakaian_id");
        let ukuran_refs: Vec<&(dyn ToSql + Sync)> = ukuran_params
            .iter()
            .map(|b| &**b as &(dyn ToSql + Sync))
            .collect();
        let ukuran_rows = client
            .query(&sql, &ukuran_refs[..])
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        let mut per_pegawai: std::collections::HashMap<Uuid, Vec<LaporanUkuranPegawai>> =
            std::collections::HashMap::new();
        for r in &ukuran_rows {
            let daftar = per_pegawai.entry(r.get("pegawai_id")).or_default();
            let nama: String = r.get("pakaian_nama");
            // Dua baris pakaian bernama sama (mis. satu per gender) satu kolom: yang pertama.
            if !daftar.iter().any(|u| u.pakaian_nama == nama) {
                daftar.push(LaporanUkuranPegawai {
                    pakaian_nama: nama,
                    ukuran: r.get("ukuran"),
                });
            }
        }
        for (item, row) in items.iter_mut().zip(rows.iter()) {
            let id: Uuid = row.get("pegawai_row_id");
            item.ukuran = per_pegawai.remove(&id).unwrap_or_default();
        }
        Ok((items, total))
    }

    /// Human-readable labels for the two id-shaped filters, for the exported
    /// document header. A report that was narrowed but does not say so is the
    /// same class of defect as a filter that is silently dropped, so each label
    /// falls back to the raw id rather than disappearing when the name cannot
    /// be resolved.
    pub async fn get_laporan_filter_labels(
        &self,
        pengajuan_id: Uuid,
        filter: &LaporanFilter,
    ) -> AppResult<LaporanFilterLabels> {
        let mut labels = LaporanFilterLabels::default();
        if filter.satker_id.is_none()
            && filter.jenis_pakaian_id.is_none()
            && filter.wilayah.is_none()
        {
            return Ok(labels);
        }

        let client = self
            .pool
            .get()
            .await
            .map_err(|e| bad_request(&e.to_string()))?;

        if let Some(ref satker_id) = filter.satker_id {
            let row = client
                .query_opt(
                    "SELECT nama_satker FROM integrasi.mysimkari_satker WHERE kode_satker = $1",
                    &[satker_id],
                )
                .await
                .map_err(|e| bad_request(&e.to_string()))?;
            labels.satker = Some(nama_atau_kode(
                row.and_then(|r| r.get::<_, Option<String>>("nama_satker")),
                satker_id,
            ));
        }

        if let Some(ref wilayah) = filter.wilayah {
            let kode = wilayah.trim();
            labels.wilayah = Some(if kode.eq_ignore_ascii_case(WILAYAH_PUSAT) {
                "Di luar Kejati (pusat)".to_string()
            } else {
                nama_wilayah(&client, kode).await?
            });
        }

        if let Some(jenis_pakaian_id) = filter.jenis_pakaian_id {
            // `jenis_pakaian_nama` is denormalised onto the pengajuan's own item
            // rows, so this stays inside perlengkapan and reflects the name as
            // it stood when the campaign was configured.
            let row = client
                .query_opt(
                    "SELECT jenis_pakaian_nama \
                     FROM perlengkapan.pengajuan_pakaian_dinas_pakaian \
                     WHERE pengajuan_id = $1 AND jenis_pakaian_id = $2 \
                     LIMIT 1",
                    &[&pengajuan_id, &jenis_pakaian_id],
                )
                .await
                .map_err(|e| bad_request(&e.to_string()))?;
            labels.jenis_pakaian = Some(
                row.map(|r| r.get::<_, String>("jenis_pakaian_nama"))
                    .unwrap_or_else(|| jenis_pakaian_id.to_string()),
            );
        }

        Ok(labels)
    }

    // ============ Rich report queries (long-format, for Excel/PDF export) ============

    /// Ordered, distinct clothing-item labels configured for a pengajuan.
    /// These become the dynamic columns of the daftar report.
    ///
    /// Takes the same filter as the rows so a clothing-type selection narrows
    /// the columns too; otherwise the export gains a column for every other
    /// type with nothing under it. The shared `push_laporan_filters` is not
    /// usable here — this query joins neither `psp` nor `ps`, so its
    /// pegawai-level predicates would be unknown identifiers.
    pub async fn get_laporan_daftar_columns(
        &self,
        pengajuan_id: Uuid,
        filter: &LaporanFilter,
    ) -> AppResult<Vec<String>> {
        let client = self
            .pool
            .get()
            .await
            .map_err(|e| bad_request(&e.to_string()))?;

        let mut sql = "SELECT DISTINCT spesifikasi_nama \
                       FROM perlengkapan.pengajuan_pakaian_dinas_pakaian \
                       WHERE pengajuan_id = $1"
            .to_string();
        let mut params: Vec<Box<dyn ToSql + Sync + Send>> = vec![Box::new(pengajuan_id)];
        if let Some(jenis_pakaian_id) = filter.jenis_pakaian_id {
            sql.push_str(" AND jenis_pakaian_id = $2");
            params.push(Box::new(jenis_pakaian_id));
        }
        sql.push_str(" ORDER BY spesifikasi_nama");

        let refs: Vec<&(dyn ToSql + Sync)> =
            params.iter().map(|b| &**b as &(dyn ToSql + Sync)).collect();
        let rows = client
            .query(&sql, &refs[..])
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        Ok(rows.iter().map(|r| r.get::<_, String>(0)).collect())
    }

    /// The clothing tables the rekap prints, one entry per distinct
    /// (spesifikasi, size group, gender) of the campaign. Not narrowed to what
    /// somebody picked: an item nobody has been measured for still gets its page.
    pub async fn get_laporan_rekap_pakaians(
        &self,
        pengajuan_id: Uuid,
        filter: &LaporanFilter,
    ) -> AppResult<Vec<RekapPakaian>> {
        let client = self
            .pool
            .get()
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        let mut sql = format!(
            "SELECT DISTINCT spesifikasi_nama, spesifikasi_ukuran_group, \
             COALESCE(subspesifikasi_gender, '') AS gender \
             FROM perlengkapan.pengajuan_pakaian_dinas_pakaian \
             WHERE pengajuan_id = $1 AND spesifikasi_ukuran_group IN ({GRUP_PILIHAN})"
        );
        let mut params: Vec<Box<dyn ToSql + Sync + Send>> = vec![Box::new(pengajuan_id)];
        if let Some(jenis_pakaian_id) = filter.jenis_pakaian_id {
            sql.push_str(" AND jenis_pakaian_id = $2");
            params.push(Box::new(jenis_pakaian_id));
        }
        sql.push_str(" ORDER BY spesifikasi_nama, gender");
        let refs: Vec<&(dyn ToSql + Sync)> =
            params.iter().map(|b| &**b as &(dyn ToSql + Sync)).collect();
        let rows = client
            .query(&sql, &refs[..])
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        Ok(rows
            .iter()
            .map(|r| RekapPakaian {
                nama: r.get("spesifikasi_nama"),
                ukuran_group: r.get("spesifikasi_ukuran_group"),
                gender: r.get("gender"),
            })
            .collect())
    }

    /// Every satker of the campaign inside the caller's scope (and the optional
    /// `satker_id` filter), whatever its status, in satker-code order. These are
    /// the rows of the rekap and the headings of the daftar; the counts under
    /// them still come only from satker that reached `Selesai`.
    pub async fn get_laporan_satker_names(
        &self,
        pengajuan_id: Uuid,
        filter: &LaporanFilter,
        scope: &SatkerScope,
    ) -> AppResult<Vec<String>> {
        let client = self
            .pool
            .get()
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        Self::get_laporan_satker_names_with(&client, pengajuan_id, filter, scope).await
    }

    /// [`get_laporan_satker_names`](Self::get_laporan_satker_names) over any client, so a report can read it inside the
    /// transaction that gives all its reads one view of the database.
    pub(crate) async fn get_laporan_satker_names_with<C: deadpool_postgres::GenericClient>(
        client: &C,
        pengajuan_id: Uuid,
        filter: &LaporanFilter,
        scope: &SatkerScope,
    ) -> AppResult<Vec<String>> {
        let mut params: Vec<Box<dyn ToSql + Sync + Send>> = vec![Box::new(pengajuan_id)];
        // DISTINCT ON the code: the satker master can carry the same code twice,
        // and each copy would otherwise print its own row.
        let mut sql =
            "SELECT DISTINCT ON (ps.satker_id) COALESCE(s.nama_satker, ps.satker_id) AS nama, \
                    ps.aktivitas_id \
                       FROM perlengkapan.pengajuan_pakaian_dinas_satker ps \
                       LEFT JOIN integrasi.mysimkari_satker s ON ps.satker_id = s.kode_satker \
                       WHERE ps.pengajuan_id = $1"
                .to_string();
        push_filter_satker(&mut sql, &mut params, filter, scope);
        sql.push_str(" ORDER BY ps.satker_id");
        let refs: Vec<&(dyn ToSql + Sync)> =
            params.iter().map(|b| &**b as &(dyn ToSql + Sync)).collect();
        let rows = client
            .query(&sql, &refs[..])
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        Ok(rows
            .iter()
            .map(|r| nama_dengan_tahap(&r.get::<_, String>("nama"), r.get("aktivitas_id")))
            .collect())
    }

    /// The stage-dependent reads of a Daftar export, inside one read-only REPEATABLE READ
    /// transaction.
    ///
    /// The satker blocks are named with their stage (`nama_dengan_tahap`) and the pivot builds its
    /// blocks BY that name, reading the list of blocks and the rows separately. Read one after the
    /// other on their own connections, an approval committing in between gave the same satker two
    /// names: an empty provisional block, then a plain block holding the employees. One snapshot
    /// means the list, the rows and the coverage sentence all describe the same moment.
    pub async fn snapshot_laporan_daftar(
        &self,
        pengajuan_id: Uuid,
        filter: &LaporanFilter,
        scope: &SatkerScope,
    ) -> AppResult<SnapshotDaftar> {
        self.snapshot_laporan_daftar_dengan_jeda(pengajuan_id, filter, scope, || async {})
            .await
    }

    /// [`snapshot_laporan_daftar`](Self::snapshot_laporan_daftar) with a seam for tests: `jeda`
    /// runs after the blocks are read and before the rows are, which is exactly where an approval
    /// from another session would land. A test that approves inside it proves the two reads still
    /// agree; without the snapshot (read committed) they would not.
    #[doc(hidden)]
    pub async fn snapshot_laporan_daftar_dengan_jeda<F, Fut>(
        &self,
        pengajuan_id: Uuid,
        filter: &LaporanFilter,
        scope: &SatkerScope,
        jeda: F,
    ) -> AppResult<SnapshotDaftar>
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = ()>,
    {
        let mut client = self
            .pool
            .get()
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        let tx = client
            .build_transaction()
            .isolation_level(tokio_postgres::IsolationLevel::RepeatableRead)
            .read_only(true)
            .start()
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        let cakupan = Self::get_laporan_cakupan_with(&tx, pengajuan_id, filter, scope).await?;
        let satker_names =
            Self::get_laporan_satker_names_with(&tx, pengajuan_id, filter, scope).await?;
        jeda().await;
        let rows = Self::get_laporan_daftar_long_with(&tx, pengajuan_id, filter, scope).await?;
        tx.commit().await.map_err(|e| bad_request(&e.to_string()))?;
        Ok(SnapshotDaftar {
            cakupan,
            satker_names,
            rows,
        })
    }

    /// The same for a Rekap export (see [`snapshot_laporan_daftar`](Self::snapshot_laporan_daftar)).
    pub async fn snapshot_laporan_rekap(
        &self,
        pengajuan_id: Uuid,
        filter: &LaporanFilter,
        scope: &SatkerScope,
    ) -> AppResult<SnapshotRekap> {
        self.snapshot_laporan_rekap_dengan_jeda(pengajuan_id, filter, scope, || async {})
            .await
    }

    /// The test seam of [`snapshot_laporan_rekap`](Self::snapshot_laporan_rekap), as for the Daftar.
    #[doc(hidden)]
    pub async fn snapshot_laporan_rekap_dengan_jeda<F, Fut>(
        &self,
        pengajuan_id: Uuid,
        filter: &LaporanFilter,
        scope: &SatkerScope,
        jeda: F,
    ) -> AppResult<SnapshotRekap>
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = ()>,
    {
        let mut client = self
            .pool
            .get()
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        let tx = client
            .build_transaction()
            .isolation_level(tokio_postgres::IsolationLevel::RepeatableRead)
            .read_only(true)
            .start()
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        let cakupan = Self::get_laporan_cakupan_with(&tx, pengajuan_id, filter, scope).await?;
        let satker_names =
            Self::get_laporan_satker_names_with(&tx, pengajuan_id, filter, scope).await?;
        jeda().await;
        let rows = Self::get_laporan_rekap_long_with(&tx, pengajuan_id, filter, scope).await?;
        tx.commit().await.map_err(|e| bad_request(&e.to_string()))?;
        Ok(SnapshotRekap {
            cakupan,
            satker_names,
            rows,
        })
    }

    /// How much of the campaign an export covers, for the statement printed in its header: of the
    /// satker inside the caller's scope (and the satker filter), how many are there, how many have
    /// submitted, and how many are approved. Same scope and filter as the rows beneath it.
    pub async fn get_laporan_cakupan(
        &self,
        pengajuan_id: Uuid,
        filter: &LaporanFilter,
        scope: &SatkerScope,
    ) -> AppResult<CakupanLaporan> {
        let client = self
            .pool
            .get()
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        Self::get_laporan_cakupan_with(&client, pengajuan_id, filter, scope).await
    }

    /// [`get_laporan_cakupan`](Self::get_laporan_cakupan) over any client, so a report can read it inside the
    /// transaction that gives all its reads one view of the database.
    pub(crate) async fn get_laporan_cakupan_with<C: deadpool_postgres::GenericClient>(
        client: &C,
        pengajuan_id: Uuid,
        filter: &LaporanFilter,
        scope: &SatkerScope,
    ) -> AppResult<CakupanLaporan> {
        let diajukan = aktivitas_diajukan_sql();
        let mut params: Vec<Box<dyn ToSql + Sync + Send>> = vec![Box::new(pengajuan_id)];
        let mut sql = format!(
            "SELECT COUNT(*) AS total, \
                    COUNT(*) FILTER (WHERE ps.aktivitas_id IN ({diajukan})) AS diajukan, \
                    COUNT(*) FILTER (WHERE ps.aktivitas_id = {AKTIVITAS_SELESAI}) AS selesai \
             FROM perlengkapan.pengajuan_pakaian_dinas_satker ps \
             WHERE ps.pengajuan_id = $1"
        );
        push_filter_satker(&mut sql, &mut params, filter, scope);
        let refs: Vec<&(dyn ToSql + Sync)> =
            params.iter().map(|b| &**b as &(dyn ToSql + Sync)).collect();
        let row = client
            .query_one(&sql, &refs[..])
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        Ok(CakupanLaporan {
            total: row.get("total"),
            diajukan: row.get("diajukan"),
            selesai: row.get("selesai"),
        })
    }

    /// The second heading line of a laporan (legacy `$header->inst_nama`): the
    /// satker's own name when the report is about one satker, otherwise
    /// `WILAYAH <Kejati>`; a national reader gets the Kejaksaan Agung.
    pub async fn get_laporan_inst_nama(
        &self,
        filter: &LaporanFilter,
        scope: &SatkerScope,
    ) -> AppResult<String> {
        let client = self
            .pool
            .get()
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        let satker_name = |code: String| {
            let client = &client;
            async move {
                let row = client
                    .query_opt(
                        "SELECT nama_satker FROM integrasi.mysimkari_satker WHERE kode_satker = $1",
                        &[&code],
                    )
                    .await
                    .map_err(|e| bad_request(&e.to_string()))?;
                // `nama_satker` boleh NULL: namanya, atau kodenya (lihat `nama_atau_kode`).
                AppResult::Ok(nama_atau_kode(
                    row.and_then(|r| r.get::<_, Option<String>>("nama_satker")),
                    &code,
                ))
            }
        };
        let one_satker = filter.satker_id.clone().or(match scope {
            SatkerScope::Satker(code) => Some(code.clone()),
            _ => None,
        });
        if let Some(code) = one_satker {
            return satker_name(code).await;
        }
        let wilayah: Option<String> = match scope {
            // Wilayah yang dipilih di filter menamai kepala laporan; lingkup pemanggil tetap sudah
            // membatasi barisnya, jadi pilihan di luar lingkupnya hanya menghasilkan laporan kosong.
            // Namanya dibaca lewat `nama_wilayah`, yang SAMA dengan label filter di kepala ekspor.
            _ if filter
                .wilayah
                .as_deref()
                .is_some_and(|w| !w.trim().eq_ignore_ascii_case(WILAYAH_PUSAT)) =>
            {
                let kode = filter.wilayah.as_deref().unwrap_or_default().trim();
                Some(nama_wilayah(&client, kode).await?)
            }
            SatkerScope::Wilayah(code) => {
                let row = client
                    .query_opt(
                        "SELECT wilayah_code, wilayah_nama FROM integrasi.v_satker_wilayah \
                         WHERE kode_satker = $1",
                        &[code],
                    )
                    .await
                    .map_err(|e| bad_request(&e.to_string()))?;
                row.map(|r| {
                    nama_atau_kode(
                        r.get::<_, Option<String>>("wilayah_nama"),
                        &r.get::<_, String>("wilayah_code"),
                    )
                })
            }
            SatkerScope::WilayahKode(kode) => Some(nama_wilayah(&client, kode).await?),
            _ => None,
        };
        if let Some(nama) = wilayah {
            return Ok(format!("WILAYAH {nama}"));
        }
        let pusat = satker_name(PUSAT_SATKER_CODE.to_string()).await?;
        Ok(if pusat == PUSAT_SATKER_CODE {
            "WILAYAH KEJAKSAAN AGUNG".to_string()
        } else {
            format!("WILAYAH {pusat}")
        })
    }

    /// Long-format daftar rows: one row per (pegawai × clothing item). Pegawai
    /// without any recorded sizes still appear once with NULL item/ukuran.
    pub async fn get_laporan_daftar_long(
        &self,
        pengajuan_id: Uuid,
        filter: &LaporanFilter,
        scope: &SatkerScope,
    ) -> AppResult<Vec<DaftarLongRow>> {
        let client = self
            .pool
            .get()
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        Self::get_laporan_daftar_long_with(&client, pengajuan_id, filter, scope).await
    }

    /// [`get_laporan_daftar_long`](Self::get_laporan_daftar_long) over any client, so a report can read it inside the
    /// transaction that gives all its reads one view of the database.
    pub(crate) async fn get_laporan_daftar_long_with<C: deadpool_postgres::GenericClient>(
        client: &C,
        pengajuan_id: Uuid,
        filter: &LaporanFilter,
        scope: &SatkerScope,
    ) -> AppResult<Vec<DaftarLongRow>> {
        let diajukan = aktivitas_diajukan_sql();
        let mut where_clause =
            format!("WHERE ps.pengajuan_id = $1 AND ps.aktivitas_id IN ({diajukan})");
        let mut params: Vec<Box<dyn ToSql + Sync + Send>> = vec![Box::new(pengajuan_id)];
        let built = push_laporan_filters(
            &mut where_clause,
            &mut params,
            filter,
            JenisPakaianPredicate::ExistsOnPegawai,
            scope,
        );
        // Keeps the LEFT JOIN shape — a pegawai with no recorded size still
        // appears once with a NULL item — while restricting which item rows
        // are emitted when a clothing type is selected.
        let pakaian_join_filter = match built.jenis_pakaian_idx {
            Some(i) => format!(" AND pp.jenis_pakaian_id = ${i}"),
            None => String::new(),
        };

        let query = format!(
            r#"
            SELECT
                COALESCE(s.nama_satker, ps.satker_id) AS satker_nama,
                psp.nip, psp.nama, psp.jabatan, psp.gol_kd, psp.jenis,
                psp.jenis_kelamin, psp.with_hijab,
                pp.spesifikasi_nama AS item_nama, pu.ukuran,
                ps.aktivitas_id AS satker_aktivitas_id
            FROM perlengkapan.pengajuan_pakaian_dinas_satker_pegawai psp
            JOIN perlengkapan.pengajuan_pakaian_dinas_satker ps ON psp.pengajuan_satker_id = ps.id
            LEFT JOIN integrasi.mysimkari_satker s ON ps.satker_id = s.kode_satker
            LEFT JOIN perlengkapan.pengajuan_pakaian_dinas_satker_pegawai_ukuran pu ON psp.id = pu.pegawai_id
            LEFT JOIN perlengkapan.pengajuan_pakaian_dinas_pakaian pp ON pu.pakaian_id = pp.id{}
            {}
            ORDER BY ps.satker_id, psp.nama, pp.spesifikasi_nama
            "#,
            pakaian_join_filter, where_clause
        );

        let refs: Vec<&(dyn ToSql + Sync)> =
            params.iter().map(|b| &**b as &(dyn ToSql + Sync)).collect();
        let rows = client
            .query(&query, &refs[..])
            .await
            .map_err(|e| bad_request(&e.to_string()))?;

        Ok(rows
            .iter()
            .map(|r| DaftarLongRow {
                // The stage is part of the block's name: it is what the exported heading prints,
                // and it must equal the name `get_laporan_satker_names` produced for the block.
                satker_nama: nama_dengan_tahap(
                    &r.get::<_, String>("satker_nama"),
                    r.get("satker_aktivitas_id"),
                ),
                nip: r.get("nip"),
                nama: r.get("nama"),
                jabatan: r.try_get("jabatan").ok(),
                golongan: r.try_get("gol_kd").ok(),
                jenis: r.try_get("jenis").ok(),
                jenis_kelamin: r.get("jenis_kelamin"),
                with_hijab: r.try_get("with_hijab").unwrap_or(false),
                item_nama: r.try_get("item_nama").ok(),
                ukuran: r.try_get("ukuran").ok(),
            })
            .collect())
    }

    /// Long-format rekap rows: count per (pakaian × gender × satker × ukuran).
    pub async fn get_laporan_rekap_long(
        &self,
        pengajuan_id: Uuid,
        filter: &LaporanFilter,
        scope: &SatkerScope,
    ) -> AppResult<Vec<RekapLongRow>> {
        let client = self
            .pool
            .get()
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        Self::get_laporan_rekap_long_with(&client, pengajuan_id, filter, scope).await
    }

    /// [`get_laporan_rekap_long`](Self::get_laporan_rekap_long) over any client, so a report can read it inside the
    /// transaction that gives all its reads one view of the database.
    pub(crate) async fn get_laporan_rekap_long_with<C: deadpool_postgres::GenericClient>(
        client: &C,
        pengajuan_id: Uuid,
        filter: &LaporanFilter,
        scope: &SatkerScope,
    ) -> AppResult<Vec<RekapLongRow>> {
        let diajukan = aktivitas_diajukan_sql();
        let mut query = format!(
            r#"
            SELECT
                pp.spesifikasi_nama AS pakaian_nama,
                pp.spesifikasi_ukuran_group AS ukuran_group,
                psp.jenis_kelamin AS gender,
                COALESCE(s.nama_satker, ps.satker_id) AS satker_nama,
                ps.aktivitas_id AS satker_aktivitas_id,
                pu.ukuran,
                COUNT(*) AS jumlah
            FROM perlengkapan.pengajuan_pakaian_dinas_satker_pegawai_ukuran pu
            JOIN perlengkapan.pengajuan_pakaian_dinas_satker_pegawai psp ON pu.pegawai_id = psp.id
            JOIN perlengkapan.pengajuan_pakaian_dinas_satker ps ON psp.pengajuan_satker_id = ps.id
            LEFT JOIN integrasi.mysimkari_satker s ON ps.satker_id = s.kode_satker
            JOIN perlengkapan.pengajuan_pakaian_dinas_pakaian pp ON pu.pakaian_id = pp.id
            WHERE ps.pengajuan_id = $1
              AND ps.aktivitas_id IN ({diajukan})
              AND pp.spesifikasi_ukuran_group IN ({GRUP_PILIHAN})
        "#
        );

        let mut params: Vec<Box<dyn ToSql + Sync + Send>> = vec![Box::new(pengajuan_id)];
        push_laporan_filters(
            &mut query,
            &mut params,
            filter,
            JenisPakaianPredicate::Column,
            scope,
        );

        query.push_str(
            " GROUP BY pp.spesifikasi_nama, pp.spesifikasi_ukuran_group, \
              psp.jenis_kelamin, s.nama_satker, ps.satker_id, ps.aktivitas_id, pu.ukuran \
              ORDER BY pp.spesifikasi_nama, psp.jenis_kelamin, ps.satker_id, pu.ukuran",
        );

        let refs: Vec<&(dyn ToSql + Sync)> =
            params.iter().map(|b| &**b as &(dyn ToSql + Sync)).collect();
        let rows = client
            .query(&query, &refs[..])
            .await
            .map_err(|e| bad_request(&e.to_string()))?;

        Ok(rows
            .iter()
            .map(|r| RekapLongRow {
                pakaian_nama: r.get("pakaian_nama"),
                ukuran_group: r.get("ukuran_group"),
                gender: r.get("gender"),
                satker_nama: nama_dengan_tahap(
                    &r.get::<_, String>("satker_nama"),
                    r.get("satker_aktivitas_id"),
                ),
                ukuran: r.get("ukuran"),
                jumlah: r.get("jumlah"),
            })
            .collect())
    }

    // ============ Workflow Methods ============
}

#[cfg(test)]
mod tahap_tests {
    use super::*;

    #[test]
    fn an_approved_satker_keeps_its_plain_name() {
        assert_eq!(nama_dengan_tahap("KEJARI X", 1008), "KEJARI X");
    }

    #[test]
    fn a_submitted_but_unapproved_satker_says_which_stage_it_is_at() {
        for (kode, tahap) in [
            (1001, "Diajukan ke Validator"),
            (1012, "Diajukan ke Validator Wilayah"),
            (1004, "Diajukan ke Pusat"),
            (1010, "Diajukan ke Pusat dari Wilayah"),
        ] {
            assert_eq!(
                nama_dengan_tahap("KEJARI X", kode),
                format!("KEJARI X — {tahap} (belum disetujui)")
            );
        }
    }

    #[test]
    fn a_satker_that_is_not_counted_says_so_instead_of_looking_empty() {
        for (kode, tahap) in [
            (1000, "Input"),
            (1003, "Revisi Pelaksana"),
            (1005, "Revisi Satker"),
            (1006, "Ditolak"),
            (1007, "Revisi Wilayah"),
        ] {
            assert_eq!(
                nama_dengan_tahap("KEJARI X", kode),
                format!("KEJARI X — {tahap} (belum mengajukan, tidak dihitung)")
            );
        }
    }

    #[test]
    fn every_counted_status_is_marked_unapproved_and_none_is_marked_uncounted() {
        // The marker and the SQL list must agree: a status in `AKTIVITAS_DIAJUKAN` is counted by
        // every report query, so its heading may not claim it is not.
        for kode in AKTIVITAS_DIAJUKAN {
            let nama = nama_dengan_tahap("N", kode);
            assert!(!nama.contains("tidak dihitung"), "{kode}: {nama}");
        }
    }

    #[test]
    fn the_coverage_sentence_is_explicit_about_being_final_or_not() {
        let c = |total, diajukan, selesai| {
            CakupanLaporan {
                total,
                diajukan,
                selesai,
            }
            .pernyataan()
        };
        assert!(c(3, 3, 3).contains("final") && !c(3, 3, 3).contains("BELUM FINAL"));
        let s = c(10, 5, 1);
        assert!(s.contains("5 dari 10 satker sudah mengajukan"), "{s}");
        assert!(s.contains("1 di antaranya sudah disetujui"), "{s}");
        assert!(s.contains("ANGKA BELUM FINAL"), "{s}");
        assert!(c(4, 0, 0).contains("0 dari 4 satker sudah mengajukan"));
        assert!(c(0, 0, 0).contains("belum ada satker"));
    }

    #[test]
    fn the_status_list_in_sql_is_the_list_the_enum_names() {
        assert_eq!(aktivitas_diajukan_sql(), "1001, 1012, 1004, 1010, 1008");
    }
}
