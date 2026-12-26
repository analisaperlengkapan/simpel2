//! Chart primitives: plain SVG, no chart dependency, no theme assumptions.
//!
//! # Why hand-rolled SVG rather than a chart crate
//!
//! These render three shapes — a bar, a line and a label. A charting
//! library buys axis autoscaling, interaction and layout engines that a
//! dashboard summary does not use, at the cost of a WASM payload every user
//! downloads. `leptos-chartistry` stays available (see [`super::chartistry`])
//! for the day a page genuinely needs interactive plotting.
//!
//! # Colour
//!
//! A single series is one colour, `--grafik-utama` (lib/ui/styles/tema.css), which follows the theme:
//! length and the printed number carry the comparison, so a different hue per bar would only say
//! "these are different things", which the labels already do. Status colours are kept for status
//! (see [`BatangKomposisi`]).
//!
//! # Accessibility
//!
//! Colour is never the only carrier of meaning: every series is also named and
//! its value written out in the legend or beside the bar. Each chart exposes
//! `role="img"` with an `aria-label` summarising the whole series, so a screen
//! reader gets the numbers rather than "graphic".

use leptos::prelude::*;

/// One labelled measurement.
#[derive(Clone, Debug, PartialEq)]
pub struct Slice {
    pub label: String,
    pub value: f64,
}

impl Slice {
    pub fn new(label: impl Into<String>, value: f64) -> Self {
        Self {
            label: label.into(),
            value,
        }
    }
}

/// One part of a whole in a [`BatangKomposisi`]. The colour is any CSS colour and must MEAN
/// something (a status); the label and number beside it carry the same information in words.
#[derive(Clone, Debug, PartialEq)]
pub struct PotonganBatang {
    pub label: String,
    pub value: f64,
    pub color: &'static str,
}

/// Share of `value` in `total`, as text. One decimal with an Indonesian comma; a part that exists but
/// rounds to nothing says so instead of reading as zero.
pub fn format_persen(value: f64, total: f64) -> String {
    if total <= 0.0 {
        return "0%".to_string();
    }
    let p = value / total * 100.0;
    if value > 0.0 && p < 0.05 {
        return "<0,1%".to_string();
    }
    let teks = format!("{p:.1}").replace('.', ",");
    format!("{}%", teks.strip_suffix(",0").unwrap_or(&teks))
}

/// Group thousands with a dot, the Indonesian convention.
pub fn format_id(n: f64) -> String {
    let neg = n < 0.0;
    let mut s = String::new();
    for (i, ch) in (n.abs().round() as i64)
        .to_string()
        .chars()
        .rev()
        .enumerate()
    {
        if i > 0 && i % 3 == 0 {
            s.push('.');
        }
        s.push(ch);
    }
    let mut out: String = s.chars().rev().collect();
    if neg {
        out.insert(0, '-');
    }
    out
}

/// Rupiah, abbreviated to the largest sensible unit.
///
/// A dashboard tile cannot show `81.937.885.460.397` legibly, and rounding to
/// "Rp 81,9 T" is what a reader actually needs from a summary. The exact figure
/// stays available on the detail pages.
pub fn format_rupiah_short(v: f64) -> String {
    let a = v.abs();
    let (div, unit) = if a >= 1e12 {
        (1e12, "T")
    } else if a >= 1e9 {
        (1e9, "M")
    } else if a >= 1e6 {
        (1e6, "Jt")
    } else {
        (1.0, "")
    };
    if unit.is_empty() {
        format!("Rp {}", format_id(v))
    } else {
        format!("Rp {:.1} {}", v / div, unit).replace('.', ",")
    }
}

