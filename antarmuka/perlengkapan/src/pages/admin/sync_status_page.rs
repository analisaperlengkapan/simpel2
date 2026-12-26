//! `/admin/status-sinkronisasi`: are the master-data syncs running, and is anything wrong.
//!
//! Every form that fills a person in from a NIP, or lets the operator pick an asset, reads a copy
//! of MySIMKARI (satker, employees) and SIMAN (assets) that integrasi's CronJobs refresh. When a
//! sync stops, nothing on those forms fails: they answer from an older copy, or find nobody. This
//! page shows what every run recorded (`GET /admin/status-sinkronisasi`, reading
//! `integrasi.sync_status`), with the server's judgement per row, so an administrator can see it
//! without cluster access.

use leptos::prelude::*;
use leptos::task::spawn_local;
use lib_ui::components::charts::format_id;
use lib_ui::components::icon::AppIcon;
use lib_ui::hooks::LatestOnly;
use lib_ui::utils::formatters::format_iso_local_opt;
use phosphor_leptos::{ARROW_CLOCKWISE, WARNING};

use crate::api::admin::{SyncStatusEntry, fetch_sync_status};
use crate::api::error::AppError;
use crate::components::layout::{
    EmptyState, ErrorState, LoadingState, PageBreadcrumb, PageLayout, SectionCard,
};

#[component]
pub fn AdminSyncStatusPage() -> impl IntoView {
    let (entries, set_entries) = signal::<Vec<SyncStatusEntry>>(Vec::new());
    let (loading, set_loading) = signal(true);
    let (error, set_error) = signal::<Option<AppError>>(None);
    let (reload_tick, set_reload_tick) = signal(0_u32);
    // A slow answer to an earlier "Muat ulang" must not overwrite a newer one.
    let latest = LatestOnly::new();

    Effect::new(move |_| {
        let _ = reload_tick.get();
        set_loading.set(true);
        set_error.set(None);
        let ticket = latest.ticket();
        spawn_local(async move {
            let result = fetch_sync_status().await;
            if !latest.is_current(ticket) {
                return;
            }
            match result {
                Ok(rows) => set_entries.set(rows),
                Err(e) => set_error.set(Some(e)),
            }
            set_loading.set(false);
        });
    });

    let breadcrumbs = vec![
        PageBreadcrumb::new("Dasbor", crate::routes::path::DASHBOARD),
        // Admin has no index route; Otorisasi is the always-reachable admin home.
        PageBreadcrumb::new("Admin", crate::routes::path::ADMIN_ROLES),
        PageBreadcrumb::leaf("Status sinkronisasi"),
    ];

    // Sources (not rows: MySIMKARI has two) an administrator has to act on.
    let attention = move || {
        entries.with(|rows| {
            let mut sources: Vec<&str> = rows
                .iter()
                .filter(|r| matches!(r.keadaan.as_str(), "GAGAL" | "TERLAMBAT"))
                .map(|r| r.sumber.as_str())
                .collect();
            sources.sort_unstable();
            sources.dedup();
            sources.len()
        })
    };

    view! {
        <PageLayout
            title="Status sinkronisasi"
            description="Hasil setiap sinkronisasi data induk: pegawai dan satuan kerja dari MySIMKARI, aset BMN dari SIMAN. Form yang mengisi data dari NIP atau memilih aset membaca salinan ini."
            breadcrumbs=breadcrumbs
        >
            <SectionCard title="Sumber data induk">
                <div class="mb-3 flex flex-wrap items-center justify-between gap-3">
                    <p class="text-xs text-slate-400">
                        "Waktu ditampilkan menurut jam perangkat Anda. Setiap sinkronisasi terjadwal mencatat hasilnya di sini."
                    </p>
                    <button
                        type="button"
                        data-testid="sync-reload"
                        class="tombol tombol-garis"
                        disabled=move || loading.get()
                        on:click=move |_| set_reload_tick.update(|t| *t += 1)
                    >
                        <AppIcon icon=ARROW_CLOCKWISE />
                        "Muat ulang"
                    </button>
                </div>
                {move || {
                    if loading.get() && entries.with(Vec::is_empty) {
                        view! { <LoadingState message="Memuat status sinkronisasi…" /> }.into_any()
                    } else if let Some(e) = error.get() {
                        let retry: Box<dyn Fn()> = Box::new(move || {
                            set_reload_tick.update(|t| *t += 1);
                        });
                        view! { <ErrorState error=e on_retry=retry /> }.into_any()
                    } else if entries.with(Vec::is_empty) {
                        view! {
                            <EmptyState
                                title="Belum ada sumber tercatat"
                                description="Tabel integrasi.sync_status kosong. Migrasi integrasi belum dijalankan di lingkungan ini."
                                icon="fas fa-inbox"
                            />
                        }
                            .into_any()
                    } else {
                        let n = attention();
                        view! {
                            {(n != 0)
                                .then(|| {
                                    view! {
                                        <div
                                            data-testid="sync-attention"
                                            class="pesan pesan-bahaya mb-3"
                                        >
                                            <AppIcon icon=WARNING />
                                            {format!(
                                                "{n} sumber perlu perhatian: sinkronisasi terakhirnya gagal atau jadwalnya tidak berjalan.",
                                            )}
                                        </div>
                                    }
                                })}
                            <SyncTable rows=entries />
                        }
                            .into_any()
                    }
                }}
            </SectionCard>

            <SectionCard title="Arti keadaan" dense=true>
                <dl class="grid grid-cols-1 gap-2 text-xs md:grid-cols-2">
                    {KEADAAN
                        .iter()
                        .map(|(code, label, class, meaning)| {
                            view! {
                                <div class="flex items-start gap-2">
                                    <dt>
                                        <span
                                            class=format!(
                                                "lencana {class}",
                                            )
                                            data-keadaan=*code
                                        >
                                            {*label}
                                        </span>
                                    </dt>
                                    <dd class="text-slate-400">{*meaning}</dd>
                                </div>
                            }
                        })
                        .collect_view()}
                </dl>
            </SectionCard>
        </PageLayout>
    }
}

