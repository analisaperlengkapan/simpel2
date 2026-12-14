-- Kampanye pakaian dinas untuk angkatan tertentu saja.
--
-- NIP 18 digit: 8 digit tanggal lahir, 6 digit TMT CPNS (tahun dan bulan, YYYYMM), 1 digit jenis
-- kelamin, 3 digit nomor urut. Angkatan = digit 9-14, mis. `202505` = CPNS Mei 2025.
--
-- `angkatan` berisi satu atau lebih nilai YYYYMM; NULL atau kosong = semua pegawai (perilaku lama).
-- Daftar pegawai yang dibekukan (snapshot) dan satker yang dibuatkan baris hanya memuat pegawai
-- dengan angkatan itu. Kolom baru nullable: kode versi lama tak membacanya dan tetap jalan.
ALTER TABLE perlengkapan.pengajuan_pakaian_dinas
    ADD COLUMN IF NOT EXISTS angkatan text[];

COMMENT ON COLUMN perlengkapan.pengajuan_pakaian_dinas.angkatan IS
    'Angkatan (NIP digit 9-14, YYYYMM) yang wajib mengisi; NULL atau kosong = semua pegawai.';
