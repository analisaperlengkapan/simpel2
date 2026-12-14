-- Pilihan hijab hanya lewat kolom referensi (Ya/Tidak), tidak lagi lewat kolom "Berhijab" bawaan.
--
-- Layar pengisian menampilkan DUA kolom hijab sekaligus: kolom hijab dari referensi ukuran
-- (Ya/Tidak, berlaku untuk gender yang ditetapkan referensinya) dan kolom "Berhijab" milik V023.
-- Yang kedua dihapus dari layar pengisian, tabel laporan, dan penyaklarnya di referensi jenis.
-- Di sisi data, V023 menyalakan tanda itu secara bawaan untuk semua jenis, sehingga templat dan
-- impor Excel serta roster masih memuat kolom Berhijab. Migrasi ini mematikannya di semua tempat
-- yang membacanya, tanpa menyentuh kode lama: kode versi sebelumnya hanya melihat tanda `false`
-- (rollback aman, tanpa memulihkan basis data).
--
-- * `ms_jenis_pakaian_dinas.ada_pilihan_hijab`: nilai bawaan dan nilai sekarang jadi false;
-- * `pengajuan_pakaian_dinas_pakaian.jenis_ada_pilihan_hijab`: salinan beku di tiap kampanye,
--   juga jadi false, supaya kampanye yang sudah ada ikut tanpa kolom itu.
-- Jawaban hijab yang sudah tersimpan (`with_hijab` pegawai) tidak disentuh.
-- Idempoten.

ALTER TABLE perlengkapan.ms_jenis_pakaian_dinas
    ALTER COLUMN ada_pilihan_hijab SET DEFAULT false;
ALTER TABLE perlengkapan.pengajuan_pakaian_dinas_pakaian
    ALTER COLUMN jenis_ada_pilihan_hijab SET DEFAULT false;

UPDATE perlengkapan.ms_jenis_pakaian_dinas SET ada_pilihan_hijab = false WHERE ada_pilihan_hijab;
UPDATE perlengkapan.pengajuan_pakaian_dinas_pakaian SET jenis_ada_pilihan_hijab = false
 WHERE jenis_ada_pilihan_hijab;
