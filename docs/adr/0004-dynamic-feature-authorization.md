# ADR-0004: Otorisasi Fitur/Menu Dinamis per Role

- **Status**: Accepted
- **Date**: 2026-12-10
- **Deciders**: SIMPEL Perlengkapan
- **Technical context**: modul baru masih dalam pengembangan; menu yang belum siap tidak boleh terlihat untuk role operasional

## Konteks

`lib_core::authz::Capability` menjawab "boleh melakukan tindakan apa" dan
sengaja berupa tabel compile-time. Ia tidak menjawab pertanyaan lain yang
muncul saat modul bertambah: "layar/menu mana yang boleh dibuka role ini".
Sebelum ADR ini, jawaban kedua dihitung dari peran di sidebar dan dari
`AdminLayout`, sehingga setiap kali sebuah modul belum siap, perubahan harus
dilakukan di kode dan di-deploy.

Kebutuhan nyata: administrator dan `validator_pusat` melihat semua fitur;
role lain (validator wilayah, operator satker, dan role baru) cukup melihat
Pakaian Dinas sampai administrator membuka fitur lain lewat halaman admin.

## Keputusan

1. Tambahkan katalog `Feature` di `lib_core::authz` — satu entri per
   permukaan aplikasi (menu/halaman), terpisah dari `Capability`.
2. Tetapkan bawaan di kode: admin = semua fitur; `validator_pusat` = semua
   fitur bisnis (tanpa halaman admin); role lain = fitur Pakaian Dinas.
   Role yang tidak ada di katalog tetap mendapat bawaan Pakaian Dinas.
3. Simpan hanya **override** per role di `perlengkapan.rbac_role_features`
   (V024). Tanpa baris = pakai bawaan; array kosong = sengaja tanpa fitur.
4. Administrator mengeditnya di `/admin/roles` (`GET/PUT/DELETE
   /admin/rbac[/{role}]`). `GET /authz/features` mengembalikan fitur efektif
   pemanggil (gabungan semua role-nya). Setiap role membawa `revision`; simpan
   dan reset mengirim revisi yang menjadi dasar draft. Server membandingkannya
   di dalam transaksi yang sama dengan advisory lock dan menjawab `409` bila
   sudah berubah, sehingga dua editor tidak saling menimpa secara diam-diam.
   Revisi disimpan terpisah di `perlengkapan.rbac_role_revisions` (V026) agar
   bertahan setelah reset: reset menghapus override tetapi menaikkan revisi,
   jadi editor yang masih memegang revisi lama tetap ditolak. Tanpa baris
   revisi = bawaan kode dengan revisi 0; setiap simpan/reset yang mengubah
   keadaan menaikkannya.
5. Sidebar dan `FeatureGate` (pembungkus rute terautentikasi) memakai
   jawaban yang sama; deep link ke halaman yang tidak di-grant ditolak.
6. Halaman admin tidak pernah bisa di-grant ke role non-admin: server
   membuangnya saat menyimpan, dan `AdminLayout` tetap mensyaratkan
   `Capability::Administer`. Minimal satu role admin harus mempertahankan
   fitur Otorisasi agar instalasi tidak mengunci dirinya sendiri.

## Konsekuensi

- Modul baru bisa disembunyikan/dibuka tanpa deploy; role baru otomatis
  aman (hanya Pakaian Dinas).
- `Feature` **bukan** pengganti otorisasi data. Endpoint tetap memakai
  `Capability` dan scoping satker; matriks ini mengatur layar yang dibuka,
  bukan baris yang boleh dibaca.
- Satu query tambahan saat memuat sesi (`/authz/features`) dan saat admin
  membuka matriks; hasilnya di-cache di signal sampai sesi berubah. Setelah
  simpan/reset, halaman admin memakai handle refresh yang di-resolve saat
  setup, sehingga menu administrator yang mengubah grant-nya sendiri ikut
  berubah tanpa reload dan respons untuk sesi lama tetap diabaikan.
- Dua administrator yang membuka role yang sama tidak lagi saling menimpa:
  penyimpan kedua dari revisi lama mendapat konflik dan memuat ulang matriks.
  Revisi bertahan setelah reset, jadi simpan–reset–simpan ulang tidak membuka
  kembali revisi yang sudah basi.
- Menambah permukaan baru menuntut entri `Feature` + pemetaan path di
  `navigation::feature_for_path`; tanpa itu halaman dianggap selalu boleh
  dibuka.
