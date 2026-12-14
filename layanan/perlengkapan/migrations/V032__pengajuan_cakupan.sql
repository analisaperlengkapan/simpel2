-- Cakupan kampanye pakaian dinas yang dinamis.
--
-- Kampanye bisa menyasar: semua satker; satu atau LEBIH wilayah hukum Kejaksaan Tinggi; atau satker
-- tertentu; dan, di semuanya, boleh mengecualikan Kejaksaan Agung dan unit pusatnya (satker yang
-- tak berada di bawah Kejaksaan Tinggi mana pun, yaitu wilayah SIMAN 0199).
--
-- Dua kolom baru, keduanya hanya untuk ditampilkan dan dilacak. Siapa yang melihat kampanye tetap
-- ditentukan `scope_satker` + `satker_terpilih` (tak berubah): lebih dari satu wilayah, atau
-- "semua kecuali pusat", dijabarkan menjadi daftar satker eksplisit dan `scope_satker = 'sebagian'`.
--   * wilayah_ids       = kode Kejati yang dipilih (NULL = tak memilih wilayah);
--   * kecualikan_pusat  = true bila Kejaksaan Agung dan unit pusat dikecualikan.
-- Nullable/berbawaan, jadi kode lama tak membacanya dan tetap jalan.
ALTER TABLE perlengkapan.pengajuan_pakaian_dinas
    ADD COLUMN IF NOT EXISTS wilayah_ids text[],
    ADD COLUMN IF NOT EXISTS kecualikan_pusat boolean NOT NULL DEFAULT false;

COMMENT ON COLUMN perlengkapan.pengajuan_pakaian_dinas.wilayah_ids IS
    'Kode Kejaksaan Tinggi yang dipilih sebagai cakupan (satu atau lebih); NULL = bukan cakupan per wilayah.';
COMMENT ON COLUMN perlengkapan.pengajuan_pakaian_dinas.kecualikan_pusat IS
    'Kejaksaan Agung dan unit pusat (satker di luar semua Kejaksaan Tinggi, wilayah SIMAN 0199) dikecualikan.';
