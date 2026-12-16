// Dashboard repository for database queries

use crate::dashboard::models::*;
use crate::shared::agg_cache;
use crate::shared::error::AppError;
// Which half of `integrasi.siman_aset` the SIMAN ingest actually writes, and in
// what format. Shared with bank_aset and pemakaian_bmn so a fix in one place
// cannot leave the others reading the dead half — which is exactly what
// happened here after the condition column was corrected but `kode_barang`
// and `kategori_aset` were not.
use crate::bank_aset::AsetScope;
use crate::shared::satker_scope::{BoxedParam, SatkerScope, as_refs, scope_and};
use crate::shared::siman_columns::{ASSET_KODE_BARANG_SQL, ASSET_KONDISI_BAIK_PREDICATE};
use deadpool_postgres::Pool;
use std::collections::HashMap;

/// `AsetScope` as an extra `AND` over `integrasi.siman_aset.kdsatker_keu`.
///
/// Sibling of [`scope_and`], which does the same for the MySIMKARI-keyed
/// workflow tables. Two scopes are needed on this one module because the
/// dashboard aggregates BOTH sides: perlengkapan's own workflow rows (keyed by
/// MySIMKARI `kode_satker`) and SIMAN assets (keyed by the disjoint finance
/// code `kdsatker_keu`). Filtering one and not the other is how a "scoped"
/// dashboard still reports 624 533 national assets.
fn aset_and(scope: &AsetScope, params: &mut Vec<BoxedParam>) -> String {
    match scope.push_condition(params) {
        Some(cond) => format!(" AND {cond}"),
        None => String::new(),
    }
}

/// Human label for a workflow status, resolved from the seeded master rather
/// than shown raw.
///
/// These two rekaps grouped by the `status` TEXT column and put its literal
/// contents on screen: users read `KONSEP_SK_GENERATED`, `SUBMIT_WILAYAH`,
/// `SUBMIT_PUSAT`, `ACTIVE`. The integer `status_kode` beside it (4005, 4001,
/// 4003, 3004) resolves through `ms_workflow_status` to "Konsep SK Digenerate",
/// "Diajukan ke Validator Wilayah", "Diajukan ke Validator Pusat", "Aktif" —
/// which is exactly what `fetch_kebutuhan_metrics` above already does. Doing it
/// here too means one definition of a status label instead of a translation
/// table in the frontend that drifts from the seed.
///
/// Three levels, in order of how much is actually known:
///   1. the master's name — the answer whenever the code is seeded;
///   2. `Kode 4009` when there IS a code but no master row — obviously
///      unmapped, so a missing seed reads as a gap rather than as a
///      plausible-looking constant;
///   3. the raw `status` text when there is no code at all, which is the
///      legacy shape and at least a real word. An earlier draft of this
///      constant folded 2 and 3 together and produced "Kode DRAFT" — the test
///      caught it.
const STATUS_LABEL_SQL: &str = "COALESCE(w.nama, \
     CASE WHEN p.status_kode IS NOT NULL THEN 'Kode ' || p.status_kode::text END, \
     p.status)";

/// `AsetScope` as a complete `WHERE` clause (empty for the unrestricted tier).
fn aset_where(scope: &AsetScope, params: &mut Vec<BoxedParam>) -> String {
    match scope.push_condition(params) {
        Some(cond) => format!(" WHERE {cond}"),
        None => String::new(),
    }
}

