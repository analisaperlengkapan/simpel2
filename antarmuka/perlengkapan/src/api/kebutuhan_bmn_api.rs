#[allow(unused_imports)]
use super::common::*;
use super::kebutuhan_bmn_types::*;

#[cfg(target_arch = "wasm32")]
use crate::api::client::{
    auth_delete_json, auth_get_binary, auth_get_json, auth_post_json, auth_put_json,
};

use serde::{Deserialize, Serialize};

// ============================================================================
// KEBUTUHAN BMN API FUNCTIONS
// ============================================================================

#[cfg(target_arch = "wasm32")]
const KEBUTUHAN_BMN_BASE: &str = "/api/v1/perlengkapan/kebutuhan-bmn";

// --- Pengajuan CRUD ---
#[cfg(target_arch = "wasm32")]
pub async fn fetch_kebutuhan_bmn_list(
    query: KebutuhanBmnQuery,
    page: i32,
    per_page: i32,
) -> Result<PaginatedResponse<KebutuhanBmnSummary>, crate::api::AppError> {
    let mut url = format!(
        "{}/pengajuan?page={}&per_page={}",
        KEBUTUHAN_BMN_BASE, page, per_page
    );
    if let Some(tahun) = query.tahun {
        url.push_str(&format!("&tahun={}", tahun));
    }
    if let Some(status_kode) = query.status_kode {
        url.push_str(&format!("&status_kode={}", status_kode));
    }
    if let Some(ref satker_id) = query.satker_id {
        url.push_str(&format!("&satker_id={}", satker_id));
    }
    if let Some(ref search) = query.search {
        url.push_str(&format!("&search={}", search));
    }

    auth_get_json(&url).await
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn fetch_kebutuhan_bmn_list(
    _query: KebutuhanBmnQuery,
    _page: i32,
    _per_page: i32,
) -> Result<PaginatedResponse<KebutuhanBmnSummary>, crate::api::AppError> {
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
pub async fn fetch_kebutuhan_bmn_detail(
    id: &str,
) -> Result<ApiResponse<PengajuanDetailResponse>, crate::api::AppError> {
    auth_get_json(&format!("{}/pengajuan/{}", KEBUTUHAN_BMN_BASE, id)).await
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn fetch_kebutuhan_bmn_detail(
    _id: &str,
) -> Result<ApiResponse<PengajuanDetailResponse>, crate::api::AppError> {
    Err(crate::api::AppError::Unknown(
        "Server-side stub".to_string(),
    ))
}

#[cfg(target_arch = "wasm32")]
pub async fn create_kebutuhan_bmn(
    request: CreateKebutuhanBmnRequest,
) -> Result<ApiResponse<PengajuanDetailResponse>, crate::api::AppError> {
    auth_post_json(&format!("{}/pengajuan", KEBUTUHAN_BMN_BASE), &request).await
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn create_kebutuhan_bmn(
    _request: CreateKebutuhanBmnRequest,
) -> Result<ApiResponse<PengajuanDetailResponse>, crate::api::AppError> {
    Err(crate::api::AppError::Unknown(
        "Server-side stub".to_string(),
    ))
}

#[cfg(target_arch = "wasm32")]
pub async fn update_kebutuhan_bmn(
    id: &str,
    request: UpdateKebutuhanBmnRequest,
) -> Result<ApiResponse<PengajuanDetailResponse>, crate::api::AppError> {
    auth_put_json(
        &format!("{}/pengajuan/{}", KEBUTUHAN_BMN_BASE, id),
        &request,
    )
    .await
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn update_kebutuhan_bmn(
    _id: &str,
    _request: UpdateKebutuhanBmnRequest,
) -> Result<ApiResponse<PengajuanDetailResponse>, crate::api::AppError> {
    Err(crate::api::AppError::Unknown(
        "Server-side stub".to_string(),
    ))
}

#[cfg(target_arch = "wasm32")]
pub async fn delete_kebutuhan_bmn(id: &str) -> Result<ApiResponse<()>, crate::api::AppError> {
    auth_delete_json(&format!("{}/pengajuan/{}", KEBUTUHAN_BMN_BASE, id)).await
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn delete_kebutuhan_bmn(_id: &str) -> Result<ApiResponse<()>, crate::api::AppError> {
    Err(crate::api::AppError::Unknown(
        "Server-side stub".to_string(),
    ))
}

// --- Workflow Transition ---
#[cfg(target_arch = "wasm32")]
pub async fn transition_kebutuhan_bmn_status(
    id: &str,
    request: WorkflowTransitionRequest,
) -> Result<ApiResponse<PengajuanDetailResponse>, crate::api::AppError> {
    auth_post_json(
        &format!("{}/pengajuan/{}/transition", KEBUTUHAN_BMN_BASE, id),
        &request,
    )
    .await
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn transition_kebutuhan_bmn_status(
    _id: &str,
    _request: WorkflowTransitionRequest,
) -> Result<ApiResponse<PengajuanDetailResponse>, crate::api::AppError> {
    Err(crate::api::AppError::Unknown(
        "Server-side stub".to_string(),
    ))
}

/// Barang per permintaan. Server menerima sampai 1000 per halaman; 200 menjaga satu jawaban tetap kecil.
const BARANG_PER_HALAMAN: i32 = 200;

/// Satu halaman barang satker. Tanpa `page` dan `per_page` server memberi halaman pertama dengan 20 baris.
#[cfg(target_arch = "wasm32")]
async fn fetch_satker_barang_halaman(
    satker_id: &str,
    page: i32,
    per_page: i32,
) -> Result<ApiResponse<SatkerWithBarangResponse>, crate::api::AppError> {
    auth_get_json(&format!(
        "{}/satker/{}?page={}&per_page={}",
        KEBUTUHAN_BMN_BASE, satker_id, page, per_page
    ))
    .await
}

#[cfg(not(target_arch = "wasm32"))]
async fn fetch_satker_barang_halaman(
    _satker_id: &str,
    _page: i32,
    _per_page: i32,
) -> Result<ApiResponse<SatkerWithBarangResponse>, crate::api::AppError> {
    Err(crate::api::AppError::Unknown(
        "Server-side stub".to_string(),
    ))
}

/// Halaman sesudah yang pertama, bila `total` baris dibagi `per_halaman`. Kosong bila semuanya sudah di
/// halaman pertama.
pub fn halaman_tersisa(total: i64, per_halaman: i32) -> std::ops::RangeInclusive<i32> {
    let per = i64::from(per_halaman.max(1));
    let jumlah = (total.max(0) + per - 1) / per;
    2..=i32::try_from(jumlah).unwrap_or(i32::MAX)
}

/// Satker dengan SEMUA barangnya. Halaman ini mencari dan mengekspor barang di browser, jadi seluruh barang
/// harus termuat: satu halaman 20 baris membuat barang ke-21 tak pernah cocok dengan pencarian dan tak masuk
/// berkas. Satu permintaan yang gagal membatalkan semuanya (daftar separuh jalan lebih buruk daripada galat).
///
/// `total_jumlah` dari server hanya menjumlah barang pada halaman yang ia kirim, jadi dihitung ulang dari
/// seluruh barang; kalau tidak kartu "Total Jumlah Diminta" salah untuk satker dengan lebih dari satu halaman.
pub async fn fetch_satker_with_barang(
    satker_id: &str,
) -> Result<ApiResponse<SatkerWithBarangResponse>, crate::api::AppError> {
    let mut hasil = fetch_satker_barang_halaman(satker_id, 1, BARANG_PER_HALAMAN).await?;
    for halaman in halaman_tersisa(hasil.data.total_barang, BARANG_PER_HALAMAN) {
        let lanjut = fetch_satker_barang_halaman(satker_id, halaman, BARANG_PER_HALAMAN).await?;
        hasil.data.barang_list.extend(lanjut.data.barang_list);
    }
    hasil.data.total_jumlah = jumlah_semua_barang(&hasil.data.barang_list);
    Ok(hasil)
}

/// Jumlah yang diminta di seluruh barang.
pub fn jumlah_semua_barang(barang: &[crate::api::PengajuanKebutuhanBmnBarang]) -> i64 {
    barang.iter().map(|b| i64::from(b.jumlah)).sum()
}

#[cfg(target_arch = "wasm32")]
pub async fn fetch_satker_aktivitas(
    satker_id: &str,
) -> Result<ApiResponse<Vec<PengajuanKebutuhanBmnAktivitas>>, crate::api::AppError> {
    auth_get_json(&format!(
        "{}/satker/{}/aktivitas",
        KEBUTUHAN_BMN_BASE, satker_id
    ))
    .await
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn fetch_satker_aktivitas(
    _satker_id: &str,
) -> Result<ApiResponse<Vec<PengajuanKebutuhanBmnAktivitas>>, crate::api::AppError> {
    Ok(ApiResponse {
        success: true,
        data: vec![],
        message: "Server-side stub".to_string(),
    })
}

#[cfg(target_arch = "wasm32")]
pub async fn fetch_satker_analisis(
    satker_id: &str,
) -> Result<ApiResponse<AnalisisKelayakanResponse>, crate::api::AppError> {
    auth_get_json(&format!(
        "{}/satker/{}/analisis",
        KEBUTUHAN_BMN_BASE, satker_id
    ))
    .await
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn fetch_satker_analisis(
    _satker_id: &str,
) -> Result<ApiResponse<AnalisisKelayakanResponse>, crate::api::AppError> {
    Err(crate::api::AppError::Unknown(
        "Server-side stub".to_string(),
    ))
}

// --- Barang Operations ---
#[cfg(target_arch = "wasm32")]
pub async fn create_kebutuhan_bmn_barang(
    satker_id: &str,
    request: CreateKebutuhanBmnBarangRequest,
) -> Result<ApiResponse<PengajuanKebutuhanBmnBarang>, crate::api::AppError> {
    auth_post_json(
        &format!("{}/satker/{}/barang", KEBUTUHAN_BMN_BASE, satker_id),
        &request,
    )
    .await
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn create_kebutuhan_bmn_barang(
    _satker_id: &str,
    _request: CreateKebutuhanBmnBarangRequest,
) -> Result<ApiResponse<PengajuanKebutuhanBmnBarang>, crate::api::AppError> {
    Err(crate::api::AppError::Unknown(
        "Server-side stub".to_string(),
    ))
}

#[cfg(target_arch = "wasm32")]
pub async fn delete_kebutuhan_bmn_barang(
    barang_id: &str,
) -> Result<ApiResponse<()>, crate::api::AppError> {
    auth_delete_json(&format!("{}/barang/{}", KEBUTUHAN_BMN_BASE, barang_id)).await
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn delete_kebutuhan_bmn_barang(
    _barang_id: &str,
) -> Result<ApiResponse<()>, crate::api::AppError> {
    Err(crate::api::AppError::Unknown(
        "Server-side stub".to_string(),
    ))
}

// --- Batch Operations ---

/// Batch operation item result
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BatchOperationItemResult {
    pub kebutuhan_id: String,
    pub success: bool,
    pub error_message: Option<String>,
}

/// Batch operation response
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BatchOperationResponse {
    pub batch_id: String,
    pub total_items: usize,
    pub successful_items: usize,
    pub failed_items: usize,
    pub results: Vec<BatchOperationItemResult>,
    pub operation_type: String,
    pub executed_at: String,
    pub executed_by: Option<String>,
}

#[cfg(target_arch = "wasm32")]
pub async fn batch_approve_kebutuhan(
    ids: Vec<uuid::Uuid>,
    komentar: Option<String>,
) -> Result<BatchOperationResponse, crate::api::AppError> {
    use serde_json::json;

    let body = json!({
        "kebutuhan_ids": ids,
        "komentar": komentar,
    });

    let api_response: ApiResponse<BatchOperationResponse> =
        auth_post_json(&format!("{}/batch/approve", KEBUTUHAN_BMN_BASE), &body).await?;
    Ok(api_response.data)
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn batch_approve_kebutuhan(
    _ids: Vec<uuid::Uuid>,
    _komentar: Option<String>,
) -> Result<BatchOperationResponse, crate::api::AppError> {
    Err(crate::api::AppError::Unknown(
        "Server-side stub".to_string(),
    ))
}

#[cfg(target_arch = "wasm32")]
pub async fn batch_reject_kebutuhan(
    ids: Vec<uuid::Uuid>,
    komentar: String,
) -> Result<BatchOperationResponse, crate::api::AppError> {
    use serde_json::json;

    let body = json!({
        "kebutuhan_ids": ids,
        "komentar": komentar,
    });

    let api_response: ApiResponse<BatchOperationResponse> =
        auth_post_json(&format!("{}/batch/reject", KEBUTUHAN_BMN_BASE), &body).await?;
    Ok(api_response.data)
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn batch_reject_kebutuhan(
    _ids: Vec<uuid::Uuid>,
    _komentar: String,
) -> Result<BatchOperationResponse, crate::api::AppError> {
    Err(crate::api::AppError::Unknown(
        "Server-side stub".to_string(),
    ))
}

// --- Kebutuhan BMN Workflow: Submit Satker to Wilayah ---
#[cfg(target_arch = "wasm32")]
pub async fn submit_kebutuhan_satker_to_wilayah(
    satker_id: &str,
    request: SubmitKebutuhanSatkerRequest,
) -> Result<ApiResponse<PengajuanKebutuhanBmnSatker>, crate::api::AppError> {
    auth_post_json(
        &format!("{}/satker/{}/submit-wilayah", KEBUTUHAN_BMN_BASE, satker_id),
        &request,
    )
    .await
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn submit_kebutuhan_satker_to_wilayah(
    _satker_id: &str,
    _request: SubmitKebutuhanSatkerRequest,
) -> Result<ApiResponse<PengajuanKebutuhanBmnSatker>, crate::api::AppError> {
    Err(crate::api::AppError::Unknown(
        "Server-side stub".to_string(),
    ))
}

// --- Kebutuhan BMN Workflow: Validator Wilayah Action ---
#[cfg(target_arch = "wasm32")]
pub async fn kebutuhan_validator_wilayah_action(
    satker_id: &str,
    request: KebutuhanValidatorWilayahActionRequest,
) -> Result<ApiResponse<PengajuanKebutuhanBmnSatker>, crate::api::AppError> {
    auth_post_json(
        &format!(
            "{}/satker/{}/validator-wilayah",
            KEBUTUHAN_BMN_BASE, satker_id
        ),
        &request,
    )
    .await
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn kebutuhan_validator_wilayah_action(
    _satker_id: &str,
    _request: KebutuhanValidatorWilayahActionRequest,
) -> Result<ApiResponse<PengajuanKebutuhanBmnSatker>, crate::api::AppError> {
    Err(crate::api::AppError::Unknown(
        "Server-side stub".to_string(),
    ))
}

// --- Kebutuhan BMN Workflow: Validator Pusat Decision ---
#[cfg(target_arch = "wasm32")]
pub async fn kebutuhan_validator_pusat_keputusan(
    satker_id: &str,
    request: ValidatorPusatKeputusanRequest,
) -> Result<ApiResponse<PengajuanKebutuhanBmnSatker>, crate::api::AppError> {
    auth_post_json(
        &format!(
            "{}/satker/{}/keputusan-pusat",
            KEBUTUHAN_BMN_BASE, satker_id
        ),
        &request,
    )
    .await
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn kebutuhan_validator_pusat_keputusan(
    _satker_id: &str,
    _request: ValidatorPusatKeputusanRequest,
) -> Result<ApiResponse<PengajuanKebutuhanBmnSatker>, crate::api::AppError> {
    Err(crate::api::AppError::Unknown(
        "Server-side stub".to_string(),
    ))
}

// ============================================================================
// SIMAN Integration API
// ============================================================================

// --- Laporan rekap (E-5) ---
/// Query string for the recap + its export; empty filters are omitted so the
/// backend applies "all".
#[cfg(target_arch = "wasm32")]
fn rekap_query(tahun: Option<i32>, status_kode: Option<i32>) -> String {
    let mut q: Vec<String> = Vec::new();
    if let Some(t) = tahun {
        q.push(format!("tahun={}", t));
    }
    if let Some(s) = status_kode {
        q.push(format!("status_kode={}", s));
    }
    if q.is_empty() {
        String::new()
    } else {
        format!("?{}", q.join("&"))
    }
}

#[cfg(target_arch = "wasm32")]
pub async fn fetch_rekap_laporan(
    tahun: Option<i32>,
    status_kode: Option<i32>,
) -> Result<ApiResponse<Vec<RekapLaporanRow>>, crate::api::AppError> {
    auth_get_json(&format!(
        "{}/laporan/rekap{}",
        KEBUTUHAN_BMN_BASE,
        rekap_query(tahun, status_kode)
    ))
    .await
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn fetch_rekap_laporan(
    _tahun: Option<i32>,
    _status_kode: Option<i32>,
) -> Result<ApiResponse<Vec<RekapLaporanRow>>, crate::api::AppError> {
    Ok(ApiResponse {
        success: true,
        data: vec![],
        message: "Server-side stub".to_string(),
    })
}

/// Statuses the laporan filter may offer, from `ms_workflow_status`.
#[cfg(target_arch = "wasm32")]
pub async fn fetch_laporan_status_options()
-> Result<ApiResponse<Vec<StatusOption>>, crate::api::AppError> {
    auth_get_json(&format!("{}/laporan/status-options", KEBUTUHAN_BMN_BASE)).await
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn fetch_laporan_status_options()
-> Result<ApiResponse<Vec<StatusOption>>, crate::api::AppError> {
    Ok(ApiResponse {
        success: true,
        data: vec![],
        message: "Server-side stub".to_string(),
    })
}

/// `format` = "xlsx" | "pdf".
#[cfg(target_arch = "wasm32")]
pub async fn export_rekap_laporan(
    format: &str,
    tahun: Option<i32>,
    status_kode: Option<i32>,
) -> Result<Vec<u8>, crate::api::AppError> {
    let q = rekap_query(tahun, status_kode);
    let sep = if q.is_empty() { "?" } else { "&" };
    auth_get_binary(&format!(
        "{}/laporan/rekap/export{}{}format={}",
        KEBUTUHAN_BMN_BASE, q, sep, format
    ))
    .await
}

#[cfg(test)]
mod tests {
    use super::{halaman_tersisa, jumlah_semua_barang};
    use crate::api::PengajuanKebutuhanBmnBarang;

    fn barang(jumlah: i32) -> PengajuanKebutuhanBmnBarang {
        serde_json::from_value(serde_json::json!({
            "id": "b", "pengajuan_satker_id": "s", "nama": "x", "kode_barang": null, "jumlah": jumlah,
            "satuan": "unit", "jml_setuju": 0, "alasan": null, "keterangan": null, "prioritas": 1,
            "skor": 0.0, "file_pendukung": null, "existing_count": 0, "existing_condition": null,
            "created_by": null, "updated_by": null, "created_at": "", "updated_at": ""
        }))
        .expect("barang minimal")
    }

    #[test]
    fn a_satker_that_fits_one_page_asks_for_no_more() {
        assert_eq!(halaman_tersisa(0, 200).count(), 0);
        assert_eq!(halaman_tersisa(1, 200).count(), 0);
        assert_eq!(
            halaman_tersisa(200, 200).count(),
            0,
            "tepat satu halaman penuh"
        );
    }

    #[test]
    fn one_row_past_a_full_page_asks_for_the_next_page() {
        assert_eq!(halaman_tersisa(21, 20).collect::<Vec<_>>(), [2]);
        assert_eq!(halaman_tersisa(201, 200).collect::<Vec<_>>(), [2]);
        assert_eq!(halaman_tersisa(1000, 200).collect::<Vec<_>>(), [2, 3, 4, 5]);
        assert_eq!(
            halaman_tersisa(1001, 200).collect::<Vec<_>>(),
            [2, 3, 4, 5, 6]
        );
    }

    #[test]
    fn a_nonsense_total_or_page_size_cannot_loop_forever_or_panic() {
        assert_eq!(halaman_tersisa(-5, 200).count(), 0);
        assert!(
            halaman_tersisa(10, 0).count() <= 10,
            "per_halaman 0 diperlakukan 1"
        );
    }

    #[test]
    fn the_total_quantity_covers_every_page_not_the_one_the_server_summed() {
        let semua: Vec<_> = (1..=21).map(barang).collect();
        assert_eq!(jumlah_semua_barang(&semua), 231);
        assert_eq!(
            jumlah_semua_barang(&semua[..20]),
            210,
            "yang dijumlah server: halaman pertama"
        );
        assert_eq!(jumlah_semua_barang(&[]), 0);
    }
}
