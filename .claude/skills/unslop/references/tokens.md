# Tokens (SIMPEL edition)

The project already has a design system, so these are **the app's real tokens first** and upstream's scales second. When the two disagree, the project wins. Where a value below says "starting point", it is the default for a NEW surface that has no neighbour to copy; a new screen should look like the screen next to it.

## The app's own tokens

One source for Portal, Perlengkapan and `lib/ui`. Do not add colors in an app; use these.

- `lib/ui/styles/tema.css` — the values, one block per theme (`[data-theme="light"]`, the default, and `[data-theme="dark"]`). A new token goes into both.
- `lib/ui/tailwind-preset.js` — the Tailwind names. Each app's `tailwind.config.js` only loads it and lists its `content`.
- `lib/ui/styles/komponen.css` — the component classes below. `cetak-dan-gerak.css` — print rules and the few animations.

| Role | Light | Dark | How to write it |
| --- | --- | --- | --- |
| Page background | `#f4f6f9` | `#0c1626` | `bg-surface` |
| Panel / card | `#ffffff` | `#111f34` | `kartu`, or `bg-surface-panel` |
| Raised (menu, dialog) | `#ffffff` | `#17273f` | `menu-melayang`, `dialog`, or `bg-surface-raised` |
| Sunken (table head, code) | `#ebeff4` | `#08111d` | `bg-surface-sunken`, `kotak` |
| Hairline | navy 12% | pale blue 16% | `border-garis`, `divide-garis` |
| Edge of a control | navy 24% | pale blue 30% | `border-garis-kuat` |
| Hover / overlay | navy at low alpha | white at low alpha | `bg-tinta/5` (never `bg-white/5`) |
| Headings, key figures | `#101c30` | `#f4f7fb` | `text-slate-50` |
| Body | `#374761` | `#bcc8d8` | `text-slate-300` |
| Captions, meta | `#4a5a73`, `#56667e` | `#9aa9be`, `#8596ad` | `text-slate-400`, `text-slate-500` (both ≥ 4.5:1 on every surface; `slate-600` and up are lines, not text) |
| Primary action | navy `#1e3a5f`, white text | brass `#d4a843`, navy text | `tombol-utama` |
| Brass marker | `#a87f26` | `#d4a843` | `border-kuningan`, `bg-kuningan` (a line), `bg-kuningan-tipis` (behind the selected option) |
| Link | `#28568f` | `#9cc0ee` | `tautan`, `text-tautan` |
| Status text / fill | shades 200–400 / 500 | same | `text-danger-300`, `bg-success-500` (a dot, a bar), `lencana-*`, `pesan-*` |
| Chart, single series | `#3d6a9f` | `#7ea6d9` | `text-grafik`, `bg-grafik`, `grafik-redup`, `grafik-jalur` (track) |

Paper that is really white (label print preview, QR ground) is `bg-kertas`/`bg-white` in the one file the guard allows.

## Component classes

Written once in `komponen.css`; Tailwind utilities win over them, so layout (`w-full`, `mt-4`, `text-right`) goes in the markup.

| Thing | Class | Notes |
| --- | --- | --- |
| Button | `tombol` + `tombol-utama` / `tombol-garis` / `tombol-hantu` / `tombol-bahaya` | plus `tombol-kecil`, `tombol-ikon` (square, needs `aria-label`). One `tombol-utama` per screen or dialog |
| Field | `label-isian`, `isian` (`isian-rapat` inside tables), `petunjuk-isian`, `galat-isian` | for `<input>`, `<select>`, `<textarea>`; an invalid field gets `aria-invalid="true"` |
| Card | `kartu` | `kotak` for a quieter box inside a card; never a card inside a card |
| One record's fields | `<dl class="rincian">` + `InfoField` | small label above the value, in columns; not one box per field. `lebar=true` for a paragraph |
| Row action in a table | `tombol tombol-garis tombol-kecil` with a word, or `tombol tombol-hantu tombol-ikon` with `title` + `aria-label` | the primary button is for the page, never repeated per row |
| Table | `tabel` on `<table>` | cells only add alignment and width; wrap in `overflow-x-auto` |
| Status label | `lencana`, `lencana-baik` / `-awas` / `-bahaya` / `-info` | plain `lencana` for a neutral state |
| Message | `pesan`, `pesan-baik` / `-awas` / `-bahaya` / `-info` | in the page, where the person is looking; `role="alert"` for errors |
| Tabs, filters | `tab` + `tab-aktif`, `saringan` + `saringan-aktif` | or `aria-selected` / `aria-pressed`, which style themselves |
| Dialog | `tirai`, `dialog` | |
| Menu, popover, toast | `menu-melayang`, `menu-baris` | |
| Link in text | `tautan` | |