/// Fetch kebutuhan metrics from database
pub async fn fetch_kebutuhan_metrics(
    db_pool: &Pool,
    params: &DashboardParams,
    scope: &SatkerScope,
) -> Result<KebutuhanMetrics, AppError> {
    let client = db_pool.get().await?;

    // Total by status. The unit of "a kebutuhan" is the PER-SATKER response
    // (`pengajuan_kebutuhan_bmn_satker`), not the campaign — the campaign carries
    // its own separate status. The human label comes from `ms_workflow_status`
    // rather than being hard-coded, so it cannot drift from the seed.
    let mut sp: Vec<BoxedParam> = vec![Box::new(params.tahun_anggaran)];
    let sp_scope = scope_and(scope, "ps.satker_id", &mut sp);
    let status_query = format!(
        r#"
        SELECT COALESCE(w.nama, 'Kode ' || ps.status_kode::text) AS status,
               COUNT(*) AS count
        FROM perlengkapan.pengajuan_kebutuhan_bmn_satker ps
        JOIN perlengkapan.pengajuan_kebutuhan_bmn p ON p.id = ps.pengajuan_id
        LEFT JOIN perlengkapan.ms_workflow_status w
               ON w.modul = 'kebutuhan_bmn' AND w.kode = ps.status_kode
        WHERE p.tahun = $1{sp_scope}
        GROUP BY status
    "#
    );

    let rows = client.query(status_query.as_str(), &as_refs(&sp)).await?;

    let total_by_status: HashMap<String, i64> = rows
        .into_iter()
        .map(|row| (row.get("status"), row.get("count")))
        .collect();

    // Total by satker (top 10). `ps.satker_id` holds the MySIMKARI `kode_satker`,
    // so the name resolves from the SoT (`integrasi.mysimkari_satker`) — NOT from
    // `authenc.satkers`, which is an IAM read-model and whose column is `name`
    // anyway (the old query selected a non-existent `s.nama`).
    let mut kp: Vec<BoxedParam> = vec![Box::new(params.tahun_anggaran)];
    let kp_scope = scope_and(scope, "ps.satker_id", &mut kp);
    let satker_query = format!(
        r#"
        SELECT ps.satker_id,
               COALESCE(ms.nama_satker, ps.satker_nama, ps.satker_id) AS satker_nama,
               COUNT(*) AS count
        FROM perlengkapan.pengajuan_kebutuhan_bmn_satker ps
        JOIN perlengkapan.pengajuan_kebutuhan_bmn p ON p.id = ps.pengajuan_id
        LEFT JOIN integrasi.mysimkari_satker ms ON ms.kode_satker = ps.satker_id
        WHERE p.tahun = $1{kp_scope}
        -- Group by the SOURCE columns, not the output alias: `satker_nama` is
        -- also an input column here (ps.satker_nama), so `GROUP BY satker_nama`
        -- binds to the input and leaves ms.nama_satker ungrouped.
        GROUP BY ps.satker_id, ms.nama_satker, ps.satker_nama
        ORDER BY count DESC
        LIMIT 10
    "#
    );

    let rows = client.query(satker_query.as_str(), &as_refs(&kp)).await?;

    let total_by_satker: Vec<SatkerCount> = rows
        .into_iter()
        .map(|row| SatkerCount {
            satker_id: row.get("satker_id"),
            satker_nama: row.get("satker_nama"),
            count: row.get("count"),
        })
        .collect();

    // Total by tahun (last 5 years), counted over per-satker responses.
    let mut tp: Vec<BoxedParam> = Vec::new();
    // `WHERE TRUE` so the scope can be spliced in unconditionally: this query
    // has no filter of its own, and the unrestricted tier contributes the empty
    // string.
    let tp_scope = scope_and(scope, "ps.satker_id", &mut tp);
    let tahun_query = format!(
        r#"
        SELECT p.tahun AS tahun_anggaran, COUNT(*) AS count
        FROM perlengkapan.pengajuan_kebutuhan_bmn_satker ps
        JOIN perlengkapan.pengajuan_kebutuhan_bmn p ON p.id = ps.pengajuan_id
        WHERE TRUE{tp_scope}
        GROUP BY p.tahun
        ORDER BY p.tahun DESC
        LIMIT 5
    "#
    );

    let rows = client.query(tahun_query.as_str(), &as_refs(&tp)).await?;

    let total_by_tahun: HashMap<i32, i64> = rows
        .into_iter()
        .map(|row| (row.get("tahun_anggaran"), row.get("count")))
        .collect();

    Ok(KebutuhanMetrics {
        total_by_status,
        total_by_satker,
        total_by_tahun,
    })
}

