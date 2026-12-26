//! Bank Aset dashboard — KPI overview from SIMAN sync.

use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_router::components::A;
use lib_ui::components::charts::{format_persen, format_rupiah_short};
use lib_ui::components::icon::AppIcon;
use lib_ui::utils::formatters::format_iso_local;
use phosphor_leptos::{LIST, MAP_PIN_AREA};

use super::akses::AksiBankAset;
use crate::api::bank_aset::{self, BankAsetDashboard, LastSyncInfo};
use crate::api::error::AppError;
use crate::components::feature_access::use_features;
use crate::components::layout::{
    ErrorState, LoadingState, PageBreadcrumb, PageLayout, SectionCard, StatCard,
};
use crate::routes::path;

#[component]
pub fn BankAsetDashboardPage() -> impl IntoView {
    let (data, set_data) = signal::<Option<BankAsetDashboard>>(None);
    let (last_sync, set_last_sync) = signal::<Option<LastSyncInfo>>(None);
    let (loading, set_loading) = signal(true);
    let (error, set_error) = signal::<Option<AppError>>(None);
    let (reload_tick, set_reload_tick) = signal(0_u32);
    let features = use_features();
    let aksi = Signal::derive(move || AksiBankAset::dari(&features.get()));

    Effect::new(move |_| {
        let _ = reload_tick.get();
        set_loading.set(true);
        set_error.set(None);
        spawn_local(async move {
            let dash = bank_aset::fetch_dashboard(&Default::default()).await;
            let sync = bank_aset::fetch_last_sync().await;
            match (dash, sync) {
                (Ok(d), Ok(s)) => {
                    set_data.set(Some(d));
                    set_last_sync.set(Some(s));
                }
                (Err(e), _) | (_, Err(e)) => {
                    set_error.set(Some(e));
                }
            }
            set_loading.set(false);
        });
    });

    let breadcrumbs = vec![
        PageBreadcrumb::new("Dasbor", path::DASHBOARD),
        PageBreadcrumb::leaf("Bank aset"),
    ];

    view! {
        <PageLayout
            title="Dasbor bank aset"
            description="Ringkasan data BMN dari hasil sinkronisasi SIMAN."
            breadcrumbs=breadcrumbs
            actions=Box::new(move || {
                view! {
                    <Show when=move || aksi.get().daftar>
                        <A
                            href=path::BANK_ASET_DAFTAR
                            attr:class="tombol tombol-garis tombol-kecil"
                        >
                            <AppIcon icon=LIST />
                            "Daftar aset"
                        </A>
                    </Show>
                    <Show when=move || aksi.get().sebaran>
                        <A
                            href=path::BANK_ASET_SEBARAN
                            attr:class="tombol tombol-garis tombol-kecil"
                        >
                            <AppIcon icon=MAP_PIN_AREA />
                            "Sebaran"
                        </A>
                    </Show>
                }
                    .into_any()
            })
        >
            {move || {
                if loading.get() && data.get().is_none() {
                    view! { <LoadingState message="Memuat ringkasan bank aset…" /> }.into_any()
                } else if let Some(err) = error.get() {
                    view! {
                        <ErrorState
                            error=err
                            on_retry=Box::new(move || {
                                set_reload_tick.update(|t| *t += 1);
                            })
                        />
                    }
                        .into_any()
                } else if let Some(d) = data.get() {
                    view! { <DashboardContent data=d last_sync=last_sync.get() /> }.into_any()
                } else {
                    view! { <LoadingState message="Memuat ringkasan bank aset…" /> }.into_any()
                }
            }}
        </PageLayout>
    }
}