/// The parts of one whole as a single bar, with a 2px gap between them. The legend belongs to the
/// caller, which knows what each part asks of the reader.
#[component]
pub fn BatangKomposisi(#[prop(into)] bagian: Vec<PotonganBatang>) -> impl IntoView {
    let total: f64 = bagian.iter().map(|b| b.value.max(0.0)).sum();
    let aria = if total > 0.0 {
        bagian
            .iter()
            .map(|b| {
                format!(
                    "{}: {} ({})",
                    b.label,
                    format_id(b.value),
                    format_persen(b.value, total)
                )
            })
            .collect::<Vec<_>>()
            .join(", ")
    } else {
        "Tidak ada data".to_string()
    };
    view! {
        <div
            role="img"
            aria-label=aria
            class="flex h-3 w-full gap-0.5 overflow-hidden rounded-md bg-grafik-jalur"
        >
            {bagian
                .into_iter()
                .filter(|b| b.value > 0.0)
                .map(|b| {
                    let teks = format!(
                        "{}: {} ({})",
                        b.label,
                        format_id(b.value),
                        format_persen(b.value, total),
                    );
                    view! {
                        // `min-width` keeps a tiny part visible instead of rounding it away.
                        <div
                            title=teks
                            class="h-full"
                            style=format!(
                                "flex:{} 1 0;min-width:3px;background-color:{}",
                                b.value,
                                b.color,
                            )
                        ></div>
                    }
                })
                .collect_view()}
        </div>
    }
}

/// Horizontal bars, each labelled and captioned with its own value.
///
/// Horizontal rather than vertical on purpose: the categories here are BMN
/// taxonomy names ("Peralatan Mesin Khusus TIK"), which are unreadable rotated
/// under a vertical axis.
#[component]
pub fn HBarChart(
    #[prop(into)] slices: Vec<Slice>,
    /// Format each value for display. Defaults to grouped digits.
    #[prop(optional)]
    fmt: Option<Callback<f64, String>>,
    /// The whole these bars are parts of. When given, each value is followed by its share.
    #[prop(optional)]
    total: Option<f64>,
    #[prop(optional, into)] class: Option<String>,
) -> impl IntoView {
    let class = class.unwrap_or_default();
    let max = slices.iter().map(|s| s.value).fold(0.0_f64, f64::max);
    let render = move |v: f64| match &fmt {
        Some(f) => f.run(v),
        None => format_id(v),
    };

    let aria = slices
        .iter()
        .map(|s| format!("{}: {}", s.label, render(s.value)))
        .collect::<Vec<_>>()
        .join(", ");

    if slices.is_empty() {
        return view! { <p class="py-6 text-center text-sm text-slate-500">"Belum ada data"</p> }
            .into_any();
    }

    view! {
        <div class=format!("flex flex-col gap-3 {class}") role="img" aria-label=aria>
            {slices
                .into_iter()
                .map(|s| {
                    let pct = if max > 0.0 { (s.value / max * 100.0).max(0.5) } else { 0.0 };
                    let shown = render(s.value);
                    let bagian = total.map(|t| format_persen(s.value, t));
                    let judul = s.label.clone();
                    view! {
                        <div>
                            <div class="flex items-baseline justify-between gap-3 text-sm">
                                <span class="min-w-0 truncate text-slate-300" title=judul>
                                    {s.label}
                                </span>
                                <span class="shrink-0 tabular-nums">
                                    <span class="font-medium text-slate-50">{shown}</span>
                                    {bagian
                                        .map(|b| {
                                            view! {
                                                <span class="ml-2 inline-block w-11 text-right text-xs text-slate-500">
                                                    {b}
                                                </span>
                                            }
                                        })}
                                </span>
                            </div>
                            <div class="mt-1.5 h-1.5 w-full rounded-sm bg-grafik-jalur">
                                <div
                                    class="h-full rounded-sm bg-grafik"
                                    style=format!("width:{pct:.1}%")
                                ></div>
                            </div>
                        </div>
                    }
                })
                .collect_view()}
        </div>
    }
    .into_any()
}

/// The smallest round number that is not below `max`, for the top grid line of an axis. Its half is a
/// whole number too: the middle grid line is labelled, and these series count things.
fn batas_atas(max: f64) -> f64 {
    let max = max.max(1.0);
    let pangkat = 10f64.powf(max.log10().floor());
    [1.0, 1.5, 2.0, 2.5, 3.0, 4.0, 5.0, 6.0, 8.0, 10.0]
        .into_iter()
        .map(|k| k * pangkat)
        .find(|batas| *batas >= max && (batas / 2.0).fract() == 0.0)
        .unwrap_or(10.0 * pangkat)
}

