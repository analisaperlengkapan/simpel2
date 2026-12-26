//! Workflow Monitoring Dashboard
//!
//! Real-time monitoring of workflow metrics, SLA compliance, and bottlenecks.

use std::collections::HashMap;

use leptos::prelude::*;
use leptos::task::spawn_local;
use lib_ui::components::charts::{HBarChart, Slice, format_id};
use lib_ui::components::data_table::{BarisTabel, TableSearch, TableToolbar, search_haystack};
use lib_ui::components::icon::AppIcon;
use lib_ui::hooks::LatestOnly;
use phosphor_leptos::{ARROW_CLOCKWISE, CHECK_CIRCLE};
use serde::{Deserialize, Serialize};

use crate::api::client::api_get;
use crate::api::error::{AppError, AppResult};
use crate::api::workflow::format_sla;
use crate::components::layout::{
    EmptyState, ErrorState, LoadingState, PageLayout, SectionCard, StatCard, StatTone,
};

// ═══════════════════════════════════════════════════════════════════════════
// API Types (matching backend monitoring.rs)
// ═══════════════════════════════════════════════════════════════════════════

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkflowMetrics {
    pub total_active: i64,
    pub by_state: HashMap<String, i64>,
    pub avg_processing_time: HashMap<String, f64>,
    pub sla_breaches: i64,
    pub approaching_sla: i64,
    pub bottlenecks: Vec<BottleneckInfo>,
    pub calculated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BottleneckInfo {
    pub state: String,
    pub count: i64,
    pub avg_time_minutes: f64,
    pub sla_limit_minutes: Option<u32>,
    pub sla_usage_percent: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkflowSummary {
    pub id: String,
    /// MySIMKARI `kode_satker`
    pub satker_id: String,
    pub satker_nama: String,
    /// Requested items on this response. Replaces the old `kode_barang` /
    /// `nama_barang` pair: items live one-to-many under a response, so a single
    /// code/name could only ever show one arbitrary row of several.
    pub jumlah_barang: i64,
    pub status: String,
    pub state_entered_at: String,
    pub time_in_state_minutes: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiResponse<T> {
    pub success: bool,
    pub data: T,
    pub message: String,
}

// ═══════════════════════════════════════════════════════════════════════════
// API Functions
// ═══════════════════════════════════════════════════════════════════════════

pub async fn fetch_workflow_metrics() -> AppResult<WorkflowMetrics> {
    let resp: ApiResponse<WorkflowMetrics> = api_get("/workflow/monitoring/metrics").await?;
    Ok(resp.data)
}

pub async fn fetch_active_workflows() -> AppResult<Vec<WorkflowSummary>> {
    let resp: ApiResponse<Vec<WorkflowSummary>> = api_get("/workflow/monitoring/active").await?;
    Ok(resp.data)
}

// ═══════════════════════════════════════════════════════════════════════════
// Presentational helpers
// ═══════════════════════════════════════════════════════════════════════════

/// (badge, bar) of a stage by how much of its time limit the average file has used.
fn bottleneck_classes(usage_percent: f64) -> (&'static str, &'static str) {
    if usage_percent >= 90.0 {
        ("lencana lencana-bahaya", "bg-danger-500")
    } else if usage_percent >= 75.0 {
        ("lencana lencana-awas", "bg-warning-500")
    } else {
        ("lencana", "bg-grafik")
    }
}

fn format_time_in_state(minutes: i64) -> String {
    if minutes < 60 {
        format!("{minutes} menit")
    } else if minutes < 1440 {
        format!("{} jam", minutes / 60)
    } else {
        format!("{} hari", minutes / 1440)
    }
}

// ═══════════════════════════════════════════════════════════════════════════
// Bottleneck Card
// ═══════════════════════════════════════════════════════════════════════════

#[component]
fn BottleneckCard(bottleneck: BottleneckInfo) -> impl IntoView {
    let usage_percent = bottleneck.sla_usage_percent.unwrap_or(0.0);
    let (badge_class, bar_class) = bottleneck_classes(usage_percent);
    let sla_display = bottleneck
        .sla_limit_minutes
        .map(format_sla)
        .unwrap_or_else(|| "—".to_string());

    view! {
        <div class="kotak p-4">
            <div class="flex items-start justify-between gap-3">
                <div class="min-w-0">
                    <p class="text-sm font-medium text-slate-100">{bottleneck.state.clone()}</p>
                    <p class="mt-0.5 text-xs text-slate-500">{bottleneck.count} " berkas aktif"</p>
                </div>
                <span class=badge_class>{format!("{}%", desimal(usage_percent))}</span>
            </div>

            <div class="mt-3 h-1.5 rounded-sm bg-grafik-jalur">
                <div
                    class=format!("h-full rounded-sm {bar_class}")
                    style=format!("width:{:.1}%", usage_percent.clamp(1.0, 100.0))
                ></div>
            </div>

            <div class="mt-3 flex justify-between gap-3 text-xs tabular-nums text-slate-400">
                <span>
                    "Rata-rata "
                    <strong class="font-medium text-slate-200">
                        {format_time_in_state(bottleneck.avg_time_minutes.round() as i64)}
                    </strong>
                </span>
                <span>
                    "Batas " <strong class="font-medium text-slate-200">{sla_display}</strong>
                </span>
            </div>
        </div>
    }
}

/// One decimal, Indonesian comma.
fn desimal(n: f64) -> String {
    format!("{n:.1}").replace('.', ",")
}

// ═══════════════════════════════════════════════════════════════════════════
// Workflow Status Table
// ═══════════════════════════════════════════════════════════════════════════

const KOLOM_AKTIF: [&str; 5] = [
    "Kode satker",
    "Satuan kerja",
    "Jumlah barang",
    "Tahap",
    "Lama di tahap ini",
];

#[component]
fn WorkflowStatusTable(workflows: Vec<WorkflowSummary>) -> impl IntoView {
    let pencarian = TableSearch::new();
    let baris: Vec<BarisTabel> = workflows
        .iter()
        .map(|wf| {
            BarisTabel::new(
                search_haystack([
                    Some(wf.satker_id.as_str()),
                    Some(wf.satker_nama.as_str()),
                    Some(wf.status.as_str()),
                ]),
                vec![
                    wf.satker_id.clone(),
                    wf.satker_nama.clone(),
                    wf.jumlah_barang.to_string(),
                    wf.status.clone(),
                    format_time_in_state(wf.time_in_state_minutes),
                ],
            )
        })
        .collect();
    let bahan: Vec<String> = baris.iter().map(|b| b.bahan.clone()).collect();

    view! {
        <div class="space-y-3">
            <TableToolbar
                search=pencarian
                judul="Berkas alur kerja yang sedang berjalan"
                kolom=KOLOM_AKTIF.map(str::to_string).to_vec()
                kolom_angka=vec![2]
                baris=baris
                placeholder="Cari satuan kerja atau tahap"
                noun="berkas"
                testid_cari="workflow-aktif-cari"
                testid_ekspor="workflow-aktif-ekspor"
            />
            <div class="overflow-x-auto">
                <table class="tabel">
                    <thead>
                        <tr>
                            {KOLOM_AKTIF
                                .iter()
                                .enumerate()
                                .map(|(i, k)| {
                                    let rata = if i == 2 { "text-right" } else { "" };
                                    view! { <th scope="col" class=rata>{*k}</th> }
                                })
                                .collect_view()}
                        </tr>
                    </thead>
                    <tbody>
                        {workflows
                            .into_iter()
                            .zip(bahan)
                            .map(|(wf, bahan)| {
                                let cocok = pencarian.row_matches(bahan);
                                let time_display = format_time_in_state(wf.time_in_state_minutes);
                                view! {
                                    <tr class:hidden=move || !cocok.get()>
                                        <td class="tabular-nums text-slate-400">{wf.satker_id}</td>
                                        <td class="text-slate-100">{wf.satker_nama}</td>
                                        <td class="text-right tabular-nums">{wf.jumlah_barang}</td>
                                        <td>
                                            <span class="lencana">{wf.status}</span>
                                        </td>
                                        <td class="tabular-nums">{time_display}</td>
                                    </tr>
                                }
                            })
                            .collect::<Vec<_>>()}
                    </tbody>
                </table>
            </div>
        </div>
    }
}

// ═══════════════════════════════════════════════════════════════════════════
// Main Monitoring Dashboard Component
// ═══════════════════════════════════════════════════════════════════════════

#[component]
pub fn WorkflowMonitoring() -> impl IntoView {
    let (metrics, set_metrics) = signal::<Option<WorkflowMetrics>>(None);
    let (workflows, set_workflows) = signal::<Option<Vec<WorkflowSummary>>>(None);
    let (loading, set_loading) = signal(true);
    let (error, set_error) = signal::<Option<AppError>>(None);
    let (reload_tick, set_reload_tick) = signal(0_u32);

    // Refresh otomatis tiap 30 dtk dan tombol manual bisa tumpang tindih: jawaban
    // yang lebih tua tak boleh menimpa yang lebih baru. Lihat `lib_ui::hooks::use_latest`.
    let latest = LatestOnly::new();

    // Fetch both resources when tick changes.
    Effect::new(move |_| {
        let _ = reload_tick.get();
        set_loading.set(true);
        set_error.set(None);
        let ticket = latest.ticket();
        spawn_local(async move {
            let metrics_result = fetch_workflow_metrics().await;
            let workflows_result = fetch_active_workflows().await;
            if !latest.is_current(ticket) {
                return;
            }
            match (metrics_result, workflows_result) {
                (Ok(m), Ok(w)) => {
                    set_metrics.set(Some(m));
                    set_workflows.set(Some(w));
                }
                (Err(e), _) | (_, Err(e)) => {
                    set_error.set(Some(e));
                }
            }
            set_loading.set(false);
        });
    });

    // Auto-refresh every 30s.
    Effect::new(move |_| {
        let interval = gloo_timers::callback::Interval::new(30_000, move || {
            set_reload_tick.update(|c| *c += 1);
        });
        std::mem::forget(interval);
    });

    let trigger_refresh = move |_| {
        set_reload_tick.update(|c| *c += 1);
    };

    view! {
        <PageLayout
            title="Pemantauan alur kerja"
            description="Berkas yang sedang berjalan di tiap tahap, dan tahap yang mendekati atau melewati batas waktunya. Diperbarui otomatis tiap 30 detik."
            actions=Box::new(move || {
                view! {
                    <button
                        type="button"
                        on:click=trigger_refresh
                        class="tombol tombol-garis"
                    >
                        <AppIcon icon=ARROW_CLOCKWISE />
                        "Muat ulang"
                    </button>
                }
                    .into_any()
            })
        >
            {move || {
                if loading.get() && metrics.get().is_none() {
                    view! { <LoadingState message="Memuat data alur kerja…" /> }.into_any()
                } else if let Some(err) = error.get() {
                    view! {
                        <ErrorState
                            error=err
                            title="Data alur kerja tidak dapat dimuat".to_string()
                            on_retry=Box::new(move || {
                                set_reload_tick.update(|t| *t += 1);
                            })
                        />
                    }
                        .into_any()
                } else if let Some(m) = metrics.get() {
                    let w = workflows.get().unwrap_or_default();
                    view! { <MonitoringContent metrics=m workflows=w /> }.into_any()
                } else {
                    view! { <LoadingState message="Memuat data alur kerja…" /> }.into_any()
                }
            }}
        </PageLayout>
    }
}

#[component]
fn MonitoringContent(metrics: WorkflowMetrics, workflows: Vec<WorkflowSummary>) -> impl IntoView {
    let bottlenecks = metrics.bottlenecks.clone();
    let bottleneck_count = bottlenecks.len();
    let has_bottlenecks = !bottlenecks.is_empty();
    let by_state = metrics.by_state.clone();
    let has_state_distribution = !by_state.is_empty();
    // A dot only where something is wrong: a zero under a red dot reads as an alarm.
    let nada = |n: i64, tone: StatTone| if n > 0 { tone } else { StatTone::Neutral };
    let nada_lewat = nada(metrics.sla_breaches, StatTone::Danger);
    let nada_dekat = nada(metrics.approaching_sla, StatTone::Warning);
    let mut tahap: Vec<(String, i64)> = by_state.into_iter().collect();
    tahap.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let tahap: Vec<Slice> = tahap
        .into_iter()
        .map(|(state, n)| Slice::new(state, n as f64))
        .collect();

    view! {
        <div class="grid gap-4 sm:grid-cols-2 xl:grid-cols-4">
            <StatCard
                label="Berkas aktif"
                value=format_id(metrics.total_active as f64)
                caption="Belum selesai diproses"
            />
            <StatCard
                label="Melewati batas waktu"
                value=format_id(metrics.sla_breaches as f64)
                caption="Lebih lama dari batas tahapnya"
                tone=nada_lewat
            />
            <StatCard
                label="Mendekati batas waktu"
                value=format_id(metrics.approaching_sla as f64)
                caption="Sisa waktu di bawah 25%"
                tone=nada_dekat
            />
            <StatCard
                label="Tahap terhambat"
                value=bottleneck_count.to_string()
                caption="Rata-rata berkas tertahan lama"
            />
        </div>

        <SectionCard
            title="Tahap terhambat"
            description="Tahap yang rata-rata lama berkasnya mendekati atau melewati batas waktu."
        >
            {if has_bottlenecks {
                view! {
                    <div class="grid gap-4 md:grid-cols-2 xl:grid-cols-3">
                        {bottlenecks
                            .into_iter()
                            .map(|b| view! { <BottleneckCard bottleneck=b /> })
                            .collect::<Vec<_>>()}
                    </div>
                }
                    .into_any()
            } else {
                view! {
                    <p class="pesan pesan-baik">
                        <span class="mt-0.5 shrink-0">
                            <AppIcon icon=CHECK_CIRCLE />
                        </span>
                        "Tidak ada tahap yang terhambat"
                    </p>
                }
                    .into_any()
            }}
        </SectionCard>

        {has_state_distribution
            .then(|| {
                view! {
                    <SectionCard title="Berkas per tahap" description="Jumlah berkas aktif di tiap tahap.">
                        <HBarChart slices=tahap total=metrics.total_active as f64 />
                    </SectionCard>
                }
            })}

        <SectionCard title="Berkas aktif" description="Satuan kerja yang berkasnya sedang diproses.">
            {if workflows.is_empty() {
                view! {
                    <EmptyState
                        title="Tidak ada berkas aktif".to_string()
                        description="Semua berkas sudah selesai, atau belum ada yang diajukan.".to_string()
                        icon="fas fa-inbox".to_string()
                    />
                }
                    .into_any()
            } else {
                view! { <WorkflowStatusTable workflows=workflows /> }.into_any()
            }}
        </SectionCard>
    }
}