/// Fetch gap analysis (top N asset types with largest gaps)
pub async fn fetch_gap_analysis(
    db_pool: &Pool,
    limit: i64,
    scope: &SatkerScope,
    aset_scope: &AsetScope,
) -> Result<Vec<GapAnalysisResult>, AppError> {
    // The connection is scoped to the campaign query below and is back in the pool before the cached SIMAN side
    // is fetched: that call checks out its own (the data version, then the aggregate on a miss), and a request that
    // held this one meanwhile could deadlock the pool.

    // Requested items live on `..._satker_barang` (nama / kode_barang / jumlah);
    // the year filter has to climb to the campaign. Aggregated per kode_barang so
    // one row per asset type, which is what "top N gaps" means.
    //
    // The SIMAN side had TWO independent reasons to match nothing, so every gap
    // came back equal to the full requested quantity — the exact symptom the
    // condition-column comment below says was already fixed:
    //
    //   1. `sa.kode_barang` is populated in 0 of 624 533 rows. The ingest derives
    //      its INSERT columns from the SIMAN payload's keys
    //      (`layanan/integrasi/src/db.rs`), and SIMAN sends `kd_brg`.
    //   2. FORMAT: `kd_brg` is ten digits with NO dots (3050201002) while the
    //      request side stores the dotted presentation form (3.05.02.01.002), so
    //      fixing the column alone still matches nothing. Both sides are
    //      normalised at comparison time.
    //
    // Measured on staging: 0 -> 36 787 and 1 902 existing good assets for the
    // two requested codes that have any.
    //
    // Shape change: the per-request `LEFT JOIN LATERAL` scanned all 624 533 rows
    // ONCE PER REQUESTED CODE — fine while the predicate matched nothing and an
    // index on the all-NULL `kode_barang` answered instantly, but ~1.9 s for
    // three codes once it started matching, growing linearly with the campaign.
    // Pre-aggregating SIMAN once and joining costs one scan regardless: 776 ms
    // for the same result.
    // Both halves are scoped, and both must be: the requested side is keyed by
    // MySIMKARI `kode_satker`, the SIMAN side by the disjoint finance code, so
    // one scope cannot cover the other. `LIMIT` binds LAST because the scope
    // predicates occupy the earlier placeholders.
    let mut params: Vec<BoxedParam> = Vec::new();
    let req_scope = scope_and(scope, "ps.satker_id", &mut params);

    // The requested side is small and changes as campaigns are edited: always read fresh.
    let query = format!(
        r#"
        SELECT b.kode_barang,
               MIN(b.nama) AS nama_barang,
               SUM(b.jumlah)::bigint AS standard_quantity
        FROM perlengkapan.pengajuan_kebutuhan_bmn_satker_barang b
        JOIN perlengkapan.pengajuan_kebutuhan_bmn_satker ps ON ps.id = b.pengajuan_satker_id
        JOIN perlengkapan.pengajuan_kebutuhan_bmn p ON p.id = ps.pengajuan_id
        WHERE p.tahun = EXTRACT(YEAR FROM CURRENT_DATE)::int
          AND b.kode_barang IS NOT NULL{req_scope}
        GROUP BY b.kode_barang
    "#
    );
    let requested = {
        let client = db_pool.get().await?;
        client.query(query.as_str(), &as_refs(&params)).await?
    };

    // The SIMAN side reads every asset: cached while the SIMAN data is unchanged (see `shared::agg_cache`),
    // for all codes at once, so it is one scan per change of data and not one per request.
    let good = fetch_good_by_kode(db_pool, aset_scope).await?;

    let mut gap_analysis: Vec<GapAnalysisResult> = requested
        .into_iter()
        .map(|row| {
            let kode_barang: String = row.get("kode_barang");
            // SUM()/COUNT() are int8; the DTO fields are i32, so read as i64 and
            // narrow explicitly. Reading an int8 column straight into i32 panics
            // (the same trap as MysimkariPegawai::id in #94).
            let standard_quantity = row.get::<_, i64>("standard_quantity");
            let existing = good
                .get(&normalise_kode(&kode_barang))
                .copied()
                .unwrap_or(0);
            GapAnalysisResult {
                kode_barang,
                nama_barang: row.get("nama_barang"),
                standard_quantity: standard_quantity as i32,
                existing_good_quantity: existing as i32,
                gap: (standard_quantity - existing) as i32,
            }
        })
        .collect();
    // Largest gap first (what `ORDER BY gap DESC LIMIT n` did in SQL); the code breaks ties so two requests agree.
    gap_analysis.sort_by(|a, b| {
        b.gap
            .cmp(&a.gap)
            .then_with(|| a.kode_barang.cmp(&b.kode_barang))
    });
    gap_analysis.truncate(usize::try_from(limit).unwrap_or(0));

    Ok(gap_analysis)
}

/// The undotted form both sides of the gap join are compared in.
fn normalise_kode(kode: &str) -> String {
    kode.replace('.', "")
}