/// A single ordered series over time: one line, a light area under it, three grid lines, and the exact
/// value of a point on hover.
#[component]
pub fn TrendLine(
    /// `(label, value)` in display order, oldest first.
    #[prop(into)]
    points: Vec<(String, f64)>,
    /// Height of the plot in pixels, without its axis.
    #[prop(default = 160)]
    height: u32,
    #[prop(optional, into)] class: Option<String>,
    /// The LAST point is a period that has not finished (the current year): its segment is drawn
    /// dashed and the caption says so. A partial year drawn like a complete one reads as a
    /// collapse, because it is compared against years that are whole.
    #[prop(optional)]
    partial_last: bool,
) -> impl IntoView {
    let class = class.unwrap_or_default();
    if points.len() < 2 {
        return view! {
            <p class="py-6 text-center text-sm text-slate-500">
                "Belum cukup data untuk menampilkan tren"
            </p>
        }
        .into_any();
    }

    let atas = batas_atas(points.iter().map(|p| p.1).fold(0.0_f64, f64::max));
    let n = points.len();
    let step = 100.0 / (n - 1) as f64;
    // Percentages of the plot box, for the SVG (stretched to the box) and for the HTML laid over it
    // (dots and labels, which must NOT be stretched).
    let xy: Vec<(f64, f64)> = points
        .iter()
        .enumerate()
        .map(|(i, (_, v))| (i as f64 * step, 100.0 - (v / atas) * 100.0))
        .collect();

    let fmt = |pts: &[(f64, f64)]| -> String {
        pts.iter()
            .map(|(x, y)| format!("{x:.2},{y:.2}"))
            .collect::<Vec<_>>()
            .join(" ")
    };
    let area = format!("{} 100,100 0,100", fmt(&xy));
    // With three points or more the last one can be set apart; with two there is no solid line left.
    let apart = partial_last && n >= 3;
    let solid_n = if apart { n - 1 } else { n };
    let line = fmt(&xy[..solid_n]);
    let dashed = apart.then(|| fmt(&xy[solid_n - 1..]));
    let peak = points
        .iter()
        .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
        .map(|(l, v)| (l.clone(), *v))
        .unwrap_or_default();
    let last_label = points.last().map(|(l, _)| l.clone()).unwrap_or_default();
    let last = points
        .last()
        .map(|(_, v)| format_id(*v))
        .unwrap_or_default();

    let aria = points
        .iter()
        .map(|(l, v)| format!("{l}: {}", format_id(*v)))
        .collect::<Vec<_>>()
        .join(", ");
    // Thin the axis so the labels stay readable. Twenty-eight acquisition years
    // rendered every label and produced "2007200820092010..." — a solid bar of
    // digits that says less than no axis at all. First and last are always kept
    // so the range is still legible; one that would touch the last is dropped.
    let keep_every = ((n as f64) / 6.0).ceil().max(1.0) as usize;
    let labels: Vec<(f64, String)> = points
        .iter()
        .enumerate()
        .filter(|(i, _)| *i == n - 1 || (i % keep_every == 0 && n - 1 - i >= keep_every))
        .map(|(i, (l, _))| (i as f64 * step, l.clone()))
        .collect();
    let titik: Vec<(usize, f64, f64, String, String)> = points
        .iter()
        .zip(&xy)
        .enumerate()
        .map(|(i, ((l, v), (x, y)))| (i, *x, *y, l.clone(), format_id(*v)))
        .collect();

    view! {
        <div class=class>
            <div class="flex gap-2">
                <div
                    class="flex shrink-0 flex-col justify-between text-right text-xs tabular-nums leading-none text-slate-500"
                    style=format!("height:{height}px")
                    aria-hidden="true"
                >
                    <span class="-translate-y-1/2">{format_id(atas)}</span>
                    <span>{format_id(atas / 2.0)}</span>
                    <span class="translate-y-1/2">"0"</span>
                </div>
                <div class="min-w-0 flex-1 px-1.5">
                    <div class="relative" style=format!("height:{height}px")>
                        <div
                            class="absolute inset-0 flex flex-col justify-between"
                            aria-hidden="true"
                        >
                            <div class="border-t border-garis"></div>
                            <div class="border-t border-garis"></div>
                            <div class="border-t border-garis-kuat"></div>
                        </div>
                        <svg
                            viewBox="0 0 100 100"
                            preserveAspectRatio="none"
                            class="absolute inset-0 h-full w-full overflow-visible text-grafik"
                            role="img"
                            aria-label=aria
                        >
                            <polygon points=area fill="currentColor" opacity="0.08" />
                            <polyline
                                points=line
                                fill="none"
                                stroke="currentColor"
                                stroke-width="2"
                                vector-effect="non-scaling-stroke"
                                stroke-linejoin="round"
                                stroke-linecap="round"
                            />
                            {dashed
                                .map(|d| {
                                    view! {
                                        <polyline
                                            points=d
                                            fill="none"
                                            stroke="currentColor"
                                            stroke-width="2"
                                            stroke-dasharray="4 4"
                                            vector-effect="non-scaling-stroke"
                                        />
                                    }
                                })}
                        </svg>
                        // One column per point: a target as wide as the gap between points, so the
                        // value of a year is one pointer move away. Pure CSS, no signal per point.
                        {titik
                            .into_iter()
                            .map(|(i, x, y, label, nilai)| {
                                let akhir = i == n - 1;
                                let titik_class = match (akhir, apart) {
                                    (true, true) => "border-2 border-grafik bg-surface-panel",
                                    (true, false) => "bg-grafik",
                                    _ => "bg-grafik opacity-0 group-hover:opacity-100",
                                };
                                let geser = if x < 15.0 {
                                    "left-1/2 -translate-x-2"
                                } else if x > 85.0 {
                                    "right-1/2 translate-x-2"
                                } else {
                                    "left-1/2 -translate-x-1/2"
                                };
                                view! {
                                    <div
                                        class="group absolute inset-y-0 -translate-x-1/2"
                                        style=format!("left:{x:.2}%;width:{:.2}%", step.min(20.0))
                                        aria-hidden="true"
                                    >
                                        <div class="absolute inset-y-0 left-1/2 hidden w-px bg-garis-kuat group-hover:block"></div>
                                        <div
                                            class=format!(
                                                "absolute left-1/2 h-2 w-2 -translate-x-1/2 -translate-y-1/2 rounded-full {titik_class}",
                                            )
                                            style=format!("top:{y:.2}%")
                                        ></div>
                                        <div class=format!(
                                            "pointer-events-none absolute bottom-full z-10 mb-1 hidden whitespace-nowrap rounded-md border border-garis bg-surface-raised px-2 py-1 text-xs shadow-panel group-hover:block {geser}",
                                        )>
                                            <span class="text-slate-400">{label}</span>
                                            <span class="ml-2 font-medium tabular-nums text-slate-50">
                                                {nilai}
                                            </span>
                                        </div>
                                    </div>
                                }
                            })
                            .collect_view()}
                    </div>
                    <div
                        class="relative mt-2 h-4 text-xs tabular-nums text-slate-500"
                        aria-hidden="true"
                    >
                        {labels
                            .into_iter()
                            .map(|(x, l)| {
                                view! {
                                    <span
                                        class="absolute -translate-x-1/2"
                                        style=format!("left:{x:.2}%")
                                    >
                                        {l}
                                    </span>
                                }
                            })
                            .collect_view()}
                    </div>
                </div>
            </div>
            <p class="mt-3 text-xs tabular-nums text-slate-500">
                {format!("Tertinggi {} ({})", format_id(peak.1), peak.0)}
                {apart
                    .then(|| {
                        format!(" · {last_label} masih berjalan ({last}), belum setahun penuh")
                    })}
            </p>
            <p class="sr-only">{format!("Nilai terakhir: {last}")}</p>
        </div>
    }
    .into_any()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_axis_ends_on_a_round_number_at_or_above_the_peak() {
        for (max, atas) in [
            (0.0, 2.0),
            (1.0, 2.0),
            (3.0, 4.0),
            (7.0, 8.0),
            (12.0, 20.0),
            (163.0, 200.0),
            (241.0, 250.0),
            (9_400.0, 10_000.0),
            (45_210.0, 50_000.0),
        ] {
            assert_eq!(batas_atas(max), atas, "puncak {max}");
        }
    }

    #[test]
    fn a_share_is_written_the_indonesian_way_and_never_rounds_a_real_part_to_zero() {
        assert_eq!(format_persen(1_897.0, 2_315.0), "81,9%");
        assert_eq!(format_persen(1.0, 2.0), "50%");
        assert_eq!(format_persen(3.0, 624_533.0), "<0,1%");
        assert_eq!(format_persen(0.0, 624_533.0), "0%");
        assert_eq!(format_persen(5.0, 0.0), "0%");
    }
}
