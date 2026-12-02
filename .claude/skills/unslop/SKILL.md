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

**Changes made for SIMPEL** (CC BY 4.0 asks them to be stated): the upstream skill assumes a free-standing screen and a free hand over its look; SIMPEL already has a design system and a house style. So here the direction is written down once (below) instead of invented per run, "stop and wait for approval" applies only to redesigns, the token tables point at SIMPEL's real tokens, copy rules are for Indonesian interface text, and a list of defects that have actually shipped in this app is added (`references/simpel.md`). The story-video, image-generation, glyph-effect and right-to-left parts of upstream are left out: none applies to this app. Upstream has them.

## Why this exists, and when it runs

Vibecoded UI fails in predictable ways: every surface glows, every label has an emoji, spacing is whatever was typed that day, the copy shouts, and native controls ignore the theme. SIMPEL is an internal government system used for hours at a time by clerks, validators and auditors; it should look like a tool that was designed, calm and exact, with richness only where the content earns it.

**It runs on EVERY frontend change** — a new page, a restyle, and also a "small" bug fix that changes what is drawn (a dropdown, a menu, a date field, a table column). The repo rule is in `AGENTS.md` and `antarmuka/AGENTS.md`. A change that touches no pixel (pure logic, API client, a test) does not need it.

It does not replace `leptos-expert` (how to write correct Leptos) — use both: `leptos-expert` for reactivity and structure, `unslop` for what the person ends up seeing.

## The direction (already decided — do not reinvent per run)

- **Product.** SIMPEL is the state-asset (BMN) management system of Kejaksaan RI: satker operators, regional and central validators and admins enter, check and approve asset, procurement and uniform data.
- **Character.** Calm, exact, official. Dense where people work, quiet everywhere else. (Never "clean", "modern", "sleek", "premium".)
- **World.** Ledgers, stamped forms, courthouse stationery: ink-navy and a restrained brass. The world shows in the accent and in the few moments, **not** in the surfaces.
- **Surfaces.** Perlengkapan is a dark navy app (`navy-950` ramp, `color-scheme: dark`, no theme switch). The portal is light with a navy header; its theme editor exists but only the light theme is complete. Do not add a theme toggle to a screen as a drive-by; a real light theme for Perlengkapan is its own piece of work.
- **Accent.** Kejaksaan gold (the `gold` ramp, brand `gold-400` = `#d4a843`), used for the primary action, the selection, the one number that matters. Semantic colors (success, warning, danger) carry meaning only.
- **Moments.** The few places allowed rich color: the status of a workflow step, a chart whose colors each mean a series, a map. Chrome stays quiet.
- **Signature.** The Kejaksaan logo mark and the brass accent line; the workflow status chip. Nothing else is decorative.

A change that wants something outside this (a new accent, a gradient, a glow) is a design decision for the user, not for the implementer: raise it, don't ship it.

## Modes

1. **Routine change (most work).** Touch the screen, read `references/signs.md` against the screens you changed, fix what the audit finds **in the code you touch** (plus anything on the same screen that is plainly broken), keep everything else. Do not restyle a page you only opened to fix a bug. No approval stop; list what you found and fixed in the report.
2. **New screen or component.** Compose from `lib/ui` and the existing page patterns first. Apply the nine passes below to the new code before showing it. No approval stop unless you are introducing a new pattern (a new layout, a new kind of chart, a new navigation idea) — then show it first.
3. **Redesign of an existing screen** (the user asked for it). Full audit, show the audit and what you propose, **wait for the answer**, then the nine passes in order.

If a screen is already good, say so and stop; never change a good screen just to make it different.

## Run it

1. **Look at the screen as people see it.** Build or run the app (the local stack and `trunk build` recipes are in `antarmuka/AGENTS.md` and the project notes), open the page in a real browser (Playwright), and take the **before** screenshot at 1280×720 and at phone width (390). A new screen or route has no before: take the neighbouring screen it should resemble instead, and use it as the baseline for the check. Judging from code alone is how white-on-white dropdowns and menus that opened in the wrong corner reached production.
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

- One neutral ramp (the `navy` ramp on Perlengkapan, the gray/navy pair on the portal). Surfaces, borders and text all come from it. Three text roles: primary, secondary, muted. Not ten near-identical tints.
- One accent, used rarely (primary action, selection, one key figure). Text on the accent reaches 4.5:1.
- No hue-to-hue gradients on surfaces, gradient text, colored glows or colored shadows, radial washes or blobs behind content, neon borders. Borders are hairlines (`border-white/10` on dark, `border-gray-200` on light).
- On dark, depth comes from surface steps and hairlines, not shadows. A floating menu may carry one soft neutral shadow.
- Semantic colors only carry meaning (green good, red error, amber needs attention) and are toned to sit in the palette.
- **Raw hex is for tokens, not components.** The header of `antarmuka/perlengkapan/styles/tailwind.css` states the rule: colors come from Tailwind tokens (`navy`, `gold`, …) or the CSS variables defined there, so SVG fills and generated previews share one palette; `infra/scripts/check-color-contrast.py` checks contrast. Use a token or a variable; do not add a new inline hex. (The legacy inline-style sidebar is an exception being worked down, not a pattern to copy.)
- **Native controls follow the theme.** A dark app declares `color-scheme: dark`; otherwise `<select>` lists, date pickers, scrollbars and checkboxes draw light and the page's near-white text lands on a white panel.