/// Assets in good condition per (undotted) item code, within the caller's SIMAN scope.
///
/// Both sides are normalised, but only the REQUEST side is load-bearing today: `kd_brg` holds undotted digits in
/// 624 528 of 624 533 rows, so stripping dots here is a no-op and reverting it does NOT turn the test red
/// (unlike the other three halves, which do). It is kept anyway rather than trimmed as dead weight, because
/// dotted values HAVE occurred in this column (5 rows on staging carry them), so this defends against a format
/// the column has actually held, not a hypothetical one.
///
/// The condition is `ur_kondisi`-aware: `kondisi` alone is NULL in every environment fed by `ur_kondisi`, which
/// silently made every gap equal to the full requested quantity (see `fetch_asset_utilization`).
async fn fetch_good_by_kode(
    db_pool: &Pool,
    aset_scope: &AsetScope,
) -> Result<HashMap<String, i64>, AppError> {
    agg_cache::cached(
        db_pool,
        format!("dashboard:baik_per_kode:{aset_scope:?}"),
        || async {
            let client = db_pool.get().await?;
            let mut params: Vec<BoxedParam> = Vec::new();
            let good_scope = aset_and(aset_scope, &mut params);
            let query = format!(
                r#"
            SELECT replace({kode_barang}, '.', '') AS kb,
                   COUNT(*)::bigint AS good_count
            FROM integrasi.siman_aset
            WHERE {kondisi_baik}{good_scope}
            GROUP BY 1
        "#,
                kode_barang = ASSET_KODE_BARANG_SQL,
                kondisi_baik = ASSET_KONDISI_BAIK_PREDICATE
            );
            let rows = client.query(query.as_str(), &as_refs(&params)).await?;
            Ok::<_, AppError>(
                rows.into_iter()
                    .map(|row| (row.get::<_, String>("kb"), row.get::<_, i64>("good_count")))
                    .collect(),
            )
        },
    )
    .await
}

/// Fetch pakaian dinas metrics
pub async fn fetch_pakaian_dinas_metrics(
    db_pool: &Pool,
    params: &DashboardParams,
    scope: &SatkerScope,
) -> Result<PakaianDinasMetrics, AppError> {
    let client = db_pool.get().await?;

    // Total by jenis — the campaign references the master by id; the readable
    // name lives on `ms_jenis_pakaian_dinas`.
    //
    // A campaign is not owned by one satker, so this counts the campaigns the
    // caller can SEE — the same predicate the pengajuan list uses
    // (`pakaian_dinas::scope::campaign_visibility_condition`), so the card and
    // the list behind it cannot disagree about how many campaigns exist.
    let mut jp: Vec<BoxedParam> = vec![Box::new(params.tahun_anggaran)];
    let jp_scope = crate::pakaian_dinas::scope::campaign_visibility_condition(scope, &mut jp)
        .map(|c| format!(" AND {c}"))
        .unwrap_or_default();
    let jenis_query = format!(
        r#"
        SELECT COALESCE(j.nama, '(tanpa jenis)') AS jenis_pakaian, COUNT(*) AS count
        FROM perlengkapan.pengajuan_pakaian_dinas p
        LEFT JOIN perlengkapan.ms_jenis_pakaian_dinas j ON j.id = p.jenis_pakaian_dinas_id
        WHERE p.tahun = $1{jp_scope}
        GROUP BY jenis_pakaian
    "#
    );

    let rows = client.query(jenis_query.as_str(), &as_refs(&jp)).await?;

    let total_by_jenis: HashMap<String, i64> = rows
        .into_iter()
        .map(|row| (row.get("jenis_pakaian"), row.get("count")))
        .collect();

    // Total by ukuran — sizes are recorded per employee per garment, so this
    // climbs pegawai_ukuran -> satker -> campaign to reach the year.
    //
    // Sizes ARE per-satker (`pengajuan_pakaian_dinas_satker.satker_id` holds the
    // MySIMKARI kode_satker since V006/#94), so this one filters the column
    // directly rather than through campaign visibility: an operator who can see
    // a nationwide campaign still must not read another satker's body sizes.
    let mut up: Vec<BoxedParam> = vec![Box::new(params.tahun_anggaran)];
    let up_scope = scope_and(scope, "ps.satker_id", &mut up);
    // One bar per (kind of garment, size), counting PEOPLE. The old query grouped on the size
    // text alone, so a shirt "M", trousers "32" and shoes "40" shared one chart, an employee with
    // three garments was counted three times under a caption that said "pegawai", and the free
    // text of a name-tag column (the person's NAME) was listed as if it were a size. Only the
    // pick-from-a-list groups (`tipe = 'PILIHAN'`) are sizes; a text column has no distribution.
    // The key is the group's CODE and the size; the label is made from the group's name afterwards
    // (see `label_ukuran`), because two groups can have names that differ only in their brackets.
    let ukuran_query = format!(
        r#"
        SELECT g.kode, g.nama, u.ukuran, COUNT(DISTINCT u.pegawai_id) AS count
        FROM perlengkapan.pengajuan_pakaian_dinas_satker_pegawai_ukuran u
        JOIN perlengkapan.pengajuan_pakaian_dinas_pakaian pp ON pp.id = u.pakaian_id
        JOIN perlengkapan.ms_ukuran_group g
          ON g.kode = pp.spesifikasi_ukuran_group AND g.tipe = 'PILIHAN'
        JOIN perlengkapan.pengajuan_pakaian_dinas_satker ps ON ps.id = u.pengajuan_satker_id
        JOIN perlengkapan.pengajuan_pakaian_dinas p ON p.id = ps.pengajuan_id
        WHERE p.tahun = $1 AND u.ukuran IS NOT NULL AND btrim(u.ukuran) <> ''{up_scope}
        GROUP BY g.kode, g.nama, u.ukuran
    "#
    );

    let rows = client.query(ukuran_query.as_str(), &as_refs(&up)).await?;

    let total_by_ukuran = label_ukuran(
        rows.into_iter()
            .map(|row| {
                (
                    row.get::<_, String>("kode"),
                    row.get::<_, String>("nama"),
                    row.get::<_, String>("ukuran"),
                    row.get::<_, i64>("count"),
                )
            })
            .collect(),
    );

    Ok(PakaianDinasMetrics {
        total_by_jenis,
        total_by_ukuran,
    })
}

