-- Gambar untuk referensi pakaian dinas: satu gambar per jenis pakaian dan satu per spesifikasi.
--
-- Referensi pakaian dinas (jenis: PDH, PDL, ...; spesifikasi: Baju, Celana, Sepatu, ...) selama ini
-- hanya berupa nama. Operator yang diminta mengisi "Kemeja PDH" atau "Sepatu PDL" perlu melihat
-- apa yang dimaksud, dan admin atau validator pusat yang mengelola referensi perlu bisa
-- memasangkan gambarnya.
--
-- Disimpan di basis data (bytea), bukan berkas di disk: gambar referensi kecil (dibatasi 1 MiB,
-- PNG/JPEG/WebP), jumlahnya puluhan, dan ikut tercakup cadangan dan pemulihan basis data tanpa
-- volume tambahan. Tabel `ms_spesifikasi_pakaian_dinas_foto` lama (path berkas, tak pernah
-- ditulis atau dibaca aplikasi) dibiarkan: tidak disentuh, tidak dipakai.
--
-- Satu tabel, dua pemilik (kolom `jenis_id` atau `spesifikasi_id`, tepat salah satu), masing-masing
-- dengan kunci asing ON DELETE CASCADE: menghapus jenis atau spesifikasi ikut menghapus gambarnya.
--
-- ADITIF (expand): tabel baru, tak ada yang ada diubah, jadi `helm rollback` ke rilis lama aman.
-- Idempoten: dijalankan ulang tidak mengubah apa pun.
CREATE TABLE IF NOT EXISTS perlengkapan.pakaian_dinas_gambar (
    id             uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    jenis_id       uuid REFERENCES perlengkapan.ms_jenis_pakaian_dinas (id) ON DELETE CASCADE,
    spesifikasi_id uuid REFERENCES perlengkapan.ms_spesifikasi_pakaian_dinas (id) ON DELETE CASCADE,
    content_type   character varying(30) NOT NULL,
    data           bytea NOT NULL,
    ukuran_byte    integer NOT NULL,
    -- SHA-256 heksadesimal isi gambar: ETag, dan "versi" yang dibawa daftar referensi supaya
    -- layar tahu gambarnya ada dan kapan berganti tanpa mengunduhnya.
    checksum       character varying(64) NOT NULL,
    diubah_oleh    uuid,
    created_at     timestamp with time zone NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at     timestamp with time zone NOT NULL DEFAULT CURRENT_TIMESTAMP,
    CONSTRAINT pakaian_dinas_gambar_satu_pemilik
        CHECK (((jenis_id IS NOT NULL)::int + (spesifikasi_id IS NOT NULL)::int) = 1),
    CONSTRAINT pakaian_dinas_gambar_tipe
        CHECK (content_type IN ('image/png', 'image/jpeg', 'image/webp')),
    CONSTRAINT pakaian_dinas_gambar_ukuran
        CHECK (ukuran_byte > 0 AND ukuran_byte <= 1048576)
);

CREATE UNIQUE INDEX IF NOT EXISTS ux_pakaian_dinas_gambar_jenis
    ON perlengkapan.pakaian_dinas_gambar (jenis_id) WHERE jenis_id IS NOT NULL;
CREATE UNIQUE INDEX IF NOT EXISTS ux_pakaian_dinas_gambar_spesifikasi
    ON perlengkapan.pakaian_dinas_gambar (spesifikasi_id) WHERE spesifikasi_id IS NOT NULL;
