// Dashboard data models

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Query parameters for dashboard metrics
#[derive(Debug, Deserialize)]
pub struct DashboardParams {
    pub tahun_anggaran: i32,
    /// Narrow to ONE satker (MySIMKARI `kode_satker`), for a pusat or wilayah
    /// reader drilling into a single unit.
    ///
    /// It can only narrow. The scope predicate is pushed onto every query
    /// before this one is (see `dashboard/repository.rs`), so naming a satker
    /// outside the caller's tier yields an empty dashboard, never that satker's.
    /// A drill-down that widened would be #871 again — there, `?satker_id=` on
    /// the laporan export was applied INSTEAD of the scope rather than after it.
    #[serde(default)]
    pub satker: Option<String>,
    /// Narrow the SIMAN half to one wilayah (`kdsatker_keu` digits 6-9).
    #[serde(default)]
    pub wilayah: Option<String>,
}

/// Complete perlengkapan dashboard metrics
#[derive(Debug, Serialize)]
pub struct PerlengkapanDashboardMetrics {
    pub kebutuhan_metrics: KebutuhanMetrics,
    pub gap_analysis: Vec<GapAnalysisResult>,
    pub pakaian_dinas_metrics: PakaianDinasMetrics,
    pub workflow_metrics: WorkflowMetrics,
    pub asset_utilization: AssetUtilization,
    /// Rekap status Pemakaian BMN (Fase 2.7) — melengkapi cakupan 4 modul.
    pub pemakaian_metrics: ModuleStatusMetrics,
    /// Rekap status Usulan SK Penghapusan BMN (Fase 2.7).
    pub penghapusan_metrics: ModuleStatusMetrics,
}

/// Rekap jumlah per status untuk satu modul workflow (Fase 2.7).
#[derive(Debug, Serialize)]
pub struct ModuleStatusMetrics {
    pub total_by_status: HashMap<String, i64>,
    pub total: i64,
}

/// Kebutuhan BMN metrics
#[derive(Debug, Serialize)]
pub struct KebutuhanMetrics {
    pub total_by_status: HashMap<String, i64>,
    pub total_by_satker: Vec<SatkerCount>,
    pub total_by_tahun: HashMap<i32, i64>,
}

/// Satker count for kebutuhan
#[derive(Debug, Serialize)]
pub struct SatkerCount {
    /// MySIMKARI `kode_satker` — the real column is `varchar(20)`, not a uuid.
    pub satker_id: String,
    pub satker_nama: String,
    pub count: i64,
}

/// Gap analysis result
#[derive(Debug, Serialize, Clone)]
pub struct GapAnalysisResult {
    pub kode_barang: String,
    pub nama_barang: String,
    pub standard_quantity: i32,
    pub existing_good_quantity: i32,
    pub gap: i32,
}

/// Pakaian dinas metrics
#[derive(Debug, Serialize)]
pub struct PakaianDinasMetrics {
    pub total_by_jenis: HashMap<String, i64>,
    pub total_by_ukuran: HashMap<String, i64>,
}

/// Workflow performance metrics
#[derive(Debug, Serialize)]
pub struct WorkflowMetrics {
    /// Hours from submitted to completed, averaged over the completed responses; `None` when
    /// none has completed (0 would read as "instant").
    pub average_processing_time_hours: Option<f64>,
    pub bottlenecks: Vec<BottleneckInfo>,
    pub sla_breaches_today: i64,
}

/// Bottleneck information
#[derive(Debug, Serialize)]
pub struct BottleneckInfo {
    pub state: String,
    pub average_time_hours: f64,
    pub count: i64,
}

/// Asset utilization from SIMAN
#[derive(Debug, Serialize, Clone)]
pub struct AssetUtilization {
    pub total_assets: i64,
    pub assets_in_good_condition: i64,
    pub utilization_percentage: f64,
}
