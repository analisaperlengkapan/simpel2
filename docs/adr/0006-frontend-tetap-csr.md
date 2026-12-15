# ADR-0006: Frontend Portal dan Perlengkapan Tetap CSR (bukan SSR + hydrate)

- **Status**: Accepted (ditinjau ulang bila salah satu pemicu di bawah terjadi)
- **Date**: 2026-12-14
- **Deciders**: SIMPEL Perlengkapan
- **Technical context**: pemilik sistem meminta menimbang SSR + hydrate Leptos untuk Portal dan Perlengkapan "untuk menonjolkan keunggulan Leptos, atau ada pertimbangan lain"

## Konteks

Kedua aplikasi adalah Leptos CSR (Trunk, WASM) yang disajikan nginx statis. Autentikasi memakai JWT di
`localStorage`, disinkronkan antar-tab dan antar-aplikasi (ADR-0003). Keduanya di balik login dan bertanda
`noindex`; satu-satunya halaman tanpa login adalah halaman masuk.

Keunggulan SSR yang lazim: SEO, pratinjau tautan, dan waktu tampil pertama yang lebih cepat. Dua yang pertama
tidak relevan untuk aplikasi internal di balik login. Yang ketiga relevan hanya bila muat awal memang lambat,
sehingga diukur lebih dulu.

## Ukuran (staging, build rilis, 2026-12-14)

| Aplikasi | WASM mentah | WASM gzip -9 | JS |
|---|---|---|---|
| Perlengkapan | 14,999,866 B (15,0 MB) | 4,102,909 B (4,1 MB) | 82 KB |
| Portal | 8,453,407 B (8,5 MB) | tidak diukur | 90 KB |

nginx sudah mengompresi `application/wasm` (`gzip on`, `Content-Encoding: gzip` terlihat di staging). Build
`perlengkapan` lokal tanpa `--release` berukuran 99 MB, jadi `Trunk.toml`-nya (`release = false`) tidak boleh
dipakai untuk mengukur atau menyajikan; Dockerfile membangun dengan `--release`, itu yang dipakai di cluster.

Biaya terbesar muat awal adalah mengunduh dan meng-compile WASM, bukan merender HTML pertama. SSR tidak
mengurangi biaya itu: hidrasi tetap membutuhkan WASM yang sama penuh sebelum halaman interaktif.

## Keputusan

Tetap CSR. Alasan, berurutan menurut bobotnya:

1. **Model autentikasi.** Server SSR tidak bisa membaca `localStorage`. SSR menuntut token pindah ke cookie
   `HttpOnly`, dengan akibat CSRF, perubahan SSO portal ke perlengkapan, dan perubahan pencabutan token.
   Itu perubahan keamanan besar yang tidak dibayar oleh manfaat SEO yang nol.
2. **Satu layanan baru per aplikasi** (server Axum + `leptos_axum`, build dua target dengan `cargo-leptos`)
   menggantikan nginx statis, lengkap dengan probe, NetworkPolicy, mTLS, dan sumber daya. Kode FE kita sudah
   dual-cfg dan dikecualikan dari `cargo fix`; SSR memperlebar kerapuhan itu dan menambah kelas galat
   baru (ketidakcocokan hidrasi).
3. **Data per pengguna.** Hampir seluruh layar memuat data pengguna; server SSR harus menunggu API sebelum
   merender, atau merender kerangka kosong yang tak lebih baik daripada CSR. Pemuat data kita sudah punya
   bug jawaban basi (`LatestOnly`); SSR menambah satu jalur lagi.
4. **PWA bertabrakan.** Cangkang statis yang bisa di-cache dan dibuka luring adalah dasar PWA (lihat
   `antarmuka/AGENTS.md` "PWA"). HTML hasil SSR memuat data pengguna dan tidak boleh di-cache.

Yang dikerjakan sebagai gantinya, lebih murah dan langsung mengenai biaya muat awal:

- **Pengunjung kembali:** service worker PWA menyajikan WASM ber-hash dari cache (cache-dulu), jadi
  kunjungan kedua dan seterusnya tidak mengunduh 4–15 MB lagi.
- **Pengunjung pertama:** kecilkan WASM (`opt-level = "z"` / `wasm-opt -Oz` di build rilis, pecah rute), dan
  pertimbangkan Brotli di nginx (`ngx_brotli` tidak ada di image `nginx-unprivileged`; perlu image sendiri
  atau pra-kompresi saat build).
- Halaman masuk sebagai HTML statis hasil prarender saat build, bila pengukuran menunjukkan perlu.

## Pemicu untuk meninjau ulang

- Ada halaman **publik berkonten** (pengumuman, peta publik) yang perlu SEO atau pratinjau tautan, dan
  dalam kasus itu mulai dari satu halaman, bukan seluruh aplikasi; atau
- pengukuran waktu muat di perangkat dan jaringan pengguna sebenarnya tak bisa ditekan dengan langkah di atas.

## Konsekuensi

- Tidak ada perubahan perilaku. Keputusan ini mencatat alasan agar pertanyaan yang sama tidak diulang tanpa data baru.
- Angka di atas adalah ukuran berkas, bukan waktu muat; waktu muat di perangkat nyata (LCP/TTI) belum
  diukur dan harus diukur sebelum memutuskan investasi Brotli atau pemecahan rute.