/// Fetch workflow performance metrics
pub async fn fetch_workflow_metrics(
    db_pool: &Pool,
    scope: &SatkerScope,
) -> Result<WorkflowMetrics, AppError> {
    let client = db_pool.get().await?;

    // Average processing time of the per-satker responses that were COMPLETED (status_kode 2008,
    // models/status.rs): from the moment the satker first SENT it in (2002) to the moment it
    // reached completed (2008), both read from the activity log. The card says "from submitted to
    // done", but the old query took `updated_at - created_at`: `created_at` is when the campaign
    // opened the response, long before anyone submitted anything, and `updated_at` moves on any
    // later touch, so it measured how old the row was, not how long the processing took.
    //
    // No `COALESCE(.., 0)`: with nothing completed there is nothing to average, and 0 hours
    // reads as "instant". NULL goes out as `None` and the card shows a dash.
    //
    // The `::FLOAT8` is load-bearing, not defensive noise. `EXTRACT(EPOCH ...)`
    // returns NUMERIC on PostgreSQL 14+ (it was float8 before), and AVG() over
    // numeric stays numeric. tokio_postgres has no `FromSql<f64>` for NUMERIC, so
    // reading it into an f64 PANICS instead of returning Err — and because the
    // release profile sets `panic = "abort"` (root Cargo.toml), that panic takes
    // the entire service down rather than failing the one request. Verified in
    // CI: this exact query aborted layanan-perlengkapan mid-run, which is why 12
    // unrelated e2e tests then failed with ENOTFOUND.
    let mut ap: Vec<BoxedParam> = Vec::new();
    let ap_scope = scope_and(scope, "ps.satker_id", &mut ap);
    let avg_time_query = format!(
        r#"
        SELECT AVG(EXTRACT(EPOCH FROM (done.at - sent.at)) / 3600)::FLOAT8 AS avg_hours
        FROM perlengkapan.pengajuan_kebutuhan_bmn_satker ps
        CROSS JOIN LATERAL (
            SELECT MIN(ka.created_at) AS at
            FROM perlengkapan.pengajuan_kebutuhan_bmn_satker_aktivitas ka
            WHERE ka.pengajuan_satker_id = ps.id AND ka.to_status_kode = 2002
              AND ka.from_status_kode IS DISTINCT FROM ka.to_status_kode
        ) sent
        CROSS JOIN LATERAL (
            SELECT MAX(ka.created_at) AS at
            FROM perlengkapan.pengajuan_kebutuhan_bmn_satker_aktivitas ka
            WHERE ka.pengajuan_satker_id = ps.id AND ka.to_status_kode = 2008
              AND ka.from_status_kode IS DISTINCT FROM ka.to_status_kode
        ) done
        WHERE ps.status_kode = 2008 AND sent.at IS NOT NULL AND done.at >= sent.at{ap_scope}
    "#
    );

    let row = client
        .query_one(avg_time_query.as_str(), &as_refs(&ap))
        .await?;
    let average_processing_time_hours: Option<f64> = row.get("avg_hours");

    // Bottlenecks: the stages that are holding responses RIGHT NOW, longest first. For every
    // response still in a non-terminal stage, how long it has been in THAT stage (since the
    // latest activity that moved it there; the response's own creation when it never moved), and
    // per stage the average of those and how many are waiting.
    //
    // The old query averaged `NOW() - created_at` over every activity of the last 30 days. That is
    // the age of the event, not the time spent waiting: a stage entered 20 days ago and left two
    // hours later counted as 480 hours of queue, a finished stage ("Disetujui") listed as a
    // bottleneck, and the count was activities rather than responses.
    //
    // Only activities that CHANGED the status count as entering a stage: the SLA escalation logs an
    // activity whose from and to status are the same (it notifies, it does not move the response),
    // and taking that timestamp as the start of the wait reset the clock of a response that was
    // still stuck. `IS DISTINCT FROM` also accepts the first activity, whose from-status is NULL.
    //
    // The scope reaches the log through the response itself (`ps.satker_id`): the activity table
    // carries no satker of its own. Labels come from ms_workflow_status; the code is cast to text
    // because BottleneckInfo.state is a String and the kode column is INTEGER. ::FLOAT8 for the
    // same NUMERIC-vs-f64 reason as above.
    let mut bp: Vec<BoxedParam> = Vec::new();
    let bp_scope = scope_and(scope, "ps.satker_id", &mut bp);
    let bottleneck_query = format!(
        r#"
        SELECT COALESCE(w.nama, 'Kode ' || ps.status_kode::text) AS state,
               AVG(EXTRACT(EPOCH FROM (NOW() - COALESCE(entered.at, ps.created_at))) / 3600)::FLOAT8
                   AS avg_hours,
               COUNT(*) AS count
        FROM perlengkapan.pengajuan_kebutuhan_bmn_satker ps
        LEFT JOIN perlengkapan.ms_workflow_status w
               ON w.modul = 'kebutuhan_bmn' AND w.kode = ps.status_kode
        CROSS JOIN LATERAL (
            SELECT MAX(ka.created_at) AS at
            FROM perlengkapan.pengajuan_kebutuhan_bmn_satker_aktivitas ka
            WHERE ka.pengajuan_satker_id = ps.id AND ka.to_status_kode = ps.status_kode
              AND ka.from_status_kode IS DISTINCT FROM ka.to_status_kode
        ) entered
        WHERE COALESCE(w.is_terminal, FALSE) = FALSE{bp_scope}
        GROUP BY w.nama, ps.status_kode
        HAVING AVG(EXTRACT(EPOCH FROM (NOW() - COALESCE(entered.at, ps.created_at))) / 3600) > 24
        ORDER BY avg_hours DESC
        LIMIT 5
    "#
    );

    let rows = client
        .query(bottleneck_query.as_str(), &as_refs(&bp))
        .await?;

    let bottlenecks: Vec<BottleneckInfo> = rows
        .into_iter()
        .map(|row| BottleneckInfo {
            state: row.get("state"),
            average_time_hours: row.get("avg_hours"),
            count: row.get("count"),
        })
        .collect();

    // SLA breaches today (older than 2 days and still in a non-terminal state).
    // Terminality is read from `ms_workflow_status.is_terminal` instead of a
    // hard-coded name list: the old query filtered 'COMPLETED'/'ARCHIVED'/
    // 'CANCELLED'/'REJECTED', none of which are values this system ever stores
    // (the states are integer codes 2000-2010).
    let mut lp: Vec<BoxedParam> = Vec::new();
    let lp_scope = scope_and(scope, "ps.satker_id", &mut lp);
    let sla_breach_query = format!(
        r#"
        SELECT COUNT(*) AS count
        FROM perlengkapan.pengajuan_kebutuhan_bmn_satker ps
        LEFT JOIN perlengkapan.ms_workflow_status w
               ON w.modul = 'kebutuhan_bmn' AND w.kode = ps.status_kode
        WHERE ps.created_at < NOW() - INTERVAL '2 days'
          AND COALESCE(w.is_terminal, FALSE) = FALSE{lp_scope}
    "#
    );

    let row = client
        .query_one(sla_breach_query.as_str(), &as_refs(&lp))
        .await?;
    let sla_breaches_today: i64 = row.get("count");

    Ok(WorkflowMetrics {
        average_processing_time_hours,
        bottlenecks,
        sla_breaches_today,
    })
}

