-- ============================================================================
-- Migration: pemetaan manual satker SIMAN yang tak bisa dicocokkan lewat nama
-- Description: 59 satker SIMAN yang punya aset tetapi tak ketemu lewat pencocokan
--   nama persis (`v_satker_code_map_auto`), jadi aset mereka tak terlihat oleh
--   satker/wilayahnya sendiri (peran satker membaca nol baris, gagal-tertutup).
--
--   Cara menentukan pasangan (diperiksa 2026-12-13, data production):
--   * kode keuangan SIMAN memuat wilayah (digit 6-9), dan wilayah ke Kejati
--     MySIMKARI terbukti satu lawan satu (34 wilayah, 34 Kejati) pada 497 satker
--     yang sudah terpetakan; kandidat dibatasi ke Kejati itu dan jenis yang sama
--     (Kejati / Kejari / Cabang);
--   * 28 dari 31 pasangan langsung cocok bahkan tanpa filter Kejati; tiga sisanya
--     (PALI, Tobelo, Labuha) dicek terpisah di sumber publik;
--   * pasangan Cabang diputuskan dari nama tempat setelah "DI" (satu-satunya di
--     Kejati itu);
--   * 16 unit pusat dan RS Adhyaksa dipetakan ke satker `00` KEJAKSAAN AGUNG, satu-
--     satunya satker pusat di MySIMKARI (keterangan pemilik sistem: RS Adhyaksa
--     tergabung di satker Jaksa Agung Muda Bidang Pembinaan di MySIMKARI).
--
--   AKIBAT YANG HARUS DIKETAHUI: peran satker di `00` kini melihat aset SEMUA unit
--   pusat dan RS (±115 ribu baris), sebelumnya nol. Itu konsekuensi satker pusat
--   MySIMKARI yang tunggal; kalau terlalu luas, hapus baris `00` dari tabel ini.
--
-- Idempotent: ON CONFLICT DO NOTHING pada kunci unik kode keuangan, jadi koreksi
--   manual yang sudah ada tidak ditimpa. Baris hanya dibuat bila satker MySIMKARI-
--   nya ada, sehingga lingkungan dengan data lain (staging) tak mendapat acuan
--   gantung.
-- Bergantung pada 010 (banyak kode per satker).
-- ============================================================================

SET search_path TO integrasi, public;

INSERT INTO integrasi.satker_code_map
    (kode_satker, kdsatker_keu, nama_satker, match_method, verified, notes)
