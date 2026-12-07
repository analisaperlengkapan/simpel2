# Panduan Pengguna SIMPEL - Operator Satker

## Daftar Isi

1. [Pengenalan](#pengenalan)
2. [Login dan Akses](#login-dan-akses)
3. [Kebutuhan BMN](#kebutuhan-bmn)
4. [Pakaian Dinas](#pakaian-dinas)
5. [Pemakaian BMN](#pemakaian-bmn)
6. [Penghapusan BMN](#penghapusan-bmn)
7. [FAQ](#faq)

---

## Pengenalan

SIMPEL (Sistem Informasi Manajemen Perlengkapan) adalah sistem untuk mengelola Barang Milik Negara (BMN) di lingkungan Kejaksaan RI.

**Peran Operator Satker:**

- Menginput kebutuhan BMN satker
- Mengajukan kebutuhan pakaian dinas pegawai
- Membuat izin pemakaian BMN
- Mengajukan penghapusan BMN

---

## Login dan Akses

### Cara Login

1. Buka browser dan akses https://simpel.kejaksaan.go.id
2. Klik tombol **"Login"**
3. Masukkan **NIP** dan **Password** Anda
4. Klik **"Masuk"**

### Lupa Password

1. Klik **"Lupa Password?"** di halaman login
2. Masukkan NIP Anda
3. Ikuti instruksi yang dikirim ke email Anda

### Dashboard

Setelah login, Anda akan melihat dashboard dengan:

- **Ringkasan**: Total pengajuan, status, dan notifikasi
- **Menu Utama**: Akses ke semua modul
- **Notifikasi**: Pemberitahuan terbaru

Angka pada dashboard selalu hanya untuk **satker Anda**; baris "Menampilkan: …" pada
panel filter menyebut satkernya. Anda tidak perlu (dan tidak dapat) memilih wilayah
atau satker lain, tetapi **Jenis Aset**, **Tahun Anggaran**, dan **periode perolehan**
tetap dapat dipakai untuk mempersempit angka.

---

## Kebutuhan BMN

### Mengajukan Kebutuhan BMN

**Langkah-langkah:**

1. **Buka Menu Kebutuhan BMN**
   - Klik **"Kebutuhan BMN"** di menu utama
   - Pilih **"Pengajuan Aktif"**

2. **Pilih Periode**
   - Pilih periode pengajuan yang sedang aktif
   - Klik **"Buat Pengajuan"**

3. **Input Data Kebutuhan**
   - Pilih jenis BMN yang dibutuhkan
   - Masukkan jumlah kebutuhan
   - Isi justifikasi kebutuhan (wajib)
   - Upload dokumen pendukung (surat permohonan, dll)

4. **Simpan Draft**
   - Klik **"Simpan Draft"** untuk menyimpan sementara
   - Anda dapat melanjutkan nanti

5. **Submit Pengajuan**
   - Pastikan semua data sudah lengkap
   - Klik **"Submit ke Validator Wilayah"**
   - Pengajuan tidak dapat diubah setelah disubmit

**Tips:**

- Pastikan justifikasi jelas dan lengkap
- Upload dokumen pendukung yang relevan
- Cek ketersediaan BMN existing di SIMAN sebelum mengajukan

### Melihat Status Pengajuan

1. Buka **"Kebutuhan BMN"** → **"Daftar Pengajuan"**
2. Status pengajuan:
   - **DRAFT**: Masih dalam proses input
   - **SUBMITTED**: Sudah disubmit, menunggu review
   - **REVIEWED_WILAYAH**: Sedang direview Validator Wilayah
   - **REVIEWED_PUSAT**: Sedang direview Validator Pusat
   - **APPROVED**: Disetujui
   - **REJECTED**: Ditolak

### Revisi Pengajuan

Jika pengajuan dikembalikan untuk revisi:

1. Buka pengajuan yang dikembalikan
2. Lihat catatan revisi dari validator
3. Perbaiki data sesuai catatan
4. Klik **"Submit Ulang"**

---

## Pakaian Dinas

### Mengajukan Kebutuhan Pakaian Dinas

**Langkah-langkah:**

1. **Buka Menu Pakaian Dinas**
   - Klik **"Pakaian Dinas"** di menu utama
   - Pilih periode yang aktif

2. **Input Ukuran Pegawai**
   - Sistem akan menampilkan daftar pegawai dari MySIMKARI
   - Daftar ini **dikunci per pengajuan**: validator pusat membekukannya saat
     membuat periode, dan halaman menampilkan tanggalnya dalam WIB ("Data
     pegawai dikunci per pengajuan ini: per <tanggal> WIB") — tanggal yang sama
     yang tercetak di header ekspor PDF/Excel. Pegawai yang pindah masuk atau keluar
     *setelah* tanggal itu tidak mengubah daftar periode tersebut — supaya semua
     pihak melihat daftar orang yang sama sepanjang periode berjalan.
   - Untuk mencari seseorang, ketik di kotak **"Cari nama, NIP, atau jabatan"**
     di atas tabel. Daftar langsung menyaring, tanpa tombol. Semua kata yang
     diketik harus ada (mis. `budi santoso` menemukan "Santoso Budi"), huruf
     besar atau kecil sama saja, dan NIP boleh diketik sebagian atau berspasi.
     Di sebelah kotak tertulis berapa yang cocok. Tekan **Esc** atau
     **"Hapus pencarian"** untuk kembali ke seluruh daftar. Pegawai yang sudah
     dikeluarkan ikut dicari supaya mudah dimasukkan kembali. Menyaring hanya
     menyembunyikan baris: ukuran yang sedang disimpan atau gagal disimpan di
     baris yang tersembunyi tidak hilang, dan hitungan "x dari y sudah diisi"
     tetap menghitung seluruh pegawai. Kolom ukuran tidak ikut dicari.
   - Pilih ukuran **langsung di kolom pada baris pegawai**; tidak ada tombol
     aksi per baris. Kolom yang tampil mengikuti pakaian yang diminta pada
     periode itu, bukan tiga isian tetap: misalnya baju, celana, sepatu, kaos,
     atau topi. Daftar pilihannya (mis. XS, S, M, L, XL, 2XL, 3XL sampai 8XL
     untuk baju) diatur admin atau validator pusat di **Pakaian Dinas →
     Referensi Ukuran**. Kepala kolom hanya memuat nama kolom, tanpa gambar dan
     tanpa uraian; arti ukuran yang dipilih tampil di bawah pilihannya.
   - Beberapa kolom berupa **isian teks**, bukan pilihan, misalnya **Nama Dada**
     (paling banyak 100 karakter). Tulis persis seperti yang akan dicetak, lalu
     pindah ke kolom lain atau tekan Enter.
   - Bila ukuran pegawai sudah tercatat di profilnya (mis. dari data awal yang
     diimpor), di bawah namanya muncul **"Pakai ukuran tercatat"**. Satu klik mengisi
     semua kolom yang masih kosong pada baris itu dari ukuran tersebut. Ukuran
     tidak terisi sendiri: yang tersimpan hanya yang Anda pilih atau klik.
   - Untuk pegawai perempuan, centang **"Berhijab"** jika diperlukan. Kolom ini
     **hanya ada bila pengajuan memuat pakaian yang menawarkan pilihan hijab**
     (misalnya PDH ya, PDL tidak; diatur admin di **Pakaian Dinas → Jenis**).
     Bila tak ada kolom Berhijab di layar, tak ada pula di Excel unduhan, dan
     kolom pakaian di Excel mulai satu kolom lebih ke kiri.

3. **Penyimpanan Otomatis**
   - Setiap perubahan **tersimpan sendiri** begitu dipilih; tidak ada tombol
     "Simpan". Di bawah nama pegawai tertulis **"Menyimpan…"**, lalu
     **"Tersimpan"**. Ukuran tetap ada saat halaman dimuat ulang.
   - Bila gagal (mis. koneksi putus atau periode sudah ditutup), baris itu
     menyebut alasannya dan menawarkan **"Coba lagi"**; pilihan Anda tetap di
     layar. Selama ada baris yang belum tersimpan, tombol **"Ajukan"**, unggah
     Excel, dan pengeluaran pegawai menunggu, supaya yang diajukan sama dengan
     yang tampil. Konfirmasi yang sudah terbuka pun diperiksa ulang saat
     ditekan.
   - Berpindah ke halaman lain di aplikasi tidak menghilangkan perubahan: yang
     sedang dikirim diselesaikan sendiri, termasuk perubahan kedua yang
     mengantre. Bila itu gagal, pemberitahuannya muncul di pojok layar. Bila
     Anda membuka daftar yang sama lagi selagi perubahan tadi masih disimpan,
     halaman menulis bahwa perubahan sebelumnya masih disimpan dan membuka
     tabel setelah semuanya selesai, supaya yang Anda ubah berikutnya tidak
     tertimpa. Server yang tidak menjawab dalam 30 detik dianggap gagal dan
     baris itu menawarkan **"Coba lagi"**; perubahan itu **mungkin** sudah
     tersimpan di server, hanya balasannya yang lambat. Bila Anda sudah
     meninggalkan halaman saat itu terjadi, perubahan terakhir yang belum
     sempat dikirim tidak dibuang: begitu daftar dibuka lagi, baris itu
     menampilkannya sebagai draf bertanda gagal dengan **"Coba lagi"**, dan
     tombol **"Ajukan"** menunggu sampai Anda menyelesaikannya. Hal yang sama
     berlaku untuk baris yang sudah tampil gagal lalu Anda tinggalkan:
     isinya dikembalikan saat daftar dibuka lagi, sampai berhasil disimpan.
     Yang dikembalikan hanya kolom yang Anda ubah, di atas isi terbaru dari
     server: ukuran yang sementara itu disimpan dari tab atau perangkat lain
     tidak terhapus. Bila kolom yang sama juga diubah di tempat lain, nilai
     yang sudah tersimpan dipertahankan dan baris menyebutkan kolom mana yang
     pilihan Anda tidak dipakai. (Menutup atau memuat ulang tab membuangnya;
     peramban memperingatkan lebih dulu, juga saat Anda sudah kembali ke
     daftar satker.)
   - Menutup atau memuat ulang tab memunculkan peringatan dari peramban selagi
     ada baris yang belum tersimpan, atau selagi ada ketikan di kotak teks
     (mis. Nama Dada) yang belum Anda tinggalkan. Kotak teks tersimpan saat
     fokus pindah atau Enter, bukan tiap huruf; mengetik lalu menghapusnya
     kembali seperti semula tidak dihitung sebagai perubahan.
   - Selama unggahan Excel diproses, kotak-kotak di tabel terkunci. Setelah
     selesai, tabel dimuat ulang dan menampilkan hasil impor.

   **Satker besar: isi lewat Excel.** Di atas daftar ada **"Unduh Excel"** dan
   **"Unggah Excel"**. Unduh daftar pegawai, isi ukurannya di Excel, lalu
   unggah kembali berkas yang sama (format `.xlsx`, paling besar 2 MB). Seluruh
   berkas diperiksa lebih dulu: diterapkan seluruhnya atau tidak sama sekali.
   Bila ada kesalahan, layar menampilkan daftar **baris, NIP, kolom, dan
   masalahnya**; perbaiki lalu unggah ulang. Berkas dari periode atau satker
   lain, atau buatan sendiri tanpa penanda bawaan, ditolak.

4. **Submit Pengajuan**
   - Setelah semua pegawai diinput, klik **"Submit"**
   - Sebelum terkirim, sistem menghitung pegawai yang **belum mengisi ukuran**.
     Bila masih ada, muncul konfirmasi: *"Masih ada N pegawai yang belum
     mengisi ukuran. Tetap ajukan?"* — pengajuan **tidak diblokir**, tetapi
     satker Anda akan tercatat "diajukan, belum lengkap" di Validator Wilayah.
     Setelah diajukan, ukuran **tidak dapat diubah** lagi sampai Validator
     Wilayah mengembalikan pengajuan ke satker Anda (status "Dikembalikan");
     ketika itu ukurannya bisa dilengkapi lalu diajukan ulang.
   - Pengajuan akan masuk ke alur persetujuan 3 tingkat:
     1. Kejari (Pimpinan Satker)
     2. Kejati (Validator Wilayah)
     3. Kejagung (Validator Pusat)

### Pegawai yang Tidak Memerlukan Pakaian Dinas

Beberapa pegawai kadang tidak memerlukan pakaian dinas pada periode berjalan
(mis. tugas belajar, akan pensiun, atau bukan penerima). Untuk mereka:

1. Buka daftar pegawai satker pada periode tersebut.
2. Klik ikon **"Keluarkan dari pengajuan"** (gambar orang bertanda minus) di
   sebelah nama pegawai, lalu **"Ya, keluarkan"** untuk memastikan.

Pegawai tersebut pindah ke bagian **"Dikeluarkan dari pengajuan"** di bawah
daftar pegawai dan **tidak lagi dihitung** sebagai "belum mengisi" — baik pada
konfirmasi Submit di atas maupun pada hitungan kesiapan Validator
Wilayah/Pusat. Data historisnya tidak dihapus.

Bila ternyata ia tetap memerlukan pakaian dinas, buka bagian "Dikeluarkan dari
pengajuan" dan klik **"Masukkan kembali"**. Ia kembali muncul di daftar utama
sebagai "belum mengisi" sampai ukurannya diisi.

> Catatan: baris **tanpa satu pun ukuran** tidak dihitung sebagai "sudah
> mengisi" (begitu juga bila semua ukurannya dikosongkan kembali). Pilih
> minimal satu ukuran, atau gunakan "Keluarkan dari pengajuan" bila pegawai
> memang tidak memerlukan.

**Tips:**

- Pastikan ukuran akurat untuk menghindari revisi
- Cek data pegawai (eselon, pangkat, jabatan) sudah benar
- Untuk pegawai baru, pastikan sudah terdaftar di MySIMKARI

### Melihat Laporan

1. Buka **"Pakaian Dinas"** → **"Laporan"**
2. Pilih jenis laporan:
   - **Laporan Daftar**: Daftar pegawai dengan ukuran
   - **Laporan Rekap**: Rekapitulasi per ukuran
3. Pilih format: PDF atau Excel
4. Klik **"Download"**

---

## Pemakaian BMN

### Membuat Izin Pemakaian BMN

**Langkah-langkah:**

1. **Buka Menu Pemakaian BMN**
   - Klik **"Pemakaian BMN"** di menu utama
   - Klik **"Buat Izin Baru"**

2. **Pilih Pegawai**
   - Pilih pegawai dari dropdown (data dari MySIMKARI)
   - Sistem akan menampilkan foto dan data pegawai

3. **Pilih BMN**
   - Klik **"Pilih BMN"**
   - Sistem akan menampilkan BMN yang tersedia
   - Pilih satu atau lebih BMN
   - Sistem akan validasi ketersediaan (satu BMN = satu izin aktif)

4. **Tentukan Periode**
   - Masukkan tanggal mulai
   - Masukkan tanggal selesai

5. **Generate Dokumen**
   - Klik **"Generate Dokumen Konsep"**
   - Sistem akan membuat dokumen DOCX dengan:
     - Halaman 1: Data pegawai + foto
     - Halaman 2+: Tabel BMN
   - Download dokumen

6. **Upload Dokumen Bertanda Tangan**
   - Minta tanda tangan Pimpinan Satker
   - Upload dokumen PDF yang sudah ditandatangani
   - Klik **"Upload"**
   - Status izin menjadi **COMPLETED**

**Tips:**

- Cek ketersediaan BMN sebelum memilih
- Pastikan periode pemakaian sesuai kebutuhan
- Simpan dokumen yang sudah ditandatangani dengan baik

### Memperpanjang Izin

Jika izin akan berakhir:

1. Buka izin yang akan berakhir
2. Klik **"Perpanjang Izin"**
3. Tentukan periode baru
4. Ulangi proses generate dan upload dokumen

### Notifikasi Kadaluarsa

Sistem akan mengirim notifikasi:

- **H-30**: 30 hari sebelum berakhir
- **H-14**: 14 hari sebelum berakhir
- **H-7**: 7 hari sebelum berakhir

---

## Penghapusan BMN

### Mengajukan Penghapusan BMN

**Langkah-langkah:**

1. **Buka Menu Penghapusan BMN**
   - Klik **"Penghapusan BMN"** di menu utama
   - Klik **"Buat Pengajuan Baru"**

2. **Pilih BMN**
   - Pilih BMN yang akan dihapus dari daftar
   - Sistem akan validasi BMN tidak sedang digunakan

3. **Input Alasan**
   - Pilih alasan penghapusan:
     - Rusak berat tidak dapat diperbaiki
     - Hilang
     - Kadaluarsa
     - Lainnya
   - Isi deskripsi detail

4. **Pilih Metode Penghapusan**
   - Dijual
   - Dihibahkan
   - Dimusnahkan

5. **Upload Dokumen Pendukung**
   - Upload foto kondisi BMN
   - Upload berita acara (jika ada)
   - Upload dokumen pendukung lainnya

6. **Submit Pengajuan**
   - Klik **"Submit ke Validator Wilayah"**
   - Pengajuan akan masuk ke alur persetujuan

**Tips:**

- Pastikan BMN tidak sedang digunakan (tidak ada izin aktif)
- Upload foto kondisi BMN yang jelas
- Isi alasan dengan lengkap dan detail

### Melihat SK Penghapusan

Setelah disetujui Validator Pusat:

1. Buka pengajuan yang sudah disetujui
2. Klik **"Lihat SK Penghapusan"**
3. Download SK dalam format PDF
4. SK dapat digunakan untuk proses penghapusan di SIMAN

---

## FAQ

### Pertanyaan Umum

**Q: Bagaimana cara mengubah password?**
A: Klik profil Anda di pojok kanan atas → **"Ubah Password"**

**Q: Saya lupa password, bagaimana?**
A: Klik **"Lupa Password?"** di halaman login dan ikuti instruksi

**Q: Pengajuan saya ditolak, apa yang harus dilakukan?**
A: Baca catatan penolakan dari validator, perbaiki data, dan submit ulang

**Q: BMN yang saya butuhkan tidak ada di daftar, bagaimana?**
A: Hubungi Validator Pusat untuk menambahkan BMN ke daftar eligible

**Q: Izin pemakaian saya akan berakhir, bagaimana memperpanjang?**
A: Buka izin → Klik **"Perpanjang Izin"** → Tentukan periode baru

**Q: Dokumen yang saya upload salah, bisa diubah?**
A: Hubungi Admin untuk menghapus dokumen, lalu upload ulang

**Q: Notifikasi tidak masuk ke email, kenapa?**
A: Cek folder spam/junk email Anda. Jika masih tidak ada, hubungi Admin

### Kontak Bantuan

**Helpdesk SIMPEL:**

- **Email:** helpdesk@simpel.kejaksaan.go.id
- **Telepon:** (021) 1234-5678
- **Jam Kerja:** Senin-Jumat, 08:00-16:00 WIB

**Panduan Video:**

- Kunjungi https://simpel.kejaksaan.go.id/panduan untuk video tutorial

---

**Versi:** 1.0.0
**Terakhir Diperbarui:** Februari 2026