## 3. Icons

- Phosphor, through `lib_ui::components::icon::AppIcon` (and `icon_from_fa_class` for the legacy `fas fa-*` names in `navigation.rs`). One size and one stroke weight per context (16 or 18).
- No emoji as icons or label decoration — including in notification categories and status text. Use an icon or nothing. (`NotificationCategory::icon()` still returns emoji: replace it when you touch notifications.)
- Icons take the color of their text role; they never get their own colors. The icon box has one width in every row so labels align.
- Drop icons that add nothing. Categories that need color get a small status dot.

## 4. Copy (Indonesian interface text)

- Say what the thing is or does, in plain words. Titles name the context (the page, the period), not a greeting: no `Selamat datang kembali, Budi! 👋`.
- No exclamation marks. No hype words (revolusioner, canggih, mudah banget). No `AI-powered`.
- Short labels: `Cari`, not `Cari apa saja...`. Sentence case: `Ukuran pegawai`, not `UKURAN PEGAWAI` (acronyms keep their capitals: BMN, NIP, PDH).
- Headlines, labels, buttons, captions end without a period. Only multi-sentence paragraphs keep periods.
- A change says what it compares to: `+12% dari bulan lalu`.
- Errors say what happened and what to do, in the person's words, and **where** (which row, which column, which field). Never a raw status code or an enum (`SUBMIT_WILAYAH`), never an English library message.
- Dates are written **DD/MM/YYYY** (or `1 Desember 2026`), never MM/DD. Use `DateInput` for date fields. Numbers use Indonesian separators (`1.234.567`, comma for decimals) in one format across the screen. Currency `Rp 1.250.000`.
- Mock/sample data looks real (plausible names, NIP shapes, figures), never `[X]` or `123456`. Real names of people never go in committed fixtures.

## 5. Type

- The app font stack is the project's (Inter / Segoe UI / system-ui); do not add a family. A few sizes from a scale, two weights (400/500), 600 for rare emphasis. No 700–900 headings, no gradient text.
- Hierarchy from size and color, not weight.
- Sentence case everywhere. No `uppercase tracking-widest` labels (the existing small section captions are tolerated; do not add more).
- Small text (< 16px) never gets negative tracking.
- Numbers use `tabular-nums` in tables, totals and counters, one format per screen.
- No italic for emphasis.

## 6. Layout

- Keep sections and their order unless asked. Real app proportions: the shell fills the viewport, a 250–280 sidebar, fluid content (cap ~1440–1600), page as long as its content.
- **Every table or list of data rows has a search box and Excel / CSV / PDF export buttons directly above it** (rules, client vs server mode, and the inventory: `antarmuka/AGENTS.md` → "Tabel dan daftar: pencarian dan ekspor"). A paginated list searches and exports on the server; filtering one page in the browser hides matches on the other pages. Filtering hides rows (`class:hidden`), it never rebuilds them.
- Tables are the main surface for many screens: header row distinct, row hover and selection states readable apart, numeric columns right-aligned, long text truncated with a title, the action column narrow.
- Forms: one column of labelled fields, label above the field, required marked, error text under the field it belongs to, the primary action once.
- At 390px everything stacks in reading order; tables scroll inside their own container; nothing is cut off and the page never scrolls sideways.
- A menu, popover or tooltip opens **beside its trigger**, inside the viewport, and stays open until dismissed.

## 7. Details

- Nested radius: inner = outer − padding (never below 4). Controls 8–10, cards 12–16, panels 14–20. Not everything is a pill.
- Counts and meta are quiet text, not glowing pills. Keyboard shortcuts are keycaps.
- The **active** state is visible: the current sidebar entry is highlighted, and the group that holds it is open. Hover and focus states exist and stay inside the palette; every interactive element has a visible keyboard focus ring (`focus-ring`).
- Disabled looks disabled and says why when it is not obvious.
- Empty, loading and error states exist for every list and every fetch and say something true — not a blank panel, not a spinner forever, not a silent `logging::error!`.
- Charts: muted grid, muted labels, one highlight color; one main chart larger than the rest; the chart type fits the data (trend = line, comparison = bars, share = stacked bar or list).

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
- Do not introduce a new accent, a new font or a new icon set. Do not add a theme toggle or a light theme as a side effect of another change.
- Do not format `view!` bodies with leptosfmt (removed from the repo; it breaks markup silently). Format `view!` by hand; run only rustfmt. Details: `antarmuka/AGENTS.md`.

## Checklist (tick before saying "done")

- [ ] I looked at the real rendered screen (1280 and 390 wide) and **read** the screenshots: before and after for a changed screen; for a brand-new screen or route there is no "before", so the "after" is compared with the neighbouring screen it is modelled on (same page pattern, spacing, controls)
- [ ] Spacing on the 4px scale; equal things equal; columns aligned
- [ ] One neutral ramp, three text roles, one accent with 4.5:1 contrast; no hue gradients, glows, gradient text
- [ ] No emoji in the interface; one icon set (Phosphor via `AppIcon`)
- [ ] Native controls (select, date, checkbox, scrollbar) are legible in the app's theme
- [ ] Indonesian copy: no exclamation marks, no greeting titles, no raw enums/status codes, sentence case, no trailing period on short strings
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
