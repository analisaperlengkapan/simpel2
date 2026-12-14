-- ============================================================================
-- Migration: unit pusat dan atase menjadi satker sendiri (memperluas 012)
-- Description: MySIMKARI hanya punya satu satker pusat (`00` KEJAKSAAN AGUNG) berisi 5.578
--   pegawai, sedangkan SIMAN memberi tiap Jaksa Agung Muda, Badiklat, Badan Pemulihan Aset
--   dan tiap atase luar negeri satker (kode keuangan) sendiri. Memetakan semuanya ke `00`
--   membuat setiap pegawai Kejaksaan Agung melihat aset semua unit; membiarkannya membuat
--   aset unit pusat tak terlihat oleh siapa pun yang terikat satker.
--
--   Aturan (keputusan pemilik sistem, 2026-12-13):
--     * pegawai masuk ke unit menurut `bidang`-nya (PIDSUS, INTELIJEN, PIDUM, PENGAWASAN,
--       DATUN, PIDMIL, BADIKLAT, dan keluarga PEMULIHAN ASET);
--     * atase (Bangkok, Hongkong, Singapura, Riyadh) menurut JABATAN-nya: jabatan lebih
--       spesifik daripada `bidang` (mereka ber-`bidang` PEMBINAAN), jadi menang;
--     * rumah sakit (012) tetap menurut jabatan;
--     * SISANYA, termasuk pegawai tanpa `bidang` atau ber-`bidang` yang tak dikenal (staf ahli,
--       asisten Jaksa Agung, ...), masuk ke Jaksa Agung Muda Bidang Pembinaan (`penampung`).
--   Urutan ditentukan `prioritas` (kecil menang): jabatan 10, bidang 50, penampung 100.
--
--   Fungsi `terapkan_satker_turunan()` ditulis ulang: satu pegawai dinilai terhadap SEMUA
--   aturan induknya dan diberi satu unit (yang prioritasnya terkecil). Pegawai yang sudah
--   berada di sebuah turunan ikut dinilai ulang, supaya perubahan aturan berlaku tanpa
--   menunggu tarikan. Hanya baris yang benar-benar berpindah yang dihitung.
--
--   Foto mutasi (013) dibuat ulang bila pemecahan memindahkan pegawai (deploy pertama), karena
--   ±5.500 pegawai berubah satker sekaligus; tanpa itu tarikan berikutnya mencatat semuanya
--   sebagai "pindah".
-- Expand/contract: kolom dan aturan baru; fungsi diganti dengan yang kompatibel.
-- ============================================================================

SET search_path TO integrasi, public;
SET LOCAL lock_timeout = '15s';

ALTER TABLE integrasi.satker_turunan ADD COLUMN IF NOT EXISTS bidang     TEXT[];
ALTER TABLE integrasi.satker_turunan ADD COLUMN IF NOT EXISTS prioritas  INTEGER NOT NULL DEFAULT 10;
ALTER TABLE integrasi.satker_turunan ADD COLUMN IF NOT EXISTS penampung  BOOLEAN NOT NULL DEFAULT FALSE;
ALTER TABLE integrasi.satker_turunan ALTER COLUMN pola_jabatan DROP NOT NULL;

INSERT INTO integrasi.satker_turunan
    (kode_satker, nama_satker, tipe_satker, provinsi, induk_kode, pola_jabatan, bidang, prioritas, penampung, kdsatker_keu)
