/** @type {import('tailwindcss').Config} */
module.exports = {
  // `dark:` variants (shared lib/ui widgets carry them) follow the app's theme attribute, not the OS
  // preference: with `media` an OS in light mode drew light widgets inside the navy app.
  darkMode: 'class',
  content: [
    "./src/**/*.rs",
    "./index.html",
    "../../lib/ui/src/**/*.rs",
  ],
  theme: {
    extend: {
      colors: {
        // ── Tema (gelap/terang) ───────────────────────────────────────────────────────────────
        // Nilainya berubah menurut `data-theme` (lihat styles/tailwind.css); di mode gelap persis
        // palet Tailwind lama, jadi layar yang belum diubah tak bergeser sepiksel pun.
        //
        // `tinta`  = warna hairline/lapisan di atas permukaan: putih di mode gelap, navy tua di mode
        //            terang. Dipakai dengan alfa: `bg-tinta/[0.04]`, `border-tinta/[0.06]`.
        // `kertas` = putih yang SELALU putih (pratinjau label cetak).
        // `slate`  = skala teks dan latar netral; di mode terang dibalik (slate-100 jadi hampir hitam).
        tinta: 'rgb(var(--tinta) / <alpha-value>)',
        // Kepingan kecil di atas banner dasbor: navy tua di tema gelap, putih di tema terang.
        'hero-chip': 'rgb(var(--hero-chip) / <alpha-value>)',
        kertas: '#ffffff',
        slate: {
          50: 'rgb(var(--slate-50) / <alpha-value>)',
          100: 'rgb(var(--slate-100) / <alpha-value>)',
          200: 'rgb(var(--slate-200) / <alpha-value>)',
          300: 'rgb(var(--slate-300) / <alpha-value>)',
          400: 'rgb(var(--slate-400) / <alpha-value>)',
          500: 'rgb(var(--slate-500) / <alpha-value>)',
          600: 'rgb(var(--slate-600) / <alpha-value>)',
          700: 'rgb(var(--slate-700) / <alpha-value>)',
          800: 'rgb(var(--slate-800) / <alpha-value>)',
          900: 'rgb(var(--slate-900) / <alpha-value>)',
          950: 'rgb(var(--slate-950) / <alpha-value>)',
        },
        // ── aksen-otomatis-mulai (dibuat skrip; jangan sunting tangan) ──
        // Keluarga warna bawaan Tailwind yang dipakai sebagai TEKS/garis aksen di atas permukaan gelap.
        // Shade 200-400 mengikuti tema: di mode terang jadi 700-800 supaya tetap terbaca di atas putih.
        red: { 200: 'rgb(var(--red-200) / <alpha-value>)', 300: 'rgb(var(--red-300) / <alpha-value>)', 400: 'rgb(var(--red-400) / <alpha-value>)' },
        amber: { 200: 'rgb(var(--amber-200) / <alpha-value>)', 300: 'rgb(var(--amber-300) / <alpha-value>)', 400: 'rgb(var(--amber-400) / <alpha-value>)' },
        emerald: { 200: 'rgb(var(--emerald-200) / <alpha-value>)', 300: 'rgb(var(--emerald-300) / <alpha-value>)', 400: 'rgb(var(--emerald-400) / <alpha-value>)' },
        blue: { 200: 'rgb(var(--blue-200) / <alpha-value>)', 300: 'rgb(var(--blue-300) / <alpha-value>)', 400: 'rgb(var(--blue-400) / <alpha-value>)' },
        sky: { 200: 'rgb(var(--sky-200) / <alpha-value>)', 300: 'rgb(var(--sky-300) / <alpha-value>)', 400: 'rgb(var(--sky-400) / <alpha-value>)' },
        purple: { 200: 'rgb(var(--purple-200) / <alpha-value>)', 300: 'rgb(var(--purple-300) / <alpha-value>)', 400: 'rgb(var(--purple-400) / <alpha-value>)' },
        violet: { 200: 'rgb(var(--violet-200) / <alpha-value>)', 300: 'rgb(var(--violet-300) / <alpha-value>)', 400: 'rgb(var(--violet-400) / <alpha-value>)' },
        indigo: { 200: 'rgb(var(--indigo-200) / <alpha-value>)', 300: 'rgb(var(--indigo-300) / <alpha-value>)', 400: 'rgb(var(--indigo-400) / <alpha-value>)' },
        teal: { 200: 'rgb(var(--teal-200) / <alpha-value>)', 300: 'rgb(var(--teal-300) / <alpha-value>)', 400: 'rgb(var(--teal-400) / <alpha-value>)' },
        cyan: { 200: 'rgb(var(--cyan-200) / <alpha-value>)', 300: 'rgb(var(--cyan-300) / <alpha-value>)', 400: 'rgb(var(--cyan-400) / <alpha-value>)' },
        rose: { 200: 'rgb(var(--rose-200) / <alpha-value>)', 300: 'rgb(var(--rose-300) / <alpha-value>)', 400: 'rgb(var(--rose-400) / <alpha-value>)' },
        pink: { 200: 'rgb(var(--pink-200) / <alpha-value>)', 300: 'rgb(var(--pink-300) / <alpha-value>)', 400: 'rgb(var(--pink-400) / <alpha-value>)' },
        orange: { 200: 'rgb(var(--orange-200) / <alpha-value>)', 300: 'rgb(var(--orange-300) / <alpha-value>)', 400: 'rgb(var(--orange-400) / <alpha-value>)' },
        yellow: { 200: 'rgb(var(--yellow-200) / <alpha-value>)', 300: 'rgb(var(--yellow-300) / <alpha-value>)', 400: 'rgb(var(--yellow-400) / <alpha-value>)' },
        green: { 200: 'rgb(var(--green-200) / <alpha-value>)', 300: 'rgb(var(--green-300) / <alpha-value>)', 400: 'rgb(var(--green-400) / <alpha-value>)' },
        // ── aksen-otomatis-selesai ──
        // Kejaksaan navy surface palette
        navy: {
          50: '#f0f4f8',
          100: '#d9e2ec',
          200: '#bcccdc',
          300: '#9fb3c8',
          400: '#829ab1',
          500: '#627d98',
          600: '#486581',
          700: '#334e68',
          800: '#1e3a5f',
          900: '#102a43',
          950: '#061523',
        },
        // `primary` IS navy. The frontends have always written `bg-primary-600`,
        // `ring-primary-500`, `text-primary-700` … (~100 uses, most of them in
        // the shared lib/ui crate) but neither config defined the scale, so
        // Tailwind emitted nothing: primary buttons rendered transparent and
        // focus rings never appeared. It is defined as an alias of the navy
        // scale above; `check-color-contrast.py` fails if the two drift apart.
        primary: {
          DEFAULT: '#1e3a5f', // = navy-800, for bare `bg-primary` / `text-primary`
          dark: '#102a43', // = navy-900, for `hover:bg-primary-dark`
          50: '#f0f4f8',
          100: '#d9e2ec',
          200: '#bcccdc',
          300: '#9fb3c8',
          400: '#829ab1',
          500: '#627d98',
          600: '#486581',
          700: '#334e68',
          800: '#1e3a5f',
          900: '#102a43',
          950: '#061523',
        },
        // Kejaksaan gold accent
        gold: {
          50: '#fbf7e6',
          100: '#f5ebc5',
          200: 'rgb(var(--gold-200) / <alpha-value>)', // gelap #edd996
          300: 'rgb(var(--gold-300) / <alpha-value>)', // gelap #e3c162
          400: 'rgb(var(--gold-400) / <alpha-value>)', // gelap #d4a843
          500: 'rgb(var(--gold-500) / <alpha-value>)', // gelap #b88d2d
          600: '#926d1f',
          700: '#705115',
          800: '#523a0f',
          900: '#36260a',
          950: '#201605',
        },
        // Semantic surface tokens used by PageLayout/SectionCard/StatCard.
        // Resolve to navy shades so the whole app shares one palette.
        surface: {
          DEFAULT: 'var(--surface-base)',
          raised: 'var(--surface-raised)',
          sunken: 'var(--surface-sunken)',
          panel: 'var(--surface-panel)',
          border: 'var(--surface-border)',
          muted: 'var(--surface-muted)',
        },
        // Semantic status tokens (matching Tailwind defaults, named for
        // readability and so contract tests can enforce "no hex colors").
        //
        // The scales must stay CONTIGUOUS over what the tree actually uses.
        // 200 and 300 were missing while 115 classes referenced them —
        // `text-warning-300`, `text-danger-300` and friends — and Tailwind
        // generates nothing for a shade it does not know, so the text simply
        // inherited whatever colour was around it. Every status message in
        // perlengkapan was rendering in plain slate on a correctly-coloured
        // background. `check-tailwind-shades-exist.py` now derives the used
        // set from the content globs and fails on the next gap.
        success: {
          50:  '#ecfdf5',
          100: '#d1fae5',
          200: 'rgb(var(--success-200) / <alpha-value>)', // gelap #a7f3d0
          300: 'rgb(var(--success-300) / <alpha-value>)', // gelap #6ee7b7
          400: 'rgb(var(--success-400) / <alpha-value>)', // gelap #34d399
          500: '#10b981',
          600: '#059669',
          700: '#047857',
          900: '#064e3b',
        },
        warning: {
          50:  '#fffbeb',
          100: '#fef3c7',
          200: 'rgb(var(--warning-200) / <alpha-value>)', // gelap #fde68a
          300: 'rgb(var(--warning-300) / <alpha-value>)', // gelap #fcd34d
          400: 'rgb(var(--warning-400) / <alpha-value>)', // gelap #fbbf24
          500: '#f59e0b',
          600: '#d97706',
          700: '#b45309',
          900: '#78350f',
        },
        danger: {
          50:  '#fef2f2',
          100: '#fee2e2',
          200: 'rgb(var(--danger-200) / <alpha-value>)', // gelap #fecaca
          300: 'rgb(var(--danger-300) / <alpha-value>)', // gelap #fca5a5
          400: 'rgb(var(--danger-400) / <alpha-value>)', // gelap #f87171
          500: '#ef4444',
          600: '#dc2626',
          700: '#b91c1c',
          900: '#7f1d1d',
        },
        info: {
          50:  '#eff6ff',
          100: '#dbeafe',
          200: 'rgb(var(--info-200) / <alpha-value>)', // gelap #bfdbfe
          300: 'rgb(var(--info-300) / <alpha-value>)', // gelap #93c5fd
          400: 'rgb(var(--info-400) / <alpha-value>)', // gelap #60a5fa
          500: '#3b82f6',
          600: '#2563eb',
          700: '#1d4ed8',
          900: '#1e3a8a',
        },
      },
      fontFamily: {
        sans: [
          'Inter',
          'Segoe UI',
          'system-ui',
          '-apple-system',
          'sans-serif',
        ],
      },
      fontSize: {
        '2xs': ['0.68rem', { lineHeight: '1rem' }],
      },
      boxShadow: {
        'card':    'var(--bayangan-card)',
        'panel':   'var(--bayangan-panel)',
        'overlay': 'var(--bayangan-overlay)',
      },
      borderRadius: {
        'xl2': '1.125rem',
      },
      backgroundImage: {
        'app-gradient': 'linear-gradient(180deg, var(--halaman-a) 0%, var(--halaman-b) 50%, var(--halaman-c) 100%)',
        'gold-gradient': 'linear-gradient(135deg, #d4a843 0%, #facc15 100%)',
      },
      // Centralized z-index layers — every overlay (dropdown, popover,
      // tooltip, modal, toast) picks one of these instead of hardcoding
      // numeric values. Each layer leaves room above/below for ad-hoc
      // adjustments without colliding with the next named layer.
      zIndex: {
        'dropdown': '40',
        'popover':  '60',
        'tooltip':  '70',
        'modal':    '80',
        'toast':    '90',
      },
    },
  },
  plugins: [],
}
