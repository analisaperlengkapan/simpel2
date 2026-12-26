---
name: unslop
description: Craft check for EVERY SIMPEL frontend change (antarmuka/portal, antarmuka/perlengkapan, lib/ui, styles) — new screens, bug fixes that touch the UI, restyles. Audits the touched screens for "AI slop" (gradients, glows, emoji icons, shouty or hype copy, uneven spacing, uppercase tracked labels, pulsing motion, mismatched native controls) and fixes it pass by pass inside the project's own design system, then verifies in a real browser with before/after screenshots. Use whenever a change alters what a person sees or operates in the browser, before writing it and again before calling it done. Adapted from unslop by Damir Sokolovsky (CC BY 4.0).
license: CC-BY-4.0
metadata:
  author: Damir Sokolovsky (original); adapted for SIMPEL
  source: https://github.com/heydamir/unslop
  x: https://x.com/heydamir
---

# Unslop (SIMPEL edition)

unslop was created by Damir Sokolovsky ([@heydamir](https://x.com/heydamir)), who started the Unslopping series on X, and is licensed under CC BY 4.0: <https://github.com/heydamir/unslop>. **Keep this credit in any copy or adaptation.**

**Changes made for SIMPEL** (CC BY 4.0 asks them to be stated): the upstream skill assumes a free-standing screen and a free hand over its look; SIMPEL has one design system and one house style for both apps. So here the direction is written down once (below) instead of invented per run, "stop and wait for approval" applies only to redesigns, the token tables point at SIMPEL's real tokens, copy rules are for Indonesian interface text, and a list of defects that have actually shipped in this app is added (`references/simpel.md`). The story-video, image-generation, glyph-effect and right-to-left parts of upstream are left out: none applies to this app. Upstream has them.

## Why this exists, and when it runs

Vibecoded UI fails in predictable ways: every surface glows, every label has an emoji, spacing is whatever was typed that day, the copy shouts, and native controls ignore the theme. SIMPEL is an internal government system used for hours at a time by clerks, validators and auditors; it should look like a tool that was designed, calm and exact, with richness only where the content earns it.

**It runs on EVERY frontend change** — a new page, a restyle, and also a "small" bug fix that changes what is drawn (a dropdown, a menu, a date field, a table column). The repo rule is in `AGENTS.md` and `antarmuka/AGENTS.md`. A change that touches no pixel (pure logic, API client, a test) does not need it.

It does not replace `leptos-expert` (how to write correct Leptos) — use both: `leptos-expert` for reactivity and structure, `unslop` for what the person ends up seeing.

## The direction (already decided — do not reinvent per run)

- **Product.** SIMPEL is the state-asset (BMN) management system of Kejaksaan RI: satker operators, regional and central validators and admins enter, check and approve asset, procurement and uniform data.
- **Character.** Calm, exact, official. Dense where people work, quiet everywhere else. (Never "clean", "modern", "sleek", "premium".)
- **World.** Ledgers, stamped forms, courthouse stationery: navy ink on paper, one brass marker. The world shows in the ink, the hairlines and the marker, **not** in decoration on the surfaces.
- **One system, two themes.** Portal and Perlengkapan share the same tokens and component classes (`lib/ui/styles/`, `lib/ui/tailwind-preset.js`). Both have a light theme (the default: ink on paper) and a dark one (navy surfaces, off-white text), one choice stored for both apps. Public pages (login, MFA, logged out) are always light. Every screen is checked in both themes.
- **Surfaces.** Page, panel, raised, sunken: a step of tone and a hairline (`border-garis`). No gradients, no glass, no shadow on cards beyond the token; only what floats (menu, dialog, toast) has a real shadow.
- **Primary action.** One `tombol-utama` per screen or dialog: navy with white text in the light theme, brass with navy text in the dark one (`--aksi`). Everything else is `tombol-garis` or `tombol-hantu`; `tombol-bahaya` only for an action that destroys or rejects, never for a neutral one because its icon is red (a PDF download is not dangerous).
- **Brass (`kuningan`).** A marker, never a text color or a panel (the dark theme's primary button is its only fill): the 2px line at the top of the header, the bar beside the active menu entry, the edge of an unread or selected row, the border of the selected option (`border-kuningan bg-kuningan-tipis`).
- **Semantic colors** (`success`, `warning`, `danger`, `info`) carry meaning only: a status, a deviation, an error.
- **Type.** IBM Plex Sans, self-hosted (`lib/ui/assets/fonts`), its tabular figures in tables and totals. Weights 400, 500, 600.
- **Moments.** The few places allowed richness: the map, the workflow progress, one main chart per screen. Chrome stays quiet.
- **Signature.** The SIMPEL mark and the brass line; the workflow status label. Nothing else is decorative.

A change that wants something outside this (a new accent, a gradient, a glow, a second font) is a design decision for the user, not for the implementer: raise it, don't ship it. When the user does decide, change this section, the tokens and `references/tokens.md` in the same change, so the next run starts from the new decision and not from the old one.

## Modes

1. **Routine change (most work).** Touch the screen, read `references/signs.md` against the screens you changed, fix what the audit finds **in the code you touch** (plus anything on the same screen that is plainly broken), keep everything else. Do not restyle a page you only opened to fix a bug. No approval stop; list what you found and fixed in the report.
2. **New screen or component.** Compose from the shared component classes (`tombol`, `isian`, `kartu`, `tabel`, `lencana`, `pesan`: `references/tokens.md`), `lib/ui` and the existing page patterns (`PageLayout`/`SectionCard` in Perlengkapan, `MainLayout`/`KepalaHalaman` in Portal) first. Apply the nine passes below to the new code before showing it. No approval stop unless you are introducing a new pattern (a new layout, a new kind of chart, a new navigation idea) — then show it first.
3. **Redesign of an existing screen** (the user asked for it). Full audit, show the audit and what you propose, **wait for the answer**, then the nine passes in order. If the user has handed the direction over ("you decide", "make it the best you can"), that is the answer: say in two lines what you will do and go on. A redesign that spans screens starts from the shared layer (tokens, component classes, `lib/ui`), then the shells, then page by page; restyling page by page first is how one app ended up with four different primary buttons.

If a screen is already good, say so and stop; never change a good screen just to make it different.

## Run it

1. **Look at the screen as people see it.** Build or run the app (the local stack and `trunk build` recipes are in `antarmuka/AGENTS.md` and the project notes), open the page in a real browser (Playwright), and take the **before** screenshot at 1280×720 in both themes and at phone width (390). A new screen or route has no before: take the neighbouring screen it should resemble instead, and use it as the baseline for the check. Judging from code alone is how white-on-white dropdowns and menus that opened in the wrong corner reached production.
2. **Audit** with `references/signs.md` and `references/simpel.md`. One line per sign, with where it lives.
3. **Fix** — in the order of the nine passes, finishing one pass across the screen before the next. Spacing first (everything reads differently once the rhythm is right); copy before type and layout (a headline's length decides its size); motion last.
4. **Check** the checklist at the end, then take the **after** screenshots (same page, same viewport, same data) and **look at them**. A screenshot that was taken but not read proves nothing. Keyboard: Tab through the change, Esc closes what opened.
5. **Report** to the user: the screenshots (project rule for every FE change) — before and after for a changed screen, the after plus its neighbouring baseline for a new one — what the audit found, what changed per pass, what was left alone and why.

## 1. Spacing

- Everything sits on a 4px grid (Tailwind steps: `1`=4, `2`=8, `3`=12, `4`=16, `5`=20, `6`=24, `8`=32). Arbitrary values (`mt-[13px]`) are replaced by a step.
- Same thing, same size: rows in a list share one height and gap; cards in a row share one padding.
- Space shows grouping: inside a group smaller than between groups.
- Things line up: icons in one column, labels starting on one line, numbers right-aligned in one column.
- Padding follows density: compact panels/sidebars ~16, cards 20–24, page edges 24–32. Table rows 36 (compact 32); touch targets ≥ 40.
- The sidebar is the densest part of the app: rows 32–36 tall, 2–4 between rows, a section label closer to its own items than to the section above. Measure it after the pass.

## 2. Color

- One neutral ramp, `slate`, which follows the theme (in the light theme it is reversed: `slate-50` is ink, `slate-900` a pale grey). Text roles: headings and key figures `slate-50`, body `slate-300`, captions `slate-400`/`slate-500`. Not ten near-identical tints. The families Tailwind ships (`gray`, `blue`, `red`, …) are not used at all: they neither follow the theme nor get checked (`check-dark-theme-palette.py` rejects them).
- One primary action, one marker color (see the direction). Text on the action color reaches 4.5:1 in both themes.
- No hue-to-hue gradients on surfaces, gradient text, colored glows or colored shadows, radial washes or blobs behind content, neon borders. Borders are hairlines (`border-garis`, `divide-garis`; `border-garis-kuat` for the edge of a control).
- Depth comes from surface steps and hairlines, not shadows. What floats (menu, dialog, toast) carries the one token shadow (`menu-melayang`, `dialog`).
- Semantic colors only carry meaning (green good, red error, amber needs attention) and are toned to sit in the palette. The 200–400 shades are text, 500 is a fill (dot, bar, segment), 600 and up do not follow the theme.
- Selected is not the same as primary: a chosen tab, filter or option is `border-kuningan bg-kuningan-tipis` (or `tab-aktif`, `saringan-aktif`), never a filled button. A row of filters where one looks like the page's main action is a sign.
- **Raw hex is for tokens, not components.** Colors come from `lib/ui/styles/tema.css` through the Tailwind names, so SVG fills and generated previews share one palette; a new token goes into **both** theme blocks and `infra/scripts/check-color-contrast.py` checks it. No inline `style=` for anything a class can say.
- **Native controls follow the theme.** Each theme block declares its `color-scheme`; without it `<select>` lists, date pickers, scrollbars and checkboxes draw in the other theme and the page's text lands on the wrong ground.

## 3. Icons

- Phosphor, through `lib_ui::components::icon::AppIcon` (and `icon_from_fa_class` for the legacy `fas fa-*` names in `navigation.rs`). One size and one stroke weight per context (16 or 18).
- No emoji as icons or label decoration — including in notification categories and status text. Use an icon or nothing.
- An icon never breaks away from its label: both sit in one `inline-flex` (every `tombol` class does this). A page title carries no icon; the sidebar already marks the page.
- Icons take the color of their text role; they never get their own colors. The icon box has one width in every row so labels align.
- Drop icons that add nothing. Categories that need color get a small status dot.

## 4. Copy (Indonesian interface text)

- Say what the thing is or does, in plain words. Titles name the context (the page, the period), not a greeting: no `Selamat datang kembali, Budi! 👋`.
- No exclamation marks. No hype words (revolusioner, canggih, mudah banget). No `AI-powered`.
- Short labels: `Cari`, not `Cari apa saja...`. **Sentence case** everywhere, buttons and headings included: `Ukuran pegawai`, not `Ukuran Pegawai` or `UKURAN PEGAWAI`. Capitals stay on acronyms (BMN, NIP, PDH), names of institutions and offices (Kejaksaan Tinggi, Biro Perlengkapan) and names of menus being pointed at (`menu Admin`). The ellipsis is one character: `Memuat…`.
- One word per thing, the same on every screen: `kata sandi` (not password), `nama pengguna` (not username), `Dasbor`, `peran` (not role), `alur kerja` (not workflow), `jejak audit`, `kode cadangan`, `verifikasi dua langkah (MFA)`, `masuk`/`keluar` (not login/logout), `unduh`/`unggah`, `satker` or `satuan kerja` (not unit). A label is what the reader calls it, not what the code calls it. Labels that the server defines (workflow statuses, spreadsheet headers) are changed on the server or not at all: the interface must not show a second name for the same status.
- Headlines, labels, buttons, captions end without a period. Only multi-sentence paragraphs keep periods.
- A change says what it compares to: `+12% dari bulan lalu`.
- Errors say what happened and what to do, in the person's words, and **where** (which row, which column, which field). Never a raw status code or an enum (`SUBMIT_WILAYAH`), never an English library message.
- Dates are written **DD/MM/YYYY** (or `1 Desember 2026`), never MM/DD. Use `DateInput` for date fields. Numbers use Indonesian separators (`1.234.567`, comma for decimals) in one format across the screen. Currency `Rp 1.250.000`.
- Mock/sample data looks real (plausible names, NIP shapes, figures), never `[X]` or `123456`. Real names of people never go in committed fixtures.

## 5. Type

- IBM Plex Sans through `font-sans`; do not add a family. No monospace for NIP, codes or dates: `tabular-nums` aligns them. A few sizes from the scale, two weights (400/500), 600 for headings and key figures. No 700–900, no gradient text.
- Hierarchy from size and color, not weight.
- Sentence case everywhere. No `uppercase tracking-widest` labels.
- Small text (< 16px) never gets negative tracking.
- Numbers use `tabular-nums` in tables, totals and counters, one format per screen.
- No italic for emphasis.

## 6. Layout

- Keep sections and their order unless asked. Real app proportions: the shell fills the viewport, a 250–280 sidebar, fluid content (cap ~1440–1600), page as long as its content.
- **Every table or list of data rows has a search box and Excel / CSV / PDF export buttons directly above it** (rules, client vs server mode, and the inventory: `antarmuka/AGENTS.md` → "Tabel dan daftar: pencarian dan ekspor"). A paginated list searches and exports on the server; filtering one page in the browser hides matches on the other pages. Filtering hides rows (`class:hidden`), it never rebuilds them.
- Tables are the main surface for many screens: header row distinct, row hover and selection states readable apart, numeric columns right-aligned, long text truncated with a title, the action column narrow.
- Forms: one column of labelled fields, label above the field, required marked, error text under the field it belongs to, the primary action once. The class says it: `label-isian`, `isian`, `petunjuk-isian` (why, format), `galat-isian`.
- One page heading, on the left, with at most one line saying what the page is for; its actions sit on the right of the same row. Page content is not a stack of banners: no hero panel repeating the title.
- At 390px everything stacks in reading order; tables scroll inside their own container; nothing is cut off and the page never scrolls sideways.
- A menu, popover or tooltip opens **beside its trigger**, inside the viewport, and stays open until dismissed.

## 7. Details

- Nested radius: inner = outer − padding (never below 4). Controls 8, cards, menus and dialogs 12. Not everything is a pill.
- Counts and meta are quiet text, not glowing pills. A status label (`lencana`) appears where a status is the point; if every row carries one that says the same, drop it. Keyboard shortcuts are keycaps.
- The **active** state is visible: the current sidebar entry is highlighted, and the group that holds it is open. Hover and focus states exist and stay inside the palette; every interactive element shows the one focus outline (`--fokus`, set globally in `komponen.css`); do not remove it with `outline-none`.
- Disabled looks disabled and says why when it is not obvious.
- Empty, loading and error states exist for every list and every fetch and say something true — not a blank panel, not a spinner forever, not a silent `logging::error!`. A failed load says it failed; it never shows the empty state ("Tidak ada data" after a 500 is a false statement).
- A dialog covers a `tirai` and uses `dialog`: title, body, actions right-aligned with the primary one last; Esc and the backdrop close it unless work would be lost.
- Charts: muted grid, muted labels, one hue (`grafik`) for a single series and status colors only for statuses; one main chart larger than the rest; the chart type fits the data (trend = line, comparison = bars, share = stacked bar or list). Counts that do not relate to each other are a row of numbers, not a rainbow of tiles.

## 8. Visuals

SIMPEL is a tool, not a landing page. Decorative filler (blobs, orbs, glowing grids, stock robots) is never added. Dashboards get their richness from the data drawn well. Login and error screens may carry the Kejaksaan mark and nothing more.

## 9. Motion

- No looping motion on things that are not live (`animate-pulse`, `animate-ping`, shimmer, breathing glows, floating). A spinner while loading is fine.
- No `transition-all`, no bouncy springs, no `hover:scale` on cards. Transition `colors`, `opacity`, `transform` by name; never width/height/top/left/margins.
- One easing curve, short durations: 120–180ms feedback, 160–220ms menus/popovers, 300–500ms entrances. Respect `prefers-reduced-motion`.

## Do not

- Do not rename the product or change what it does; keep features, content and the order of sections unless asked.
- Do not replace removed decoration with new decoration (no swapping one trend for another: glass, grain, neon, bento).
- Do not invent features, claims, data or numbers. A figure on screen comes from the API or is labelled as sample data.
- Do not introduce a new accent, a new font or a new icon set.
- Do not write a new look for something that has a class. A button, field, card, table, badge, message, menu or dialog built again from utilities is a sign, even when it looks right today.
- Do not leave a control that changes nothing (a settings page whose value no screen reads, a tab that is always empty). Make it work or remove it, and say so in the report.
- Do not format `view!` bodies with leptosfmt (removed from the repo; it breaks markup silently). Format `view!` by hand; run only rustfmt. Details: `antarmuka/AGENTS.md`.

## Checklist (tick before saying "done")

- [ ] I looked at the real rendered screen (1280 in light and dark, and 390 wide) and **read** the screenshots: before and after for a changed screen; for a brand-new screen or route there is no "before", so the "after" is compared with the neighbouring screen it is modelled on (same page pattern, spacing, controls)
- [ ] Spacing on the 4px scale; equal things equal; columns aligned
- [ ] One neutral ramp, three text roles, one `tombol-utama`, brass only as a marker; no hue gradients, glows, gradient text
- [ ] Shared classes used (`tombol`, `isian`, `kartu`, `tabel`, `lencana`, `pesan`, `dialog`); no raw Tailwind family, no hex, no inline style a class could replace
- [ ] No emoji in the interface; one icon set (Phosphor via `AppIcon`)
- [ ] Native controls (select, date, checkbox, scrollbar) are legible in both themes
- [ ] Indonesian copy: no exclamation marks, no greeting titles, no raw enums/status codes, sentence case, no trailing period on short strings, the shared vocabulary (kata sandi, peran, alur kerja, Dasbor)
- [ ] Dates DD/MM/YYYY, numbers in one Indonesian format with tabular figures
- [ ] Menus/popovers open beside their trigger, inside the viewport, close on Esc and outside click
- [ ] The active sidebar entry is marked and its group is open
- [ ] Every table or list has its search box and Excel / CSV / PDF export above it (client filter only when ALL rows are loaded; paginated data searches and exports on the server; export follows the same filter as the screen)
- [ ] Empty, loading and error states are present and truthful; an error says where and what to do
- [ ] Keyboard path works (Tab order, visible focus, Enter/Esc)
- [ ] Phone width: nothing clipped, no sideways page scroll
- [ ] No looping motion, no `transition-all`
- [ ] Template check: if the product name were swapped for another product's, would the copy still fit? Make the copy use this product's own nouns (satker, BMN, pengajuan, validator)
- [ ] Before/after screenshots (after + the neighbouring baseline, for a new screen) are in the report to the user

---

References: [signs.md](references/signs.md) (audit list) · [tokens.md](references/tokens.md) (scales and SIMPEL tokens) · [simpel.md](references/simpel.md) (defects that have shipped here).

Part of unslop by Damir Sokolovsky ([@heydamir](https://x.com/heydamir)), CC BY 4.0, adapted for SIMPEL. Keep this credit in copies and adaptations.
