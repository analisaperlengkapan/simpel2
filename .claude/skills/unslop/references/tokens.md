# Tokens (SIMPEL edition)

The project already has a design system, so these are **the app's real tokens first** and upstream's scales second. When the two disagree, the project wins. Where a value below says "starting point", it is the default for a NEW surface that has no neighbour to copy; a new screen should look like the screen next to it.

## The app's own tokens

Source: `antarmuka/*/tailwind.config.js` (palette), `antarmuka/perlengkapan/styles/tailwind.css` (CSS variables). Do not add colors; use these.

| Role | Perlengkapan (dark) | How to write it |
| --- | --- | --- |
| Page background | `--surface-base #0f172a` | `bg-app-gradient` (shell), `var(--surface-base)` |
| Raised surface / card | `--surface-raised #111c36` | `bg-white/[0.03]`–`bg-white/[0.06]` on the base, `bg-surface-panel` |
| Sunken / sidebar | `--surface-sunken #0a1020`, `--surface-panel #0c1425` | `bg-surface-panel` |
| Hairline | `--surface-border rgba(148,163,184,.14)` | `border-white/10` |
| Primary text | `--text-primary #f8fafc` | `text-slate-100` |
| Secondary text | `--text-secondary #cbd5e1` | `text-slate-300` |
| Muted text and icons | `--text-muted #94a3b8` | `text-slate-400` (meta only) |
| Dim text | `--text-dim #7b8ba1` (≥ 4.5:1 on every surface) | `text-slate-500` is **below** 4.5:1 on raised surfaces: use it for decoration only, never for information |
| Accent | `--brand-gold #d4a843`, ramp `gold-50…950` | `text-gold-400`, `border-gold-400/…`, `ring-gold-400` |
| Success / warning / danger / info | `--state-success #10b981`, `--state-warning #f59e0b`, `--state-danger #f05252`, `--state-info #3b82f6` | `text-success-300`, `bg-warning-500/10`, `border-danger-500/20` |

The portal is light: page `bg-gray-50`, cards white with `border-gray-200`, navy header (`navy-700`), gold accent. Its `dark:` variants follow a `dark` class on `<html>` (not the OS) and only light is complete — do not rely on `dark:` there.

Perlengkapan must declare `html { color-scheme: dark }` in `antarmuka/perlengkapan/styles/tailwind.css` (added by PR #1177): without it the browser draws `<select>` lists, date pickers and scrollbars in its light palette. Keep it; if it is ever missing, restore it before anything else.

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

- Navigation/inline buttons 32 to 36 tall, form buttons 40, padding 12 to 16 on the sides.
- Primary: the gold accent fill with dark text (4.5:1) or, on dark, an off-white fill with dark text. One primary per view.
- Secondary: raised surface with a hairline, primary text. Destructive: danger tone, confirmed in a dialog, never a one-click delete.

## Type scale (Tailwind)

| Use | Size | Weight |
| --- | --- | --- |
| Small labels, meta, counts | `text-xs` 12 | 400 |
| Secondary text, captions, table cells | `text-sm` 14 | 400 |
| Body, nav items, inputs | `text-sm`/`text-base` 14–16 | 400–500 |
| Card figures | `text-2xl`/`text-3xl` 24–30, `tabular-nums` | 500 |
| Page title | `text-2xl`/`text-3xl` | 500–600 |

Tracking is 0 below 16px. The `text-[0.65rem]`/`text-[0.6rem]` captions in the code base are below the 12px floor; do not add more.

## Radius

| Element | Radius |
| --- | --- |
| Keycap, tag, small button | `rounded` / `rounded-md` (4–6) |
| Row, input, button | `rounded-lg` (8) |
| Card | `rounded-xl` (12) |
| Panel, modal, popover | `rounded-2xl` (16) |

Nested radius: inner = outer − padding, never below 4.

## Icons

Phosphor via `AppIcon`, 16 or 18, color of the text role, 8 to 10 gap to the label.

## Depth

- Dark: surface steps plus a hairline. One soft neutral shadow for floating panels (`shadow-2xl` on a popover is the ceiling).
- Light: `shadow-sm` for small things, `shadow-lg` for floating ones, neutral.

## Motion

One easing curve for everything, `cubic-bezier(0.22, 1, 0.36, 1)`.

| Use | Duration |
| --- | --- |
| Hover, press, toggles | 120 to 180ms |
| Menus, popovers, tooltips | 160 to 220ms |
| Entrances, sheets, layout changes | 300 to 500ms |

Rise distance on enter 6 to 12px; press scale 0.97 to 0.98. Transition color, background, border, opacity and transform only; honour `prefers-reduced-motion`.

---

Scales and motion table adapted from unslop by Damir Sokolovsky ([@heydamir](https://x.com/heydamir)), CC BY 4.0; the palette mapping is SIMPEL's. Keep this credit in copies and adaptations.