/// `(code, label, badge classes, meaning)` of every judgement the server makes.
const KEADAAN: &[(&str, &str, &str, &str)] = &[
    (
        "BERHASIL",
        "Berhasil",
        "lencana-baik",
        "Sinkronisasi terakhir selesai. Jumlah data = baris yang kini dibaca aplikasi.",
    ),
    (
        "BERJALAN",
        "Sedang berjalan",
        "lencana-info",
        "Sinkronisasi sedang berlangsung.",
    ),
    (
        "GAGAL",
        "Gagal",
        "lencana-bahaya",
        "Sinkronisasi terakhir gagal; alasannya tertulis di Keterangan. Aplikasi masih memakai salinan dari \"Terakhir berhasil\".",
    ),
    (
        "TERLAMBAT",
        "Terlambat",
        "lencana-awas",
        "Jadwal berikutnya sudah lewat lebih dari satu jam tanpa sinkronisasi baru: jadwalnya tidak berjalan, atau sinkronisasi sebelumnya terhenti di tengah jalan.",
    ),
    (
        "BELUM_PERNAH",
        "Belum pernah berjalan",
        "",
        "Belum ada sinkronisasi yang tercatat untuk sumber ini (mis. sumber dinonaktifkan, atau token API belum diisi).",
    ),
];

fn keadaan_badge(code: &str) -> (&'static str, &'static str) {
    KEADAAN
        .iter()
        .find(|(c, ..)| *c == code)
        .map(|(_, label, class, _)| (*label, *class))
        .unwrap_or(("Tidak dikenal", ""))
}

/// What a person calls the source and the part.
fn sumber_label(sumber: &str, bagian: &str) -> (String, String) {
    let source = match sumber {
        "MonSAKTI_ADM" => "MonSAKTI",
        other => other,
    };
    let part = match (sumber, bagian) {
        ("MySIMKARI", "satker") => "Satuan kerja",
        ("MySIMKARI", "pegawai") => "Pegawai aktif",
        ("SIMAN", "aset") => "Aset BMN",
        (_, "ref_admin") => "Referensi administrasi",
        (_, "ref_bank") => "Referensi bank",
        (_, "ref_jns_spp") => "Referensi jenis SPP",
        (_, other) => other,
    };
    (source.to_string(), part.to_string())
}

/// Longer reasons are clamped to three lines with a "Selengkapnya" toggle.
const LONG_REASON_CHARS: usize = 160;

const TH: &str = "border-b border-garis px-3 py-2 text-left text-xs font-medium text-slate-400";

