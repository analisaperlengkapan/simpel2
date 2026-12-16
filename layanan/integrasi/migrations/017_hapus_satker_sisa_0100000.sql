-- ============================================================================
-- Migration: hapus satker sisa tarikan `0100000` (KEJAKSAAN AGUNG REPUBLIK INDONESIA)
-- Description: Baris ini dibuat tarikan MySIMKARI 2026-08-25 dan tak pernah muncul lagi di tarikan sesudahnya: tak ada
--   pegawai, tak ada pasangan SIMAN, tak ada aset, tak ada satker di bawahnya. Tarikan hanya menambah dan memperbarui
--   baris, tak pernah menghapusnya, jadi baris itu tinggal selamanya dan muncul di pemilih satker form kampanye.
--
--   Dihapus HANYA bila memang yatim: tanpa pegawai, tanpa anak, tanpa pasangan kode, bukan satker turunan atau induk
--   satker turunan, dan tak dirujuk satu pun kampanye (kampanye menyimpan kode satker sebagai teks, tanpa kunci
--   asing, jadi dicek satu per satu bila tabelnya ada). Satu baris yang punya apa pun dari itu dibiarkan.
--   Bila MySIMKARI masih mengembalikannya, tarikan berikutnya membuatnya lagi; pemilih satker perlengkapan
--   menyembunyikannya juga (pagar kedua), jadi tampilannya tak bergantung pada ini.
--
-- Hanya data, tak ada perubahan skema: aman untuk rollback. Idempotent (tak ada baris = tak ada yang dihapus).
--   Pemicu `versi_mysimkari_satker` menaikkan versi data sehingga cache agregat ikut tak berlaku.
-- ============================================================================

DO $$
DECLARE
    dirujuk boolean := false;
    tabel   text;
BEGIN
    IF to_regclass('integrasi.mysimkari_satker') IS NULL THEN
        RETURN;
    END IF;

    -- Kampanye menyimpan kode satker sebagai teks; satu rujukan saja menahan penghapusan.
    -- `_satker_terpilih` WAJIB ikut: kampanye menyimpan pilihan satker di sana SEBELUM baris workflow
    -- disaring menurut angkatan/gender, jadi sebuah pilihan bisa menjadi satu-satunya rujukan.
    FOREACH tabel IN ARRAY ARRAY[
        'perlengkapan.pengajuan_pakaian_dinas_satker',
        'perlengkapan.pengajuan_pakaian_dinas_satker_terpilih',
        'perlengkapan.pengajuan_kebutuhan_bmn_satker',
        'perlengkapan.pegawai_pakaian_dinas'
    ] LOOP
        IF to_regclass(tabel) IS NOT NULL THEN
            EXECUTE format(
                'SELECT EXISTS (SELECT 1 FROM %s WHERE %I = $1)',
                tabel,
                CASE WHEN tabel = 'perlengkapan.pegawai_pakaian_dinas' THEN 'kode_satker' ELSE 'satker_id' END
            ) INTO dirujuk USING '0100000';
            EXIT WHEN dirujuk;
        END IF;
    END LOOP;

    IF dirujuk THEN
        RETURN;
    END IF;

    DELETE FROM integrasi.mysimkari_satker s
     WHERE s.kode_satker = '0100000'
       AND NOT EXISTS (SELECT 1 FROM integrasi.mysimkari_pegawai p
                        WHERE p.satker_id = s.api_id OR p.satker_id = s.kode_satker)
       AND NOT EXISTS (SELECT 1 FROM integrasi.mysimkari_satker c WHERE c.parent_id = s.api_id)
       AND NOT EXISTS (SELECT 1 FROM integrasi.satker_code_map m WHERE m.kode_satker = s.kode_satker)
       AND NOT EXISTS (SELECT 1 FROM integrasi.satker_turunan t
                        WHERE t.kode_satker = s.kode_satker OR t.induk_kode = s.kode_satker);
END
$$;
