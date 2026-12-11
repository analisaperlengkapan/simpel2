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

Kebutuhan nyata: rilis pertama hanya membuka modul Pakaian Dinas; modul lain
masih dalam pengembangan dan tidak boleh terlihat oleh role operasional.
Administrator memperluasnya per role lewat halaman admin seiring modul siap.
Apa yang dilihat tiap role adalah **data** (diatur administrator di
database), bukan konstanta di kode.

## Keputusan

1. Tambahkan katalog `Feature` di `lib_core::authz` — satu entri per
   permukaan aplikasi (menu/halaman), terpisah dari `Capability`.
2. Bawaan di kode: admin = semua fitur (agar matriks selalu terjangkau);
   **role lain = tanpa menu**. Role yang tidak punya baris, termasuk role yang
   tidak ada di katalog, tidak melihat apa pun sampai diberi.
3. Isi per role disimpan di `perlengkapan.rbac_role_features` (V024). Migrasi
   seed V027 memberi empat fitur Pakaian Dinas (`PAKAIAN_DINAS_FEATURES`) ke
   `operator_satker`, `validator_satker`, `approver_satker` dan
   `validator_wilayah`, dan **semua fitur bisnis** (tanpa halaman admin) ke
   `validator_pusat` agar validator pusat dapat menguji seluruh aplikasi
   selama modul lain diuji (`ON CONFLICT DO NOTHING`, tidak menimpa simpanan
   administrator). Administrator memperluas atau mempersempitnya per role dari
   matriks. Tanpa baris = bawaan kode (nol untuk non-admin); array kosong =
   sengaja tanpa fitur. Tes menjaga kedua daftar seed SQL tetap sama dengan
   `PAKAIAN_DINAS_FEATURES` dan dengan "semua fitur non-admin".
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
   keadaan menaikkannya. Baris seed berada di revisi 0 seperti bawaan.
   "Kembalikan ke bawaan" menghapus baris sehingga role itu kembali ke bawaan
   kode, yaitu **tanpa menu** untuk non-admin, bukan ke isi seed.
5. Sidebar dan `FeatureGate` (pembungkus rute terautentikasi) memakai
   jawaban yang sama; deep link ke halaman yang tidak di-grant ditolak.
   Karena bawaan non-admin kosong, browser tidak boleh menyimpulkan "tidak
   diberi" sebelum `GET /authz/features` menjawab: `FeatureGate` menunggu
   (panel "Memuat akses...") sampai jawaban datang, dan bila permintaan
   gagal tetap menolak (gagal-tertutup) alih-alih menunggu selamanya.
6. Halaman admin tidak pernah bisa di-grant ke role non-admin: server
   membuangnya saat menyimpan, dan `AdminLayout` tetap mensyaratkan
   `Capability::Administer`. Minimal satu role admin harus mempertahankan
   fitur Otorisasi agar instalasi tidak mengunci dirinya sendiri.

## Konsekuensi

- Modul baru bisa disembunyikan/dibuka tanpa deploy; role baru otomatis
  aman (tidak melihat apa pun sampai diberi).
- Role di luar lima yang di-seed tidak lagi mendapat Pakaian Dinas secara
  otomatis; administrator memberinya dari matriks bila perlu.
- Reset sebuah role membuatnya tanpa menu, bukan kembali ke seed.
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
