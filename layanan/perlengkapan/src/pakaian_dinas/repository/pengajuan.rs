use super::PakaianDinasRepository;
use super::laporan::{AKTIVITAS_SELESAI, aktivitas_diajukan_sql};
use crate::pakaian_dinas::models::*;
use crate::pakaian_dinas::scope::campaign_visibility_condition;
use crate::shared::error::{AppError, AppResult, bad_request};
use crate::shared::satker_scope::SatkerScope;
use chrono::{Datelike, NaiveDate};
use tokio_postgres::types::ToSql;
use uuid::Uuid;

type BoxedParam = Box<dyn ToSql + Sync + Send>;

/// The three satker counts a campaign row carries (`total_satker`, `satker_selesai`,
/// `satker_diajukan`), as select-list SQL over a campaign aliased `p`.
///
/// They count the satker the CALLER may see, not the whole campaign. Campaign visibility decides
/// which campaigns a satker operator can read; it never decided which submissions the numbers on
/// them include, so an operator reading a shared campaign was told how far every other satker
/// had got. The report beneath those numbers is already scoped, so the counts now describe the
/// same set of satker the report does ("5 of the 5 you can see"), for every role: a Kejati
/// validator reads its own region, the Validator Pusat the whole country.
///
/// Pushes the scope's bind parameter (when it has one) onto `params`; the caller must do this
/// BEFORE pushing anything that is numbered after it.
/// Kode "wilayah" untuk Kejaksaan Agung dan unit pusat (satker tanpa Kejaksaan Tinggi). Sama dengan nilai `pusat` pada
/// filter wilayah laporan.
pub const WILAYAH_PUSAT: &str = "pusat";
/// Nama yang ditampilkan pada daftar wilayah hukum.
pub const NAMA_WILAYAH_PUSAT: &str = "KEJAKSAAN AGUNG";
/// Kode MySIMKARI lama untuk Kejaksaan Agung, digantikan unit per bidang oleh integrasi 014.
pub const KODE_PUSAT_LAMA: &str = "00";
/// Unit penampung yang menggantikan [`KODE_PUSAT_LAMA`] (Jaksa Agung Muda Bidang Pembinaan).
pub const KODE_PUSAT_PENAMPUNG: &str = "005016";

fn hitungan_satker_sql(scope: &SatkerScope, params: &mut Vec<BoxedParam>) -> String {
    let diajukan = aktivitas_diajukan_sql();
    let batas = scope
        .push_condition("ps.satker_id", params)
        .map(|c| format!(" AND {c}"))
        .unwrap_or_default();
    format!(
        "(SELECT COUNT(*) FROM perlengkapan.pengajuan_pakaian_dinas_satker ps \
          WHERE ps.pengajuan_id = p.id{batas}) AS total_satker, \
         (SELECT COUNT(*) FROM perlengkapan.pengajuan_pakaian_dinas_satker ps \
          WHERE ps.pengajuan_id = p.id AND ps.aktivitas_id = {AKTIVITAS_SELESAI}{batas}) AS satker_selesai, \
         (SELECT COUNT(*) FROM perlengkapan.pengajuan_pakaian_dinas_satker ps \
          WHERE ps.pengajuan_id = p.id AND ps.aktivitas_id IN ({diajukan}){batas}) AS satker_diajukan"
    )
}

impl PakaianDinasRepository {
    /// List pakaian-dinas campaigns, tiered-RBAC scoped to what the caller may
    /// see (#72). The same visibility predicate is applied to BOTH the COUNT and
    /// the data query so pagination totals match the rows returned.
    pub async fn get_all_pengajuan(
        &self,
        page: i32,
        per_page: i32,
        tahun: Option<i32>,
        scope: &SatkerScope,
    ) -> AppResult<(Vec<PengajuanPakaianDinas>, i64)> {
        let client = self
            .pool
            .get()
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        let offset = (page - 1) * per_page;

        // Shared predicate: optional year filter + campaign-visibility scope.
        // Built with positional binds so COUNT and data stay in lockstep.
        let mut params: Vec<BoxedParam> = Vec::new();
        let mut conds: Vec<String> = Vec::new();
        if let Some(t) = tahun {
            params.push(Box::new(t));
            conds.push(format!("p.tahun = ${}", params.len()));
        }
        if let Some(cond) = campaign_visibility_condition(scope, &mut params) {
            conds.push(cond);
        }
        let where_clause = if conds.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", conds.join(" AND "))
        };

        // COUNT with the same predicate. Scoped in a block so the immutable
        // borrow of `params` ends before we extend it with LIMIT/OFFSET below.
        let count_sql = format!(
            "SELECT COUNT(*) as total FROM perlengkapan.pengajuan_pakaian_dinas p {where_clause}"
        );
        let total: i64 = {
            let count_refs: Vec<&(dyn ToSql + Sync)> = params
                .iter()
                .map(|b| b.as_ref() as &(dyn ToSql + Sync))
                .collect();
            client
                .query_one(&count_sql, &count_refs)
                .await
                .map_err(|e| bad_request(&e.to_string()))?
                .get("total")
        };

        // Data query: same predicate + the scoped counts + LIMIT/OFFSET appended.
        let hitungan = hitungan_satker_sql(scope, &mut params);
        params.push(Box::new(per_page as i64));
        let limit_idx = params.len();
        params.push(Box::new(offset as i64));
        let offset_idx = params.len();
        let data_sql = format!(
            r#"
            SELECT p.*, j.nama as jenis_pakaian_nama,
                   COALESCE(a.deskripsi, a.nama) as aktivitas_label,
                   {hitungan}
            FROM perlengkapan.pengajuan_pakaian_dinas p
            LEFT JOIN perlengkapan.ms_jenis_pakaian_dinas j ON p.jenis_pakaian_dinas_id = j.id
            LEFT JOIN perlengkapan.ms_aktivitas_bmn a ON p.aktivitas_id = a.kode
            {where_clause}
            ORDER BY p.created_at DESC
            LIMIT ${limit_idx} OFFSET ${offset_idx}
            "#
        );
        let data_refs: Vec<&(dyn ToSql + Sync)> = params
            .iter()
            .map(|b| b.as_ref() as &(dyn ToSql + Sync))
            .collect();
        let rows = client
            .query(&data_sql, &data_refs)
            .await
            .map_err(|e| bad_request(&e.to_string()))?;

