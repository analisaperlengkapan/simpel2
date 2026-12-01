//! A date field that reads and shows **DD/MM/YYYY**, whatever the browser's locale is.
//!
//! `<input type="date">` draws its text from the browser's own locale, and a page cannot change
//! that: a browser set to English shows `MM/DD/YYYY`, so `03/12/2026` is the 12th of March to the
//! person typing and the 3rd of December to everyone reading the form back. For a government
//! form whose dates are deadlines, that is not a cosmetic difference. This component is a text
//! field with a DD/MM/YYYY mask, plus a calendar button that opens the browser's own picker for
//! people who would rather click.
//!
//! The value handed in and out is always the ISO form `YYYY-MM-DD` (what the API stores), or the
//! empty string when the field is empty, incomplete or not a real date — so a caller swaps its
//! `<input type="date">` for this without touching what it sends.

use leptos::prelude::*;
use phosphor_leptos::CALENDAR_BLANK;

use crate::components::icon::AppIcon;

/// What the person has typed, cut down to the characters a DD/MM/YYYY field accepts and with the
/// two slashes put in: digits only, at most eight, `31122026` → `31/12/2026`. A slash typed by the
/// person is dropped and re-derived, so `3/` and `03/` end up the same and deleting works.
pub fn mask_dmy(raw: &str) -> String {
    let digits: Vec<char> = raw.chars().filter(char::is_ascii_digit).take(8).collect();
    let mut out = String::with_capacity(10);
    for (i, c) in digits.iter().enumerate() {
        if i == 2 || i == 4 {
            out.push('/');
        }
        out.push(*c);
    }
    out
}

/// Largest number of digits of each part: day, month, year.
const LEBAR_BAGIAN: [usize; 3] = [2, 2, 4];

/// Index (in characters) just after the `n`-th digit of `masked`; `0` for `n == 0`.
fn posisi_setelah_digit(masked: &str, n: usize) -> usize {
    if n == 0 {
        return 0;
    }
    let mut dilihat = 0;
    for (i, c) in masked.chars().enumerate() {
        if c.is_ascii_digit() {
            dilihat += 1;
            if dilihat == n {
                return i + 1;
            }
        }
    }
    masked.chars().count()
}

/// The text after an edit, and where the caret goes, given the field's raw text and the caret
/// position (in characters) the browser reports after the edit.
///
/// [`mask_dmy`] alone regroups ALL digits into 2/2/4, which is right for typing forwards or
/// pasting `01122026` but wrong for editing the middle of a date: select `15` in `15/08/2026`,
/// type `2`, and the digits regroup to `20/82/026` while the caret jumps to the end. So:
///
/// * text that still has its slashes in place, each part within its width, keeps its parts as
///   they are (`2/08/2026` stays `2/08/2026`, so the next digit completes the DAY);
/// * anything else (a deleted slash, a pasted run of digits, one part overflowing) is regrouped
///   from the digits, as before;
/// * the caret stays after the same digit it was after, and steps over a slash when the part
///   before it is complete, so typing on carries into the next part.
pub fn mask_dmy_dengan_kursor(raw: &str, caret: usize) -> (String, usize) {
    let sebelum = raw.chars().take(caret).filter(char::is_ascii_digit).count();

    let bagian: Vec<String> = raw
        .split('/')
        .map(|b| b.chars().filter(char::is_ascii_digit).collect())
        .collect();
    let utuh = raw.contains('/')
        && bagian.len() <= 3
        && bagian
            .iter()
            .zip(LEBAR_BAGIAN)
            .all(|(b, l)| b.chars().count() <= l);
    let masked = if utuh {
        bagian.join("/")
    } else {
        mask_dmy(raw)
    };

    let mut pos = posisi_setelah_digit(&masked, sebelum);
    // Just before a slash, with the part before it complete: carry on in the next part.
    let karakter: Vec<char> = masked.chars().collect();
    if karakter.get(pos) == Some(&'/') {
        let mulai = karakter[..pos]
            .iter()
            .rposition(|c| *c == '/')
            .map_or(0, |i| i + 1);
        let indeks_bagian = karakter[..pos].iter().filter(|c| **c == '/').count();
        if pos - mulai >= LEBAR_BAGIAN[indeks_bagian.min(2)] {
            pos += 1;
        }
    }
    (masked, pos)
}