Page patterns: Perlengkapan `PageLayout` (heading, one line; the page's primary button goes in `actions`, not on its own row below), `SectionCard`, `StatCard`, `EmptyState`, `LoadingState`, `ErrorState`; Portal `MainLayout`, `KepalaHalaman`, `Rincian` (one record's fields), `Halaman` (pagination), `AuthLayout` (public pages); both `lib_ui::components::data_table`, `DateInput`, `AppIcon`.

## Spacing scale

4, 8, 12, 16, 20, 24, 32, 40, 48, 64 (Tailwind `1 2 3 4 5 6 8 10 12 16`).

- Inside a control: 4 to 12
- Between related items, like rows in a list: 2 to 8
- Between groups, like a label and its list or two cards: 12 to 24
- Between sections: 32 to 64
- Row heights: 32 compact, 36 default, 40 to 44 touch

## App layout

- Perlengkapan sidebar 250 wide, content fluid with page padding 24 (`p-6`), top bar 56 tall.
- Navigation rows 32 to 36, gap 2 to 4, section labels about 24 above and 8 below.
- Stat cards in a row share one height; 3 or 4 compact cards per row on desktop, numbers only (label, figure, change with what it compares to).
- The main chart spans at least two thirds of the content width, 280 to 360 tall; a second data block next to it is a list or table, narrower, not another chart.

## Buttons

- 36 tall, `tombol-kecil` 30; fields share the height of the button beside them.
- Destructive is confirmed in a dialog, never a one-click delete. In a table row the action is `tombol-hantu` or `tombol-garis`; twenty filled buttons in a column are twenty primaries.

## Type scale (Tailwind)

| Use | Size | Weight |
| --- | --- | --- |
| Small labels, meta, counts | `text-xs` 12 | 400 |
| Secondary text, captions, table cells | `text-sm` 14 | 400 |
| Body, nav items, inputs | `text-sm`/`text-base` 14–16 | 400–500 |
| Card figures | `text-2xl` 24, `tabular-nums` | 600 |
| Page title | `text-2xl` | 600 |
| Section title | `text-base` | 600 |

Tracking is 0 below 16px. 12px is the floor for anything to be read; `text-2xs` (11) is for a counter inside an icon only.

## Radius

| Element | Radius |
| --- | --- |
| Keycap, tag, small button | `rounded` / `rounded-md` (4–6) |
| Row, input, button | `rounded-lg` (8) |
| Card, popover, menu, dialog | `rounded-xl` (12) |

Nested radius: inner = outer − padding, never below 4.

## Icons

Phosphor via `AppIcon`, 16 or 18, color of the text role, 8 to 10 gap to the label.

## Depth

- Both themes: surface steps plus a hairline. The three shadows are tokens (`shadow-card`, `shadow-panel`, `shadow-overlay`) and only the last two are visible at a glance: for what floats.

## Motion

One easing curve for everything: the preset's default (`ease-out`, 140ms), so `transition-colors` alone is enough.

| Use | Duration |
| --- | --- |
| Hover, press, toggles | 120 to 180ms |
| Menus, popovers, tooltips | 160 to 220ms |
| Entrances, sheets, layout changes | 300 to 500ms |

Rise distance on enter 4 to 8px, no scaling. Transition color, background, border, opacity and transform only; honour `prefers-reduced-motion`.

---

Scales and motion table adapted from unslop by Damir Sokolovsky ([@heydamir](https://x.com/heydamir)), CC BY 4.0; the palette mapping is SIMPEL's. Keep this credit in copies and adaptations.
