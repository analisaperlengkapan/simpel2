//! Dashboard Home for Perlengkapan.
//!
//! # What this page is
//!
//! An operational summary, ordered by how a reader uses it: what the asset base
//! looks like, what needs a decision today, then the analysis behind both. The
//! wording, the tiers and the panels all follow from one fact — these numbers
//! are SCOPED, so what an operator sees is their satker, what a wilayah
//! validator sees is their region, and the page has to say which.
//!
//! # No sample data, anywhere
//!
//! Every figure is a query result from one of two scoped endpoints,
//! `GET /bank-aset/dashboard` and `GET /dashboard/perlengkapan`. Nothing is a
//! placeholder series, an illustrative example, or a designed-in shape. Where
//! the backend has no such measurement the panel says so rather than drawing
//! something plausible.
//!
//! # "Real time" here means polled, and says so
//!
//! Both queries refresh on an interval and the page stamps the moment it last
//! succeeded, so a stale figure is visible as stale. It deliberately does NOT
//! subscribe to `/dashboard/ws`: that socket authenticates and then delivers
//! nothing, because `broadcast_dashboard_update` has no callers anywhere in the
//! backend. Subscribing to it would look like live push and be a spinner that
//! never turns.

use crate::api::bank_aset::{
    AsetFilterQuery, BankAsetDashboard, BankAsetFilterOptions, fetch_dashboard,
    fetch_filter_options_dasbor,
};
use crate::api::dashboard::{PerlengkapanDashboardMetrics, fetch_perlengkapan_metrics};
use crate::components::feature_access::use_features;
use crate::components::layout::ErrorState;
use crate::components::pakaian_dinas_progres::progres_ringkas;
use crate::components::session_authz::use_session;
use crate::pages::dashboard_panels::{
    DistribusiUkuran, FilterBar, Hambatan, KebutuhanPerSatker, KesenjanganKebutuhan, KomposisiAset,
    NilaiPerJenis, SatkerTeratas, StatusKebutuhan, StatusModul, TrenKebutuhan, TrenPerolehan,
};
use crate::routes;
use chrono::{Datelike, Timelike};
use leptos::prelude::*;
use leptos_fetch::QueryClient;
use leptos_meta::Title;
use lib_core::authz::{Feature, FeatureSet};
use lib_ui::components::charts::{BatangKomposisi, PotonganBatang, format_persen};
use lib_ui::components::icon::{AppIcon, icon_from_fa_class};
use phosphor_leptos::{ARROWS_CLOCKWISE, CARET_RIGHT, DOWNLOAD_SIMPLE};

/// One group of panels under its heading.
#[component]
fn Bagian(title: &'static str, children: Children) -> impl IntoView {
    view! {
        <section class="flex min-w-0 flex-col gap-3">
            <h2 class="text-lg font-semibold text-slate-50">{title}</h2>
            {children()}
        </section>
    }
}

/// One figure in the strip under "Perlu tindakan": what it counts, the number, what it means.
/// Every tile looks the same; `perhatian` puts a status dot on the ones that ask for a decision.
#[component]
fn Angka(
    label: &'static str,
    #[prop(into)] value: String,
    subtitle: &'static str,
    #[prop(default = false)] perhatian: bool,
) -> impl IntoView {
    view! {
        <div class="h-full bg-surface-panel p-4 sm:px-5">
            <p class="flex items-center gap-2 text-sm text-slate-400">
                {perhatian
                    .then(|| {
                        view! {
                            <span
                                class="h-2 w-2 shrink-0 rounded-full bg-warning-500"
                                aria-hidden="true"
                            ></span>
                        }
                    })}
                {label}
            </p>
            <p class="mt-1 text-2xl font-semibold tabular-nums text-slate-50">{value}</p>
            <p class="mt-1 text-xs leading-5 text-slate-500">{subtitle}</p>
        </div>
    }
}

/// Holds the height of a panel while its figures load. Still, and named for a screen reader.
#[component]
fn PanelMemuat() -> impl IntoView {
    view! {
        <div class="kartu flex min-h-[9rem] items-center justify-center p-5" role="status">
            <p class="text-sm text-slate-500">"Memuat data…"</p>
        </div>
    }
}