/// `31/12/2026` → `Some("2026-12-31")`. `None` unless the text is complete AND names a real day:
/// `31/02/2026` and `00/01/2026` are refused, `29/02/2028` (leap year) is accepted. Years before
/// 1900 are refused as typos (`12/05/0026`) — no date in this system predates them.
pub fn parse_dmy(text: &str) -> Option<String> {
    let t = text.trim();
    let mut parts = t.split('/');
    let (d, m, y) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() || d.len() != 2 || m.len() != 2 || y.len() != 4 {
        return None;
    }
    let (d, m, y): (u32, u32, i32) = (d.parse().ok()?, m.parse().ok()?, y.parse().ok()?);
    if y < 1900 {
        return None;
    }
    let date = chrono::NaiveDate::from_ymd_opt(y, m, d)?;
    Some(date.format("%Y-%m-%d").to_string())
}

/// `2026-12-31` → `31/12/2026`; anything that is not an ISO date → the empty string. Tolerates a
/// trailing time (`2026-12-31T00:00:00Z`), which some endpoints return for a plain date.
pub fn iso_to_dmy(iso: &str) -> String {
    let day = iso.trim().get(..10).unwrap_or("");
    match chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d") {
        Ok(d) => d.format("%d/%m/%Y").to_string(),
        Err(_) => String::new(),
    }
}

