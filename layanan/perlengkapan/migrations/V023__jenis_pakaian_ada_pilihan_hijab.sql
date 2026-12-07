-- Pilihan hijab menurut jenis pakaian dinas.
--
-- Selama ini setiap pegawai perempuan selalu ditanya "Berhijab (Y/T)" di layar pengisian dan di
-- Excel, apa pun pakaian yang diminta kampanye. Padahal hijab hanya bermakna untuk sebagian jenis
-- (mis. PDH punya pilihan hijab, PDL tidak): kolom itu mengganggu operator dan di Excel jadi
-- kolom yang harus dikosongkan.
--
-- Referensi jenis pakaian kini membawa tanda `ada_pilihan_hijab`. Kolom Berhijab (Y/T) hanya
-- tampil bila kampanye memuat setidaknya satu jenis bertanda itu. Jawabannya tetap SATU per
-- pegawai (`with_hijab`), tidak per jenis.
--
-- Tanda disalin ("dibekukan") ke tiap pakaian kampanye seperti nama jenisnya: menyunting referensi
-- tak boleh mengubah kampanye yang sedang berjalan, dan jawaban hijab yang sudah tersimpan tak
-- boleh mendadak tersembunyi.
--
-- Bawaan `true` di kedua tempat: seluruh jenis dan kampanye yang sudah ada berperilaku persis
-- seperti sebelumnya sampai admin mematikan tanda pada jenis tertentu.
--
-- ADITIF (expand): dua kolom berbawaan, tak ada yang ada diubah atau dihapus, dan kode lama yang
-- tak menyebut kolom ini tetap jalan, jadi `helm rollback` ke rilis lama aman. Idempoten.
ALTER TABLE perlengkapan.ms_jenis_pakaian_dinas
    ADD COLUMN IF NOT EXISTS ada_pilihan_hijab boolean NOT NULL DEFAULT true;

ALTER TABLE perlengkapan.pengajuan_pakaian_dinas_pakaian
    ADD COLUMN IF NOT EXISTS jenis_ada_pilihan_hijab boolean NOT NULL DEFAULT true;

COMMENT ON COLUMN perlengkapan.ms_jenis_pakaian_dinas.ada_pilihan_hijab IS
    'Jenis ini menawarkan pilihan hijab (Y/T) kepada pegawai perempuan. Kolom Berhijab muncul hanya bila kampanye memuat jenis bertanda ini.';
COMMENT ON COLUMN perlengkapan.pengajuan_pakaian_dinas_pakaian.jenis_ada_pilihan_hijab IS
    'Salinan ms_jenis_pakaian_dinas.ada_pilihan_hijab saat kampanye dibuat.';