VALUES
    -- atase: menurut jabatan
    ('009120', 'ATASE KEJAKSAAN KBRI BANGKOK',   'Perwakilan Luar Negeri', NULL, '00',
     '(atase|staf ?teknis).*bangkok',          NULL, 10, FALSE, '006010199009120000KP'),
    ('009137', 'ATASE KEJAKSAAN KBRI HONGKONG', 'Perwakilan Luar Negeri', NULL, '00',
     '(atase|staf ?teknis).*hong ?kong',       NULL, 10, FALSE, '006010199009137000KP'),
    ('417024', 'ATASE KEJAKSAAN KBRI SINGAPURA','Perwakilan Luar Negeri', NULL, '00',
     '(atase|staf ?teknis).*singapura',        NULL, 10, FALSE, '006010199417024000KP'),
    ('419347', 'ATASE KEJAKSAAN KBRI RIYADH',   'Perwakilan Luar Negeri', NULL, '00',
     '(atase|staf ?teknis).*riyadh',           NULL, 10, FALSE, '006010199419347000KP'),
    -- unit pusat: menurut bidang
    ('419344', 'JAKSA AGUNG MUDA BIDANG TINDAK PIDANA KHUSUS', 'Unit Pusat', 'DKI JAKARTA', '00',
     NULL, ARRAY['PIDSUS'],      50, FALSE, '006010199419344000KP'),
    ('419345', 'JAKSA AGUNG MUDA BIDANG INTELIJEN',            'Unit Pusat', 'DKI JAKARTA', '00',
     NULL, ARRAY['INTELIJEN'],   50, FALSE, '006010199419345000KP'),
    ('418326', 'JAKSA AGUNG MUDA BIDANG TINDAK PIDANA UMUM',   'Unit Pusat', 'DKI JAKARTA', '00',
     NULL, ARRAY['PIDUM'],       50, FALSE, '006010199418326000KP'),
    ('419346', 'JAKSA AGUNG MUDA BIDANG PENGAWASAN',           'Unit Pusat', 'DKI JAKARTA', '00',
     NULL, ARRAY['PENGAWASAN'],  50, FALSE, '006010199419346000KP'),
    ('417023', 'JAKSA AGUNG MUDA BIDANG PERDATA DAN TATA USAHA NEGARA', 'Unit Pusat', 'DKI JAKARTA', '00',
     NULL, ARRAY['DATUN'],       50, FALSE, '006010199417023000KP'),
    ('677111', 'JAKSA AGUNG MUDA BIDANG PIDANA MILITER',       'Unit Pusat', 'DKI JAKARTA', '00',
     NULL, ARRAY['PIDMIL'],      50, FALSE, '006010199677111000KP'),
    ('666405', 'BADIKLAT KEJAKSAAN RI',                        'Unit Pusat', 'DKI JAKARTA', '00',
     NULL, ARRAY['BADIKLAT'],    50, FALSE, '006010199666405000KP'),
    ('691270', 'BADAN PEMULIHAN ASET',                         'Unit Pusat', 'DKI JAKARTA', '00',
     NULL, ARRAY['BADAN PEMULIHAN ASET', 'PUSAT PEMULIHAN ASET',
                 'PUSAT MANAJEMEN, PENELUSURAN, DAN PERAMPASAN ASET', 'PUSAT PENYELESAIAN ASET', 'ASET'],
     50, FALSE, '006010199691270000KP'),
    -- penampung: Pembinaan menerima semua yang tak cocok aturan lain
    ('005016', 'JAKSA AGUNG MUDA BIDANG PEMBINAAN',            'Unit Pusat', 'DKI JAKARTA', '00',
     NULL, NULL, 100, TRUE, '006010199005016000KP')
ON CONFLICT (kode_satker) DO NOTHING;

CREATE OR REPLACE FUNCTION integrasi.terapkan_satker_turunan()
RETURNS TABLE (satker_dibuat INTEGER, pegawai_dipindah INTEGER)
LANGUAGE plpgsql AS $fn$
DECLARE
    a INTEGER;
    b INTEGER;
    tertinggi BIGINT;
    saat_ini  BIGINT;