/// The asset base by condition: the total, one bar, and what each part asks of the reader.
///
/// "Perlu Perbaikan" used to be ONE card summing every RUSAK* bucket. Measured on staging that card
/// read 76 459, of which 64 522 (84%) are "Rusak Berat" — in BMN practice a candidate for
/// PENGHAPUSAN, not repair. The single label therefore pointed the reader at the wrong next action
/// for most of what it counted, so the buckets stay apart and each names the action it implies.
///
/// An absolute count alone does not say whether 76 459 damaged assets is a crisis or a rounding
/// error; against 624 533 it is 12%, and that is the figure a reader reasons with. Hence the share.
#[component]
fn KondisiAset(data: BankAsetDashboard) -> impl IntoView {
    let total = data.total_aset;
    let baik = count_kondisi(&data, |k| k == "BAIK");
    let ringan = count_kondisi(&data, |k| k == "RUSAK RINGAN");
    let berat = count_kondisi(&data, |k| k == "RUSAK BERAT");
    // Assets SIMAN gives no condition for (or one outside the three). Said, not hidden: without it
    // the parts would silently not add up to the total.
    let lain = (total - baik - ringan - berat).max(0);

    let rincian = [
        (
            "Kondisi baik",
            baik,
            "Layak digunakan",
            "rgb(var(--success-500))",
        ),
        (
            "Rusak ringan",
            ringan,
            "Kandidat perbaikan",
            "rgb(var(--warning-500))",
        ),
        (
            "Rusak berat",
            berat,
            "Kandidat penghapusan",
            "rgb(var(--danger-500))",
        ),
        (
            "Kondisi belum tercatat",
            lain,
            "Lengkapi di SIMAN",
            "var(--garis-kuat)",
        ),
    ];
    let rincian: Vec<_> = rincian
        .into_iter()
        .enumerate()
        .filter(|(i, r)| *i != 3 || r.1 > 0)
        .map(|(_, r)| r)
        .collect();
    let bagian: Vec<PotonganBatang> = rincian
        .iter()
        .map(|(label, n, _, color)| PotonganBatang {
            label: label.to_string(),
            value: *n as f64,
            color,
        })
        .collect();

    view! {
        <section class="kartu p-4 sm:p-5">
            <div class="flex flex-wrap items-baseline justify-between gap-x-6 gap-y-1">
                <h2 class="text-base font-semibold text-slate-50">"Total aset BMN"</h2>
                <p class="text-xs text-slate-500">"Sumber: SIMAN"</p>
            </div>
            <p class="mt-1 text-4xl font-semibold leading-tight tabular-nums text-slate-50">
                {format_number(total)}
            </p>
            <div class="mt-4">
                <BatangKomposisi bagian=bagian />
            </div>
            <dl class="mt-4 grid gap-x-8 gap-y-4 sm:grid-cols-2 lg:flex lg:flex-wrap">
                {rincian
                    .into_iter()
                    .map(|(label, n, arti, color)| {
                        view! {
                            <div class="min-w-0 lg:min-w-[11rem]">
                                <dt class="flex items-center gap-2 text-sm text-slate-300">
                                    <span
                                        class="h-2.5 w-2.5 shrink-0 rounded-sm"
                                        style=format!("background-color:{color}")
                                        aria-hidden="true"
                                    ></span>
                                    {label}
                                </dt>
                                <dd class="mt-0.5 pl-[1.125rem]">
                                    <span class="text-xl font-semibold tabular-nums text-slate-50">
                                        {format_number(n)}
                                    </span>
                                    <span class="ml-2 text-sm tabular-nums text-slate-400">
                                        {format_persen(n as f64, total as f64)}
                                    </span>
                                    <span class="block text-xs leading-5 text-slate-500">{arti}</span>
                                </dd>
                            </div>
                        }
                    })
                    .collect_view()}
            </dl>
        </section>
    }
}

/// A shortcut to one module. Quiet rows, one icon colour: the label says where it goes.
#[component]
fn QuickNav(
    href: &'static str,
    icon: &'static str,
    label: &'static str,
    description: &'static str,
    /// The menu this shortcut opens. The dashboard is reachable with a narrow
    /// feature set, so it must not offer a shortcut the route guard will refuse.
    #[prop(optional)]
    feature: Option<Feature>,
) -> impl IntoView {
    let features = use_features();
    view! {
        <Show when=move || feature.is_none_or(|f| features.get().contains(f))>
            <a
                href=href
                class="kartu flex items-center gap-3 p-4 transition-colors hover:border-garis-kuat"
            >
                <span class="shrink-0 text-slate-400">
                    <AppIcon icon=icon_from_fa_class(icon) size=20 />
                </span>
                <span class="min-w-0 flex-1">
                    <span class="block text-sm font-medium text-slate-50">{label}</span>
                    <span class="mt-0.5 block text-xs leading-5 text-slate-400">{description}</span>
                </span>
                <span class="shrink-0 text-slate-500">
                    <AppIcon icon=CARET_RIGHT size=14 />
                </span>
            </a>
        </Show>
    }
}

/// leptos-fetch query wrapper for the SIMAN summary.
///
/// Reads `GET /bank-aset/dashboard` — the SAME endpoint the Bank Aset page
/// uses. The home page used to call `/dashboard/stats`, a second aggregate over
/// the same table whose payload was a strict subset of this one and which was
/// never row-scoped: measured on staging, an operator at satker 0200010 was
/// shown 624 533 assets across 556 satkers here while the Bank Aset page
/// correctly showed their own 1 681. One endpoint means the two pages cannot
/// disagree, and the scope is inherited rather than re-implemented.
async fn query_dashboard_stats(
    key: (AsetFilterQuery, u32),
) -> Result<BankAsetDashboard, crate::api::AppError> {
    // No `map_err(Into::into)`: both sides are already
    // `api::error::AppError`, and clippy's `useless_conversion` is denied
    // in CI.
    fetch_dashboard(&key.0).await
}

/// Dropdown contents, asked for once.
///
/// Not keyed by the chosen region: each satker carries the region it sits in, and the filter bar
/// narrows the satker list itself. Keyed by the region (as it was), choosing one cost a 2-3 s
/// round trip for pusat, and for those seconds the satker list still offered the whole country.
///
/// A separate query from the data so changing a filter does not re-fetch the lists, and so an
/// options failure leaves the dashboard readable with the filters unavailable rather than
/// blanking the page.
async fn query_filter_options(_: ()) -> Result<BankAsetFilterOptions, crate::api::AppError> {
    fetch_filter_options_dasbor().await
}