#[component]
fn SyncTable(rows: ReadSignal<Vec<SyncStatusEntry>>) -> impl IntoView {
    view! {
        <div class="overflow-x-auto rounded-xl border border-garis">
            <table class="tabel">
                <thead>
                    <tr>
                        <th class=TH>"Sumber"</th>
                        <th class=TH>"Keadaan"</th>
                        <th class=TH>"Terakhir berhasil"</th>
                        <th class=TH>"Terakhir berjalan"</th>
                        <th class=TH>"Jadwal berikutnya"</th>
                        <th class=TH>"Jumlah data"</th>
                        <th class=TH>"Keterangan"</th>
                    </tr>
                </thead>
                <tbody>
                    {move || {
                        rows.get()
                            .into_iter()
                            .map(|r| {
                                let (source, part) = sumber_label(&r.sumber, &r.bagian);
                                let (label, class) = keadaan_badge(&r.keadaan);
                                let ran = r.mulai_terakhir.is_some();
                                let run = if ran {
                                    format!(
                                        "{} → {}",
                                        format_iso_local_opt(r.mulai_terakhir.as_deref()),
                                        if r.status_terakhir == "running" {
                                            "berjalan".to_string()
                                        } else {
                                            format_iso_local_opt(r.selesai_terakhir.as_deref())
                                        },
                                    )
                                } else {
                                    "—".to_string()
                                };
                                let note = r
                                    .galat
                                    .clone()
                                    .filter(|g| !g.trim().is_empty())
                                    .unwrap_or_else(|| "—".to_string());
                                // A SIMAN failure names all ten categories; clamped, it does not
                                // push the other rows off the screen. The full text stays in the
                                // element (and in `title`), the clamp is only visual.
                                let long = note.chars().count() > LONG_REASON_CHARS;
                                let (expanded, set_expanded) = signal(false);
                                let note_title = note.clone();
                                // Before the first run, `sync_frequency` holds migration 002's
                                // guess ("daily"/"weekly"), not the CronJob's schedule.
                                let schedule = ran.then(|| r.jadwal.clone().unwrap_or_default());
                                let counts = format!(
                                    "{} berhasil · {} gagal",
                                    r.total_berhasil,
                                    r.total_gagal,
                                );
                                view! {
                                    <tr
                                        class="align-top"
                                        data-testid="sync-row"
                                        data-sumber=r.sumber.clone()
                                        data-bagian=r.bagian.clone()
                                        data-keadaan=r.keadaan.clone()
                                    >
                                        <td>
                                            <div class="font-semibold text-slate-50">{source}</div>
                                            <div class="text-xs text-slate-400">{part}</div>
                                        </td>
                                        <td>
                                            <span
                                                data-testid="sync-keadaan"
                                                class=format!(
                                                    "lencana {class}",
                                                )
                                            >
                                                {label}
                                            </span>
                                            <div class="mt-1 text-xs text-slate-500">
                                                {counts}
                                            </div>
                                        </td>
                                        <td
                                            data-testid="sync-berhasil"
                                        >
                                            {format_iso_local_opt(r.berhasil_terakhir.as_deref())}
                                        </td>
                                        <td class="text-slate-400">
                                            {run}
                                        </td>
                                        <td class="text-slate-400">
                                            <div class="whitespace-nowrap">
                                                {format_iso_local_opt(
                                                    r.jadwal_berikutnya.as_deref(),
                                                )}
                                            </div>
                                            <div class="text-xs text-slate-500 font-mono">
                                                {schedule}
                                            </div>
                                        </td>
                                        <td
                                            class="text-right font-mono"
                                            data-testid="sync-jumlah"
                                        >
                                            {format_id(r.jumlah_data as f64)}
                                        </td>
                                        <td class="max-w-md">
                                            <div
                                                data-testid="sync-galat"
                                                title=note_title
                                                class=move || {
                                                    if long && !expanded.get() {
                                                        "break-words line-clamp-3"
                                                    } else {
                                                        "break-words"
                                                    }
                                                }
                                            >
                                                {note}
                                            </div>
                                            {long
                                                .then(|| {
                                                    view! {
                                                        <button
                                                            type="button"
                                                            data-testid="sync-galat-toggle"
                                                            class="tautan mt-1 text-xs font-medium"
                                                            on:click=move |_| set_expanded.update(|e| *e = !*e)
                                                        >
                                                            {move || {
                                                                if expanded.get() { "Ringkas" } else { "Selengkapnya" }
                                                            }}
                                                        </button>
                                                    }
                                                })}
                                        </td>
                                    </tr>
                                }
                            })
                            .collect_view()
                    }}
                </tbody>
            </table>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_judgement_the_server_makes_has_a_label() {
        // The five values `admin::sync_status` can answer with.
        for code in ["BERHASIL", "BERJALAN", "GAGAL", "TERLAMBAT", "BELUM_PERNAH"] {
            assert_ne!(keadaan_badge(code).0, "Tidak dikenal", "{code}");
        }
    }

    #[test]
    fn sources_are_named_as_people_know_them() {
        assert_eq!(
            sumber_label("MySIMKARI", "pegawai"),
            ("MySIMKARI".to_string(), "Pegawai aktif".to_string())
        );
        assert_eq!(
            sumber_label("MonSAKTI_ADM", "ref_bank"),
            ("MonSAKTI".to_string(), "Referensi bank".to_string())
        );
    }
}