BEGIN
    -- Sequence hanya dimajukan, tak pernah dimundurkan (data dengan id eksplisit tak memajukannya).
    SELECT COALESCE(max(id), 0) INTO tertinggi FROM integrasi.mysimkari_satker;
    SELECT last_value INTO saat_ini FROM integrasi.mysimkari_satker_id_seq;
    IF tertinggi > saat_ini THEN
        PERFORM setval('integrasi.mysimkari_satker_id_seq', tertinggi);
    END IF;

    -- (a) satker turunan sebagai baris satker biasa; baris dari API tak pernah ditimpa.
    INSERT INTO integrasi.mysimkari_satker
        (api_id, kode_satker, nama_satker, tipe_satker, provinsi, parent_id, synced_at)
    SELECT 'turunan-' || t.kode_satker, t.kode_satker, t.nama_satker, t.tipe_satker,
           t.provinsi, i.api_id, now()
    FROM integrasi.satker_turunan t
    JOIN integrasi.mysimkari_satker i ON i.kode_satker = t.induk_kode
    ON CONFLICT (kode_satker) DO UPDATE SET
        nama_satker = EXCLUDED.nama_satker,
        tipe_satker = EXCLUDED.tipe_satker,
        provinsi    = EXCLUDED.provinsi,
        parent_id   = EXCLUDED.parent_id,
        synced_at   = now(),
        updated_at  = now()
    WHERE integrasi.mysimkari_satker.api_id LIKE 'turunan-%';
    GET DIAGNOSTICS a = ROW_COUNT;

    -- (b) tiap pegawai aktif di satker induk (atau di salah satu turunannya) diberi SATU unit:
    -- aturan yang cocok dengan prioritas terkecil. Hanya yang benar-benar berpindah diperbarui.
    WITH pilihan AS (
        SELECT DISTINCT ON (p.id)
               p.id AS pegawai_id, d.api_id AS satker_baru, t.nama_satker AS nama_baru
        FROM integrasi.mysimkari_pegawai p
        JOIN integrasi.satker_turunan t
          ON (t.pola_jabatan IS NOT NULL AND p.jabatan ~* t.pola_jabatan)
          OR (t.bidang IS NOT NULL AND upper(btrim(coalesce(p.bidang, ''))) = ANY (t.bidang))
          OR t.penampung
        JOIN integrasi.mysimkari_satker i ON i.kode_satker = t.induk_kode
        JOIN integrasi.mysimkari_satker d ON d.kode_satker = t.kode_satker
        WHERE p.status_pegawai = 'aktif'
          AND (p.satker_id IN (i.api_id, i.kode_satker)
               OR p.satker_id IN (SELECT 'turunan-' || x.kode_satker
                                    FROM integrasi.satker_turunan x
                                   WHERE x.induk_kode = t.induk_kode))
        ORDER BY p.id, t.prioritas, t.kode_satker
    )
    UPDATE integrasi.mysimkari_pegawai p
       SET satker_id = pilihan.satker_baru, nama_satker = pilihan.nama_baru, updated_at = now()
      FROM pilihan
     WHERE p.id = pilihan.pegawai_id
       AND p.satker_id IS DISTINCT FROM pilihan.satker_baru;
    GET DIAGNOSTICS b = ROW_COUNT;

    -- (c) kode keuangan SIMAN-nya. Koreksi manual yang sudah ada tak ditimpa.
    INSERT INTO integrasi.satker_code_map
        (kode_satker, kdsatker_keu, nama_satker, match_method, verified, notes)
    SELECT t.kode_satker, t.kdsatker_keu, t.nama_satker, 'manual', FALSE, 'satker turunan'
    FROM integrasi.satker_turunan t
    WHERE t.kdsatker_keu IS NOT NULL
      AND EXISTS (SELECT 1 FROM integrasi.mysimkari_satker m WHERE m.kode_satker = t.kode_satker)
    ON CONFLICT (kdsatker_keu) WHERE kdsatker_keu IS NOT NULL DO NOTHING;

    RETURN QUERY SELECT a, b;
END
$fn$;

-- Foto dasar baru HANYA bila pemecahan benar-benar memindahkan pegawai (deploy pertama):
-- itu bukan "mutasi" tiap pegawai. Migrasi dijalankan ulang di tiap deploy, dan di deploy lain
-- tak ada yang berpindah, sehingga mutasi yang belum tercatat tidak ikut terhapus.
DO $do$
DECLARE
    dipindah INTEGER;
BEGIN
    SELECT t.pegawai_dipindah INTO dipindah FROM integrasi.terapkan_satker_turunan() t;
    IF dipindah > 0 THEN
        TRUNCATE integrasi.pegawai_terakhir;
        PERFORM integrasi.catat_mutasi_pegawai();
    END IF;
END
$do$;