/// Fetch asset utilization from SIMAN data, cached while the SIMAN data is unchanged (it reads every asset).
pub async fn fetch_asset_utilization(
    db_pool: &Pool,
    aset_scope: &AsetScope,
) -> Result<AssetUtilization, AppError> {
    agg_cache::cached(
        db_pool,
        format!("dashboard:utilisasi:{aset_scope:?}"),
        || fetch_asset_utilization_uncached(db_pool, aset_scope),
    )
    .await
}

async fn fetch_asset_utilization_uncached(
    db_pool: &Pool,
    aset_scope: &AsetScope,
) -> Result<AssetUtilization, AppError> {
    let client = db_pool.get().await?;

    // Two fixes over the previous form, both of which killed the process rather
    // than erroring (release profile is `panic = "abort"`):
    //
    //  * COALESCE around SUM(): with no GROUP BY, an EMPTY siman_aset still yields
    //    one row, and SUM() over zero rows is NULL. Reading NULL into i64 panics.
    //    That is the state of every environment before its first SIMAN sync.
    //  * the condition column: `kondisi` is only populated when the SIMAN API
    //    returns a KONDISI field (siman/transform.rs:107); the e2e seed and much
    //    real data carry `ur_kondisi` instead, so `kondisi = 'BAIK'` counted zero
    //    good assets. integrasi's own gRPC reader coalesces both
    //    (grpc/service.rs:972) — that is the SoT owner's canonical form, so use it.
    let mut params: Vec<BoxedParam> = Vec::new();
    let scope_sql = aset_where(aset_scope, &mut params);
    let query = format!(
        r#"
        SELECT
            COUNT(*) AS total_assets,
            COALESCE(SUM(
                CASE WHEN UPPER(COALESCE(kondisi, ur_kondisi, '')) = 'BAIK'
                     THEN 1 ELSE 0 END
            ), 0) AS assets_in_good_condition
        FROM integrasi.siman_aset{scope_sql}
    "#
    );

    let row = client.query_one(query.as_str(), &as_refs(&params)).await?;

    let total_assets: i64 = row.get("total_assets");
    let assets_in_good_condition: i64 = row.get("assets_in_good_condition");

    let utilization_percentage = if total_assets > 0 {
        (assets_in_good_condition as f64 / total_assets as f64) * 100.0
    } else {
        0.0
    };

    Ok(AssetUtilization {
        total_assets,
        assets_in_good_condition,
        utilization_percentage,
    })
}

