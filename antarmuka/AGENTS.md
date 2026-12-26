# 🤖 AGENTS.md - Antarmuka (Frontend Microfrontends)

> **Notice to Agents**: File ini adalah pedoman (Level 2 Archetype) untuk SELURUH Frontend Microfrontends (`antarmuka/`) di monorepo SIMPEL. Baca file ini sebelum memodifikasi kode frontend.
>
> **WAJIB — Skill `unslop` untuk SETIAP perubahan frontend** (`antarmuka/*`, `lib/ui`, `styles/`): halaman baru, restyle, dan juga perbaikan bug kecil yang mengubah apa yang digambar (dropdown, menu, kolom tanggal, kolom tabel). Skill ini (`.claude/skills/unslop/`, diadaptasi dari [heydamir/unslop](https://github.com/heydamir/unslop), CC BY 4.0) memuat arah desain SIMPEL, daftar tanda "slop", token, dan daftar cacat yang pernah lolos ke produksi. Pakai **sebelum** menulis (audit layar yang disentuh) dan **sebelum** menyatakan selesai (daftar periksa + screenshot sebelum/sesudah yang dibaca). Ia melengkapi `leptos-expert` (cara menulis Leptos yang benar), tidak menggantikannya.
>
> **WAJIB — Setiap tabel atau daftar baris data punya kotak pencarian DAN tombol ekspor Excel, CSV, PDF tepat di atasnya** (aturan, mode klien/server, dan inventaris: bagian "Tabel dan daftar: pencarian dan ekspor" di bawah). Berlaku untuk tabel baru dan tabel yang disentuh perubahan.

## 📑 Daftar Isi (Table of Contents)

1. 🏛️ Frontend Architecture
2. 🔐 Authentication Flow (Frontend Side)
--- *Batas Truncation* ---
3. 🦀 Code Patterns (Leptos 0.8.x)
4. ⚡ Performance Optimization (WASM, Trunk)
5. 🧪 Testing Strategy (Frontend)

## 🏛️ Frontend Architecture

Frontend SIMPEL menggunakan arsitektur **Microfrontend** berbasis WebAssembly (WASM) Client-Side Rendering (CSR).

- **Framework**: Leptos v0.8.x
- **Kompilasi**: Trunk (`trunk build --release`)
- **UI Library**: Komponen bersama harus diletakkan di `lib/ui/` dan diimpor.
- **Komunikasi**: Microfrontends WAJIB berkomunikasi ke backend menggunakan **REST API (JSON/HTTP)**. Dilarang keras memanggil gRPC backend (seperti Authenc atau Secreton) secara langsung.

## 🔐 Authentication Flow (Frontend Side)

1. **Pengecekan Sesi**: Periksa `localStorage` (BUKAN `sessionStorage`) untuk sinkronisasi token JWT lintas tab.
2. **Validasi**: Panggil `/api/auth/status` (REST API). Jika 401 Unauthorized, *redirect* ke halaman login.
3. **Penggunaan Token**: Sertakan JWT di *header* HTTP untuk setiap permintaan REST ke backend.

> **Catatan**: Gunakan *hooks* dari `lib_ui::hooks::use_auth` untuk standardisasi.
>
> **Skill:** untuk pengembangan/refactor Leptos (model reaktif, Resource/Action,
> ErrorBoundary, pitfalls reaktivitas) pakai Skill **`leptos-expert`** (`.claude/skills/`).
> Untuk **apa yang dilihat orang** (spasi, warna, ikon, teks, kontrol bawaan browser, menu/popover,
> navigasi aktif, keadaan kosong/muat/galat) pakai Skill **`unslop`** — wajib pada setiap perubahan
> frontend (lihat catatan di puncak berkas ini).

### Tabel dan daftar: pencarian dan ekspor (WAJIB)

Setiap **tabel atau daftar baris data** (bukan menu navigasi, pilihan dropdown, atau kartu detail satu rekaman) punya dua hal **tepat di atasnya**:

1. **Kotak pencarian** ("Cari …", ikon kaca pembesar, `type="search"`). Mencari di semua kolom yang **mengenali** baris (nama, kode, NIP, nomor, jabatan, status, …) tanpa membedakan huruf besar/kecil. Setiap kata yang diketik harus ada (`budi santoso` menemukan `Santoso, Budi`; NIP yang ditulis berspasi tetap ketemu). Menampilkan jumlah yang cocok; bila nihil, menyebut kata kuncinya dan menawarkan "Hapus pencarian"; Esc mengosongkan.
2. **Tombol ekspor Excel, CSV, dan PDF** atas isi yang sedang tampil: hasil pencarian dan filter ikut terbawa, judul kolomnya sama dengan layar.

Aturan yang tak boleh dilanggar (tiap butir adalah cacat yang nyata atau nyaris terjadi):

- **Mode pencarian mengikuti cara data dimuat.** Seluruh data sudah di memori → saring di klien. Data **berhalaman dari server** → pencarian dan ekspor dilakukan di **server** dengan parameter yang sama (`q`); menyaring satu halaman di klien menyembunyikan hasil yang ada di halaman lain, dan **dilarang**. Ekspor tabel berhalaman memuat **semua** hasil, bukan halaman yang tampil.
- **Sembunyikan baris, jangan membuatnya ulang.** Baris yang punya keadaan (suntingan, status simpan, fokus) tak boleh dibuang oleh penyaringan: pakai `class:hidden`, bukan `.filter()` ke dalam daftar yang dirender. Membuatnya ulang menghapus suntingan yang gagal atau sedang disimpan tanpa kabar.
- **Kolom yang diedit orang di tempat tidak ikut dicari** (mis. ukuran di halaman pengisian): baris yang lenyap dari bawah tangan operator tepat saat nilainya diubah membuat pengisian tak karuan.
- **Satu sumber kebenaran:** yang tampil, yang diekspor, dan yang dihitung ("12 cocok") berasal dari penyaringan yang sama.
- **Satu tabel standar di `lib/ui`: `lib_ui::components::data_table`** (`DataTable<T>` untuk tabel baca, dan bagian-bagiannya yang bisa dipasang sendiri untuk baris yang punya keadaan: `TableSearch`, `SearchBox`, `ExportBar`). Jangan menulis tabel baru dengan `<table>` mentah dan jangan menulis ulang pencarian per halaman. Hingga hari ini semua tabel ditulis tangan: `components::display::Table` dan `components::data_table_v2` lama tak berpengguna dan akan digantikan oleh komponen standar ini. Status: pencarian (`TableSearch`, `SearchBox`, `SearchEmpty`) dibuat di PR pengisian ukuran (#1180); ekspor (`ExportBar`, `TabelEkspor`) dan pembantu unduh/cetak dibuat di PR tabel bersama (PR-1); `TableToolbar` + `BarisTabel` untuk tabel baca-saja dibuat di PR Pakaian Dinas (PR-2); `DataTable<T>` yang juga menggambar tabelnya menyusul (lihat inventaris).
- **Cara memasang ekspor (tabel yang datanya termuat penuh):** letakkan `<ExportBar ambil=… nonaktif=… />` sebaris dengan `SearchBox`, di atas tabel. `ambil` adalah `Callback<(), TabelEkspor>` yang dipanggil **saat tombol ditekan** dan menyusun tabel dari baris yang lolos pencarian dengan nilai yang sedang tampil (kolom dan urutan sama dengan layar). Susun lewat fungsi murni yang diuji di host (contoh: `tabel_ekspor` di `pakaian_dinas_pengisian.rs`). Baris yang memegang keadaan sendiri (isian, suntingan belum tersimpan) mendaftarkan sinyalnya ke tingkat halaman supaya ekspor membaca yang tampil, bukan salinan server.
- **Tabel baca-saja (barisnya tak punya isian atau status simpan): `TableToolbar` + `BarisTabel`.** Bangun satu `BarisTabel::new(bahan, sel)` per baris: `bahan` adalah teks yang dicari (`search_haystack` atas kolom yang pantas dicari; angka pendek cocok di mana-mana, jangan dimasukkan), `sel` adalah teks sel seperti di layar. Serahkan semua baris ke `<TableToolbar search=… judul=… kolom=… baris=… placeholder=… noun=… />` (kotak cari, "n cocok", Excel/CSV/PDF, pesan kosong), lalu sembunyikan barisnya sendiri dengan `pencarian.row_matches(bahan)` + `class:hidden`. Bahan yang sama menyembunyikan baris, menghitung, dan menyaring berkas, jadi berkas tak bisa menyimpang dari layar. `TableSearch::new()` dibuat di tingkat halaman, bukan di dalam daftar yang dimuat ulang. Ekspor memuat **semua** baris yang cocok, termasuk yang terlipat di balik "tampilkan semua": lipatan itu bantuan tampilan, dan selama mencari lipatan tak berlaku. **Mode klien hanya benar bila SEMUA baris sudah termuat**: data yang dibaca dari API berhalaman dimuat semua halamannya dulu (lihat `query_spesifikasi` di `spesifikasi_page.rs`), kalau tidak pencarian melaporkan "tidak ada" untuk baris di halaman dua dan berkas kehilangan baris itu tanpa kabar. **Sel yang di layar tampil "-" karena kosong ditulis kosong di berkas**: "-" di awal sel dinetralkan penetral rumus menjadi `'-`; tanda "tak berlaku" yang sungguhan memakai `—` (lihat butir di bawah).
- **Tiga keluaran dari satu model.** Excel (`.xlsx`, ditulis sendiri di `ekspor.rs`: zip tanpa kompresi, tanpa dependensi, +24 KB terkompresi untuk seluruh fitur; `rust_xlsxwriter` ditolak karena +1,7 MB wasm dan **panik di wasm32**, yang tak terlihat oleh tes host): sel teks bawaannya, supaya NIP 18 digit tak menjadi `1,99E+17` dan tak ada sel yang dijalankan sebagai rumus. **Tetapi teks tak bisa dijumlahkan** (`SUM` mengabaikannya dan memberi 0), jadi kolom yang memang untuk dijumlahkan (jumlah satker, pegawai) dinyatakan eksplisit lewat `TabelEkspor::dengan_kolom_angka` (di `TableToolbar`: prop `kolom_angka`); di kolom itu sel yang bilangan polos (digit, minus, satu titik pecahan, ≤ 15 digit, tanpa nol di depan) ditulis sebagai angka, yang lain tetap teks. Persen ditulis `80`, bukan `80%` (kepala kolomnya yang menyebut persen). CSV: titik koma sebagai pemisah (Excel berbahasa Indonesia memakai koma desimal, jadi pemisah daftarnya titik koma), BOM UTF-8, CRLF, dan sel yang bisa dibaca sebagai rumus (`=`, `+`, `-`, `@`) diawali `'`; **Excel membuka CSV dengan mengubah NIP panjang menjadi angka ilmiah**, jadi pakai Excel (`.xlsx`) untuk data yang akan dibaca orang dan CSV hanya untuk mesin. PDF: cetak dari peramban (`cetak_tabel` meletakkan salinan tabel di `#area-cetak`, anak **pertama** `<body>`; aturan `@media print` di `styles/` tiap aplikasi menyembunyikan saudara sesudahnya lewat `#area-cetak ~ *` dan memakai halaman bernama `@page tabel` untuk A4 lanskap; pengguna memilih "Simpan sebagai PDF"). **Aturan cetak tak boleh global**: `window.print()` juga dipanggil dari tempat lain (label QR, kode cadangan) yang mencetak dokumen yang tampil, jadi menyembunyikan halaman dan `@page` tanpa nama hanya boleh berlaku selama salinan tabel ada (dijaga tes `the_print_rules_hide_the_page_only_while_a_table_copy_exists`, cakupannya diturunkan dari aplikasi yang memakai `ExportBar`). Tabel berhalaman memakai berkas dari server, bukan ini.
- **Sel yang tak berlaku bukan sel kosong.** Di layar dan di berkas, sel yang tak berlaku (rok bagi pria, isian pegawai yang dikeluarkan) memakai satu tanda yang sama (`TAK_BERLAKU`); sel kosong berarti masih harus dikumpulkan. Yang dihitung kotak cari, yang tampil, dan yang diekspor mencakup semua bagian layar (mis. daftar pegawai yang dikeluarkan, dengan kolom Status), dan tombol ekspor mati hanya bila jumlah itu nol. **Kolom yang ditulis ke berkas ikut dicari**: kata di kolom Status (`Aktif` / `Dikeluarkan`) menemukan baris yang sama di layar dan di berkas, tepat selama kolom itu ada, dan satu fungsi (`status_pegawai`) memberi kata itu untuk sel dan untuk bahan cari. Efek sampingnya, karena pencarian itu substring: ketukan satu huruf yang kebetulan potongan kata status (`f`, `k`, `t`) ikut mencocokkan baris yang namanya tak memuatnya, dan hanya bila roster punya yang dikeluarkan.
- **Satu pembantu unduh: `unduh_berkas`.** Jangan menulis lagi "blob → `<a download>`" di halaman.
- **Tabel baru, atau tabel yang disentuh perubahan, memenuhi aturan ini di PR yang sama.** Bila tak bisa, tulis alasannya di PR dan catat di [`docs/FE_TABEL_INVENTARIS.md`](../docs/FE_TABEL_INVENTARIS.md). Tabel lama dibawa memenuhi aturan ini bertahap (satu modul per PR), bukan sekaligus.
- Matriks konfigurasi (mis. matriks peran) dan panel dasbor yang bukan daftar rekaman boleh dikecualikan; tulis pengecualiannya di inventaris.

### Tampilan bersama: token, kelas komponen, dan tema

Portal, Perlengkapan, dan `lib/ui` memakai **satu** sumber tampilan. Konfigurasi tiap aplikasi hanya memuatnya; jangan menambah warna, font, atau bentuk di salah satu aplikasi.

| Berkas | Isi |
|---|---|
| `lib/ui/styles/tema.css` | nilai token, satu blok per tema (`[data-theme="light"]`, awal, dan `[data-theme="dark"]`) |
| `lib/ui/tailwind-preset.js` | nama token bagi Tailwind (`tailwind.config.js` tiap aplikasi = `presets` + `content`) |
| `lib/ui/styles/komponen.css` | kelas komponen: `tombol-*`, `isian`, `label-isian`, `galat-isian`, `kartu`, `kotak`, `rincian` (data satu catatan), `tabel`, `lencana-*`, `pesan-*`, `tab`, `saringan`, `dialog`, `menu-melayang`, `nav-*` |
| `lib/ui/styles/cetak-dan-gerak.css` | aturan cetak dan animasi |
| `lib/ui/assets/fonts/` | IBM Plex Sans (lisensi OFL ikut disalin), dilayani dari host sendiri |

Arah desain, tabel token, dan aturan pakainya: Skill `unslop` (`SKILL.md` → "The direction", `references/tokens.md`).

- **Pakai kelas komponen, jangan menyusun ulang dari utilitas.** Tombol, isian, kartu, tabel, lencana, pesan, dan dialog punya kelasnya; utilitas Tailwind hanya untuk tata letak (`w-full`, `mt-4`, `text-right`) dan menang atas kelas itu. Satu `tombol-utama` per layar atau per dialog.
- **`@import` ditulis di puncak `styles/tailwind.css`**, sebelum baris `@tailwind` dan di luar `@layer`. Di tempat lain ia lolos apa adanya ke CSS jadi dan diabaikan peramban (cincin fokus dan aturan cetak Portal pernah tak sampai ke halaman selama berbulan-bulan).
- **Teks netral: `slate-50` judul, `slate-300` isi, `slate-400`/`500` keterangan.** Skalanya dibalik di tema terang (`slate-50` hampir hitam). `slate-600` ke atas untuk garis, bukan teks. `text-white` hanya di atas isian yang tetap berwarna.
- **Lapisan/garis tipis: `border-garis`, `divide-garis`, `bg-tinta/5`. Jangan `bg-white/5`**: putih translusen tak terlihat di tema terang.
- **Status: `success`/`warning`/`danger`/`info`.** 200-400 = teks dan garis, 500 = isian (titik, batang), 600 ke atas tetap. Keluarga bawaan Tailwind (`gray`, `red`, `amber`, `blue`, …) tidak dipakai: tak mengikuti tema dan tak diperiksa kontrasnya. `check-dark-theme-palette.py` menolaknya di kedua aplikasi dan `lib/ui`.
- **Jangan menulis warna di `style=`**, juga tidak lewat `var(--…)`: variabel yang sudah dihapus tak menggagalkan apa pun, warnanya saja yang hilang. Pakai kelas.
- **Token baru ditambahkan di kedua blok** sekaligus. `check-color-contrast.py` memeriksa tiap pasangan di kedua tema dan menolak token yang hanya ada di satu tema.

**Dua tema di kedua aplikasi**, terang (awal) dan gelap. Atribut `data-theme` dan kelas `dark`/`light` ada di `<html>`; pilihan disimpan di `localStorage` (`simpelv2_theme`, kunci milik `lib_ui::core::theme`), jadi satu pilihan berlaku untuk Portal dan Perlengkapan, dan dipasang oleh skrip kecil di `index.html` **sebelum cat pertama** (tanpa itu layar berkedip). Tombolnya di header Perlengkapan dan di Portal → Pengaturan → Tema. Tema awal sengaja terang, bukan "ikut sistem operasi".

- **Seluruh tampilan berganti bersama**: header, menu kiri, 404, peta, pratinjau JSON. Bila sebuah blok memang harus tetap gelap, bungkus dengan `data-theme="dark"` dan catat alasannya; variabelnya terjawab ulang di dalamnya. Warna peta dipegang `--peta-*` di kedua blok.
- **Satu pengecualian yang disengaja: halaman publik** (masuk, MFA, keluar; di kedua aplikasi) selalu terang. `AuthLayout` memasang `data-theme="light"` pada dirinya, dan halamannya memanggil `lib_ui::core::theme::kunci_tema_terang()` saat terpasang dan `lepas()` di `on_cleanup`; pilihan tersimpan tak disentuh.
- **Logo satu berkas per tema**, dipilih dengan `dark:hidden` / `hidden dark:block` pada dua `<img>`; jangan memasang logo untuk permukaan gelap di atas permukaan terang.
- **Putih sungguhan** (pratinjau label cetak, `pages/bank_aset/qrcode_page.rs`) tetap `bg-white` dan tercatat di `ALLOWED` pada `check-dark-theme-palette.py`.
- Setiap layar baru diperiksa di **kedua** tema (`tests/e2e/tema.spec.ts` menangkap teks dengan kontras < 3:1).

**Kosakata antarmuka** (satu kata per hal, huruf besar hanya di awal kalimat dan pada nama): kata sandi, nama pengguna, Dasbor, peran, alur kerja, jejak audit, kode cadangan, verifikasi dua langkah (MFA), masuk/keluar, unduh/unggah, satuan kerja (satker). Status dan judul kolom yang ditetapkan server tidak diganti di klien. Mengubah teks berarti mencari teks lamanya juga di `tests/e2e`.

### PWA (dapat dipasang di Android/iOS/desktop)

Portal (`/portal/`) dan Perlengkapan (`/perlengkapan/simpel/`) masing-masing adalah PWA terpisah dengan
lingkupnya sendiri. Sumbernya di `antarmuka/<app>/pwa/` (`manifest.webmanifest`, `sw.js`, `daftar-pwa.js`;
`sw.js` dan `daftar-pwa.js` **identik** di kedua aplikasi), disalin ke `dist/` oleh Trunk `copy-file`.
Ikon di `assets/simpel-pwa-*.png` (192, 512, 512 maskable; latar putih, karena ikon transparan menjadi
hitam di iOS). Penjaga: `infra/scripts/check-pwa.py` (CI) dan e2e `pwa.spec.ts` / `portal-pwa.spec.ts`.

- **Service worker hanya menyimpan cangkang** (HTML, JS, WASM, CSS, gambar). `/api/*` dan `config.json`
  tidak pernah disentuh: jawabannya memuat data pegawai/aset dan token; jawaban basi di layar lebih buruk
  daripada galat yang jujur. Jangan menambah cache data tanpa ADR.
- **`sw.js`, `daftar-pwa.js`, dan manifest WAJIB `no-cache` di nginx** (lokasi khusus SEBELUM blok regex
  berkas statis). Aturan `.js` ⇒ `immutable 1y` akan membuat service worker yang rusak tak bisa diganti.
- Pendaftaran memakai alamat **relatif** (`sw.js`): dibaca terhadap `<base href>`, sehingga lingkupnya otomatis
  `/portal/` atau `/perlengkapan/simpel/`. Manifest memakai `./` (relatif terhadap manifest itu sendiri); e2e
  memeriksa alamat HASIL penguraiannya, bukan penulisannya.
- Di `localhost` pendaftaran **mati** kecuali `localStorage.simpel_pwa = '1'`; Playwright memblokir service
  worker (`serviceWorkers: 'block'`) kecuali spek PWA, supaya cache tak mengubah hasil e2e lain.
- Mengubah logika `sw.js` ⇒ naikkan `VERSI` di dalamnya. Berkas aplikasi baru otomatis bernama baru (hash Trunk).
- iOS tidak punya tombol "pasang": pengguna memilih Bagikan ▸ Tambah ke Layar Utama. Android/Chrome
  menawarkannya sendiri bila HTTPS dipercaya peramban (sertifikat penerbit publik; sertifikat internal tidak).

### Kompresi WASM (Brotli + gzip pra-kompresi)

WASM adalah >99% byte yang diunduh (rilis: Perlengkapan 15,0 MB, Portal 8,5 MB mentah). Dockerfile membuat
`<file>.wasm.br` (q11) dan `<file>.wasm.gz` (-9) di samping aslinya; nginx menyajikan `.br` bila klien
menerima `br` DAN berkasnya ada, selain itu `.gz` (`gzip_static`), selain itu aslinya. Transfer Perlengkapan:
4,83 MB → 2,29 MB. Jangan mengaku `Content-Encoding: br` tanpa memeriksa berkasnya (`-f`): tanpa itu nginx
menjawab 404 dan aplikasi tak mau terbuka. Penjaga: `infra/scripts/check-wasm-compression.py`; e2e di
`pwa.spec.ts` / `portal-pwa.spec.ts`. Alasan memilih ini dan bukan SSR: `docs/adr/0006-frontend-tetap-csr.md`.

**Helm mengganti nginx.conf image.** Di staging dan produksi nginx memakai ConfigMap `portal-nginx-config` /
`perlengkapan-nginx-config` (`infra/helm/simpel/templates/configmaps/nginx.yaml`), BUKAN `antarmuka/*/nginx.conf`.
Aturan PWA (sw.js, daftar-pwa.js, manifest tanpa `immutable 1y`) dan negosiasi Brotli ada di keduanya; potongan
bersamanya di `templates/_nginx_frontend.tpl`. Mengubah salah satu tanpa yang lain berarti aturan itu tak berlaku
di klaster. Penjaga: `infra/scripts/check-helm-nginx.py` menjalankan nginx nyata dengan konfigurasi hasil render
(job helm di `security.yml`).

### Struktur feature-first (F0-B)

Tiap app diorganisir **per bounded-context di `src/features/<domain>/`**, bukan
page-centric. Konvensi (portal sudah mengikuti ini; `perlengkapan` menyusul):

```
antarmuka/<app>/src/
  main.rs  lib.rs  app.rs        # root component + provide_context global
  routes.rs                      # rute bertipe (satu sumber)
  features/
    <domain>/                    # mis. dashboard, profile, admin, kebutuhan_bmn
      mod.rs                     # `pub mod` + re-export glob (jaga path publik)
      page.rs | pages/           # komponen route-target
      components/                # komponen lokal fitur (opsional)
      api.rs                     # klien HTTP bertipe fitur (opsional)
      state.rs                   # signal/Resource/Action khusus fitur (opsional)
    auth/                        # context/service + OAuth + login/callback pages
    session/                     # cross-tab session monitor + sessions page
  components/                    # HANYA komponen dumb/shared lintas-fitur
  utils/                         # helper non-domain (BUKAN tempat API domain)
  tests/e2e/
```

Aturan:
- **Halaman milik fiturnya** — `pages/<x>.rs` lama → `features/<domain>/`. `mod.rs`
  me-`pub use` ulang sehingga path `crate::features::*` tetap stabil; `app.rs`
  meng-impor view dari modul fitur.
- `components/` top-level **hanya** untuk komponen dumb/shared; komponen domain
  tinggal di fiturnya. Komponen shared yang layak naik → `lib/ui`.
- Cross-cutting (mis. `microfrontends` registry) boleh tetap modul datar.
- Saat memecah/memindah: pakai path absolut `crate::features::…`, jaga re-export
  `mod.rs`. Murni pemindahan kode — verifikasi `cargo check --target
  wasm32-unknown-unknown -p <app>` + `trunk build` hijau.

---

## 🦀 Code Patterns

### Leptos 0.8.x Pattern

```rust
use leptos::prelude::*;
use lib_ui::prelude::*;  // Shared UI components

// ✅ Signal creation (NOT create_signal!)
#[component]
pub fn Counter(initial: i32) -> impl IntoView {
    let (count, set_count) = signal(initial);

    let increment = move |_| *set_count.write() += 1;
    let decrement = move |_| *set_count.write() -= 1;

    view! {
        <div class="counter">
            <button on:click=decrement>"-1"</button>
            <span>{count}</span>
            <button on:click=increment>"+1"</button>
        </div>
    }
}

// ✅ Global State Management (NO prop-drilling!)
#[component]
pub fn AppRoot() -> impl IntoView {
    // Provide state globally at the root
    let (user_session, set_user_session) = signal(None::<UserSession>);
    provide_context((user_session, set_user_session));
    
    view! { <MainRouter /> }
}

// ✅ Resource for async data (calls REST API, NOT gRPC!)
#[component]
pub fn UserList() -> impl IntoView {
    let users = Resource::new(
        || (),
        |_| async move {
            gloo_net::http::Request::get("/api/v1/users")
                .send().await?.json::<Vec<User>>().await
        }
    );

    view! {
        <Suspense fallback=|| view! { <Loading /> }>
            {move || users.get().map(|result| match result {
                Ok(users) => view! { <UserTable users=users /> }.into_any(),
                Err(e) => view! { <Error message=e.to_string() /> }.into_any(),
            })}
        </Suspense>
    }
}

// ✅ Main mount (CSR)
pub fn main() {
    console_error_panic_hook::set_once();
    leptos::mount::mount_to_body(App);
}
```

---

## 🎨 Formatting & Linting (FE crates)

Dua hal yang **WAJIB** dipahami sebelum menyentuh crate FE
(`perlengkapan-microfrontend`, `portal-microfrontend`):

### 1. `view!` diformat MANUAL — leptosfmt DIHAPUS (2026-07-19)

`cargo fmt` (rustfmt) **tidak** masuk ke dalam token-tree makro, jadi isi
`view! { … }` tak tersentuh. Dulu celah itu ditutup **leptosfmt** (`0.1.33`) via
autofix bot. **Itu sudah dihapus dari `autofix.yml`** — isi `view!` sekarang
diformat tangan.

> 🚨 **Alasan penghapusan: leptosfmt MERUSAK markup secara SENYAP.** Ia
> mem-parse isi `view!` sebagai markup, sehingga **memotong ekspresi atribut di
> `>` pertama**. File `antarmuka/portal/src/features/admin/users.rs` dirusak
> **dua kali** dengan pola sama:
>
> ```rust
> // sebelum
> disabled=move || page.get() >= total_pages.get()
> class="px-3 py-1 …"
> // sesudah leptosfmt
> disabled=move || page.get()   // u32, bukan bool
> >                             // tag close liar
> = total_pages.get()           // jadi TEXT CHILD tombol
> class=
> "px-3 py-1 …"                 // juga text child
> ```
>
> **Yang membuatnya berbahaya: hasilnya TETAP KOMPILASI** (terverifikasi
> `cargo check -p portal-microfrontend --target wasm32-unknown-unknown` = exit 0).
> Tak ada gate kompilasi yang bisa menangkapnya — yang ter-deploy adalah tombol
> dengan teks sampah dan state `disabled` salah. Ini **lebih buruk** daripada
> build error. Hanya e2e yang meng-assert paginasi yang bisa menangkapnya.
>
> Karena leptosfmt tak pernah jadi gate, menghapusnya **tidak menghilangkan
> jaminan apa pun**.

**Aturan yang tetap berlaku (agar aman untuk formatter/tool apa pun):**

1. **JANGAN taruh operator perbandingan (`>`, `<`, `>=`, `<=`) di posisi
   atribut `view!`.** Ekstrak ke `Memo` di atas `view!`:

   ```rust
   let on_last_page = Memo::new(move |_| page.get() >= total_pages.get());
   // …
   <button disabled=on_last_page class="…">
   ```

   Ini pola yang dipakai `users.rs` sekarang.
2. **JANGAN taruh komentar non-doc `//` di dalam / tepat setelah blok kode
   `{ … }` di dalam `view!`.** leptosfmt memakai fork prettyplease yang tak
   mendukung komentar di code-block → output **non-idempoten** (~17 file
   berosilasi). Relevan lagi bila suatu saat formatter `view!` dihidupkan ulang.

### 2. FE crates di-**exclude** dari `cargo fix` / `clippy --fix`

Crate FE bersifat **dual-cfg**: kode browser `#[cfg(target_arch = "wasm32")]` +
~189 stub host `#[cfg(not(target_arch = "wasm32"))]`. `cargo fix`/`clippy --fix`
hanya mengevaluasi **satu** konfigurasi cfg dan membuang yang ter-gate ke cfg lain
sebagai "dead" → merusak (pernah membobol PR #526). Maka autofix bot **meng-exclude**
kedua crate FE dari kedua fixer itu (`--exclude perlengkapan-microfrontend
--exclude portal-microfrontend`; lihat `.github/workflows/autofix.yml`). **Lint FE
diperbaiki MANUAL secara cfg-aware** — cfg-gate import wasm-only; pakai
`#[cfg_attr(not(target_arch = "wasm32"), allow(unused_variables))]` pada binding
wasm-only; **JANGAN** `_`-prefix nama yang di-bind closure/PropsBuilder Leptos.
Gate clippy di `ci.yml` tetap menjaring lint FE (di target wasm32, `--all-features`).

---

## ⚡ Performance Optimization Patterns

### WASM Optimization (Trunk & Cargo)

- **Code splitting**: Gunakan *lazy loading* pada *routes* untuk memperkecil ukuran *bundle* awal.
- **Compression**: Gunakan kompresi gzip/brotli untuk *production builds*.
- **Tree shaking**: Singkirkan *unused code*.

**Konfigurasi `Trunk.toml` Standar:**

```toml
[tools]
wasm-bindgen = "0.2"
wasm-opt = ['-O3', '--enable-bulk-memory']
tailwindcss = "3.3.5"   # WAJIB dipin — lihat aturan di bawah

[build]
release = true
```

**ATURAN: tiap tool yang diunduh trunk WAJIB dipin di `[tools]` DAN di-pre-seed
di Dockerfile.** Trunk mengunduh binari tool-nya (tailwindcss, wasm-bindgen,
wasm-opt) dari GitHub releases **sekali-tembak tanpa retry**, dan untuk
tailwindcss itu terjadi di *asset pipeline* — yaitu SETELAH kompilasi wasm
~10 menit. Satu koneksi putus membuang seluruh build (insiden nyata: CI run
30778634989/30778635010, `failed downloading release archive / client error
(SendRequest)`).

Mekanismenya (`trunk/src/tools.rs:338-348`): trunk memeriksa
`~/.cache/trunk/{nama}-{versi}/{nama}` dan **melewati unduhan sepenuhnya bila
file itu ada & executable** — tanpa verifikasi checksum. Jadi pre-seed di
Dockerfile mematikan ketergantungan jaringan itu:

```dockerfile
RUN mkdir -p /root/.cache/trunk/tailwindcss-3.3.5 && \
    curl -fsSL --retry 5 --retry-delay 2 --retry-all-errors \
      -o /root/.cache/trunk/tailwindcss-3.3.5/tailwindcss \
      https://github.com/.../v3.3.5/tailwindcss-linux-x64 && \
    chmod +x /root/.cache/trunk/tailwindcss-3.3.5/tailwindcss
```

Versi di `[tools]` dan versi di path cache **harus sama** — kalau tidak, trunk
mencari direktori lain dan mengunduh lagi (diam-diam kembali rapuh). Tanpa pin,
versinya = default trunk yang berubah senyap saat trunk di-bump.

Ini insiden ke-4 dari kelas yang sama (#114 tag `nightly` mengambang, #711
actionlint via GitHub API, plugin Blade bertag mengambang). Pola umumnya:
**jangan pernah menggantungkan build pada unduhan jaringan tanpa pin + retry.**

### Signal Reactivity Best Practices

Gunakan Leptos 0.8.x *signal API* untuk reaktivitas yang efisien:

```rust
use leptos::prelude::*;

// ✅ Gunakan signal() untuk reaktivitas pasif
let (count, set_count) = signal(0);

// ✅ Gunakan derived signal untuk computed values
let doubled = move || *count.read() * 2;

// ❌ Hindari create_signal() iterasi lama
// let (count, set_count) = create_signal(0);
```

### Debouncing untuk User Input

Untuk *input* pencarian yang memicu panggilan API mahal, gunakan *debouncing*:

```rust
use leptos::prelude::*;

let (search_query, set_search_query) = signal(String::new());

// Debounced search - hanya trigger setelah user berhenti mengetik
let debounced_search = Memo::new(move |_| {
    // Implement debouncing logic (menggunakan timer dari gloo-timers)
    search_query.read().clone()
});
```

### Jawaban basi tak boleh menimpa yang baru (`LatestOnly`) — WAJIB

Pemuat yang berjalan ulang tiap filter/halaman/pencarian/id di URL berubah
(`Effect::new` + `spawn_local`) membiarkan beberapa permintaan tumpang tindih, dan
jawaban HTTP **tidak** tiba menurut urutan pertanyaannya: yang tiba **paling akhir**
menang, bukan yang ditanyakan paling akhir.

Terukur di staging (2026-11-06), daftar Bank Aset: pencarian `E2E-` di 624.533 baris
memakan ±10 detik dan halaman mengirimnya **dua kali** (ketukan + "Terapkan"). Jawaban
kedua tiba setelah jawaban filter "Rusak Ringan" lalu menimpanya — dropdown bertuliskan
Rusak Ringan, tabel berisi lima aset *Baik* (4 dari 12 percobaan). Hijau di CI karena
database kosong menjawab dalam milidetik.

```rust
use lib_ui::hooks::LatestOnly;

let latest = LatestOnly::new();               // sekali per pemuat, di badan komponen
Effect::new(move |_| {
    let filter = baca_filter();               // pembacaan reaktif
    let ticket = latest.ticket();             // SAAT permintaan dimulai — sebelum `return` dini
    spawn_local(async move {
        let hasil = fetch(&filter).await;
        if !latest.is_current(ticket) {       // ada permintaan yang lebih baru
            return;                           // jawabannya yang berlaku; jangan sentuh sinyal apa pun
        }
        terbitkan(hasil);                     // termasuk `set_loading.set(false)`
    });
});
```

- Ambil tiket di **awal** efek, sebelum cabang `return` dini (id kosong, mode bukan
  edit): cabang itu pun harus membatalkan jawaban yang masih tertunda.
- Yang tersisih kembali **sebelum** menyentuh sinyal apa pun, termasuk `loading`.
- Efek **aksi** (penghitung `*_trigger` yang menjalankan mutasi) dikecualikan: permintaan
  yang sudah tercatat di server harus tetap melaporkan hasilnya.
- Ditegakkan `infra/scripts/check-fe-reactive-loaders-guarded.py` (CI): efek yang
  membaca sinyal selain `reload_tick` lalu menerbitkan sesudah `.await` wajib memuat
  `.is_current(`. Spesifikasi e2e `a slow answer to an older search cannot overwrite the
  newer kondisi filter` menahan jawaban pencarian 3 detik agar urutan buruknya pasti terjadi
  secepat apa pun server.

---

## 🧪 Testing Strategy (Frontend)

- **E2E Testing**: Gunakan Playwright untuk menguji seluruh alur pengguna (user flows) di antarmuka web, termasuk penanganan CAPTCHA jika diperlukan.
- **Komponen**: Uji *logic* statis secara independen. Hindari menempatkan *business logic* kompleks di dalam komponen antarmuka.
- **Halaman daftar/riwayat/audit: uji ISI-nya, bukan hanya akses dan judul.** Halaman Audit Log admin kosong
  *menurut rancangan* (membaca dua tabel yang tak pernah ditulis) dan tetap hijau, karena spec hanya menanyakan
  siapa yang boleh membukanya. Spec harus membuat satu peristiwa nyata lewat API lalu menegaskan barisnya muncul;
  sebelum menyebut halaman riwayat "benar", cari **penulis** tabel sumbernya (`grep "INSERT INTO <tabel>"`).
- **Opsi dropdown filter diturunkan dari data** (`GET /audit/facets`), bukan daftar tulis-tangan: daftar lama
  menawarkan `bank_aset`/`login` yang tak pernah tercatat dan melewatkan `tiket`/`pengajuan_satker` yang ada.
  Spec-nya memilih tiap opsi dan menegaskan **setidaknya satu baris**, semuanya membawa nilai itu.
- **Kolom tanggal memakai `lib_ui::components::DateInput`** (teks berformat HH/BB/TTTT dengan tombol kalender; nilainya tetap ISO `YYYY-MM-DD`). `<input type="date">` bawaan mengikuti locale browser — browser berbahasa Inggris menampilkan `MM/DD/YYYY`, yang di formulir berisi tenggat adalah bahaya, bukan kosmetik. Spec Playwright mengisinya dengan `HH/BB/TTTT` (`getByTestId(...).fill("31/12/2026")`).
- **Filter tanggal dikirim sebagai instan RFC 3339** (awal/akhir hari di zona pemirsa);
  `YYYY-MM-DD` polos diabaikan server tanpa error dan terbaca "filter diterapkan" padahal semua baris tampil.

---

## 📋 Common Tasks

> **Catatan:** sebagian contoh di bawah masih menampilkan layout transisi `perlengkapan`
> (`pages/`, `src/api/<modul>.rs`) yang sedang dimigrasi. **Kode baru ikut feature-first**
> (`features/<domain>/{page,api,state}.rs`, lihat "Struktur feature-first (F0-B)" di atas).

### 1. Add a new MFE route with auth guard

Place the route's view component in its feature module
(`src/features/<domain>/`, see "Struktur feature-first" above), then wire it in
the router. Both Portal and Perlengkapan MFE use `leptos_router` with parent-route
layouts as guards (Next.js-style `layout.tsx`). The shape:

```rust
// In `src/lib.rs` of the MFE:
<ParentRoute path=path!("/") view=AuthenticatedLayout>
    <Route path=path!("/dashboard") view=DashboardHome />
    // ↑ AuthenticatedLayout reads UserSession from context, redirects
    //   to /login if absent — childless routes get the guard for free.
</ParentRoute>

<ParentRoute path=path!("/admin") view=AdminLayout>
    <Route path=path!("/workflow") view=WorkflowConfigManagement />
    // ↑ AdminLayout asserts is_admin() — non-admins get a "Forbidden"
    //   page rather than the child view.
</ParentRoute>
```

For a route that needs **session context** to render (e.g. derive
NIP/name from the JWT instead of receiving as a prop), use a wrapper
component that reads `expect_context::<ReadSignal<Option<UserSession>>>()`
(the same value the guards in `components/guards.rs` check) and passes what
the page needs as props. Never hard-code an identity in the route.

### 2. Consume a new backend endpoint

The fetch flow is the same across both MFEs:

1. **Client function** in `src/api/<modul>.rs` — gate the
   `wasm32` body with `#[cfg(target_arch = "wasm32")]` and provide a
   stub for the non-wasm build so `cargo check` from `tests/` etc.
   still type-checks. Pattern:

   ```rust
   #[cfg(target_arch = "wasm32")]
   pub async fn fetch_thing(id: &str) -> Result<ApiResponse<Thing>, AppError> {
       use crate::api::client::get_auth_token;
       use gloo_net::http::Request;
       let url = format!("{}/things/{}", API_BASE, id);
       let token = get_auth_token().ok_or_else(|| AppError::Auth("…".into()))?;
       let resp = Request::get(&url)
           .header("Authorization", &format!("Bearer {}", token))
           .send().await?;
       if !resp.ok() { return Err(/* HTTP error */); }
       resp.json::<ApiResponse<Thing>>().await.map_err(|e| /* … */)
   }

   #[cfg(not(target_arch = "wasm32"))]
   pub async fn fetch_thing(_id: &str) -> Result<ApiResponse<Thing>, AppError> {
       Err(AppError::Unknown("Server-side stub".into()))
   }
   ```

2. **Caching** — for read-heavy endpoints prefer
   `leptos_fetch::QueryClient::local_resource` so re-renders hit cache
   instead of refetching. See
   `pages/workflow/config_management.rs` for the convention.

3. **POST/PUT/DELETE** — surface backend's structured error: read the
   response body on non-2xx and bubble up via `AppError::Unknown(format!("HTTP {}: {}", status, body))`
   so the user sees the actual reason, not just "500".

4. **Response DTO nullability WAJIB cermin backend.** Kalau field di model
   backend `Option<T>`, di DTO FE **harus** `Option<T>` juga. Kalau ragu,
   pilih `Option`.

   Alasannya bukan gaya, tapi radius kerusakannya: serde gagal pada
   **SELURUH** respons begitu satu field required menerima `null`. Satu kolom
   audit yang null mengosongkan **seluruh halaman**, padahal API-nya
   sehat — halaman tampak "tidak ada data", bukan error.

   Kejadian nyata (2026-07-19): `IzinPemakaianBmn.created_by`/`created_by_nama`
   ditulis `String` di FE padahal backend `Option<Uuid>`/`Option<String>` dan
   skema-nya nullable. Seed e2e tidak mengisi kolom itu → daftar Pemakaian BMN
   **kosong total** di browser. Semua field audit tetangganya
   (`approved_by`/`revoked_by`/`updated_by`) sudah `Option` — dua ini
   satu-satunya yang luput. Ironisnya keduanya **tidak pernah dibaca** UI;
   mereka ada murni untuk deserialisasi, lalu justru mematahkannya.

   **Kenapa tidak ada gerbang yang menangkap ini:** `cargo check` hijau (tipe
   FE konsisten dengan dirinya sendiri), `cargo check` backend hijau, dan spec
   e2e yang memanggil endpoint via `request.get()` juga hijau — karena ia
   membaca `body.data.map(r => r.id)` sebagai JSON mentah, tak pernah lewat
   struct Rust FE. Jadi drift ini **tak terlihat oleh kedua compiler maupun
   tes API**. Satu-satunya yang menangkapnya = spec yang membuka halamannya
   di browser.

   Sapuan pembanding FE↔BE ada di riwayat sesi (bandingkan optionality per
   field untuk struct bernama sama di `antarmuka/*/src/api/*.rs` vs
   `layanan/*/src/**`). Ditegakkan oleh
   `infra/scripts/check-fe-be-dto-drift.py` (**BLOCKING**, job *Enforce Repo
   Invariants*).

   Perbaikan struktural yang lebih tuntas (belum dikerjakan): pindahkan DTO
   respons ke `lib/perlengkapan` yang sudah WASM-safe dan pakai **tipe yang
   sama** di kedua sisi, seperti `lib_perlengkapan::response::PaginatedResponse`
   — kalau tipenya satu, drift-nya mustahil.

5. **Nama parameter query WAJIB sama persis dengan field `Query<T>` backend.**
   Sebelumnya di sini tertulis bahwa arah `Request`/`Query` "aman" karena FE
   selalu mengirim nilai. **Itu salah**, dan cara gagalnya justru lebih senyap
   daripada arah respons: serde **membuang** kunci query yang tak dikenal, jadi
   parameter yang salah nama tidak menghasilkan 400, tidak menghasilkan error
   deserialisasi, dan **tidak menghasilkan sinyal apa pun** — hanya 200 dengan
   filternya diam-diam diabaikan.

   Kejadian nyata (2026-08-31): `GET /pakaian-dinas/spesifikasi` menyempitkan
   daftar per jenis. Backend menamai parameternya `jenis_id`; kedua pemanggil
   FE sejak awal mengirim `jenis_pakaian_dinas_id` (nama kolomnya, dan nama
   field di DTO create). Akibatnya laci master menampilkan spesifikasi milik
   jenis lain, dan **picker di form pengajuan menawarkan baris Toga saat
   operator memilih PDH** — ke dalam campaign yang membekukan apa pun yang
   dipilih. Status 200, amplop JSON benar, dan kedua `cargo check` hijau karena
   dua nama itu hidup di crate berbeda yang tak pernah bertemu di batas tipe.

   Penjaganya `infra/scripts/check-fe-query-params-reach-backend.py`
   (**BLOCKING**, job *Enforce Repo Invariants*): ia menurunkan setiap kunci
   query yang bisa dibaca backend (struct di balik ekstraktor `Query<...>`,
   mengikuti `serde(flatten)` dan menghormati `serde(rename)`) dan setiap nama
   parameter yang dirangkai FE ke dalam URL, lalu menggagalkan yang tak
   berpasangan. Ia memindai **seluruh pohon FE**, bukan `src/api/`: portal
   menaruh kliennya di `src/utils/authenc_api.rs`, jadi cakupan per-direktori
   akan meliput perlengkapan saja — kegagalan cakupan-tulis-tangan yang sama
   yang justru ingin dicegah penjaga ini. Ia juga memisahkan query string dari
   **body form**: `"grant_type=…&code=…"` yang di-POST bursa token OAuth
   terlihat identik dengan query string, jadi literal hanya dihitung bila
   memuat `?` atau diawali `&` (bentuk *append*, yang justru bentuk bug di
   atas). Yang **tidak** ia periksa: apakah parameter itu milik struct di
   balik path tersebut — memasangkan URL→rute→handler butuh tabel rute diparse
   dan path FE yang dirangkai saat runtime diselesaikan, dan turunan yang salah
   lebih buruk daripada tidak ada (lihat memori
   `project_gate_scope_must_be_derived`). Bentuk union tidak punya false
   positive dan tetap menangkap kasus di atas.

   **Uji filter sebagai filter, bukan sebagai nama.** Tes yang hanya membaca
   ulang daftar akan lulus: baris yang dicari MEMANG ada di respons yang tak
   terfilter, bersama baris yang seharusnya tidak ada. Asersi yang benar
   membuat dua induk dengan satu anak masing-masing lalu menuntut respons
   memuat yang satu dan **tidak** memuat yang lain
   (`pakaian_dinas_spesifikasi_filter_test.rs`).

### 3. Run a single MFE locally

```bash
# Portal (default port 8080)
cd antarmuka/portal && trunk serve --open

# Perlengkapan (different port to coexist with Portal)
cd antarmuka/perlengkapan && trunk serve --port 8082

# Or both at once via docker-compose (recommended for cross-MFE flows):
docker-compose up portal-mfe perlengkapan-mfe
```

`trunk serve` watches `index.html` + Rust sources and re-builds on
change. For backend-dependent pages you need the matching `layanan/*`
service running — easiest path is docker-compose so DB + Authenc +
Perlengkapan are all wired up.

To test cross-MFE token sync manually:
1. Login on Portal tab → confirm `auth_token` set in DevTools →
   Application → Local Storage.
2. Open Perlengkapan in a separate tab same origin → confirm session
   loads without re-auth.
3. Hit logout on Portal → Perlengkapan tab should redirect within
   ~2 seconds via the `logout_event` listener.

---

## 🔐 Secret Boundary (Frontend NEVER Touches Secreton)

- Frontend Leptos **TIDAK** memanggil Secreton (gRPC/HTTP) langsung. Semua secret hidup di server-side (backend Rust / authenc / Secreton).
- `config.json` runtime (di-generate `entrypoint.sh` saat container start) hanya berisi **URL public** (`PORTAL_URL`, `AUTHENC_URL`, `API_URL`) — bukan secret.
- JWT token user disimpan di `localStorage` (key `auth_token`, canonical), dikirim ke backend di header `Authorization: Bearer <token>`. Tidak ada API key client-side.
- Saat `secretonAuth.enabled=true` di Helm: pod portal & perlengkapan **TIDAK** punya projected SA token Secreton (tidak butuh — frontend tidak fetch secret).
- CSP `connect-src` dibatasi ke domain backend resmi (`https://*.kejaksaan.go.id`) — set via `values.yaml` `portal.csp.connectSrc`.
