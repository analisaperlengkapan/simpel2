-- Referensi ukuran: keterangan pada grup dan pada tiap ukuran.
--
-- Referensi ukuran kini dapat diubah admin DAN validator pusat (yang menetapkan ukuran apa saja yang
-- ditawarkan pada kampanye). Yang mengubahnya perlu bisa menjelaskan arti sebuah ukuran
-- ("L: lingkar dada 98-102 cm", "ukur di bagian terlebar") supaya operator satker memilih dengan
-- benar. Keterangan itu tampil sebagai petunjuk di layar pengisian.
--
-- ADITIF (expand): kolom nullable tanpa default, jadi `helm rollback` ke rilis lama tetap aman
-- (kode lama tak membaca kolom ini) dan menjalankan ulang migrasi ini tidak mengubah apa pun.
ALTER TABLE perlengkapan.ms_ukuran_group
    ADD COLUMN IF NOT EXISTS deskripsi text;
ALTER TABLE perlengkapan.ms_ukuran
    ADD COLUMN IF NOT EXISTS deskripsi text;
