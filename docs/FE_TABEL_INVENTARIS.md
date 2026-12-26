# Inventaris tabel dan daftar: pencarian dan ekspor

Aturan: `antarmuka/AGENTS.md` → "Tabel dan daftar: pencarian dan ekspor". Setiap tabel atau daftar baris data
punya kotak pencarian dan tombol ekspor Excel, CSV, PDF di atasnya. Tabel lama dibawa memenuhi aturan ini
bertahap, satu modul per PR; tabel baru atau yang disentuh perubahan memenuhinya di PR yang sama.

Komponen standar: `lib_ui::components::data_table`. Komponen tabel lama (`components::display::Table`,
`components::data_table_v2`) tak punya pengguna dan akan digantikan.
Sudah ada: `TableSearch`/`SearchBox`/`SearchEmpty` (pencarian), `ExportBar`/`TabelEkspor` (Excel, CSV, PDF), dan `TableToolbar`/`BarisTabel` (keduanya sekaligus untuk tabel baca-saja). Menyusul: `DataTable<T>` yang juga menggambar tabelnya.

Perombakan tampilan Desember 2026 menyentuh hampir semua tabel, tetapi hanya mengganti kelasnya (`tabel`), bukan
cara datanya dimuat. Tabel berhalaman dari server tidak diberi ekspor di perubahan itu: berkasnya harus dibuat di
server dengan saringan yang sama, dan endpoint-nya belum ada. Baris yang tertulis **belum** di bawah tetap berlaku.

Daftar di bawah dibuat dari `grep -rn '<table' antarmuka/perlengkapan/src antarmuka/portal/src lib/ui/src`
(42 tag; nomor baris bisa bergeser). Kolom **Jenis** dan **Mode** diisi saat modul itu diaudit:

- **Mode** `klien` = seluruh data sudah dimuat (pencarian disaring di browser); `server` = data berhalaman
  (pencarian dan ekspor di server dengan parameter `q` yang sama; **jangan** menyaring satu halaman di browser).
- **Jenis** `data` = daftar rekaman (wajib); `matriks`/`panel` = bukan daftar rekaman (boleh dikecualikan, tulis
  alasannya di kolom Catatan).

