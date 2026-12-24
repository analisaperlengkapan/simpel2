/** Seluruh token Tailwind SIMPEL, dipakai Portal, Perlengkapan, dan `lib/ui`. Konfigurasi tiap aplikasi
 *  hanya memuat berkas ini dan menyebut `content`-nya sendiri.
 *
 *  Warna yang mengikuti tema hidup di `lib/ui/styles/tema.css` (dua blok: terang dan gelap); di sini
 *  hanya namanya. Kedua aplikasi memuat kedua tema (awalnya terang) dengan kosakata kelas yang sama,
 *  jadi satu komponen `lib/ui` tampil benar di mana pun.
 *
 *  Keluarga warna bawaan Tailwind (`gray`, `red`, `blue`, ...) tidak dipakai di sumber: netral = `slate`,
 *  status = `success`/`warning`/`danger`/`info`. Dijaga `infra/scripts/check-dark-theme-palette.py`.
 *  @type {import('tailwindcss').Config} */
const berubah = (nama) => `rgb(var(--${nama}) / <alpha-value>)`

module.exports = {
  // `dark:` mengikuti kelas di <html>, bukan preferensi sistem operasi.
  darkMode: 'class',
  theme: {
    extend: {
      colors: {
        // `tinta` = lapisan dan garis tipis di atas permukaan: navy tua di tema terang, putih di tema
        // gelap. Dipakai dengan alfa: `bg-tinta/5`.
        // `kertas` = putih yang SELALU putih (pratinjau label cetak, latar kode QR).
        tinta: berubah('tinta'),
        kertas: '#ffffff',
        // Skala teks dan latar netral. Di tema terang dibalik: `slate-50` hampir hitam, `slate-900`
        // abu-abu muda. Judul `slate-50`, isi `slate-300`, keterangan `slate-400`/`slate-500`.
        slate: {
          50: berubah('slate-50'),
          100: berubah('slate-100'),
          200: berubah('slate-200'),
          300: berubah('slate-300'),
          400: berubah('slate-400'),
          500: berubah('slate-500'),
          600: berubah('slate-600'),
          700: berubah('slate-700'),
          800: berubah('slate-800'),
          900: berubah('slate-900'),
          950: berubah('slate-950'),
        },
        aksi: {
          DEFAULT: 'var(--aksi)',
          hover: 'var(--aksi-hover)',
          teks: 'var(--aksi-teks)',
        },
        kuningan: {
          DEFAULT: 'var(--kuningan)',
          tipis: 'var(--kuningan-tipis)',
        },
        tautan: 'var(--tautan)',
        garis: {
          DEFAULT: 'var(--surface-border)',
          kuat: 'var(--garis-kuat)',
        },
        grafik: {
          DEFAULT: 'var(--grafik-utama)',
          redup: 'var(--grafik-redup)',
          jalur: 'var(--grafik-jalur)',
        },
        surface: {
          DEFAULT: 'var(--surface-base)',
          raised: 'var(--surface-raised)',
          sunken: 'var(--surface-sunken)',
          panel: 'var(--surface-panel)',
          border: 'var(--surface-border)',
          muted: 'var(--surface-muted)',
        },
        // Navy Kejaksaan yang TETAP (tidak mengikuti tema): merek, bukan permukaan.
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
        // `primary` = navy, nada demi nada (`check-color-contrast.py` gagal bila keduanya berbeda).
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
        // Status. 200-400 = TEKS dan garis (mengikuti tema), 500 = ISIAN (titik, batang, segmen grafik;
        // mengikuti tema, dipilih supaya hijau/kuning/merah tetap terbedakan oleh mata buta warna),
        // 600 ke atas = tetap.
        //
        // Skalanya harus UTUH untuk semua yang dipakai: 200 dan 300 pernah tidak ada padahal 115 kelas
        // menyebutnya, dan Tailwind diam saja, jadi pesan status tampil tanpa warna.
        // `check-tailwind-shades-exist.py` menjaganya.
        success: {
          50:  '#ecfdf5',
          100: '#d1fae5',
          200: berubah('success-200'),
          300: berubah('success-300'),
          400: berubah('success-400'),
          500: berubah('success-500'),
          600: '#059669',
          700: '#047857',
          900: '#064e3b',
        },
        warning: {
          50:  '#fffbeb',
          100: '#fef3c7',
          200: berubah('warning-200'),
          300: berubah('warning-300'),
          400: berubah('warning-400'),
          500: berubah('warning-500'),
          600: '#d97706',
          700: '#b45309',
          900: '#78350f',
        },
        danger: {
          50:  '#fef2f2',
          100: '#fee2e2',
          200: berubah('danger-200'),
          300: berubah('danger-300'),
          400: berubah('danger-400'),
          500: berubah('danger-500'),
          600: '#dc2626',
          700: '#b91c1c',
          900: '#7f1d1d',
        },
        info: {
          50:  '#eff6ff',
          100: '#dbeafe',
          200: berubah('info-200'),
          300: berubah('info-300'),
          400: berubah('info-400'),
          500: berubah('info-500'),
          600: '#2563eb',
          700: '#1d4ed8',
          900: '#1e3a8a',
        },
      },
      fontFamily: {
        sans: ['IBM Plex Sans', 'Segoe UI', 'system-ui', '-apple-system', 'sans-serif'],
      },
      fontSize: {
        '2xs': ['0.6875rem', { lineHeight: '1rem' }],
      },
      boxShadow: {
        card: 'var(--bayangan-card)',
        panel: 'var(--bayangan-panel)',
        overlay: 'var(--bayangan-overlay)',
      },
      transitionDuration: {
        DEFAULT: '140ms',
      },
      transitionTimingFunction: {
        DEFAULT: 'ease-out',
      },
      // Lapisan bernama: setiap overlay (dropdown, popover, tooltip, modal, toast) memakai salah satu,
      // bukan angka sendiri. Ada jarak di atas dan bawahnya untuk penyesuaian setempat.
      zIndex: {
        dropdown: '40',
        popover: '60',
        tooltip: '70',
        modal: '80',
        toast: '90',
      },
    },
  },
}