        let items: Vec<PengajuanPakaianDinas> =
            rows.iter().map(PengajuanPakaianDinas::from_row).collect();
        Ok((items, total))
    }

    /// Is this campaign one the caller may see at all?
    ///
    /// The same predicate the LIST uses (`campaign_visibility_condition`), so
    /// a campaign cannot be absent from a caller's list yet readable by id.
    /// Read-only callers use this as a gate; the workflow paths do not need it
    /// because every action on a campaign is already a cross-satker role's.
    pub async fn campaign_in_scope(&self, id: Uuid, scope: &SatkerScope) -> AppResult<bool> {
        let client = self
            .pool
            .get()
            .await
            .map_err(|e| bad_request(&e.to_string()))?;

        let mut params: Vec<BoxedParam> = vec![Box::new(id)];
        let cond = campaign_visibility_condition(scope, &mut params)
            .map(|c| format!(" AND {c}"))
            .unwrap_or_default();
        let refs: Vec<&(dyn ToSql + Sync)> =
            params.iter().map(|b| &**b as &(dyn ToSql + Sync)).collect();
        let row = client
            .query_one(
                &format!(
                    "SELECT EXISTS (SELECT 1 FROM perlengkapan.pengajuan_pakaian_dinas p \
                     WHERE p.id = $1{cond}) AS visible"
                ),
                &refs,
            )
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        Ok(row.get::<_, bool>("visible"))
    }

    /// The campaign as the SYSTEM reads it (workflow moves, report headers): the satker counts
    /// cover every satker. A response to a person goes through
    /// [`get_pengajuan_by_id_in_scope`](Self::get_pengajuan_by_id_in_scope) instead.
    pub async fn get_pengajuan_by_id(&self, id: Uuid) -> AppResult<PengajuanPakaianDinas> {
        self.get_pengajuan_by_id_in_scope(id, &SatkerScope::All)
            .await
    }

    /// The campaign with its satker counts restricted to what `scope` may see (see
    /// [`hitungan_satker_sql`]).
    pub async fn get_pengajuan_by_id_in_scope(
        &self,
        id: Uuid,
        scope: &SatkerScope,
    ) -> AppResult<PengajuanPakaianDinas> {
        let client = self
            .pool
            .get()
            .await
            .map_err(|e| bad_request(&e.to_string()))?;

        // `format!`, not a bare `r#"..."#`: a raw literal handed straight to
        // `query_opt` keeps `{AKTIVITAS_SELESAI}` as literal characters, which
        // compiles clean and then fails in Postgres at request time.
        let mut params: Vec<BoxedParam> = vec![Box::new(id)];
        let hitungan = hitungan_satker_sql(scope, &mut params);
        let sql = format!(
            r#"
                SELECT p.*, j.nama as jenis_pakaian_nama,
                       COALESCE(a.deskripsi, a.nama) as aktivitas_label,
                       {hitungan}
                FROM perlengkapan.pengajuan_pakaian_dinas p
                LEFT JOIN perlengkapan.ms_jenis_pakaian_dinas j ON p.jenis_pakaian_dinas_id = j.id
                LEFT JOIN perlengkapan.ms_aktivitas_bmn a ON p.aktivitas_id = a.kode
                WHERE p.id = $1
                "#
        );
        let refs: Vec<&(dyn ToSql + Sync)> = params
            .iter()
            .map(|b| b.as_ref() as &(dyn ToSql + Sync))
            .collect();
        let row = client
            .query_opt(&sql, &refs)
            .await
            .map_err(|e| bad_request(&e.to_string()))?
            .ok_or_else(|| AppError::NotFound("Pengajuan tidak ditemukan".to_string()))?;

        Ok(PengajuanPakaianDinas::from_row(&row))
    }

    pub async fn create_pengajuan(
        &self,
        request: CreatePengajuanRequest,
        user_id: Option<Uuid>,
    ) -> AppResult<PengajuanPakaianDinas> {
        let id = Uuid::new_v4();
        let now = chrono::Utc::now();
        let tahun = request.tahun.unwrap_or_else(|| chrono::Local::now().year());

        // Resolve target satkers up front. A read on its own connection, and it
        // must happen before the transaction so a wilayah lookup failure cannot
        // leave a half-written campaign behind.
        //
        // - "wilayah" (#19): auto-resolve dari integrasi.v_satker_wilayah
        //   (satker di bawah satu Kejaksaan Tinggi).
        // - "sebagian": pakai satker_ids dari operator.
        // - "all"/"semua": kosong (artinya seluruh satker).
        // Cakupan dijabarkan menjadi daftar satker eksplisit bila perlu, supaya siapa yang melihat
        // kampanye tetap ditentukan oleh `scope_satker` + `satker_terpilih` (tak berubah):
        //   * wilayah: gabungan satker semua wilayah yang dipilih (satu atau lebih);
        //   * sebagian: satker yang dipilih;
        //   * semua: kosong (seluruh satker), kecuali bila pusat dikecualikan.
        let wilayah_pilihan: Vec<String> = {
            let mut daftar: Vec<String> = request
                .wilayah_ids
                .iter()
                .flatten()
                .chain(request.wilayah_id.iter())
                .map(|w| w.trim().to_string())
                .filter(|w| !w.is_empty())
                .collect();
            daftar.sort();
            daftar.dedup();
            daftar
        };
        let mut wilayah_terpakai: Vec<String> = wilayah_pilihan.clone();
        let mut resolved_satker_codes: Vec<String> = if request.pilihan_satker == "wilayah" {
            let mut gabungan: Vec<String> = Vec::new();
            let mut terpakai: Vec<String> = Vec::new();
            for wid in &wilayah_pilihan {
                let satker = self.list_satker_codes_by_wilayah(wid).await?;
                if satker.is_empty() {
                    // Kejaksaan Agung hanyalah alias bagi unit pusat. Bila tak satu pun unit pusat
                    // memenuhi syarat (mis. hanya tersisa `0100000` yang disembunyikan), jangan
                    // menolak wilayah lain yang sah dalam pilihan yang sama.
                    if wid == WILAYAH_PUSAT {
                        continue;
                    }
                    return Err(bad_request(&format!(
                        "Wilayah \"{wid}\" tidak dikenal atau tak memiliki satker."
                    )));
                }
                terpakai.push(wid.clone());
                gabungan.extend(satker);
            }
            if gabungan.is_empty() {
                return Err(bad_request(&format!(
                    "Wilayah \"{}\" tidak dikenal atau tak memiliki satker.",
                    wilayah_pilihan.join("\", \"")
                )));
            }
            gabungan.sort();
            gabungan.dedup();
            wilayah_terpakai = terpakai;
            gabungan
        } else {
            request.satker_ids.clone().unwrap_or_default()
        };
        // Kejaksaan Agung dan unit pusat = satker yang tak berada di bawah Kejaksaan Tinggi mana pun
        // (tak punya baris di `v_satker_wilayah`; wilayah SIMAN 0199). Satu aturan untuk semua
        // lingkup: bagi "semua" daftarnya dibentuk dari satker yang berada di bawah Kejati.
        if request.kecualikan_pusat {
            let di_bawah_kejati: Vec<String> = self.list_satker_codes_di_bawah_kejati().await?;
            if resolved_satker_codes.is_empty() {
                resolved_satker_codes = di_bawah_kejati;
            } else {
                resolved_satker_codes.retain(|k| di_bawah_kejati.contains(k));
            }
            if resolved_satker_codes.is_empty() {
                return Err(bad_request(
                    "Tidak ada satker yang tersisa setelah Kejaksaan Agung dan unit pusat dikecualikan.",
                ));
            }
        }
        // Yang dibaca daftar kampanye dan pembatas akses: satu wilayah tetap `wilayah`; lebih dari satu
        // wilayah, atau semua-tanpa-pusat, sudah menjadi daftar satker eksplisit.
        // "KEJAKSAAN AGUNG" bukan Kejaksaan Tinggi: tak ada `validator_wilayah` dan tak ada baris di `v_satker_wilayah`,
        // jadi pembatas akses "wilayah" tak akan pernah mencocokkannya. Ia selalu menjadi daftar satker eksplisit.
        let scope_efektif: String = match request.pilihan_satker.as_str() {
            "wilayah" if wilayah_terpakai.len() == 1 && wilayah_terpakai[0] != WILAYAH_PUSAT => {
                "wilayah".to_string()
            }
            "wilayah" => "sebagian".to_string(),
            "all" | "semua" if request.kecualikan_pusat => "sebagian".to_string(),
            lain => lain.to_string(),
        };
        let wilayah_id_simpan: Option<String> = (scope_efektif == "wilayah")
            .then(|| wilayah_terpakai.first().cloned())
            .flatten();
        let wilayah_ids_simpan: Option<Vec<String>> =
            (request.pilihan_satker == "wilayah").then(|| wilayah_terpakai.clone());

        // Angkatan dirapikan dan diperiksa SEBELUM apa pun ditulis: nilai buruk menolak permintaan,
        // bukan diam-diam diabaikan sehingga kampanye "untuk angkatan 202505" memuat semua pegawai.
        let angkatan: Vec<String> = crate::pakaian_dinas::models::normalkan_angkatan(
            request.angkatan.as_deref().unwrap_or(&[]),
        )
        .map_err(|pesan| bad_request(&pesan))?;
        let angkatan_param: Option<Vec<String>> = if angkatan.is_empty() {
            None
        } else {
            Some(angkatan.clone())
        };

        // One transaction: the campaign header, its clothing columns, its
        // per-satker workflow rows, and the frozen employee roster land together
        // or not at all. Before the roster snapshot this ran statement by
        // statement, so a failure partway left a campaign with columns but no
        // satker rows — nothing to open, nothing to fill.
        let mut client = self
            .pool
            .get()
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        // REPEATABLE READ: satu potret MySIMKARI untuk seluruh pembuatan. Kampanye membaca pegawai dua kali
        // (satker mana yang punya pegawai sasaran, lalu pembekuan daftarnya), dan pada Read Committed tiap
        // pernyataan punya potret sendiri: sinkron yang memindahkan pegawai di antara keduanya membuat satker
        // lama terbuka dengan daftar kosong, satker baru tak terbuka, dan pegawainya hilang dari daftar beku.
        // Transaksi ini hanya menulis baris baru miliknya sendiri, jadi tak ada konflik serialisasi.
        let tx = client
            .build_transaction()
            .isolation_level(tokio_postgres::IsolationLevel::RepeatableRead)
            .start()
            .await
            .map_err(|e| bad_request(&e.to_string()))?;

        // `00` dan `005016` adalah satu satker, tetapi kampanye yang hanya menyasar `005016`
        // tidak akan membekukan pegawai yang masih tercatat di `00`. Rekonsiliasi integrasi 014
        // memindahkan mereka SESUDAH kampanye dibuat, dan barisnya tak pernah ikut terbentuk.
        // Unit tujuannya tak bisa ditentukan dengan aman di sini (bergantung bidang/jabatan),
        // jadi tolak dengan pesan yang bisa ditindaklanjuti alih-alih menyimpan daftar tak lengkap.
        if resolved_satker_codes
            .iter()
            .any(|k| k.as_str() == KODE_PUSAT_PENAMPUNG)
            && !resolved_satker_codes
                .iter()
                .any(|k| k.as_str() == KODE_PUSAT_LAMA)
        {
            let tertinggal: i64 = tx
                .query_one(
                    r#"
                    SELECT COUNT(*)
                      FROM integrasi.mysimkari_pegawai p
                      JOIN integrasi.mysimkari_satker ms ON ms.api_id = p.satker_id
                     WHERE ms.kode_satker = $1
                       AND p.status_pegawai = 'aktif'
                       AND ($2::text[] IS NULL OR substring(p.nip FROM 9 FOR 6) = ANY($2))
                       AND (cardinality($3::uuid[]) = 0 OR EXISTS (
                             SELECT 1 FROM perlengkapan.ms_spesifikasi_pakaian_dinas s
                              WHERE s.id = ANY($3)
                                AND (s.gender NOT IN ('L', 'P') OR s.gender = upper(p.jk))))
                    "#,
                    &[&KODE_PUSAT_LAMA, &angkatan_param, &request.spesifikasi_ids],
                )
                .await
                .map_err(|e| bad_request(&e.to_string()))?
                .get(0);
            if tertinggal > 0 {
                return Err(bad_request(&format!(
                    "{tertinggal} pegawai masih tercatat di satker {KODE_PUSAT_LAMA} (KEJAKSAAN AGUNG) \
                     dan belum direkonsiliasi ke {KODE_PUSAT_PENAMPUNG}. Jalankan rekonsiliasi satker \
                     Integrasi (migrasi 014) sebelum membuat kampanye Kejaksaan Agung."
                )));
            }
        }

        // Insert main pengajuan. `roster_snapshot_at = $13` records WHEN the
        // employee list below was frozen; every role shows it as the as-of date.
        tx.execute(
            r#"
                INSERT INTO perlengkapan.pengajuan_pakaian_dinas
                    (id, nama, deskripsi, tgl_mulai, tgl_selesai, is_reguler, tahun,
                     pilihan_satker, dengan_unit_kerja, jenis_pakaian_dinas_id, aktivitas_id,
                     created_by, created_at, updated_at, scope_satker, wilayah_id,
                     roster_snapshot_at, angkatan, wilayah_ids, kecualikan_pusat)
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $13, $14, $15, $13, $16, $17, $18)
                "#,
            &[
                &id,
                &request.nama,
                &request.deskripsi,
                &request.tgl_mulai,
                &request.tgl_selesai,
                &request.is_reguler,
                &tahun,
                &request.pilihan_satker,
                &request.dengan_unit_kerja,
                &request.jenis_pakaian_dinas_id,
                &1000i32, // Initial status: Input
                &user_id,
                &now,
                // `scope_satker` = lingkup yang dibaca pembatas akses (lihat `scope_efektif`);
                // `pilihan_satker` di atas tetap yang dipilih pembuatnya.
                &scope_efektif,
                &wilayah_id_simpan,
                &angkatan_param,
                &wilayah_ids_simpan,
                &request.kecualikan_pusat,
            ],
        )
        .await
        .map_err(|e| bad_request(&e.to_string()))?;

        // Insert selected pakaian (specifications)
        for spec_id in &request.spesifikasi_ids {
            let pakaian_id = Uuid::new_v4();
            tx.execute(
                r#"
                    INSERT INTO perlengkapan.pengajuan_pakaian_dinas_pakaian
                        (id, pengajuan_id, jenis_pakaian_id, jenis_pakaian_nama,
                         spesifikasi_id, spesifikasi_nama, spesifikasi_ukuran_group,
                         jenis_ada_pilihan_hijab, subspesifikasi_gender)
                    -- Gender spesifikasi ikut dibekukan: spesifikasi khusus perempuan (mis. Hijab) tanpa ini
                    -- dianggap berlaku untuk semua, dan pegawai laki-laki diberi pilihan yang bukan miliknya.
                    -- 'SEMUA' disimpan NULL, sama dengan kolom lain yang berlaku untuk semua orang.
                    SELECT $1, $2, s.jenis_pakaian_dinas_id, j.nama, s.id, s.nama, s.ukuran_group,
                           COALESCE(j.ada_pilihan_hijab, false),
                           CASE WHEN s.gender IN ('L', 'P') THEN s.gender END
                    FROM perlengkapan.ms_spesifikasi_pakaian_dinas s
                    LEFT JOIN perlengkapan.ms_jenis_pakaian_dinas j ON s.jenis_pakaian_dinas_id = j.id
                    WHERE s.id = $3
                    "#,
                &[&pakaian_id, &id, spec_id],
            )
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        }

        for satker_id in &resolved_satker_codes {
            tx.execute(
                r#"
                    INSERT INTO perlengkapan.pengajuan_pakaian_dinas_satker_terpilih
                        (pengajuan_id, satker_id, is_show_in_form)
                    VALUES ($1, $2, true)
                    ON CONFLICT (pengajuan_id, satker_id) DO NOTHING
                    "#,
                &[&id, satker_id],
            )
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        }

        // Baris workflow per satker. Tanpa ini kampanye lahir tanpa satu pun
        // satker yang bisa dibuka: `_satker_terpilih` hanya mencatat SIAPA yang
        // disasar, sedangkan yang punya status, riwayat, dan tombol adalah
        // `_satker`. Terbukti: kampanye yang dibuat lewat API mengembalikan
        // `total_satker: 2` sementara daftar satkernya kosong, sehingga tidak
        // ada yang bisa diisi maupun diajukan.
        //
        // Dibuat di depan, bukan saat satker pertama kali membuka: pusat perlu
        // melihat siapa yang BELUM mulai, dan daftar yang hanya memuat yang
        // sudah bergerak tidak bisa menjawab itu.
        let satker_workflow: Vec<String> = if resolved_satker_codes.is_empty() {
            // "semua": seluruh satker MySIMKARI. Daftarnya diambil dari SoT,
            // bukan dikirim klien.
            tx.query(
                "SELECT kode_satker FROM integrasi.mysimkari_satker
                     WHERE kode_satker IS NOT NULL AND btrim(kode_satker) <> ''
                     ORDER BY kode_satker",
                &[],
            )
            .await
            .map_err(|e| bad_request(&e.to_string()))?
            .iter()
            .map(|row| row.get::<_, String>("kode_satker"))
            .collect()
        } else {
            resolved_satker_codes.clone()
        };

        // Kampanye untuk angkatan tertentu hanya membuka satker yang punya pegawai angkatan itu:
        // satker tanpa satu pun pegawai sasaran tak punya apa-apa untuk diisi dan hanya akan
        // tampil sebagai "belum mulai" selamanya. Pegawainya dicari dengan gabungan yang sama dengan
        // pembekuan daftar di bawah, supaya keduanya tak berbeda.
        let satker_workflow: Vec<String> = match &angkatan_param {
            None => satker_workflow,
            Some(daftar) => {
                let punya: Vec<String> = tx
                    .query(
                        "SELECT DISTINCT ms.kode_satker
                           FROM integrasi.mysimkari_pegawai p
                           JOIN integrasi.mysimkari_satker ms ON ms.api_id = p.satker_id
                          WHERE ms.kode_satker = ANY($1)
                            AND p.status_pegawai = 'aktif'
                            AND substring(p.nip FROM 9 FOR 6) = ANY($2)",
                        &[&satker_workflow, daftar],
                    )
                    .await
                    .map_err(|e| bad_request(&e.to_string()))?
                    .iter()
                    .map(|row| row.get::<_, String>(0))
                    .collect();
                if punya.is_empty() {
                    return Err(bad_request(&format!(
                        "Tidak ada pegawai berangkatan {} di satker yang dipilih.",
                        daftar.join(", ")
                    )));
                }
                satker_workflow
                    .into_iter()
                    .filter(|k| punya.contains(k))
                    .collect()
            }
        };

        // Kolom khusus satu gender (mis. Hijab = perempuan) tak berlaku untuk pegawai gender lain. Satker yang
        // pegawai sasarannya (angkatan yang dipilih) tak satu pun punya kolom yang berlaku akan terbuka tanpa
        // sel yang bisa diisi, dan tombol Ajukan menuntut sekurangnya satu ukuran: tak akan pernah bisa
        // dikirim. Maka hanya satker yang punya sekurangnya satu pasangan (pegawai, kolom) berlaku yang dibuka,
        // memakai gender spesifikasi yang sama dengan yang dibekukan ke kolom kampanye di atas. Bila semua
        // kolom berlaku untuk semua orang dan tak ada angkatan, daftar dibiarkan (perilaku lama).
        let ada_kolom_khusus: bool = if request.spesifikasi_ids.is_empty() {
            false
        } else {
            tx.query_one(
                "SELECT EXISTS (SELECT 1 FROM perlengkapan.ms_spesifikasi_pakaian_dinas
                                 WHERE id = ANY($1) AND gender IN ('L', 'P'))",
                &[&request.spesifikasi_ids],
            )
            .await
            .map_err(|e| bad_request(&e.to_string()))?
            .get(0)
        };
        let satker_workflow: Vec<String> = if angkatan_param.is_none() && !ada_kolom_khusus {
            satker_workflow
        } else {
            let berlaku: Vec<String> = tx
                .query(
                    "SELECT DISTINCT ms.kode_satker
                       FROM integrasi.mysimkari_pegawai p
                       JOIN integrasi.mysimkari_satker ms ON ms.api_id = p.satker_id
                      WHERE ms.kode_satker = ANY($1)
                        AND p.status_pegawai = 'aktif'
                        AND ($2::text[] IS NULL OR substring(p.nip FROM 9 FOR 6) = ANY($2))
                        AND EXISTS (
                              SELECT 1 FROM perlengkapan.ms_spesifikasi_pakaian_dinas s
                               WHERE s.id = ANY($3)
                                 AND (s.gender NOT IN ('L', 'P') OR s.gender = upper(p.jk)))",
                    &[&satker_workflow, &angkatan_param, &request.spesifikasi_ids],
                )
                .await
                .map_err(|e| bad_request(&e.to_string()))?
                .iter()
                .map(|row| row.get::<_, String>(0))
                .collect();
            if berlaku.is_empty() {
                return Err(bad_request(
                    "Tidak ada pegawai sasaran yang punya kolom ukuran berlaku di satker yang dipilih \
                     (kolom khusus laki-laki atau perempuan tak berlaku untuk gender lain).",
                ));
            }
            satker_workflow
                .into_iter()
                .filter(|k| berlaku.contains(k))
                .collect()
        };

        for satker_id in &satker_workflow {
            // Tak ada unique constraint pada (pengajuan_id, satker_id), jadi
            // penjagaannya di predikat — `ON CONFLICT` akan diam-diam tidak
            // melakukan apa pun karena tak ada konflik yang bisa dideteksi.
            tx.execute(
                r#"
                    INSERT INTO perlengkapan.pengajuan_pakaian_dinas_satker
                        (pengajuan_id, satker_id, aktivitas_id, created_by)
                    -- Cast eksplisit, bukan hiasan: tanpa itu Postgres
                    -- menyimpulkan `$2` sebagai `text` dari daftar SELECT dan
                    -- sebagai `character varying` dari perbandingan di
                    -- NOT EXISTS, lalu menolak seluruh pernyataan dengan
                    -- "inconsistent types deduced for parameter $2". Lolos
                    -- `cargo check` maupun clippy — hanya tes terhadap
                    -- Postgres sungguhan yang menangkapnya.
                    SELECT $1::uuid, $2::varchar, 1000, $3::uuid
                    WHERE NOT EXISTS (
                        SELECT 1 FROM perlengkapan.pengajuan_pakaian_dinas_satker
                        WHERE pengajuan_id = $1::uuid AND satker_id = $2::varchar
                    )
                    "#,
                &[&id, satker_id, &user_id],
            )
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        }

        // BEKUKAN daftar pegawai per satker target (V018). Satu INSERT..SELECT
        // untuk seluruh satker: `satker_workflow` adalah daftar kode_satker yang
        // barisnya baru saja dibuat. Identitasnya dari `integrasi.mysimkari_pegawai`
        // apa adanya saat ini, lalu tidak pernah disentuh lagi — inilah yang
        // membuat "data pegawai per <tanggal>" yang sama berlaku untuk semua
        // role, dan tidak berubah walau MySIMKARI berubah esok hari.
        tx.execute(
            r#"
                INSERT INTO perlengkapan.pengajuan_pakaian_dinas_pegawai_snapshot
                    (pengajuan_id, satker_id, nip, nama_pegawai, pangkat, jabatan, eselon,
                     jenis_kelamin, gol_kd, jenis, foto, snapshot_at)
                -- `COALESCE(p.nama, p.nip)`: MySIMKARI mengizinkan nama NULL dan
                -- penyimpanannya memang menulis NULL saat nama tak tersedia.
                -- Kolom snapshot NOT NULL, jadi menyalin NULL apa adanya
                -- menggagalkan seluruh transaksi — dan karena ini satu
                -- INSERT..SELECT untuk semua satker target, satu pegawai tanpa
                -- nama memblokir pembuatan periode untuk SELURUH satker.
                -- Pegawai tetap ikut serta; NIP dipakai sebagai label pengganti.
                SELECT $1::uuid, ms.kode_satker, p.nip, COALESCE(p.nama, p.nip), p.golpang, p.jabatan,
                       p.eselon, p.jk, p.gol_kd, p.jenis_jabatan_terakhir, p.foto, $2
                FROM integrasi.mysimkari_pegawai p
                JOIN integrasi.mysimkari_satker ms ON ms.api_id = p.satker_id
                WHERE ms.kode_satker = ANY($3)
                  AND p.status_pegawai = 'aktif'
                  -- Angkatan = NIP digit 9-14 (TMT CPNS, YYYYMM); NULL = semua pegawai.
                  AND ($4::text[] IS NULL OR substring(p.nip FROM 9 FOR 6) = ANY($4))
                  -- Hanya pegawai yang punya SEDIKITNYA SATU kolom berlaku (gender spesifikasi yang dibekukan):
                  -- aturan yang sama dengan pemilihan satker di atas. Pegawai tanpa kolom berlaku tak punya
                  -- sel yang bisa diisi, namun ikut terhitung "belum selesai" di kesiapan dan progres.
                  AND (cardinality($5::uuid[]) = 0 OR EXISTS (
                        SELECT 1 FROM perlengkapan.ms_spesifikasi_pakaian_dinas s
                         WHERE s.id = ANY($5)
                           AND (s.gender NOT IN ('L', 'P') OR s.gender = upper(p.jk))))
                ON CONFLICT (pengajuan_id, satker_id, nip) DO NOTHING
                "#,
            &[
                &id,
                &now,
                &satker_workflow,
                &angkatan_param,
                &request.spesifikasi_ids,
            ],
        )
        .await
        .map_err(|e| bad_request(&e.to_string()))?;

        tx.commit().await.map_err(|e| bad_request(&e.to_string()))?;

        // The transaction just added the whole frozen roster (about 21,000 rows) and one row per satker to
        // tables the planner knows as empty, and autovacuum only analyzes them a while later. The progress
        // and readiness queries run the moment the campaign opens, and on those statistics one of them
        // ran for 25 minutes on production (2026-12-12), held its locks, and stalled the deploy migration
        // queued behind it. Analyze right away; the campaign already exists, so a failure here is logged,
        // never returned.
        for tabel in [
            "perlengkapan.pengajuan_pakaian_dinas_pegawai_snapshot",
            "perlengkapan.pengajuan_pakaian_dinas_satker",
        ] {
            if let Err(e) = client.batch_execute(&format!("ANALYZE {tabel}")).await {
                tracing::warn!(error = %e, tabel, "ANALYZE sesudah membuat pengajuan gagal");
            }
        }

        self.get_pengajuan_by_id(id).await
    }

    /// Resolve `kode_satker` untuk satu wilayah Kejaksaan Tinggi (#19), sumber
    /// `integrasi.v_satker_wilayah`. Kembar dgn
    /// `KebutuhanBmnRepository::list_satker_codes_by_wilayah` — nama dan bentuk
    /// sengaja disamakan.
    ///
    /// Sebelum V006/#94 fungsi ini `SELECT id` lalu membacanya sebagai `Uuid`,
    /// padahal kolomnya `BIGSERIAL` → tokio-postgres menolak konversi dan
    /// pembuatan campaign ber-scope "wilayah" selalu gagal.
    pub async fn list_satker_codes_by_wilayah(&self, wilayah: &str) -> AppResult<Vec<String>> {
        if wilayah == WILAYAH_PUSAT {
            return self.list_satker_codes_pusat().await;
        }
        let client = self
            .pool
            .get()
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        let rows = client
            .query(
                // `wilayah_code` = kode_satker Kejati penaung. Dulu ini
                // membaca `mysimkari_satker.wilayah`, yang berisi I/II/III:
                // menargetkan satu "wilayah" berarti menargetkan 238 satker.
                "SELECT kode_satker FROM integrasi.v_satker_wilayah \
                 WHERE wilayah_code = $1 ORDER BY kode_satker",
                &[&wilayah],
            )
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        Ok(rows
            .iter()
            .map(|r| r.get::<_, String>("kode_satker"))
            .collect())
    }

    /// Satker "wilayah" Kejaksaan Agung: Kejaksaan Agung sendiri dan semua unit pusat (Jaksa Agung Muda, Badiklat,
    /// Badan Pemulihan Aset), atase, dan Rumah Sakit Adhyaksa: yang tak punya Kejaksaan Tinggi di atasnya.
    /// Aturannya sama dengan [`Self::satker_jalur_pusat_dengan`] (bukan kantor regional dan tanpa baris di
    /// `v_satker_wilayah`), supaya satu satker tak bisa pusat menurut satu tempat dan daerah menurut tempat lain.
    /// `00` tidak ikut bila `005016` ada: keduanya satu satker (lihat [`Self::list_satker_pilihan`]).
    pub async fn list_satker_codes_pusat(&self) -> AppResult<Vec<String>> {
        let client = self
            .pool
            .get()
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        let rows = client
            .query(
                "SELECT s.kode_satker FROM integrasi.mysimkari_satker s
                  WHERE s.kode_satker IS NOT NULL AND btrim(s.kode_satker) <> ''
                    AND s.tipe_satker IS NOT NULL
                    AND lower(s.tipe_satker) NOT LIKE '%kejaksaan tinggi%'
                    AND lower(s.tipe_satker) NOT LIKE '%kejaksaan negeri%'
                    AND NOT EXISTS (SELECT 1 FROM integrasi.v_satker_wilayah w WHERE w.kode_satker = s.kode_satker)
                    AND NOT (s.kode_satker = '00' AND EXISTS (
                            SELECT 1 FROM integrasi.mysimkari_satker x WHERE x.kode_satker = '005016'))
                    AND s.kode_satker <> '0100000'
                  ORDER BY s.kode_satker",
                &[],
            )
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        Ok(rows
            .iter()
            .map(|r| r.get::<_, String>("kode_satker"))
            .collect())
    }

    /// Daftar "wilayah hukum" di form kampanye: setiap Kejaksaan Tinggi, ditambah "KEJAKSAAN AGUNG" (kode
    /// [`WILAYAH_PUSAT`]) untuk satker yang tak berada di bawah Kejaksaan Tinggi mana pun. Kejaksaan Agung adalah
    /// sebuah wilayah, bukan satker, jadi ia dipilih di sini, bukan hanya lewat "satuan kerja tertentu".
    /// Ia hanya muncul bila [`Self::list_satker_codes_pusat`] memang punya satker sasaran.
    pub async fn list_wilayah_pilihan(
        &self,
    ) -> AppResult<Vec<crate::kebutuhan_bmn::models::WilayahKejati>> {
        use crate::kebutuhan_bmn::models::WilayahKejati;
        // Wilayah hanya ditawarkan bila benar-benar punya satker sasaran. Memakai predicate yang
        // sama dengan pembuatan kampanye, supaya pilihan yang ditawarkan tak ditolak saat disimpan.
        let ada_pusat = !self.list_satker_codes_pusat().await?.is_empty();
        let client = self
            .pool
            .get()
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        let rows = client
            .query(
                "SELECT DISTINCT wilayah_code, wilayah_nama FROM integrasi.v_satker_wilayah ORDER BY wilayah_nama",
                &[],
            )
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        let mut daftar = Vec::new();
        if ada_pusat {
            daftar.push(WilayahKejati {
                kode: WILAYAH_PUSAT.to_string(),
                nama: NAMA_WILAYAH_PUSAT.to_string(),
            });
        }
        daftar.extend(rows.iter().map(|r| {
            WilayahKejati {
                kode: r.get("wilayah_code"),
                nama: r
                    .get::<_, Option<String>>("wilayah_nama")
                    .unwrap_or_default(),
            }
        }));
        Ok(daftar)
    }

    /// Satker yang berada di bawah sebuah Kejaksaan Tinggi (punya baris di `v_satker_wilayah`).
    /// Yang tak ada di sini adalah Kejaksaan Agung dan unit pusatnya (wilayah SIMAN 0199).
    pub async fn list_satker_codes_di_bawah_kejati(&self) -> AppResult<Vec<String>> {
        let client = self
            .pool
            .get()
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        let rows = client
            .query(
                "SELECT kode_satker FROM integrasi.v_satker_wilayah ORDER BY kode_satker",
                &[],
            )
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        Ok(rows
            .iter()
            .map(|r| r.get::<_, String>("kode_satker"))
            .collect())
    }

    /// Satker untuk pemilih "satuan kerja tertentu": kode, nama, dan Kejati penaungnya (NULL bila
    /// satker pusat). `q` mencari pada nama dan kode, `wilayah` membatasi ke satu Kejati. Dibatasi
    /// `batas` baris (terurut kode) supaya daftar 540-an satker tak dikirim sekaligus.
    pub async fn list_satker_pilihan(
        &self,
        q: Option<&str>,
        wilayah: Option<&str>,
        batas: i64,
    ) -> AppResult<Vec<SatkerPilihan>> {
        let client = self
            .pool
            .get()
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        let cari: Option<String> = q
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(|t| format!("%{}%", t.replace('%', "\\%").replace('_', "\\_")));
        let wilayah: Option<String> = wilayah
            .map(str::trim)
            .filter(|w| !w.is_empty())
            .map(str::to_string);
        let rows = client
            .query(
                // Kode Kemenkeu = digit 10-15 kode SIMAN (`006010 0600 006050 000 KD`: Kejati Aceh 006050). Satker
                // yang dipasangkan ke beberapa kode SIMAN memakai yang terverifikasi lebih dulu. Satker pusat yang
                // kodenya MySIMKARI-nya sudah 6 digit (005016) tanpa pasangan memakai kodenya sendiri.
                //
                // `0100000` (KEJAKSAAN AGUNG REPUBLIK INDONESIA) tidak ditawarkan: baris sisa tarikan MySIMKARI 2026-08-25
                // yang tak pernah muncul lagi (tanpa pegawai, tanpa pasangan SIMAN, tanpa aset). Tarikan hanya menambah
                // dan memperbarui baris, tak pernah menghapusnya, jadi baris itu tak bisa hilang dengan sendirinya.
                //
                // `00` (KEJAKSAAN AGUNG) tidak ditawarkan bila `005016` (Jaksa Agung Muda Bidang Pembinaan) ada:
                // keduanya satu satker (keputusan pemilik sistem, 2026-12-16), dan pegawai Kejaksaan Agung yang
                // tak masuk unit mana pun memang dikumpulkan di 005016 (aturan `penampung`, integrasi 014).
                "SELECT s.kode_satker, COALESCE(s.nama_satker, s.kode_satker) AS nama_satker,
                        w.wilayah_code, w.wilayah_nama,
                        COALESCE(k.kode, CASE WHEN s.kode_satker ~ '^[0-9]{6}$' THEN s.kode_satker END) AS kode_kemenkeu
                   FROM integrasi.mysimkari_satker s
                   LEFT JOIN integrasi.v_satker_wilayah w ON w.kode_satker = s.kode_satker
                   LEFT JOIN LATERAL (
                        SELECT NULLIF(substring(c.kdsatker_keu FROM 10 FOR 6), '') AS kode
                          FROM integrasi.v_satker_code_map c
                         WHERE c.kode_satker = s.kode_satker AND c.kdsatker_keu IS NOT NULL
                         ORDER BY c.verified DESC, c.kdsatker_keu
                         LIMIT 1
                   ) k ON true
                  WHERE s.kode_satker IS NOT NULL AND btrim(s.kode_satker) <> ''
                    AND NOT (s.kode_satker = '00' AND EXISTS (
                            SELECT 1 FROM integrasi.mysimkari_satker x WHERE x.kode_satker = '005016'))
                    AND s.kode_satker <> '0100000'
                    AND ($1::text IS NULL OR s.nama_satker ILIKE $1 OR s.kode_satker ILIKE $1
                         OR COALESCE(k.kode, '') ILIKE $1)
                    AND ($2::text IS NULL OR w.wilayah_code = $2)
                  ORDER BY s.kode_satker
                  LIMIT $3",
                &[&cari, &wilayah, &batas],
            )
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        Ok(rows
            .iter()
            .map(|r| SatkerPilihan {
                kode: r.get("kode_satker"),
                kode_kemenkeu: r.get("kode_kemenkeu"),
                nama: r.get("nama_satker"),
                wilayah_kode: r.get("wilayah_code"),
                wilayah_nama: r.get("wilayah_nama"),
                pusat: r.get::<_, Option<String>>("wilayah_code").is_none(),
            })
            .collect())
    }

    /// Does this satker have NO Kejaksaan Tinggi above it? True for Kejaksaan Agung, its pusat units, the
    /// attachés and Rumah Sakit Adhyaksa: they have no row in `integrasi.v_satker_wilayah`, so no
    /// `validator_wilayah` can act for them, and their pakaian dinas goes to pusat directly.
    ///
    /// Defensive on purpose: absent from the view is not enough. A Kejari or Cabjari whose hierarchy is
    /// broken upstream is also absent, and must NOT skip its wilayah; a satker of a Kejati/Kejari/Cabjari
    /// type, an unknown satker, or one with no type is therefore never "jalur pusat".
    pub async fn satker_jalur_pusat(&self, satker_id: &str) -> AppResult<bool> {
        let client = self
            .pool
            .get()
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        Self::satker_jalur_pusat_dengan(&**client, satker_id).await
    }

    /// Sama dengan [`Self::satker_jalur_pusat`] tetapi memakai koneksi yang SUDAH dipegang pemanggil.
    /// Pemanggil yang sedang memegang satu koneksi (muat roster, impor Excel di dalam transaksi) tak boleh
    /// meminta koneksi kedua dari kolam yang sama: bila semua koneksi dipegang permintaan yang menunggu
    /// koneksi kedua, tak satu pun maju sampai waktu tunggu habis, dan impor yang kehabisan waktu
    /// membatalkan seluruh spreadsheet.
    ///
    /// Jalur pusat = satker bertipe BUKAN kantor Kejaksaan regional (Kejaksaan Tinggi/Negeri, termasuk
    /// Cabang) dan tak punya Kejati di `v_satker_wilayah`. Pencocokan memakai "kejaksaan negeri/tinggi",
    /// bukan sekadar "negeri": tipe "Perwakilan Luar Negeri" (atase) mengandung "negeri" dan salah dianggap
    /// regional, sehingga pengajuannya berhenti di 1001 tanpa validator wilayah. Tipe tak dikenal (tak NULL,
    /// bukan kantor regional, tanpa Kejati) ikut jalur pusat; Kejari dengan hierarki rusak tetap regional.
    pub async fn satker_jalur_pusat_dengan(
        client: &impl tokio_postgres::GenericClient,
        satker_id: &str,
    ) -> AppResult<bool> {
        let row = client
            .query_one(
                "SELECT EXISTS ( \
                     SELECT 1 FROM integrasi.mysimkari_satker s \
                      WHERE s.kode_satker = $1 \
                        AND s.tipe_satker IS NOT NULL \
                        AND lower(s.tipe_satker) NOT LIKE '%kejaksaan tinggi%' \
                        AND lower(s.tipe_satker) NOT LIKE '%kejaksaan negeri%' \
                        AND NOT EXISTS (SELECT 1 FROM integrasi.v_satker_wilayah w \
                                         WHERE w.kode_satker = s.kode_satker) \
                 ) AS jalur_pusat",
                &[&satker_id],
            )
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        Ok(row.get::<_, bool>("jalur_pusat"))
    }

    /// Refuse a change to a campaign that is outside its dates.
    ///
    /// After `tgl_selesai` NOTHING changes for anyone (the legacy report locks the
    /// whole form the same way), so a closed campaign is extended by the pusat
    /// validator, not worked around. Before `tgl_mulai`, `perlu_sudah_mulai`
    /// decides: the satker's own entries need the window to have opened, a
    /// validator's decision on an entry that exists does not.
    pub async fn pastikan_periode(
        &self,
        pengajuan_id: Uuid,
        perlu_sudah_mulai: bool,
    ) -> AppResult<()> {
        let client = self
            .pool
            .get()
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        let row = client
            .query_opt(
                "SELECT is_reguler, tgl_mulai, tgl_selesai \
                 FROM perlengkapan.pengajuan_pakaian_dinas WHERE id = $1",
                &[&pengajuan_id],
            )
            .await
            .map_err(|e| bad_request(&e.to_string()))?
            .ok_or_else(|| AppError::NotFound("Pengajuan tidak ditemukan".to_string()))?;
        let status = status_periode(
            row.get("is_reguler"),
            row.get("tgl_mulai"),
            row.get("tgl_selesai"),
            hari_ini_wib(),
        );
        match status {
            Periode::Terbuka => Ok(()),
            Periode::BelumDibuka(mulai) if perlu_sudah_mulai => Err(bad_request(&format!(
                "Kegiatan belum dibuka: pengisian dimulai {}",
                mulai.format("%d-%m-%Y")
            ))),
            Periode::BelumDibuka(_) => Ok(()),
            Periode::Ditutup(selesai) => Err(bad_request(&format!(
                "Kegiatan sudah ditutup pada {}. Perubahan tidak dapat dilakukan lagi; \
                 hubungi validator pusat untuk memperpanjang periode",
                selesai.format("%d-%m-%Y")
            ))),
        }
    }

    /// Edit a campaign's name, description and dates; what is absent stays.
    pub async fn update_pengajuan(
        &self,
        id: Uuid,
        request: &UpdatePengajuanRequest,
    ) -> AppResult<PengajuanPakaianDinas> {
        let client = self
            .pool
            .get()
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        let row = client
            .query_opt(
                "SELECT nama, deskripsi, tgl_mulai, tgl_selesai \
                 FROM perlengkapan.pengajuan_pakaian_dinas WHERE id = $1",
                &[&id],
            )
            .await
            .map_err(|e| bad_request(&e.to_string()))?
            .ok_or_else(|| AppError::NotFound("Pengajuan tidak ditemukan".to_string()))?;
        let nama: String = request.nama.clone().unwrap_or_else(|| row.get("nama"));
        let deskripsi: Option<String> = request
            .deskripsi
            .clone()
            .or_else(|| row.get::<_, Option<String>>("deskripsi"));
        let mulai: Option<NaiveDate> = request.tgl_mulai.or_else(|| row.get("tgl_mulai"));
        let selesai: Option<NaiveDate> = request.tgl_selesai.or_else(|| row.get("tgl_selesai"));
        if let (Some(m), Some(s)) = (mulai, selesai)
            && m > s
        {
            return Err(bad_request(
                "Tanggal mulai tidak boleh lebih besar dari tanggal selesai",
            ));
        }
        client
            .execute(
                "UPDATE perlengkapan.pengajuan_pakaian_dinas \
                 SET nama = $2, deskripsi = $3, tgl_mulai = $4, tgl_selesai = $5, updated_at = now() \
                 WHERE id = $1",
                &[&id, &nama, &deskripsi, &mulai, &selesai],
            )
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        self.get_pengajuan_by_id(id).await
    }

    pub async fn delete_pengajuan(&self, id: Uuid) -> AppResult<()> {
        let client = self
            .pool
            .get()
            .await
            .map_err(|e| bad_request(&e.to_string()))?;

        // Check if pengajuan exists and is still in initial status
        let pengajuan = self.get_pengajuan_by_id(id).await?;
        if pengajuan.aktivitas_id != 1000 {
            return Err(bad_request(
                "Hanya pengajuan dengan status 'Input' yang dapat dihapus",
            ));
        }

        // The header check above is not protection: nothing ever moves the HEADER off
        // 1000 (the workflow runs per satker, on the participation rows), so it passed
        // for every campaign there has ever been. What a delete destroys is what the
        // satker rows hold — sizes entered, submissions, approvals and their history —
        // and a campaign with ANY satker past Penyiapan has work in it. Refuse that;
        // a campaign nobody has submitted to is the only one that may go.
        let berjalan: i64 = client
            .query_one(
                "SELECT COUNT(*) FROM perlengkapan.pengajuan_pakaian_dinas_satker \
                 WHERE pengajuan_id = $1 AND aktivitas_id <> 1000",
                &[&id],
            )
            .await
            .map_err(|e| bad_request(&e.to_string()))?
            .get(0);
        if berjalan > 0 {
            return Err(bad_request(&format!(
                "Pengajuan tidak dapat dihapus: {berjalan} satker sudah mengajukan atau sedang \
                 diproses. Hanya pengajuan yang belum diajukan satu pun satker yang dapat dihapus."
            )));
        }

        // Every child table (satker rows, their pegawai / ukuran / aktivitas, the pakaian
        // columns, satker_terpilih) references the campaign ON DELETE CASCADE, so this is
        // ONE statement and therefore all-or-nothing. It used to be six DELETEs with
        // `.ok()` on each: no transaction, and any failure swallowed.
        let result = client
            .execute(
                "DELETE FROM perlengkapan.pengajuan_pakaian_dinas WHERE id = $1",
                &[&id],
            )
            .await
            .map_err(|e| bad_request(&e.to_string()))?;

        if result == 0 {
            return Err(AppError::NotFound("Pengajuan tidak ditemukan".to_string()));
        }

        Ok(())
    }

    // ============ Pengajuan Satker ============
}