/// Opens the browser's own date picker on `el`. `showPicker` is called by name: it is newer than
/// the `web-sys` bindings this workspace pins, and a browser without it (or one that refuses
/// because the page has no user gesture) simply leaves the typed field as the way in.
#[cfg(target_arch = "wasm32")]
fn open_native_picker(el: &web_sys::HtmlInputElement) {
    use wasm_bindgen::{JsCast, JsValue};
    if let Ok(f) = js_sys::Reflect::get(el, &JsValue::from_str("showPicker"))
        && let Some(f) = f.dyn_ref::<js_sys::Function>()
    {
        let _ = f.call0(el);
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn open_native_picker(_el: &web_sys::HtmlInputElement) {}

/// A DD/MM/YYYY date field. See the module docs.
///
/// * `value` — the ISO date (`YYYY-MM-DD`) or `""`.
/// * `on_change` — called with the ISO date when the text is a complete, real date, and with `""`
///   otherwise (emptied, half typed, or `31/02/2026`). A `required` field therefore stays
///   invalid until the date is right, and the browser's own "fill out this field" balloon says so.
#[component]
pub fn DateInput(
    #[prop(into)] value: Signal<String>,
    #[prop(into)] on_change: Callback<String>,
    #[prop(optional, into)] id: Option<String>,
    /// Classes of the visible text field.
    #[prop(optional, into)]
    class: Option<String>,
    #[prop(optional, into)] aria_label: Option<String>,
    #[prop(optional, into)] data_testid: Option<String>,
    #[prop(default = false)] required: bool,
    #[prop(default = false)] disabled: bool,
) -> impl IntoView {
    let text = RwSignal::new(iso_to_dmy(&value.get_untracked()));
    let touched = RwSignal::new(false);
    // How many reports this field made to `on_change` that the effect below has not yet seen come
    // back through `value`. An empty `value` means two different things — "the text is not a date
    // yet" (this field's own report of a half-typed draft) and "clear this" (the page's Reset) —
    // and only this count tells them apart.
    let laporan = StoredValue::new(0usize);
    let field = NodeRef::<leptos::html::Input>::new();
    let picker = NodeRef::<leptos::html::Input>::new();

    // The value changed from outside (an edit form filling in, a Reset): show it. Our own report
    // coming back is not an outside change and leaves the text alone — typing `12/0` reports ""
    // and must not wipe the draft. An empty value from OUTSIDE is a clear, and clears a half-typed
    // draft too (and with it the invalid state that would otherwise block the form's submit).
    Effect::new(move |_| {
        let iso = value.get();
        if laporan.get_value() > 0 {
            laporan.set_value(0);
            return;
        }
        let shown = text.get_untracked();
        if iso.is_empty() {
            if !shown.is_empty() {
                text.set(String::new());
            }
            touched.set(false);
        } else if parse_dmy(&shown).as_deref() != Some(iso.as_str()) {
            text.set(iso_to_dmy(&iso));
        }
    });

    let invalid = move || {
        let t = text.get();
        !t.is_empty() && parse_dmy(&t).is_none()
    };

    // The browser's constraint validation is what stops a form from being submitted, so a date
    // that is typed but wrong has to be reported to it; `required` on its own only sees "empty".
    Effect::new(move |_| {
        let bad = invalid();
        if let Some(el) = field.get() {
            el.set_custom_validity(if bad {
                "Tanggal harus lengkap dan benar, berformat HH/BB/TTTT, misalnya 31/12/2026."
            } else {
                ""
            });
        }
    });

    let on_input = move |ev: leptos::ev::Event| {
        let raw = event_target_value(&ev);
        let kursor = field
            .get()
            .and_then(|el| el.selection_start().ok().flatten())
            .map_or(raw.chars().count(), |p| p as usize);
        let (masked, pos) = mask_dmy_dengan_kursor(&raw, kursor);
        // Write the masked text back to the field itself — when the mask leaves the text as it
        // was (a letter typed into a full field) the signal does not change and would not — and
        // put the caret back: assigning `value` moves it to the end, which is what made an edit in
        // the middle of a date land its next digit on the year.
        if let Some(el) = field.get() {
            if el.value() != masked {
                el.set_value(&masked);
            }
            let _ = el.set_selection_range(pos as u32, pos as u32);
        }
        text.set(masked.clone());
        laporan.update_value(|n| *n += 1);
        on_change.run(parse_dmy(&masked).unwrap_or_default());
    };

    let on_pick = move |ev: leptos::ev::Event| {
        let iso = event_target_value(&ev);
        text.set(iso_to_dmy(&iso));
        laporan.update_value(|n| *n += 1);
        on_change.run(if iso_to_dmy(&iso).is_empty() {
            String::new()
        } else {
            iso
        });
    };

    let field_class = format!(
        "focus-ring w-full rounded-lg border bg-white/[0.04] py-2 pl-3 pr-10 text-slate-100 \
         placeholder:text-slate-500 disabled:opacity-50 {}",
        class.unwrap_or_default()
    );
    let label = aria_label.clone();

    view! {
        <div class="relative">
            <input
                node_ref=field
                id=id
                type="text"
                inputmode="numeric"
                autocomplete="off"
                maxlength="10"
                placeholder="HH/BB/TTTT"
                aria-label=label
                aria-invalid=move || invalid().to_string()
                data-testid=data_testid
                required=required
                disabled=disabled
                class=move || {
                    format!(
                        "{field_class} {}",
                        if invalid() { "border-red-500/60" } else { "border-white/10" },
                    )
                }
                prop:value=move || text.get()
                on:input=on_input
                on:blur=move |_| touched.set(true)
            />
            // Reachable by keyboard: a person who tabs through the form can open the calendar.
            <button
                type="button"
                aria-label=aria_label
                    .map(|l| format!("Pilih {l} dari kalender"))
                    .unwrap_or_else(|| "Pilih tanggal dari kalender".to_string())
                disabled=disabled
                class="absolute inset-y-0 right-0 flex w-9 items-center justify-center rounded-r-lg text-slate-400 hover:text-gold-400 disabled:opacity-50"
                on:click=move |_| {
                    if let Some(el) = picker.get() {
                        // Hand the picker the date already typed, so it opens on it.
                        el.set_value(&parse_dmy(&text.get_untracked()).unwrap_or_default());
                        open_native_picker(&el);
                    }
                }
            >
                <AppIcon icon=CALENDAR_BLANK size=16 />
            </button>
            // The browser's own picker, kept out of sight and out of the tab order. It only
            // exists to be asked to open; what it picks is copied into the text field above.
            <input
                node_ref=picker
                type="date"
                tabindex="-1"
                aria-hidden="true"
                class="pointer-events-none absolute right-0 bottom-0 h-0 w-0 opacity-0"
                on:change=on_pick
            />
            <Show when=move || touched.get() && invalid()>
                <p class="mt-1 text-xs text-red-300" role="alert">
                    "Isi tanggal lengkap berformat HH/BB/TTTT, misalnya 31/12/2026."
                </p>
            </Show>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mask_keeps_digits_and_puts_the_slashes_in() {
        assert_eq!(mask_dmy("31122026"), "31/12/2026");
        assert_eq!(mask_dmy("3112"), "31/12");
        assert_eq!(mask_dmy("311"), "31/1");
        assert_eq!(mask_dmy("31"), "31");
        assert_eq!(mask_dmy(""), "");
    }

    #[test]
    fn replacing_a_selected_day_keeps_the_month_and_year_where_they_are() {
        // Select `15` in `15/08/2026` and type `2`: the browser reports `2/08/2026`, caret 1.
        let (t, k) = mask_dmy_dengan_kursor("2/08/2026", 1);
        assert_eq!(
            t, "2/08/2026",
            "the parts stay as typed, not regrouped to 20/82/026"
        );
        assert_eq!(k, 1, "the caret stays inside the day");
        // The next digit completes the DAY, and the caret then carries over the slash.
        let (t, k) = mask_dmy_dengan_kursor("20/08/2026", 2);
        assert_eq!(t, "20/08/2026");
        assert_eq!(k, 3, "after the slash, ready for the month");
    }

    #[test]
    fn replacing_a_selected_month_or_year_works_the_same_way() {
        let (t, k) = mask_dmy_dengan_kursor("15/1/2026", 4);
        assert_eq!((t.as_str(), k), ("15/1/2026", 4));
        let (t, k) = mask_dmy_dengan_kursor("15/10/2026", 5);
        assert_eq!((t.as_str(), k), ("15/10/2026", 6));
        let (t, k) = mask_dmy_dengan_kursor("15/08/2", 7);
        assert_eq!((t.as_str(), k), ("15/08/2", 7));
    }

    #[test]
    fn typing_forwards_and_pasting_still_regroup_from_the_digits() {
        assert_eq!(mask_dmy_dengan_kursor("011", 3), ("01/1".to_string(), 4));
        assert_eq!(
            mask_dmy_dengan_kursor("01122026", 8),
            ("01/12/2026".to_string(), 10),
            "a pasted run of digits"
        );
        assert_eq!(mask_dmy_dengan_kursor("", 0), (String::new(), 0));
        assert_eq!(mask_dmy_dengan_kursor("3", 1), ("3".to_string(), 1));
    }

    #[test]
    fn deleting_a_slash_regroups_instead_of_losing_digits() {
        // `01/12/2026` with the first slash deleted arrives as `0112/2026`.
        let (t, _) = mask_dmy_dengan_kursor("0112/2026", 2);
        assert_eq!(t, "01/12/2026");
    }

    #[test]
    fn a_letter_typed_into_the_middle_is_dropped_and_the_caret_stays_put() {
        let (t, k) = mask_dmy_dengan_kursor("15/a08/2026", 4);
        assert_eq!(t, "15/08/2026");
        assert_eq!(
            k, 3,
            "after the digits before the caret (2), over the slash"
        );
    }

    #[test]
    fn the_mask_drops_what_is_not_a_digit_and_what_does_not_fit() {
        assert_eq!(mask_dmy("31/12/2026"), "31/12/2026");
        assert_eq!(mask_dmy("3a1b/1-2.2026xyz"), "31/12/2026");
        assert_eq!(mask_dmy("311220269999"), "31/12/2026");
        // Deleting back across a slash: "31/" is what the field shows after one backspace from
        // "31/1", and the mask must not put the slash back in front of nothing.
        assert_eq!(mask_dmy("31/"), "31");
    }

    #[test]
    fn a_complete_real_date_becomes_iso() {
        assert_eq!(parse_dmy("31/12/2026").as_deref(), Some("2026-12-31"));
        assert_eq!(parse_dmy("01/02/2027").as_deref(), Some("2027-02-01"));
        assert_eq!(parse_dmy(" 15/08/2026 ").as_deref(), Some("2026-08-15"));
    }

    #[test]
    fn the_day_and_the_month_are_not_swapped() {
        // The whole point: 03/12/2026 is the 3rd of December, never the 12th of March.
        assert_eq!(parse_dmy("03/12/2026").as_deref(), Some("2026-12-03"));
        assert_eq!(parse_dmy("12/03/2026").as_deref(), Some("2026-03-12"));
    }

    #[test]
    fn leap_days_are_real_only_in_leap_years() {
        assert_eq!(parse_dmy("29/02/2028").as_deref(), Some("2028-02-29"));
        assert_eq!(parse_dmy("29/02/2026"), None);
        assert_eq!(parse_dmy("29/02/2100"), None);
    }

    #[test]
    fn anything_that_is_not_a_complete_real_date_is_refused() {
        for bad in [
            "",
            "31/12",
            "31/12/26",
            "31/12/20266",
            "31/02/2026",
            "00/01/2026",
            "32/01/2026",
            "15/13/2026",
            "15/00/2026",
            "1/1/2026",
            "2026-12-31",
            "31-12-2026",
            "ab/cd/efgh",
            "31/12/2026/1",
            "31/12/0026",
            "31/12/1899",
        ] {
            assert_eq!(parse_dmy(bad), None, "{bad:?} must be refused");
        }
    }

    #[test]
    fn iso_is_shown_as_day_month_year() {
        assert_eq!(iso_to_dmy("2026-12-31"), "31/12/2026");
        assert_eq!(iso_to_dmy("2027-01-05"), "05/01/2027");
        assert_eq!(iso_to_dmy("2026-12-31T00:00:00Z"), "31/12/2026");
        assert_eq!(iso_to_dmy(""), "");
        assert_eq!(iso_to_dmy("31/12/2026"), "");
        assert_eq!(iso_to_dmy("2026-13-40"), "");
    }

    #[test]
    fn what_is_shown_round_trips_to_what_was_stored() {
        for iso in ["2026-01-01", "2026-12-31", "2028-02-29", "1999-07-04"] {
            assert_eq!(parse_dmy(&iso_to_dmy(iso)).as_deref(), Some(iso));
        }
    }
}