/// The workflow / kebutuhan / module figures, for the running budget year.
///
/// This endpoint had NO frontend caller at all (#97) — which is exactly why the
/// 500 it used to return went unnoticed until an e2e probed it directly (#116),
/// and why the seven aggregates behind it reached no screen. The key carries
/// both the year and the refresh tick so a poll actually refetches instead of
/// being served from cache.
async fn query_perlengkapan_metrics(
    key: (i32, Option<String>, Option<String>, u32),
) -> Result<PerlengkapanDashboardMetrics, crate::api::AppError> {
    fetch_perlengkapan_metrics(key.0, key.1.as_deref(), key.2.as_deref()).await
}

/// The latest pakaian dinas campaigns with how far each has got inside the caller's scope. It is
/// the campaign list's first page, which already carries the progress, so the dashboard and the
/// list never disagree.
async fn query_pakaian_progres(
    _tick: u32,
) -> Result<Vec<crate::api::pakaian_dinas::PengajuanPakaianDinas>, crate::api::AppError> {
    crate::api::pakaian_dinas::fetch_pengajuan_pakaian_dinas(1, 4, None)
        .await
        .map(|r| r.data)
}

async fn query_pakaian_menunggu(
    _tick: u32,
) -> Result<crate::api::dashboard::MenungguPakaianDinas, crate::api::AppError> {
    crate::api::dashboard::fetch_pakaian_dinas_menunggu().await
}

/// How often the page refetches, in milliseconds.
///
/// 60 s rather than a few seconds: every tick is two aggregate queries over
/// 624 533 SIMAN rows plus seven workflow aggregates, and none of these figures
/// move faster than a human approval. A dashboard that hammers the database to
/// look live is a load generator, not a monitor.
///
/// `cfg`-gated with its only consumer: `set_interval` exists on wasm alone, and
/// an unconditional constant here is dead code in the host-target build that
/// `cargo check` runs (see antarmuka/AGENTS.md on dual-cfg crates).
#[cfg(target_arch = "wasm32")]
const REFRESH_MS: u64 = 60_000;

/// Both Pakaian Dinas dashboard summaries stay visible (they carry counts the
/// role may still need) but only become links when the role may open Pengajuan.
fn pakaian_links_enabled(features: &FeatureSet) -> bool {
    features.contains(Feature::PakaianPengajuan)
}

/// Assets in a given condition, from the SIMAN `kondisi_breakdown`.
///
/// The breakdown keeps SIMAN's own labels ("Baik", "Rusak Ringan", "Rusak
/// Berat"), so "needs repair" is every RUSAK* bucket summed rather than a
/// single field. `/dashboard/stats` used to do this sum in SQL with
/// `LIKE 'RUSAK%'`; doing it here keeps the endpoint generic and the two
/// readers honest about which buckets they folded together.
fn count_kondisi(d: &BankAsetDashboard, pred: impl Fn(&str) -> bool) -> i64 {
    d.kondisi_breakdown
        .iter()
        .filter(|k| pred(&k.kondisi.to_uppercase()))
        .map(|k| k.count)
        .sum()
}

/// Fetch the dashboard recap as bytes and hand it to the browser as a download.
/// Mirrors `components::laporan_kebutuhan_bmn::download_export` — same blob +
/// synthetic-anchor pattern, kept identical so there is one way to do this.
#[cfg(target_arch = "wasm32")]
fn download_dashboard_export(
    format: &'static str,
    tahun: i32,
    satker: Option<String>,
    wilayah: Option<String>,
) {
    use leptos::task::spawn_local;
    use wasm_bindgen::JsCast;
    use web_sys::{Blob, BlobPropertyBag, Url};

    spawn_local(async move {
        // The recap is for what the dashboard is showing: the budget year the reader chose (it
        // used to be the clock's, so choosing 2025 and pressing PDF handed back 2026) and the
        // same drill-down. The year in the file name is the year that was requested.
        let bytes = match crate::api::dashboard::export_dashboard(
            format,
            tahun,
            satker.as_deref(),
            wilayah.as_deref(),
        )
        .await
        {
            Ok(b) => b,
            Err(e) => {
                leptos::logging::error!("export dashboard {format} gagal: {e}");
                return;
            }
        };
        let mime = if format == "pdf" {
            "application/pdf"
        } else {
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
        };
        let array = js_sys::Uint8Array::from(bytes.as_slice());
        let parts = js_sys::Array::new();
        parts.push(&array);
        let opts = BlobPropertyBag::new();
        opts.set_type(mime);
        let Ok(blob) = Blob::new_with_u8_array_sequence_and_options(&parts, &opts) else {
            return;
        };
        let Ok(url) = Url::create_object_url_with_blob(&blob) else {
            return;
        };
        if let Some(doc) = web_sys::window().and_then(|w| w.document()) {
            if let Ok(a) = doc.create_element("a") {
                let a: web_sys::HtmlAnchorElement = a.unchecked_into();
                a.set_href(&url);
                let ext = if format == "pdf" { "pdf" } else { "xlsx" };
                a.set_download(&format!("Rekap_Dashboard_Perlengkapan_{tahun}.{ext}"));
                a.click();
            }
        }
        let _ = Url::revoke_object_url(&url);
    });
}