/// Rekap status Pemakaian BMN (Fase 2.7) — COUNT per `status`.
pub async fn fetch_pemakaian_status_metrics(
    db_pool: &Pool,
    scope: &SatkerScope,
) -> Result<ModuleStatusMetrics, AppError> {
    let client = db_pool.get().await?;
    // `satker_code` is the authoritative owner column added by V003 — the same
    // one the pemakaian list and detail are scoped on (#66, #875).
    let mut params: Vec<BoxedParam> = Vec::new();
    let scope_sql = scope_and(scope, "p.satker_code", &mut params);
    let sql = format!(
        "SELECT {STATUS_LABEL_SQL} AS status, COUNT(*) AS count
             FROM perlengkapan.izin_pemakaian_bmn p
             LEFT JOIN perlengkapan.ms_workflow_status w
                    ON w.modul = 'pemakaian_bmn' AND w.kode = p.status_kode
             WHERE TRUE{scope_sql}
             GROUP BY 1"
    );
    let rows = client.query(sql.as_str(), &as_refs(&params)).await?;
    Ok(rows_to_status_metrics(rows))
}

/// Rekap status Usulan SK Penghapusan BMN (Fase 2.7) — COUNT per `status`.
pub async fn fetch_penghapusan_status_metrics(
    db_pool: &Pool,
    scope: &SatkerScope,
) -> Result<ModuleStatusMetrics, AppError> {
    let client = db_pool.get().await?;
    let mut params: Vec<BoxedParam> = Vec::new();
    let scope_sql = scope_and(scope, "p.satker_code", &mut params);
    let sql = format!(
        "SELECT {STATUS_LABEL_SQL} AS status, COUNT(*) AS count
             FROM perlengkapan.penghapusan_bmn p
             LEFT JOIN perlengkapan.ms_workflow_status w
                    ON w.modul = 'penghapusan_bmn' AND w.kode = p.status_kode
             WHERE TRUE{scope_sql}
             GROUP BY 1"
    );
    let rows = client.query(sql.as_str(), &as_refs(&params)).await?;
    Ok(rows_to_status_metrics(rows))
}