#[component]
fn DashboardContent(data: BankAsetDashboard, last_sync: Option<LastSyncInfo>) -> impl IntoView {
    // Was printed as stored — `2026-08-28T09:28:53.886456Z` — which is both
    // unreadable and, being UTC, the wrong hour for a reader in WIB.
    let sync_label = last_sync
        .as_ref()
        .and_then(|s| s.last_sync_at.as_deref())
        .map(format_iso_local)
        .unwrap_or_else(|| "Belum pernah sinkron".to_string());

    // The tile shows the abbreviated figure ("Rp 81,9 T"): the exact 14-digit one does not fit
    // its width and was cut off with an ellipsis, so the tile's one number could not be read.
    // The exact figure moves to the caption.
    let total_nilai = format_rupiah_short(data.total_nilai_perolehan);
    let total_nilai_persis = format_rupiah(data.total_nilai_perolehan);
    let total_aset = format_thousands(data.total_aset);
    let total_satker = format_thousands(data.total_satker);
    let total_kategori = format_thousands(data.total_kategori);

    let kondisi_view = render_kondisi(&data);
    let kategori_view = render_kategori(&data);
    let top_satker_view = render_top_satker(&data);
    let per_tahun_view = render_per_tahun(&data);

    view! {
        <div class="grid gap-4 sm:grid-cols-2 xl:grid-cols-4">
            <StatCard label="Total aset" value=total_aset caption="Unit tercatat" />
            <StatCard label="Nilai perolehan" value=total_nilai caption=total_nilai_persis />
            <StatCard label="Satuan kerja" value=total_satker caption="Yang memiliki aset" />
            <StatCard label="Kategori" value=total_kategori caption="Klasifikasi SIMAN" />
        </div>

        <div class="grid gap-4 lg:grid-cols-2">
            <SectionCard title="Kondisi aset" description="Jumlah unit menurut kondisi">
                {kondisi_view}
            </SectionCard>
            <SectionCard title="Kategori aset" description="Sepuluh kategori terbanyak">
                {kategori_view}
            </SectionCard>
        </div>

        <SectionCard
            title="Sepuluh satuan kerja teratas"
            description="Satuan kerja dengan aset terbanyak"
        >
            {top_satker_view}
        </SectionCard>

        <SectionCard title="Perolehan per tahun" description="Jumlah unit menurut tahun perolehan">
            {per_tahun_view}
        </SectionCard>

        <p class="text-xs text-slate-500">
            "Sumber: SIMAN. Sinkron terakhir " {sync_label}
        </p>
    }
}

/// Bar colour of a condition: the three SIMAN states carry the status colours used everywhere else,
/// anything unknown stays neutral.
fn warna_kondisi(kondisi: &str) -> &'static str {
    match kondisi.trim().to_uppercase().as_str() {
        "BAIK" => "bg-success-500",
        "RUSAK RINGAN" => "bg-warning-500",
        "RUSAK BERAT" => "bg-danger-500",
        _ => "bg-garis-kuat",
    }
}

fn render_kondisi(data: &BankAsetDashboard) -> impl IntoView + use<> {
    if data.kondisi_breakdown.is_empty() {
        return view! { <p class="py-6 text-center text-sm text-slate-500">"Belum ada data kondisi"</p> }
        .into_any();
    }
    let total: i64 = data.kondisi_breakdown.iter().map(|k| k.count).sum();
    let rows: Vec<_> = kondisi_digabung(&data.kondisi_breakdown)
        .into_iter()
        .take(8)
        .map(|(kondisi, count)| {
            let bagian = if total > 0 {
                (count as f64) / (total as f64) * 100.0
            } else {
                0.0
            };
            let isian = format!("h-full rounded-sm {}", warna_kondisi(&kondisi));
            let lebar = format!("width:{:.1}%", bagian.clamp(0.5, 100.0));
            view! {
                <div>
                    <div class="flex items-baseline justify-between gap-3 text-sm">
                        <span class="text-slate-300">{kondisi}</span>
                        <span class="shrink-0 tabular-nums">
                            <span class="font-medium text-slate-50">{format_thousands(count)}</span>
                            <span class="ml-2 inline-block w-11 text-right text-xs text-slate-500">
                                {format_persen(count as f64, total as f64)}
                            </span>
                        </span>
                    </div>
                    <div class="mt-1.5 h-1.5 w-full rounded-sm bg-grafik-jalur">
                        <div class=isian style=lebar></div>
                    </div>
                </div>
            }
        })
        .collect();
    view! { <div class="flex flex-col gap-3">{rows}</div> }.into_any()
}