#[cfg(not(target_arch = "wasm32"))]
fn download_dashboard_export(
    _format: &'static str,
    _tahun: i32,
    _satker: Option<String>,
    _wilayah: Option<String>,
) {
}

fn format_number(n: i64) -> String {
    let s = n.to_string();
    let mut result = String::new();
    for (i, c) in s.chars().rev().enumerate() {
        if i != 0 && i % 3 == 0 {
            result.push('.');
        }
        result.push(c);
    }
    result.chars().rev().collect()
}

#[component]
pub fn DashboardHome() -> impl IntoView {
    // Read from the JWT-backed session, not from the removed role switcher.
    // The closures stay reactive: the session signal updates on login/logout
    // and on cross-tab `storage` events, so the greeting and the scoped panels
    // follow the real identity instead of a locally chosen label.
    let session = use_session();
    let role_key = move || {
        session
            .and_then(|s| s.get())
            .map(|s| s.role)
            .unwrap_or_default()
    };
    let role_label = move || lib_core::authz::role_label(&role_key());

    // What this page actually covers, said out loud. The numbers below are
    // scoped per tier, so a heading that reads the same for everyone invites
    // exactly the misreading the scoping was meant to end: an operator seeing
    // "Ringkasan Sistem Manajemen" above 1 681 assets has no way to tell
    // whether that is the country or their own office.
    //
    // Derived from the authorization model, NOT from `role_key`. The key above
    // is the *display* role — whichever wins priority when a token carries
    // several — so branching on it made the sentence depend on which role
    // happened to sort first rather than on what the caller may actually read.
    let scope_word = move || {
        let authz = session
            .and_then(|s| s.get())
            .map(|s| s.authz())
            .unwrap_or_default();
        if authz.is_cross_satker() {
            "nasional"
        } else if authz.roles().has("validator_wilayah") {
            "wilayah Anda"
        } else {
            "satuan kerja Anda"
        }
    };
    let scope_sentence = move || {
        let authz = session
            .and_then(|s| s.get())
            .map(|s| s.authz())
            .unwrap_or_default();
        if authz.is_cross_satker() {
            "Aset BMN, kebutuhan, dan perlengkapan pada seluruh satuan kerja Kejaksaan RI."
        } else if authz.roles().has("validator_wilayah") {
            "Aset BMN, kebutuhan, dan perlengkapan pada seluruh satuan kerja di wilayah Anda."
        } else {
            "Aset BMN, kebutuhan, dan perlengkapan pada satuan kerja Anda."
        }
    };

    // Drill-down state. The satker value is the MySIMKARI `kode_satker` — the
    // one identity both halves of the dashboard key on, so a single selection
    // narrows the SIMAN aggregates and the perlengkapan workflow rows alike.
    //
    // These can only NARROW, and that is enforced on the SERVER: it resolves
    // the request against the caller's claims and returns a narrower scope or
    // Denied, never a wider one. So nothing here has to police itself, and a
    // hand-edited query string gets zeros rather than someone else's satker.
    let f_wilayah = RwSignal::new(None::<String>);
    let f_satker = RwSignal::new(None::<String>);
    let f_jenis = RwSignal::new(None::<String>);
    let f_from = RwSignal::new(None::<String>);
    let f_to = RwSignal::new(None::<String>);
    // Was the hard-coded literal "Tahun Anggaran 2025" — wrong from 1 January,
    // and already disagreeing with the export button on this same page, which
    // has always taken the year from the clock. Now derived AND selectable.
    let f_tahun = RwSignal::new(chrono::Local::now().year());
    let tahun_anggaran = move || f_tahun.get();

    let aset_filter = move || AsetFilterQuery {
        jenis: f_jenis.get(),
        satker_kode: f_satker.get(),
        kode_siman: None,
        wilayah: f_wilayah.get(),
        tgl_from: f_from.get(),
        tgl_to: f_to.get(),
    };

    // leptos-fetch — `()` keyed cache so a tab-switch back to the
    // dashboard re-uses the previous load instantly.
    let client: QueryClient = expect_context();

    // Polling, plus a manual refresh, plus a visible stamp of the last success.
    // Bumping the tick changes the query key, which is what makes leptos-fetch
    // refetch rather than answer from cache.
    let tick = RwSignal::new(0_u32);
    let refreshed_at = RwSignal::new(String::new());
    // The filters are part of the query KEY, which is what makes a selection
    // refetch instead of being answered from cache.
    let stats_resource =
        client.local_resource(query_dashboard_stats, move || (aset_filter(), tick.get()));
    let metrics_resource = client.local_resource(query_perlengkapan_metrics, move || {
        (
            tahun_anggaran(),
            f_satker.get(),
            f_wilayah.get(),
            tick.get(),
        )
    });
    let options_resource = client.local_resource(query_filter_options, || ());
    // Pakaian dinas work waiting on THIS user's role; the server scopes it.
    let menunggu_resource = client.local_resource(query_pakaian_menunggu, move || tick.get());
    // How far the latest pakaian dinas campaigns have got.
    let progres_resource = client.local_resource(query_pakaian_progres, move || tick.get());

    // Stamp the clock whenever a load lands, so "60 detik lalu" is observable
    // rather than promised.
    Effect::new(move |_| {
        if stats_resource.get().is_some() {
            let now = chrono::Local::now();
            refreshed_at.set(format!(
                "{:02}:{:02}:{:02}",
                now.hour(),
                now.minute(),
                now.second()
            ));
        }
    });

    #[cfg(target_arch = "wasm32")]
    {
        use leptos::leptos_dom::helpers::set_interval;
        use std::time::Duration;
        set_interval(
            move || tick.update(|t| *t = t.wrapping_add(1)),
            Duration::from_millis(REFRESH_MS),
        );
    }

    let is_admin = move || {
        session
            .and_then(|s| s.get())
            .map(|s| s.is_admin())
            .unwrap_or(false)
    };
    let features = use_features();
    let show_modul = Signal::derive(move || {
        let f = features.get();
        f.contains(Feature::BankAsetDaftar)
            || f.contains(Feature::KebutuhanDaftar)
            || f.contains(Feature::PakaianPengajuan)
            || f.contains(Feature::PengelolaanPemakaian)
            || f.contains(Feature::PengelolaanPenghapusan)
    });
    let show_analitik = Signal::derive(move || features.get().contains(Feature::AnalitikRoadmap));
    let show_admin = Signal::derive(move || {
        is_admin()
            && (features.get().contains(Feature::AdminOtorisasi)
                || features.get().contains(Feature::AdminAudit)
                || features.get().contains(Feature::AdminMaster)
                || features.get().contains(Feature::AdminWorkflow))
    });
    // A satker-tier caller's "top satker" list is one row naming themselves,
    // and their kebutuhan-by-satker breakdown likewise. Those panels are for
    // readers who actually oversee more than one.
    // Only a reader who already sees the whole country may pick an arbitrary
    // region; a wilayah validator's region is fixed by their claims.
    let is_pusat = move || {
        session
            .and_then(|s| s.get())
            .map(|s| s.can(lib_core::authz::Capability::ViewAllSatker))
            .unwrap_or(false)
    };
    // Anyone whose claims let them see beyond a single satker. Derived from the
    // same `is_cross_satker` rule the backend's `SatkerScope` uses, so the
    // panels shown here match the rows the server will actually return.
    let is_multi_satker = move || {
        session
            .and_then(|s| s.get())
            .map(|s| s.is_cross_satker() || s.is_validator_wilayah())
            .unwrap_or(false)
    };

    view! {
        <Title text="Dasbor — SIMPEL Perlengkapan" />
        <div class="mx-auto flex w-full max-w-[1440px] flex-col gap-6">
            <header class="flex flex-col gap-4 lg:flex-row lg:items-end lg:justify-between">
                <div class="min-w-0">
                    <h1 class="text-2xl font-semibold text-slate-50">"Ringkasan " {scope_word}</h1>
                    <p class="mt-1 max-w-3xl text-sm text-slate-400">{scope_sentence}</p>
                    <dl class="mt-3 flex flex-wrap gap-x-6 gap-y-1 text-sm text-slate-400">
                        <div class="flex gap-1.5">
                            <dt>"Peran:"</dt>
                            <dd class="font-medium text-slate-200">{role_label}</dd>
                        </div>
                        <div class="flex gap-1.5">
                            <dt>"Tahun anggaran:"</dt>
                            <dd class="font-medium tabular-nums text-slate-200">{tahun_anggaran}</dd>
                        </div>
                        // Coverage, beside the role that grants it. This used
                        // to be a headline metric ("Satuan Kerja / Unit kerja
                        // aktif"), wrong twice over: nothing here measures
                        // whether a satker is active, and once scoped the number
                        // is a constant 1 for every operator — the majority of
                        // users — while the headline is needed for
                        // figures that actually move.
                        <div class="flex gap-1.5">
                            <dt>"Cakupan:"</dt>
                            <dd class="font-medium tabular-nums text-slate-200">
                                {move || {
                                    // A satker-tier reader's coverage is their one satker. The
                                    // figure below counts SIMAN finance CODES, and one satker can
                                    // hold two (an operator on staging was told "2").
                                    if !is_multi_satker() {
                                        return "1".to_string();
                                    }
                                    stats_resource
                                        .get()
                                        .and_then(|r| r.ok())
                                        .map(|s| format_number(s.total_satker))
                                        .unwrap_or_else(|| "—".to_string())
                                }}
                                " satuan kerja"
                            </dd>
                        </div>
                    </dl>
                </div>

                <div class="flex shrink-0 flex-wrap items-center gap-2">
                    // When the figures were last actually fetched, and a way
                    // to force it. Stated rather than implied: the page
                    // polls, it does not receive push updates, and a reader
                    // deciding on these numbers is entitled to know how old
                    // they are.
                    <p class="mr-1 text-xs tabular-nums text-slate-500">
                        "Diperbarui "
                        {move || {
                            let t = refreshed_at.get();
                            if t.is_empty() { "—".to_string() } else { t }
                        }}
                    </p>
                    <button
                        type="button"
                        class="tombol tombol-garis"
                        on:click=move |_| tick.update(|t| *t = t.wrapping_add(1))
                        aria-label="Muat ulang data dasbor"
                    >
                        <AppIcon icon=ARROWS_CLOCKWISE />
                        "Muat ulang"
                    </button>
                    // Rekap dashboard export (#97/#116). These two endpoints existed but
                    // had no FE caller at all, which is why the 500 they returned went
                    // unnoticed until an e2e probed them directly. They sit in the page's own
                    // action row: the recap covers the whole page, under the filters shown below.
                    <div class="flex items-center gap-2" role="group" aria-label="Unduh rekap">
                        <button
                            type="button"
                            class="tombol tombol-garis"
                            title="Unduh rekap sebagai Excel"
                            on:click=move |_| {
                                download_dashboard_export(
                                    "excel",
                                    f_tahun.get_untracked(),
                                    f_satker.get_untracked(),
                                    f_wilayah.get_untracked(),
                                )
                            }
                        >
                            <AppIcon icon=DOWNLOAD_SIMPLE />
                            "Excel"
                        </button>
                        <button
                            type="button"
                            class="tombol tombol-garis"
                            title="Unduh rekap dalam bentuk PDF"
                            on:click=move |_| {
                                download_dashboard_export(
                                    "pdf",
                                    f_tahun.get_untracked(),
                                    f_satker.get_untracked(),
                                    f_wilayah.get_untracked(),
                                )
                            }
                        >
                            <AppIcon icon=DOWNLOAD_SIMPLE />
                            "PDF"
                        </button>
                    </div>
                </div>
            </header>

            // Drill-down, for every role, showing only the selectors its scope can use: a satker
            // operator's scope IS one satker, so they get no satker or region selector, but they
            // keep jenis, tahun and periode and a line saying whose figures these are; a wilayah
            // validator gets the satker selector; pusat gets both, cascading (a region narrows the
            // satker list). The lists are scoped server-side, so they cannot offer what their
            // reader may not see: measured on staging, 1 satker to an operator, 8 to a wilayah
            // validator, 493 to pusat.
            {move || {
                options_resource
                    .get()
                    .and_then(|r| r.ok())
                    .map(|opts| {
                        view! {
                            <FilterBar
                                options=opts
                                show_wilayah=is_pusat()
                                show_satker=is_multi_satker()
                                wilayah=f_wilayah
                                satker=f_satker
                                jenis=f_jenis
                                tahun=f_tahun
                                tgl_from=f_from
                                tgl_to=f_to
                            />
                        }
                    })
            }}

            <Suspense fallback=move || view! { <PanelMemuat /> }>
                {move || {
                    match stats_resource.get() {
                        Some(Ok(data)) => view! { <KondisiAset data=data /> }.into_any(),
                        // A figure that could not be loaded says so; a row of dashes reads as "no assets".
                        Some(Err(e)) => view! { <ErrorState error=e /> }.into_any(),
                        None => view! { <PanelMemuat /> }.into_any(),
                    }
                }}
            </Suspense>

            // ── Perlu tindakan ───────────────────────────────────────────
            //
            // The condition row above describes the asset base; this one is
            // about today. Both read `/dashboard/perlengkapan`, whose seven
            // aggregates had reached no screen at all until now (#97).
            <Suspense fallback=move || view! { <PanelMemuat /> }>
                {move || {
                    let m = metrics_resource.get().and_then(|r| r.ok());
                    let (sla, avg, pakai, hapus) = match &m {
                        Some(m) => {
                            (
                                format_number(m.workflow_metrics.sla_breaches_today),
                                // A dash, not 0, while nothing has completed: 0 hours reads as instant.
                                m.workflow_metrics
                                    .average_processing_time_hours
                                    .map(|h| format!("{h:.0} jam"))
                                    .unwrap_or_else(|| "—".to_string()),
                                format_number(m.pemakaian_metrics.total),
                                format_number(m.penghapusan_metrics.total),
                            )
                        }
                        None => ("—".into(), "—".into(), "—".into(), "—".into()),
                    };
                    // The pakaian dinas tile only exists for a role that has a turn in
                    // the flow (the server answers an empty `peran` for the rest).
                    let menunggu = menunggu_resource
                        .get()
                        .and_then(|r| r.ok())
                        .filter(|m| !m.peran.is_empty());
                    let pakaian_ok = pakaian_links_enabled(&features.get());
                    let tile_pakaian = menunggu.map(|m| {
                        let subtitle = match m.peran.as_str() {
                            "validator_wilayah" => "Satker menunggu pemeriksaan Anda",
                            "validator_pusat" => "Satker menunggu persetujuan Anda",
                            _ => "Satker dikembalikan untuk diperbaiki",
                        };
                        let kartu = view! {
                            <Angka
                                label="Pakaian dinas menunggu"
                                value=format_number(m.jumlah)
                                subtitle=subtitle
                                perhatian=m.jumlah != 0
                            />
                        };
                        if pakaian_ok {
                            view! {
                                <a
                                    data-testid="menunggu-pakaian-dinas"
                                    href=routes::path::PAKAIAN_PENGAJUAN
                                    class="min-w-[12rem] flex-1 transition-opacity hover:opacity-80"
                                >
                                    {kartu}
                                </a>
                            }
                            .into_any()
                        } else {
                            view! { <div class="min-w-[12rem] flex-1">{kartu}</div> }.into_any()
                        }
                    });
                    let lewat = m
                        .as_ref()
                        .is_some_and(|m| m.workflow_metrics.sla_breaches_today != 0);
                    // One card, its tiles set apart by the 1px gap: they are one answer to one
                    // question ("what needs me today"), not five separate things.
                    view! {
                        <Bagian title="Perlu tindakan">
                            <div class="flex flex-wrap gap-px overflow-hidden rounded-xl border border-garis bg-garis">
                                <div class="min-w-[12rem] flex-1">
                                    <Angka
                                        label="Melewati batas waktu"
                                        value=sla
                                        subtitle="Berkas belum selesai lebih dari 2 hari"
                                        perhatian=lewat
                                    />
                                </div>
                                {tile_pakaian}
                                <div class="min-w-[12rem] flex-1">
                                    <Angka
                                        label="Rata-rata proses"
                                        value=avg
                                        subtitle="Dari diajukan sampai selesai"
                                    />
                                </div>
                                <div class="min-w-[12rem] flex-1">
                                    <Angka
                                        label="Izin pemakaian"
                                        value=pakai
                                        subtitle="Seluruh berkas izin pemakaian BMN"
                                    />
                                </div>
                                <div class="min-w-[12rem] flex-1">
                                    <Angka
                                        label="Usulan penghapusan"
                                        value=hapus
                                        subtitle="Seluruh usulan SK penghapusan"
                                    />
                                </div>
                            </div>
                        </Bagian>
                    }
                }}
            </Suspense>

            // ── Progres pakaian dinas ────────────────────────────────────
            // Only campaigns in which the caller has satker, newest first. Silent when there are
            // none (or the list cannot be read): the tile is an addition, never a blocker.
            {move || {
                let pakaian_ok = pakaian_links_enabled(&features.get());
                let kegiatan: Vec<_> = progres_resource
                    .get()
                    .and_then(|r| r.ok())
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|k| k.progres.as_ref().is_some_and(|p| p.satker_total > 0))
                    .collect();
                if kegiatan.is_empty() {
                    return ().into_any();
                }
                view! {
                    <section data-testid="progres-pakaian-dashboard" class="flex min-w-0 flex-col gap-3">
                        <h2 class="text-lg font-semibold text-slate-50">"Progres pakaian dinas"</h2>
                        <div class="grid grid-cols-1 gap-4 md:grid-cols-2 xl:grid-cols-4">
                            {kegiatan
                                .into_iter()
                                .map(|k| {
                                    let blok = k.progres.as_ref().map(progres_ringkas);
                                    let kartu = view! {
                                        <h3 class="truncate text-sm font-medium text-slate-100">
                                            {k.nama.clone()}
                                        </h3>
                                        <p class="text-xs text-slate-400">
                                            {format!("Tahun {}", k.tahun)}
                                        </p>
                                        {blok}
                                    };
                                    if pakaian_ok {
                                        let tautan = routes::url::pakaian_satker_list(&k.id);
                                        view! {
                                            <a
                                                data-testid="progres-pakaian-kegiatan"
                                                href=tautan
                                                class="kartu block p-4 transition-colors hover:border-garis-kuat"
                                            >
                                                {kartu}
                                            </a>
                                        }
                                        .into_any()
                                    } else {
                                        view! {
                                            <div
                                                data-testid="progres-pakaian-kegiatan"
                                                class="kartu block p-4"
                                            >
                                                {kartu}
                                            </div>
                                        }
                                        .into_any()
                                    }
                                })
                                .collect_view()}
                        </div>
                    </section>
                }
                    .into_any()
            }}

            // ── Analisis aset ────────────────────────────────────────────
            <Suspense fallback=move || view! { <PanelMemuat /> }>
                {move || {
                    stats_resource
                        .get()
                        .and_then(|r| r.ok())
                        .map(|d| {
                            let multi = is_multi_satker();
                            view! {
                                <Bagian title="Analisis aset">
                                    <div class="grid grid-cols-1 gap-4 lg:grid-cols-2">
                                        <KomposisiAset data=d.clone() />
                                        <NilaiPerJenis data=d.clone() />
                                        <TrenPerolehan data=d.clone() />
                                        <Show when=move || multi>
                                            <SatkerTeratas data=d.clone() />
                                        </Show>
                                    </div>
                                </Bagian>
                            }
                        })
                }}
            </Suspense>

            // ── Analisis kebutuhan & alur ────────────────────────────────
            <Suspense fallback=move || view! { <PanelMemuat /> }>
                {move || {
                    metrics_resource
                        .get()
                        .and_then(|r| r.ok())
                        .map(|m| {
                            let multi_k = is_multi_satker();
                            let m_satker = m.clone();
                            // `Show` children are an `Fn` closure that may run
                            // many times, so it needs its own value rather than
                            // borrowing one the rest of the view still uses.
                            view! {
                                <Bagian title="Kebutuhan dan alur persetujuan">
                                    <div class="grid grid-cols-1 gap-4 lg:grid-cols-2">
                                        <StatusKebutuhan m=m.clone() />
                                        <Hambatan m=m.clone() />
                                        <TrenKebutuhan m=m.clone() />
                                        <Show when=move || multi_k>
                                            <KebutuhanPerSatker m=m_satker.clone() />
                                        </Show>
                                    </div>
                                    <KesenjanganKebutuhan m=m.clone() />
                                </Bagian>
                            }
                        })
                }}
            </Suspense>

            // ── Perlengkapan & pengelolaan ───────────────────────────────
            //
            // The last three series in the payload, none of which had ever
            // reached a screen: uniform sizes (what procurement orders), and
            // the status split of the two pengelolaan modules.
            <Suspense fallback=move || view! { <PanelMemuat /> }>
                {move || {
                    metrics_resource
                        .get()
                        .and_then(|r| r.ok())
                        .map(|m| {
                            let pemakaian = m.pemakaian_metrics.total_by_status.clone();
                            let penghapusan = m.penghapusan_metrics.total_by_status.clone();
                            view! {
                                <Bagian title="Perlengkapan dan pengelolaan">
                                    <div class="grid grid-cols-1 gap-4 lg:grid-cols-3">
                                        <DistribusiUkuran m=m.clone() />
                                        <StatusModul
                                            title="Status izin pemakaian"
                                            subtitle="Seluruh berkas izin pemakaian BMN"
                                            statuses=pemakaian
                                        />
                                        <StatusModul
                                            title="Status usulan penghapusan"
                                            subtitle="Seluruh usulan SK penghapusan BMN"
                                            statuses=penghapusan
                                        />
                                    </div>
                                </Bagian>
                            }
                        })
                }}
            </Suspense>

            <Show when=move || show_modul.get()>
                <Bagian title="Modul utama">
                    <div class="grid grid-cols-1 gap-3 md:grid-cols-2 xl:grid-cols-3">
                        <QuickNav
                            href=routes::path::BANK_ASET_DAFTAR
                            icon="fas fa-boxes"
                            label="Bank aset"
                            description="Katalog aset BMN dari SIMAN"
                            feature=Feature::BankAsetDaftar
                        />
                        <QuickNav
                            href=routes::path::KEBUTUHAN_DAFTAR
                            icon="fas fa-clipboard-list"
                            label="Kebutuhan BMN"
                            description="Pengajuan RKBMN dan analisis kelayakan"
                            feature=Feature::KebutuhanDaftar
                        />
                        <QuickNav
                            href=routes::path::PAKAIAN_PENGAJUAN
                            icon="fas fa-tshirt"
                            label="Pakaian dinas"
                            description="Pengajuan dan rekap ukuran pakaian dinas"
                            feature=Feature::PakaianPengajuan
                        />
                        <QuickNav
                            href=routes::path::PENGELOLAAN_PEMAKAIAN
                            icon="fas fa-file-signature"
                            label="Pemakaian BMN"
                            description="Izin pemakaian dan pemantauannya"
                            feature=Feature::PengelolaanPemakaian
                        />
                        <QuickNav
                            href=routes::path::PENGELOLAAN_PENGHAPUSAN
                            icon="fas fa-trash-alt"
                            label="Penghapusan BMN"
                            description="Usulan SK penghapusan aset"
                            feature=Feature::PengelolaanPenghapusan
                        />
                    </div>
                </Bagian>
            </Show>

            <Show when=move || show_analitik.get()>
                <Bagian title="Analitik">
                    <div class="grid grid-cols-1 gap-3 md:grid-cols-2 xl:grid-cols-3">
                        <QuickNav
                            href=routes::path::ANALITIK_ROADMAP
                            icon="fas fa-road"
                            label="Analisis kebutuhan"
                            description="Analisis dan usulan kebutuhan sarana prasarana"
                            feature=Feature::AnalitikRoadmap
                        />
                    </div>
                </Bagian>
            </Show>

            <Show when=move || show_admin.get()>
                <Bagian title="Administrasi">
                    <div class="grid grid-cols-1 gap-3 md:grid-cols-2 xl:grid-cols-4">
                        // No "Manajemen Pengguna" tile: that page was removed
                        // (user administration lives in portal, against authenc).
                        <QuickNav
                            href=routes::path::ADMIN_ROLES
                            icon="fas fa-user-tag"
                            label="Otorisasi peran"
                            description="Konfigurasi hak akses peran"
                            feature=Feature::AdminOtorisasi
                        />
                        <QuickNav
                            href=routes::path::ADMIN_AUDIT
                            icon="fas fa-history"
                            label="Jejak audit"
                            description="Riwayat seluruh aktivitas pengguna"
                            feature=Feature::AdminAudit
                        />
                        <QuickNav
                            href=routes::path::ADMIN_MASTER
                            icon="fas fa-database"
                            label="Master data"
                            description="Pengelolaan data referensi"
                            feature=Feature::AdminMaster
                        />
                        <QuickNav
                            href=routes::path::ADMIN_WORKFLOW
                            icon="fas fa-project-diagram"
                            label="Konfigurasi alur kerja"
                            description="Alur dan tahapan persetujuan"
                            feature=Feature::AdminWorkflow
                        />
                    </div>
                </Bagian>
            </Show>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pakaian_summaries_link_only_with_the_pengajuan_grant() {
        let daftar = FeatureSet::from_keys([Feature::KebutuhanDaftar.key()]);
        let pakaian = FeatureSet::from_keys([Feature::PakaianPengajuan.key()]);
        assert!(!pakaian_links_enabled(&daftar));
        assert!(pakaian_links_enabled(&pakaian));
    }
}