/// Map baris (status, count) menjadi `ModuleStatusMetrics`.
fn rows_to_status_metrics(rows: Vec<tokio_postgres::Row>) -> ModuleStatusMetrics {
    let mut total_by_status: HashMap<String, i64> = HashMap::new();
    let mut total: i64 = 0;
    for row in rows {
        let status: String = row.get("status");
        let count: i64 = row.get("count");
        total += count;
        total_by_status.insert(status, count);
    }
    ModuleStatusMetrics {
        total_by_status,
        total,
    }
}

/// "Topi (lingkar kepala, cm)" -> "Topi": the name without its unit in brackets.
fn nama_pendek(nama: &str) -> &str {
    nama.split(" (").next().unwrap_or(nama).trim()
}

/// The chart's keys from `(group code, group name, size, people)` rows: "Baju L", "Sepatu 40".
///
/// A group is identified by its CODE, not by its name: an admin can create "Sepatu (PDH)" and
/// "Sepatu (PDL)", which both shorten to "Sepatu", and keyed on the shortened label one group's
/// count silently overwrote the other's. The short name is used while it is unique; when two
/// groups share it, each uses its full name; and when even the full names are equal the code
/// tells them apart.
fn label_ukuran(rows: Vec<(String, String, String, i64)>) -> HashMap<String, i64> {
    let mut nama_kode: std::collections::BTreeMap<&str, &str> = std::collections::BTreeMap::new();
    for (kode, nama, _, _) in &rows {
        nama_kode.insert(kode, nama);
    }
    let mut pendek: HashMap<&str, usize> = HashMap::new();
    let mut penuh: HashMap<&str, usize> = HashMap::new();
    for nama in nama_kode.values() {
        *pendek.entry(nama_pendek(nama)).or_default() += 1;
        *penuh.entry(nama.trim()).or_default() += 1;
    }
    let dasar = |kode: &str, nama: &str| -> String {
        if pendek[nama_pendek(nama)] == 1 {
            nama_pendek(nama).to_string()
        } else if penuh[nama.trim()] == 1 {
            nama.trim().to_string()
        } else {
            format!("{} [{kode}]", nama.trim())
        }
    };
    let mut out: HashMap<String, i64> = HashMap::new();
    for (kode, nama, ukuran, count) in &rows {
        *out.entry(format!("{} {ukuran}", dasar(kode, nama)))
            .or_default() += count;
    }
    out
}

#[cfg(test)]
mod label_tests {
    use super::label_ukuran;

    fn r(kode: &str, nama: &str, ukuran: &str, n: i64) -> (String, String, String, i64) {
        (kode.into(), nama.into(), ukuran.into(), n)
    }

    #[test]
    fn a_unique_group_uses_its_name_without_the_unit_in_brackets() {
        let m = label_ukuran(vec![
            r("BAJU", "Baju", "L", 5),
            r("TOPI", "Topi (lingkar kepala, cm)", "56", 3),
        ]);
        assert_eq!(m.get("Baju L"), Some(&5));
        assert_eq!(m.get("Topi 56"), Some(&3));
        assert_eq!(m.len(), 2);
    }

    #[test]
    fn two_groups_that_shorten_alike_keep_separate_counts() {
        // 12 people in shoes (PDH) size 40 and 8 in shoes (PDL) size 40: one key held only one of them.
        let m = label_ukuran(vec![
            r("SEPATU_PDH", "Sepatu (PDH)", "40", 12),
            r("SEPATU_PDL", "Sepatu (PDL)", "40", 8),
        ]);
        assert_eq!(m.get("Sepatu (PDH) 40"), Some(&12));
        assert_eq!(m.get("Sepatu (PDL) 40"), Some(&8));
        assert_eq!(m.len(), 2);
    }

    #[test]
    fn groups_with_the_same_full_name_are_told_apart_by_code() {
        let m = label_ukuran(vec![r("A", "Sepatu", "40", 1), r("B", "Sepatu", "40", 2)]);
        assert_eq!(m.get("Sepatu [A] 40"), Some(&1));
        assert_eq!(m.get("Sepatu [B] 40"), Some(&2));
    }

    #[test]
    fn nothing_is_lost_in_labelling() {
        let rows = vec![
            r("BAJU", "Baju", "L", 5),
            r("BAJU", "Baju", "M", 4),
            r("SEPATU_PDH", "Sepatu (PDH)", "40", 12),
            r("SEPATU_PDL", "Sepatu (PDL)", "40", 8),
        ];
        let total: i64 = rows.iter().map(|x| x.3).sum();
        assert_eq!(label_ukuran(rows).values().sum::<i64>(), total);
    }
}