/// SIMAN spells "we do not know the condition" several ways ("TIDAK DIKETAHUI", "Tdk Ada Kondisi",
/// an empty value), and each used to be its own row. They are one row, "Tidak diketahui", counted
/// together; the rest keep their own label. Largest first, the unknown row where its count puts it.
fn kondisi_digabung(rows: &[crate::api::bank_aset::KondisiStat]) -> Vec<(String, i64)> {
    let mut out: Vec<(String, i64)> = Vec::new();
    for r in rows {
        let norm = r.kondisi.trim().to_uppercase();
        let label = if matches!(
            norm.as_str(),
            "" | "-" | "TIDAK DIKETAHUI" | "TDK ADA KONDISI" | "TIDAK ADA KONDISI"
        ) {
            "Tidak diketahui".to_string()
        } else {
            r.kondisi.clone()
        };
        match out.iter_mut().find(|(l, _)| *l == label) {
            Some((_, c)) => *c += r.count,
            None => out.push((label, r.count)),
        }
    }
    out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    out
}

fn render_kategori(data: &BankAsetDashboard) -> impl IntoView + use<> {
    if data.kategori_breakdown.is_empty() {
        return view! { <p class="py-6 text-center text-sm text-slate-500">"Belum ada data kategori"</p> }
        .into_any();
    }
    let rows: Vec<_> = data
        .kategori_breakdown
        .iter()
        .take(10)
        .map(|k| {
            view! {
                <tr>
                    <td class="text-slate-100">{k.kategori.clone()}</td>
                    <td class="text-right tabular-nums">{format_thousands(k.count)}</td>
                    <td class="whitespace-nowrap text-right tabular-nums">
                        {format_rupiah_short(k.nilai)}
                    </td>
                </tr>
            }
        })
        .collect();
    view! {
        <div class="overflow-x-auto">
            <table class="tabel">
                <thead>
                    <tr>
                        <th scope="col">"Kategori"</th>
                        <th scope="col" class="text-right">
                            "Unit"
                        </th>
                        <th scope="col" class="text-right">
                            "Nilai"
                        </th>
                    </tr>
                </thead>
                <tbody>{rows}</tbody>
            </table>
        </div>
    }
    .into_any()
}

fn render_top_satker(data: &BankAsetDashboard) -> impl IntoView + use<> {
    if data.top_satker.is_empty() {
        return view! { <p class="py-6 text-center text-sm text-slate-500">"Belum ada data satuan kerja"</p> }
        .into_any();
    }
    let rows: Vec<_> = data
        .top_satker
        .iter()
        .enumerate()
        .map(|(i, s)| {
            view! {
                <tr>
                    <td class="w-10 tabular-nums text-slate-500">{i + 1}</td>
                    <td class="text-slate-100">{s.satker.clone()}</td>
                    <td class="text-right tabular-nums">{format_thousands(s.count)}</td>
                    <td class="whitespace-nowrap text-right tabular-nums">{format_rupiah(s.nilai)}</td>
                </tr>
            }
        })
        .collect();
    view! {
        <div class="overflow-x-auto">
            <table class="tabel">
                <thead>
                    <tr>
                        <th scope="col">"No"</th>
                        <th scope="col">"Satuan kerja"</th>
                        <th scope="col" class="text-right">
                            "Jumlah unit"
                        </th>
                        <th scope="col" class="text-right">
                            "Nilai perolehan"
                        </th>
                    </tr>
                </thead>
                <tbody>{rows}</tbody>
            </table>
        </div>
    }
    .into_any()
}