| Tabel | Jenis | Mode | Pencarian | Ekspor (Excel/CSV/PDF) |
|---|---|---|---|---|
| `perlengkapan: components/admin_roles.rs` (matriks Otorisasi role × fitur) | matriks | — | dikecualikan | dikecualikan. Ini layar konfigurasi (daftar centang per role), bukan daftar rekaman yang dicari/diekspor; daftar role sudah dikelompokkan dan setiap role dibuka satu per satu |
| `perlengkapan: components/pakaian_dinas_pengisian.rs` (pengisian ukuran) | data | klien | **ya** (PR #1180) | **ya**: Excel, CSV, PDF (cetak) lewat `ExportBar` (PR-1); templat Excel unduh/unggah terpisah (#1179) |
| `perlengkapan: components/analisis_list.rs` (daftar analisis) | data | **server** (20 per halaman) | belum | belum. Menunggu pencarian dan ekspor dari server |
| `perlengkapan: components/helpdesk.rs:318` | ? | ? | belum | belum |
| `perlengkapan: components/kebutuhan_bmn_detail.rs:356` (satker pada pengajuan) | data | klien (satker ikut jawaban detail) | **ya**: nama satker, kata status (PR-3) | **ya**: Excel, CSV, PDF lewat `TableToolbar`; Prioritas ditulis sebagai angka |
| `perlengkapan: components/kebutuhan_bmn_list.rs:243` (daftar pengajuan) | data | **server** (20 per halaman) | **ya**, di server (`search`, ditunda 300 ms) | belum. Menunggu PR mode server: berkas dari server dengan filter tahun, status, dan `search` yang sama |
| `perlengkapan: components/kebutuhan_bmn_satker.rs:1086` (analisis per barang) | data | klien | **ya**: nama barang, teks rekomendasi (PR-3) | **ya**: Excel, CSV, PDF lewat `TableToolbar`; Diminta, Existing, Gap angka (Gap tanpa "+"). Daftar aset di laci tiap baris tak ikut dicari maupun diekspor |
| `perlengkapan: components/kebutuhan_bmn_satker.rs:1250` (rekap per eselon) | panel | — | dikecualikan | dikecualikan. Rekap MySIMKARI beberapa baris (satu per eselon), bukan daftar rekaman; angkanya sudah ada di kartu ringkasan |
| `perlengkapan: components/kebutuhan_bmn_satker.rs:1291` (rekap per golongan) | panel | — | dikecualikan | dikecualikan, alasan sama dengan rekap per eselon di atasnya |
| `perlengkapan: components/kebutuhan_bmn_satker.rs:842` (daftar barang) | data | klien (semua halaman barang dimuat dulu; server hanya memberi 20 per halaman) | **ya**: nama, kode, satuan, alasan (PR-3) | **ya**: Excel, CSV, PDF lewat `TableToolbar`; "5 unit" dipecah menjadi Jumlah dan Satuan, Jumlah, Disetujui, Prioritas ditulis sebagai angka |
| `perlengkapan: components/laporan_kebutuhan_bmn.rs:262` | data | klien (rekap termuat penuh menurut filter) | belum | Excel dan PDF dari server sudah ada (tombol di halaman, dengan filter tahun dan status); belum ada CSV dan pencarian. Dilengkapi bersama PR mode server supaya satu halaman tak punya dua perangkat ekspor |
| `perlengkapan: components/pakaian_dinas_jenis_list.rs:302` | data | **server** (20 per halaman) | belum | belum. Menunggu PR mode server: parameter `q` di `GET /pakaian-dinas/jenis`, berkas dari server, dan catatan audit |
| `perlengkapan: components/pakaian_dinas_laporan.rs:1089` (daftar pegawai) | data | **server** (20 per halaman) | belum | Excel dan PDF dari server sudah ada (tombol Cetak di halaman); belum ada CSV dan parameter `q`. Menunggu PR mode server |
| `perlengkapan: components/pakaian_dinas_laporan.rs:901` (rekap ukuran) | matriks | — | dikecualikan | dikecualikan. Satu tabel kecil per grup pakaian (laki-laki, perempuan, jumlah × ukuran), bukan daftar rekaman, tak ada yang dicari; seluruh laporan sudah punya Excel dan PDF dari server dengan filter yang sama |
| `perlengkapan: components/pakaian_dinas_progres.rs:213` (wilayah) | data | klien (seluruh wilayah termuat) | **ya**: nama wilayah (PR-2) | **ya**: Excel, CSV, PDF lewat `TableToolbar`, semua wilayah yang cocok termasuk yang terlipat; kolom angka ditulis sebagai angka di Excel. Daftar "Satker paling tertinggal" di bawahnya adalah panel peringkat pendek (`<ul>`), bukan daftar lengkap: yang lengkap ada di halaman satker dan pengisian |
| `perlengkapan: components/pemakaian_bmn_monitoring.rs` (daftar pemakaian) | data | **server** (berhalaman) | belum | belum. Menunggu pencarian dan ekspor dari server |
| `perlengkapan: components/pemakaian_bmn_monitoring.rs` (izin yang berakhir dalam 30 hari; riwayat pemakaian) | data | klien | belum | belum |
| `perlengkapan: pages/admin/audit_page.rs:388` (Audit Log admin + Aktivitas Saya) | data | **server** (25 per halaman) | **ya**: kotak "Pencarian bebas" (`q` di server: ringkasan, nama aksi, pengguna) + filter modul/entitas/aksi/tanggal | belum. Audit berhalaman dan lintas modul; ekspor harus memakai filter yang sama di server (bukan satu halaman di browser). Butuh endpoint ekspor `/audit` lebih dulu |
| `perlengkapan: pages/admin/master_data_page.rs:431` | ? | ? | belum | belum |
| `perlengkapan: pages/admin/sync_status_page.rs:232` | ? | ? | belum | belum |
| `perlengkapan: pages/bank_aset/dashboard_page.rs:316` | ? | ? | belum | belum |
| `perlengkapan: pages/bank_aset/list_page.rs:531` | ? | ? | belum | belum |
| `perlengkapan: pages/bank_aset/sebaran_page.rs:172` | ? | ? | belum | belum |
| `perlengkapan: pages/bank_aset/sebaran_page.rs:343` | ? | ? | belum | belum |
| `perlengkapan: pages/dashboard_panels.rs:176` | ? | ? | belum | belum |
| `perlengkapan: pages/pakaian_dinas/spesifikasi_page.rs:298` | data | klien (semua halaman dimuat sebelum tabel tampil) | **ya**: nama, grup, gender, keterangan (PR-2) | **ya**: Excel, CSV, PDF lewat `TableToolbar`; kolom Gambar dan Aksi bukan teks sehingga tak ikut. Subspesifikasi dimuat saat baris dibuka, jadi tak ikut dicari maupun diekspor |
| `perlengkapan: pages/pemakaian_bmn/detail_page.rs:375` | ? | ? | belum | belum |
| `perlengkapan: pages/pemakaian_bmn/list_page.rs:438` | ? | ? | belum | belum |
| `perlengkapan: pages/penghapusan_bmn/detail_page.rs:307` | ? | ? | belum | belum |
| `perlengkapan: pages/penghapusan_bmn/list_page.rs:462` | ? | ? | belum | belum |
| `perlengkapan: pages/workflow/config_management.rs:244` | ? | ? | belum | belum |
| `perlengkapan: pages/workflow/config/role_matrix.rs:81` | ? | ? | belum | belum |
| `perlengkapan: pages/workflow/config/transition_matrix.rs:92` | ? | ? | belum | belum |
| `perlengkapan: pages/workflow/monitoring.rs` (berkas aktif) | data | klien (semua berkas termuat) | **ya**: satuan kerja dan tahap | **ya**: Excel, CSV, PDF lewat `TableToolbar` |
| `portal: features/admin/audit.rs` (jejak audit) | data | **server** (berhalaman) | **ya**, di server: akun dan jenis tindakan | belum. Menunggu ekspor dari server dengan saringan yang sama |
| `portal: features/admin/clients.rs` (klien OAuth2) | data | klien (semua klien termuat) | **ya**: ID dan nama klien | **ya**: Excel, CSV, PDF lewat `TableToolbar` |
| `portal: features/admin/users.rs` (pengguna) | data | **server** (berhalaman) | **ya**, di server: nama, NIP, email | belum. Menunggu ekspor dari server dengan pencarian yang sama |
| `lib/ui: components/dashboard.rs:551` | ? | ? | belum | belum |
| `lib/ui: components/display.rs:33` | ? | ? | belum | belum |
| `lib/ui: components/display.rs:644` | ? | ? | belum | belum |
| `lib/ui: components/monitoring_dashboard.rs:270` | ? | ? | belum | belum |
