-- Gender spesifikasi ikut dibekukan ke kolom kampanye.
--
-- Sebelumnya `create_pengajuan` menyalin nama dan kelompok ukuran spesifikasi tetapi tidak gendernya, sehingga
-- spesifikasi khusus perempuan (mis. Hijab) tampil sebagai "berlaku untuk semua" di formulir ukuran, dan
-- pegawai laki-laki mendapat pilihan yang bukan miliknya. Kode baru menyalin gender saat kampanye dibuat.
--
-- Untuk kolom kampanye yang sudah ada, gender HANYA diisi bila data membuktikan gender spesifikasi saat
-- kampanye dibuat sama dengan yang sekarang. Admin boleh mengubah gender spesifikasi tanpa mengubah kampanye
-- lama, jadi menyalin nilai master hari ini ke kampanye lama bisa menyembunyikan jawaban yang sudah tersimpan
-- (formulir tidak mengirim sel yang tak berlaku, dan penyimpanan mengganti seluruh jawaban pegawai itu).
-- Maka kolom dibiarkan apa adanya (NULL = berlaku untuk semua) bila:
--   * spesifikasinya diubah sesudah kampanye dibuat (`updated_at` lebih baru dari kampanye): tak ada bukti; atau
--   * sudah ada jawaban tersimpan dari pegawai ber-gender lain: pengisian lama itu sah di mata kampanyenya.
-- Hanya baris tingkat spesifikasi (tanpa subspesifikasi) dan gender L atau P; 'SEMUA' tetap NULL.
-- Idempoten: baris yang sudah terisi tak disentuh.
UPDATE perlengkapan.pengajuan_pakaian_dinas_pakaian pk
   SET subspesifikasi_gender = s.gender
  FROM perlengkapan.ms_spesifikasi_pakaian_dinas s,
       perlengkapan.pengajuan_pakaian_dinas p
 WHERE s.id = pk.spesifikasi_id
   AND p.id = pk.pengajuan_id
   AND pk.subspesifikasi_id IS NULL
   AND pk.subspesifikasi_gender IS NULL
   AND s.gender IN ('L', 'P')
   AND s.updated_at <= p.created_at
   AND NOT EXISTS (
        SELECT 1
          FROM perlengkapan.pengajuan_pakaian_dinas_satker_pegawai_ukuran u
          JOIN perlengkapan.pengajuan_pakaian_dinas_satker_pegawai sp ON sp.id = u.pegawai_id
         WHERE u.pakaian_id = pk.id
           AND sp.jenis_kelamin IS DISTINCT FROM s.gender
   );