fn render_per_tahun(data: &BankAsetDashboard) -> impl IntoView + use<> {
    if data.per_tahun.is_empty() {
        return view! { <p class="py-6 text-center text-sm text-slate-500">"Belum ada data tahun perolehan"</p> }
        .into_any();
    }
    // The server answers newest first. A time axis reads oldest to newest, left to right, and the
    // fifteen years shown are the most recent fifteen, in ONE row (it used to wrap into ten plus
    // five, with 2026 at the far left).
    let mut years: Vec<_> = data.per_tahun.iter().collect();
    years.sort_by_key(|t| t.tahun);
    let years: Vec<_> = years.into_iter().rev().take(15).rev().collect();
    let max = years.iter().map(|t| t.count).max().unwrap_or(1).max(1);
    let berjalan = crate::tahun::tahun_berjalan();
    let bars: Vec<_> = years
        .iter()
        .map(|t| {
            let pct = (t.count as f64) / (max as f64) * 100.0;
            let height = format!("height: {:.1}%;", pct.max(1.0));
            // The current year is not over: a muted bar and a star, so its short bar is not read as
            // a collapse.
            let sedang_berjalan = t.tahun == berjalan;
            let bar = if sedang_berjalan {
                "w-full max-w-10 rounded-t bg-grafik-redup"
            } else {
                "w-full max-w-10 rounded-t bg-grafik"
            };
            let year = if sedang_berjalan {
                format!("{}*", t.tahun)
            } else {
                t.tahun.to_string()
            };
            let count = format_thousands(t.count);
            view! {
                <div
                    class="flex min-w-[2.5rem] flex-1 flex-col items-center"
                    data-tahun=t.tahun.to_string()
                >
                    <span class="mb-1 text-xs tabular-nums text-slate-400">{count}</span>
                    <div class="flex h-32 w-full items-end justify-center border-b border-garis-kuat">
                        <div class=bar style=height></div>
                    </div>
                    <span class="mt-1.5 text-xs tabular-nums text-slate-500">{year}</span>
                </div>
            }
        })
        .collect();
    let ada_berjalan = years.iter().any(|t| t.tahun == berjalan);
    view! {
        <div class="overflow-x-auto">
            <div class="flex min-w-[640px] gap-2" data-testid="perolehan-per-tahun">{bars}</div>
        </div>
        {ada_berjalan
            .then(|| {
                view! {
                    <p class="mt-2 text-xs text-slate-500">
                        "* Tahun berjalan, belum setahun penuh"
                    </p>
                }
            })}
    }
    .into_any()
}

pub(super) fn format_thousands<N: Into<i128>>(n: N) -> String {
    let n: i128 = n.into();
    let s = n.abs().to_string();
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, b) in bytes.iter().enumerate() {
        if i > 0 && (bytes.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(*b as char);
    }
    if n < 0 { format!("-{out}") } else { out }
}

/// Whole rupiah with grouped thousands (`Rp 15.000.000`): the one money format on screen.
pub fn format_rupiah(n: f64) -> String {
    let truncated = n.round() as i128;
    format!("Rp {}", format_thousands(truncated))
}

#[cfg(test)]
mod tests {
    use super::kondisi_digabung;
    use crate::api::bank_aset::KondisiStat;

    fn k(kondisi: &str, count: i64) -> KondisiStat {
        KondisiStat {
            kondisi: kondisi.to_string(),
            count,
        }
    }

    #[test]
    fn every_spelling_of_an_unknown_condition_is_one_row() {
        let rows = vec![
            k("Baik", 548_042),
            k("Rusak Berat", 64_522),
            k("Rusak Ringan", 11_937),
            k("TIDAK DIKETAHUI", 29),
            k("Tdk Ada Kondisi", 3),
            k("  ", 2),
        ];
        let out = kondisi_digabung(&rows);
        assert_eq!(
            out,
            vec![
                ("Baik".to_string(), 548_042),
                ("Rusak Berat".to_string(), 64_522),
                ("Rusak Ringan".to_string(), 11_937),
                ("Tidak diketahui".to_string(), 34),
            ]
        );
        // Nothing is lost by merging.
        assert_eq!(
            out.iter().map(|r| r.1).sum::<i64>(),
            rows.iter().map(|r| r.count).sum::<i64>()
        );
    }

    #[test]
    fn rows_with_equal_counts_keep_a_stable_order() {
        let out = kondisi_digabung(&[k("B", 5), k("A", 5)]);
        assert_eq!(out[0].0, "A");
    }
}