SELECT v.kode_satker, v.kdsatker_keu, v.nama_satker, 'manual', FALSE, v.notes
FROM (VALUES
    ('00', '006010100626351000KD', 'KEJAKSAAN AGUNG', 'unit pusat atau RS dilebur ke satker Kejaksaan Agung di MySIMKARI'),
    ('00', '006010199005016000KP', 'KEJAKSAAN AGUNG', 'unit pusat atau RS dilebur ke satker Kejaksaan Agung di MySIMKARI'),
    ('00', '006010199009120000KP', 'KEJAKSAAN AGUNG', 'unit pusat atau RS dilebur ke satker Kejaksaan Agung di MySIMKARI'),
    ('00', '006010199009137000KP', 'KEJAKSAAN AGUNG', 'unit pusat atau RS dilebur ke satker Kejaksaan Agung di MySIMKARI'),
    ('00', '006010199417023000KP', 'KEJAKSAAN AGUNG', 'unit pusat atau RS dilebur ke satker Kejaksaan Agung di MySIMKARI'),
    ('00', '006010199417024000KP', 'KEJAKSAAN AGUNG', 'unit pusat atau RS dilebur ke satker Kejaksaan Agung di MySIMKARI'),
    ('00', '006010199418326000KP', 'KEJAKSAAN AGUNG', 'unit pusat atau RS dilebur ke satker Kejaksaan Agung di MySIMKARI'),
    ('00', '006010199419344000KP', 'KEJAKSAAN AGUNG', 'unit pusat atau RS dilebur ke satker Kejaksaan Agung di MySIMKARI'),
    ('00', '006010199419345000KP', 'KEJAKSAAN AGUNG', 'unit pusat atau RS dilebur ke satker Kejaksaan Agung di MySIMKARI'),
    ('00', '006010199419346000KP', 'KEJAKSAAN AGUNG', 'unit pusat atau RS dilebur ke satker Kejaksaan Agung di MySIMKARI'),
    ('00', '006010199419347000KP', 'KEJAKSAAN AGUNG', 'unit pusat atau RS dilebur ke satker Kejaksaan Agung di MySIMKARI'),
    ('00', '006010199666405000KP', 'KEJAKSAAN AGUNG', 'unit pusat atau RS dilebur ke satker Kejaksaan Agung di MySIMKARI'),
    ('00', '006010199677111000KP', 'KEJAKSAAN AGUNG', 'unit pusat atau RS dilebur ke satker Kejaksaan Agung di MySIMKARI'),
    ('00', '006010199691270000KP', 'KEJAKSAAN AGUNG', 'unit pusat atau RS dilebur ke satker Kejaksaan Agung di MySIMKARI'),
    ('00', '006010500691160000KD', 'KEJAKSAAN AGUNG', 'unit pusat atau RS dilebur ke satker Kejaksaan Agung di MySIMKARI'),
    ('00', '006012900626352000KD', 'KEJAKSAAN AGUNG', 'unit pusat atau RS dilebur ke satker Kejaksaan Agung di MySIMKARI'),
    ('01.03.01', '006010600006142000KD', 'CABANG KEJAKSAAN NEGERI PIDIE DI KOTA BAKTI', 'nama dan Kejati cocok'),
    ('01.08.04', '006010600006270000KD', 'CABANG KEJAKSAAN NEGERI ACEH SELATAN DI BAKONGAN', 'nama dan Kejati cocok'),
    ('02', '006010700006287000KD', 'KEJAKSAAN TINGGI SUMATERA UTARA', 'nama dan Kejati cocok'),
    ('02.03', '006010700006451000KD', 'KEJAKSAAN NEGERI PEMATANG SIANTAR', 'nama dan Kejati cocok'),
    ('02.07', '006010700006313000KD', 'KEJAKSAAN NEGERI TANJUNG BALAI', 'kode SIMAN kedua untuk satker yang sama'),
    ('02.09.04', '006010700006430000KD', 'CABANG KEJAKSAAN NEGERI KARO DI TIGA BINANGA', 'nama dan Kejati cocok'),
    ('02.11.05', '006010700006490000KD', 'CABANG KEJAKSAAN NEGERI TAPANULI UTARA DI SIBORONG-BORONG', 'nama dan Kejati cocok'),
    ('02.12', '006010700006529000KD', 'KEJAKSAAN NEGERI PADANG SIDEMPUAN', 'nama dan Kejati cocok'),
    ('02.18.13', '006010700006508000KD', 'CABANG KEJAKSAAN NEGERI TOBA DI PORSEA', 'nama dan Kejati cocok'),
    ('02.19.15', '006010700006554000KD', 'CABANG KEJAKSAAN NEGERI MANDAILING NATAL DI KOTANOPAN', 'nama dan Kejati cocok'),
    ('02.19.16', '006010700006575000KD', 'CABANG KEJAKSAAN NEGERI MANDAILING NATAL DI NATAL', 'nama dan Kejati cocok'),
    ('02.23', '006010700006423000KD', 'KEJAKSAAN NEGERI BATU BARA', 'nama dan Kejati cocok'),
    ('03.03.01', '006010800006795000KD', 'CABANG KEJAKSAAN NEGERI PAYAKUMBUH DI PANGKALAN KOTABARU', 'nama dan Kejati cocok'),
    ('05.09.01', '006011000009720000KD', 'CABANG KEJAKSAAN NEGERI TANJUNG JABUNG TIMUR DI NIPAH PANJANG', 'nama dan Kejati cocok'),
    ('06.13', '006011100007233000KD', 'KEJAKSAAN NEGERI PENUKAL ABAB LEMATANG ILIR', 'nama dan Kejati cocok'),
    ('10.07', '006010200005126000KD', 'KEJAKSAAN NEGERI KOTA TASIKMALAYA', 'nama dan Kejati cocok'),
    ('11.01.01', '006010300005481000KD', 'CABANG KEJAKSAAN NEGERI KOTA SEMARANG DI PELABUHAN SEMARANG', 'nama dan Kejati cocok'),
    ('12', '006010400005655000KD', 'KEJAKSAAN TINGGI DAERAH ISTIMEWA YOGYAKARTA', 'nama dan Kejati cocok'),
    ('12.03', '006010400005676000KD', 'KEJAKSAAN NEGERI GUNUNG KIDUL', 'nama dan Kejati cocok'),
    ('15', '006011400007481000KD', 'KEJAKSAAN TINGGI KALIMANTAN TENGAH', 'nama dan Kejati cocok'),
    ('15.03.04', '006011400009631000KD', 'CABANG KEJAKSAAN NEGERI KAPUAS DI PALINGKAU', 'nama dan Kejati cocok'),
    ('19.02.01', '006011800008043000KD', 'CABANG KEJAKSAAN NEGERI BANGGAI DI BUNTA', 'nama dan Kejati cocok'),
    ('19.02.03', '006011800008064000KD', 'CABANG KEJAKSAAN NEGERI BANGGAI DI PAGIMANA', 'nama dan Kejati cocok'),
    ('19.03', '006011800007936000KD', 'KEJAKSAAN NEGERI TOLI-TOLI', 'nama dan Kejati cocok'),
    ('19.03.04', '006011800007940000KD', 'CABANG KEJAKSAAN NEGERI TOLI-TOLI DI LAULALANG', 'nama dan Kejati cocok'),
    ('19.03.05', '006011800007957000KD', 'CABANG KEJAKSAAN NEGERI TOLI-TOLI DI OGOTUA', 'nama dan Kejati cocok'),
    ('19.03.09', '006011800007978000KD', 'CABANG KEJAKSAAN NEGERI TOLI-TOLI DI BANGKIR', 'nama dan Kejati cocok'),
    ('19.05.18', '006011800007922000KD', 'CABANG KEJAKSAAN NEGERI DONGGALA DI TOMPE', 'nama dan Kejati cocok'),
    ('19.09.01', '006011800007999000KD', 'CABANG KEJAKSAAN NEGERI TOJO UNA-UNA DI UNA-UNA', 'nama dan Kejati cocok'),
    ('20.02', '006012000008437000KD', 'KEJAKSAAN NEGERI BAU-BAU', 'nama dan Kejati cocok'),
    ('21.01.01', '006011900008181000KD', 'CABANG KEJAKSAAN NEGERI MAKASSAR DI PELABUHAN MAKASSAR', 'nama dan Kejati cocok'),
    ('21.02', '006011900008200000KD', 'KEJAKSAAN NEGERI PARE-PARE', 'nama dan Kejati cocok'),
    ('21.03.03', '006011900009670000KD', 'CABANG KEJAKSAAN NEGERI BONE DI LAPARIAJA', 'nama dan Kejati cocok'),
    ('21.21', '006011900008221000KD', 'KEJAKSAAN NEGERI SIDENRENGRAPPANG', 'nama dan Kejati cocok'),
    ('25.01.01', '006012100008505000KD', 'CABANG KEJAKSAAN NEGERI AMBON DI BANDA NEIRA', 'nama dan Kejati cocok'),
    ('26.10', '006012500579241000KD', 'KEJAKSAAN NEGERI MIMIKA', 'nama dan Kejati cocok'),
    ('27.03', '006012800008636000KD', 'KEJAKSAAN NEGERI HALMAHERA SELATAN', 'nama dan Kejati cocok'),
    ('27.04', '006012800008601000KD', 'KEJAKSAAN NEGERI HALMAHERA UTARA', 'nama dan Kejati cocok'),
    ('29.01', '006013000007240000KD', 'KEJAKSAAN NEGERI PANGKAL PINANG', 'nama dan Kejati cocok'),
    ('30.01', '006013100009432000KD', 'KEJAKSAAN NEGERI KABUPATEN GORONTALO', 'nama dan Kejati cocok'),
    ('31.03.01', '006013200006980000KD', 'CABANG KEJAKSAAN NEGERI KARIMUN DI TANJUNG BATU', 'nama dan Kejati cocok'),
    ('32.03', '006013400008327000KD', 'KEJAKSAAN NEGERI POLEWALI MANDAR', 'nama dan Kejati cocok'),
    ('33.03', '006013300009031000KD', 'KEJAKSAAN NEGERI FAK-FAK', 'nama dan Kejati cocok')
) AS v (kode_satker, kdsatker_keu, nama_satker, notes)
WHERE EXISTS (SELECT 1 FROM integrasi.mysimkari_satker m WHERE m.kode_satker = v.kode_satker)
ON CONFLICT (kdsatker_keu) WHERE kdsatker_keu IS NOT NULL DO NOTHING;
