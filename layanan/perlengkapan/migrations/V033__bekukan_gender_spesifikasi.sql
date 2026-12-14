-- Gender spesifikasi ikut dibekukan ke kolom kampanye.
--
-- Sebelumnya `create_pengajuan` menyalin nama dan kelompok ukuran spesifikasi tetapi tidak gendernya, sehingga
-- spesifikasi khusus perempuan (mis. Hijab) tampil sebagai "berlaku untuk semua" di formulir ukuran, dan
-- pegawai laki-laki mendapat pilihan yang bukan miliknya. Kode baru menyalin gender saat kampanye dibuat;
-- ini memperbaiki kolom kampanye yang sudah ada. Hanya baris tingkat spesifikasi (tanpa subspesifikasi) dan
-- hanya yang gendernya L atau P; 'SEMUA' tetap NULL. Idempoten: baris yang sudah terisi tak disentuh.
UPDATE perlengkapan.pengajuan_pakaian_dinas_pakaian pk
   SET subspesifikasi_gender = s.gender
  FROM perlengkapan.ms_spesifikasi_pakaian_dinas s
 WHERE s.id = pk.spesifikasi_id
   AND pk.subspesifikasi_id IS NULL
   AND pk.subspesifikasi_gender IS NULL
   AND s.gender IN ('L', 'P');
