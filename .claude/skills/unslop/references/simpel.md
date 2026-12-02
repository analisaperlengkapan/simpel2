# Defects that have shipped in SIMPEL (and how to catch them)

Each of these passed `cargo check`, clippy and a green e2e run, and was found by a person looking at the screen. They are the reason the skill insists on rendering the page and reading the screenshots. Add to this list when a new one turns up; write the symptom first, then the cause, then the check.

## Native controls

- **A dropdown whose options are invisible.** The app is dark and the text is near-white, but the browser drew the `<select>` list with its own light palette, so every option was white on white. Cause: no `color-scheme: dark`. Fix (PR #1177): `html { color-scheme: dark }` plus an `option` background in `antarmuka/perlengkapan/styles/tailwind.css`. Check: open every `<select>`, date picker and scrollbar in the dark app and read the options.
- **A date field that reads `MM/DD/YYYY`.** `<input type="date">` takes its format from the browser's locale, which a page cannot change; an English browser showed `03/12/2026` for the 3rd of December. Fix (PR #1177): `lib_ui::components::DateInput` (DD/MM/YYYY mask, calendar button, value still ISO `YYYY-MM-DD`); use it for every date field, never `<input type="date">`. Both the component and the stylesheet rule land with #1177, so this skill must merge after it. Check: type `31/12/2026`, `31/02/2026`, `3/1/26` and read what the field and the saved record say. A filter that sends a date to the API still converts it to an RFC 3339 instant (see `antarmuka/AGENTS.md`).

## Menus, popovers, panels

- **A menu that opens in the wrong corner (profile menu top-left, notification bell showing nothing).** Cause 1: `AnyNodeRef::from(NodeRef)` copies the element once and never follows it, so `floating-ui` never positioned a panel that `<Show>` creates later. Use `AnyNodeRef::new()` and give the same ref to the element (`lib/ui/src/components/floating/popover.rs`). Cause 2: the "click outside" listener on `document` was installed by the same click that opened the panel, which then counted as outside and closed it in the same tick. Check: assert the panel's bounding box is **below and aligned with its trigger and inside the viewport**, wait at least a second to prove it stays open, test Esc and an outside click, and test at 480px height so a long list does not push the footer link off screen.
- **A notification that goes nowhere.** The producer stores `action_url` relative to its own module (`/pakaian-dinas/pengajuan/…`); as a plain `href` it left the app for the host root and showed a blank 404. Always resolve through `lib_ui::utils::resolve_action_url`. The request that marks it read must survive the page navigation (`keepalive`).

## Navigation

- **A sidebar that collapses every group on each page, with no sign of where you are.** The group holding the current page must be open (also after a reload or a link from another app), and the current entry must be highlighted, using the longest matching href so `/kebutuhan-bmn/laporan` does not also light `Daftar`. Check: load a deep link directly and look.

## State and data on screen

- **A report that is empty for most of a campaign's life.** It counted only the final approval stage, so mid-campaign it came back small or empty and looked identical to a complete one. A figure must say **what it covers** (how many of how many, and which stage), and a list must not hide work that exists.
- **Silent failure.** A handler that only does `logging::error!` leaves the screen unchanged when the server refuses with a reason. Show the reason, in Indonesian, where the person is looking.
- **A stale answer overwriting a fresh one.** An `Effect` + `spawn_local` loader with no ordering lets a slow earlier response replace a newer one (filters, size forms). Use `LatestOnly` (`antarmuka/AGENTS.md`).
- **Raw values on screen.** Enum names (`SUBMIT_WILAYAH`), UUIDs, UTC timestamps shown as if local, a hard-coded year, a person's name in a column that is meant to show a size. Format at the edge: `format_iso_local`/`format_iso_wib`, label maps, the year from the clock.
- **A status that makes its row grow.** The per-row save status ("Menyimpan…", "Tersimpan") sat on a line of its own that only existed while it had text, so every save pushed all the rows below it down 16px, just as the operator moved to click the next cell. Reserve the status line (or put it where it takes no height) and measure: row height and the next row's `y` before and after the status appears must be equal.
- **A fixed-height status line that its own error spills out of.** Reserving the line with `h-4` stopped the shift, but a long server reason ("Gagal terhubung ke server. Periksa koneksi internet Anda.") wrapped past it and was drawn over the control below, unreadable. Reserve with a minimum height (`min-h-[1rem]`), never a fixed one, and screenshot the failure state, not only the happy one.
- **A table whose input columns are pushed off a phone screen.** At 390px the name and job-title columns took the whole width and the size selects were scrolled out of view. Hide the secondary column below `md` (fold its text under the name), keep the name column sticky while the table scrolls sideways, and cap its width. Check at 390 with the table scrolled to the right, not only at its left edge.
- **A long list nobody can search.** A satker roster of 200–300 people had no way to find one person except scrolling and reading names. Every table or list of data rows gets a search box and Excel / CSV / PDF export above it (`antarmuka/AGENTS.md`). Two traps when adding it: filtering the one page a paginated list has loaded silently hides matches on the other pages (search and export of paginated data run on the server), and rebuilding rows on every keystroke throws away unsaved edits (hide rows, never recreate them).
- **A control that needs one click per row.** A table whose every row needs an "Isi" button and a dialog makes a 200-row task 200 round trips. Edit in place, save on change, show the saved state per row, and offer an import for bulk work, with a validation report that names the row and the column.

## Markup and tests

- **A comparison (`>`, `<`, `>=`, `<=`) in a `view!` attribute position ends the tag and breaks formatters.** Extract it into a `Memo` above the `view!` and pass the memo (`let on_last_page = Memo::new(move |_| page.get() >= total_pages.get());` then `disabled=on_last_page`). That is the rule in `antarmuka/AGENTS.md` ("Aturan yang tetap berlaku", 1); do not use the `{ }`-wrapping workaround.
- **leptosfmt is gone.** Do not run it; it silently rewrites markup. Hand-format `view!`, run rustfmt only.
- **`getByText` passes while reading the wrong element** (substring, case-insensitive). Assert on role and exact name, and on the data, not only on a title.
- **A spec that is not listed in a Playwright project's `testMatch` never runs.** Register new specs.

## Recipe: look at it

1. Build locally (`trunk build`, strip the wasm with `wasm-opt --strip-debug` if the dev build is too large to serve) or use the staging release candidate; log in with a seeded per-role user (`tests/fixtures/e2e/*.sql`).
2. Playwright: set `auth_token`/`refresh_token` in localStorage, open the page, wait for network idle plus a second, take the screenshot at 1280×720 and 390×844; for a floating element also measure its bounding box.
3. Open the images. Read them as a person would: contrast, alignment, clipped text, raw values, empty panels.
4. Keep the pair (before, after) with the same page, viewport and data for the report. A brand-new screen has no "before": keep the "after" and the neighbouring screen it is modelled on, at the same viewport.

---

Part of the SIMPEL adaptation of unslop (original by Damir Sokolovsky, [@heydamir](https://x.com/heydamir), CC BY 4.0). Keep this credit in copies and adaptations.
