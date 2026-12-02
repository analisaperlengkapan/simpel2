//! Gambar referensi pakaian dinas (V022): satu per jenis pakaian dan satu per spesifikasi.
//!
//! * `mod.rs` (berkas ini) — aturan murni: apa yang boleh disimpan sebagai gambar;
//! * [`service`] — `PakaianDinasService`: memeriksa lalu menyimpan, menghapus, membaca;
//! * [`handlers`] — HTTP: multipart, peran, ETag; tanpa aturan bisnis;
//! * `repository::gambar` — SQL.
//!
//! Berkas datang dari pengguna dan disajikan kembali ke SEMUA peran, jadi kebijakan unggah server
//! (`shared::upload`: ekstensi dalam daftar putih, isi harus cocok dengan ekstensinya, jenis isi
//! diturunkan server) berlaku di sini juga, dan ditambah satu hal yang hanya berlaku bagi gambar:
//! berkas harus BISA DIDEKODE. Tanda tangan yang utuh dengan isi terpotong lolos pemeriksaan
//! tanda tangan, lalu menimpa gambar yang sedang berfungsi dengan berkas yang tak bisa
//! ditampilkan peramban. SVG sengaja tidak termasuk: ia dokumen yang dapat memuat skrip, dan
//! menyajikannya dari asal yang sama dengan aplikasi adalah XSS tersimpan.
//!
//! Batasnya, semuanya diperiksa dari kepala berkas sebelum apa pun dialokasikan dan semuanya
//! tertulis di pesan penolakan: 1 MB berkas, 4000 piksel per sisi, dan **4 juta piksel seluruhnya**
//! (mis. 2000×2000). Memori: membaca kepala 4 MiB, dan SATU anggaran 64 MiB per dekode untuk semua
//! format (PNG lewat batas alokasi pendekodenya; JPEG diperkirakan dari kepalanya karena
//! pendekodenya tak punya batas). PNG didekode langsung dengan crate `png`: profil warna `iCCP` dan
//! teks dilewati, buffer pikselnya dihitung dari kepala dan dibandingkan dengan anggaran sebelum
//! dialokasikan (lewat `image`, profil 64 MiB dikembangkan dengan anggaran tersendiri dan puncak
//! satu unggahan menjadi 69,4 MB; kini 6,3 MB untuk gambar yang sama). Paling banyak SATU dekode
//! berjalan pada satu saat (lihat `service`).

pub mod handlers;
pub mod service;

use image::{ImageError, ImageFormat, Limits};

use crate::shared::error::AppError;
use crate::shared::upload::validate_upload;

/// Batas ukuran berkas, sama dengan CHECK pada tabel (1 MiB).
pub const MAKS_BYTE_GAMBAR: usize = 1024 * 1024;
/// Sisi terpanjang yang diterima, dalam piksel. Dibatasi terpisah dari ukuran berkas: PNG 1 MiB
/// dapat memuat puluhan ribu piksel per sisi yang saat didekode memakan gigabyte memori.
pub const MAKS_SISI_PIKSEL: u32 = 4000;
/// Jumlah piksel paling banyak: 4 juta (mis. 2000×2000 atau 2560×1560), TERMASUK bila tiap sisinya
/// masih dalam batas di atas.
pub const MAKS_PIKSEL: u64 = 4_000_000;
/// Anggaran memori SATU dekode, untuk semua format: 64 MiB. PNG: pendekode `image` diberi batas
/// alokasi ini (RGBA 4 MP = 16 MB; PNG 16-bit 32 MB). JPEG: pendekodenya tak punya batas alokasi,
/// jadi pemakaiannya DIPERKIRAKAN dari kepala berkas (`perkiraan_memori_jpeg`) dan berkas yang
/// perkiraannya melebihi anggaran ditolak sebelum didekode. Dengan satu dekode sekaligus, puncak
/// memori proses akibat unggahan gambar paling banyak ini.
pub const ANGGARAN_DEKODE_BYTE: u64 = 64 * 1024 * 1024;
/// Anggaran untuk MEMBACA KEPALA berkas saja. Tanpa batas ini pendekode memakai batas bawaannya
/// (512 MiB) dan mengembangkan profil warna PNG (`iCCP`, dimampatkan) sebelum satu pun batas di atas
/// berlaku: berkas 1 MiB cukup untuk menghabiskan memori pod.
const ALOKASI_KEPALA_BYTE: u64 = 4 * 1024 * 1024;

/// Gambar yang lolos pemeriksaan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GambarSah {
    /// `image/png` atau `image/jpeg`: diturunkan dari ekstensi yang cocok dengan isinya.
    pub content_type: &'static str,
    /// Byte yang DISIMPAN: isi berkas, kecuali JPEG yang membawa data kamera sesudah gambarnya
    /// (foto bergerak): hanya gambar diamnya, sampai penanda EOI.
    pub byte: Vec<u8>,
    /// SHA-256 dari `byte`.
    pub checksum: String,
    pub lebar: u32,
    pub tinggi: u32,
}

fn galat(pesan: impl Into<String>) -> AppError {
    AppError::BadRequest(pesan.into())
}

/// Periksa berkas yang diunggah: ukuran, kebijakan unggah server, lalu dekode.
///
/// `tipe_klien` hanya dipakai untuk menolak pertentangan (`.png` yang mengaku `text/html`); yang
/// disimpan selalu jenis yang diturunkan server.
pub fn periksa_gambar(
    nama_berkas: &str,
    tipe_klien: Option<&str>,
    data: &[u8],
) -> Result<GambarSah, AppError> {
    if data.is_empty() {
        return Err(galat("Berkas kosong. Pilih gambar PNG atau JPEG."));
    }
    if data.len() > MAKS_BYTE_GAMBAR {
        return Err(galat(format!(
            "Gambar {:.1} MB melebihi batas 1 MB. Perkecil ukurannya lalu coba lagi.",
            data.len() as f64 / (1024.0 * 1024.0)
        )));
    }
    let sah = validate_upload(nama_berkas, tipe_klien, data)?;
    let format = match sah.ext {
        "png" => ImageFormat::Png,
        "jpg" | "jpeg" => ImageFormat::Jpeg,
        _ => {
            return Err(galat(
                "Pilih gambar PNG atau JPEG (bukan SVG, GIF, WebP, atau dokumen lain).",
            ));
        }
    };
    // Yang diperiksa dan disimpan: untuk JPEG, aliran pertamanya sampai EOI. Data sesudahnya (video
    // foto bergerak, trailer kamera) bukan bagian gambar yang ditampilkan.
    let mut info_jpeg = None;
    let byte: &[u8] = if format == ImageFormat::Jpeg {
        let info = analisis_jpeg(data).ok_or_else(galat_rusak)?;
        // Hanya data PINDAI yang diperiksa: ruas metadata (APP, COM, ...) boleh memuat byte apa pun.
        if info.kotak_mp4_di_data_pindai {
            return Err(galat_rusak());
        }
        let akhir = info.akhir;
        info_jpeg = Some(info);
        &data[..akhir]
    } else {
        data
    };
    let (lebar, tinggi) = dekode(byte, format, info_jpeg.as_ref(), ANGGARAN_DEKODE_BYTE)?;
    Ok(GambarSah {
        content_type: sah.content_type,
        checksum: checksum_gambar(byte),
        byte: byte.to_vec(),
        lebar,
        tinggi,
    })
}

fn galat_rusak() -> AppError {
    galat(
        "Gambar rusak atau terpotong sehingga tidak dapat ditampilkan. \
         Pilih berkas lain, atau simpan ulang gambarnya.",
    )
}

fn galat_terlalu_besar() -> AppError {
    galat(format!(
        "Gambar terlalu besar untuk diperiksa: paling banyak {MAKS_SISI_PIKSEL} piksel per sisi \
         dan {} juta piksel seluruhnya (mis. 2000×2000). Perkecil gambarnya lalu coba lagi.",
        MAKS_PIKSEL / 1_000_000
    ))
}

/// Akhir (indeks setelah penanda EOI `FF D9`) aliran JPEG pertama di `data`, atau `None` bila
/// berkas terpotong sebelum mencapainya.
///
/// Pendekode JPEG menganggap akhir yang terpotong di tengah data pindai sebagai berhasil (baris
/// yang tersisa diisi abu-abu), sehingga "bisa didekode" saja tak membuktikan berkas itu utuh.
/// Berkas utuh pun tak selalu BERAKHIR di EOI: foto bergerak Android dan sebagian kamera
/// menambahkan video atau trailer sesudah gambar yang lengkap. Jadi ruas-ruasnya dibaca satu per
/// satu (penanda, panjang, isi dilompati; data pindai dibaca sampai penanda berikutnya) dan yang
/// dicari adalah EOI yang SEBENARNYA. Pencarian byte `FF D9` mentah akan tertipu oleh gambar mini
/// EXIF di dalam APP1 yang punya EOI sendiri.
fn analisis_jpeg(data: &[u8]) -> Option<InfoJpeg> {
    if data.get(..2)? != [0xFF, 0xD8] {
        return None;
    }
    let mut info = InfoJpeg {
        akhir: 0,
        progresif: false,
        komponen: 3,
        kotak_mp4_di_data_pindai: false,
    };
    let mut i = 2;
    loop {
        // Penanda: satu atau lebih FF, lalu kodenya.
        if *data.get(i)? != 0xFF {
            return None;
        }
        while *data.get(i)? == 0xFF {
            i += 1;
        }
        let kode = *data.get(i)?;
        i += 1;
        match kode {
            0xD9 => {
                info.akhir = i;
                return Some(info);
            }
            // Penanda tanpa isi: TEM, RSTn, SOI.
            0x01 | 0xD0..=0xD8 => continue,
            0x00 => return None,
            _ => {}
        }
        let panjang = usize::from(u16::from_be_bytes([*data.get(i)?, *data.get(i + 1)?]));
        if panjang < 2 {
            return None;
        }
        let awal_ruas = i;
        // SOF (kecuali DHT, JPG, DAC): jumlah komponen dan apakah progresif, untuk perkiraan memori.
        if matches!(kode, 0xC0..=0xCF) && !matches!(kode, 0xC4 | 0xC8 | 0xCC) {
            info.progresif = matches!(kode, 0xC2 | 0xC6 | 0xCA | 0xCE);
            info.komponen = usize::from(*data.get(i + 7)?).max(1);
        }
        i = i.checked_add(panjang)?;
        if i > data.len() {
            return None;
        }
        if kode == 0xDA {
            // Data pindai: sampai penanda yang bukan `FF 00` (byte FF yang disisipi nol), bukan
            // RSTn, dan bukan FF pengisi.
            // Dari AWAL ruas SOS: kepalanya (panjang, komponen, parameter pindai) pun bukan metadata
            // bebas isi, dan sebuah gambar yang terpotong di dalam kepala itu lalu disambung trailer
            // tidak boleh lolos hanya karena kotaknya jatuh di sana.
            let mulai = awal_ruas;
            loop {
                let b = *data.get(i)?;
                if b != 0xFF {
                    i += 1;
                    continue;
                }
                match *data.get(i + 1)? {
                    0x00 | 0xD0..=0xD7 => i += 2,
                    0xFF => i += 1,
                    _ => break,
                }
            }
            info.kotak_mp4_di_data_pindai |= memuat_kotak_mp4(&data[mulai..i]);
        }
    }
}

/// Hasil membaca ruas-ruas sebuah JPEG.
#[derive(Debug, Clone, PartialEq, Eq)]
struct InfoJpeg {
    /// Indeks sesudah EOI aliran pertama.
    akhir: usize,
    /// SOF2 (dan padanannya): koefisien SELURUH gambar disimpan di memori saat didekode.
    progresif: bool,
    /// Jumlah komponen warna menurut SOF (1 abu-abu, 3 YCbCr, 4 CMYK).
    komponen: usize,
    /// Kotak MP4 `ftyp` di dalam DATA PINDAI (bukan di ruas metadata): lihat `memuat_kotak_mp4`.
    kotak_mp4_di_data_pindai: bool,
}

/// Perkiraan puncak memori pendekode JPEG untuk gambar `lebar`×`tinggi`: satu bidang 8-bit per
/// komponen, ditambah koefisien 16-bit seluruh gambar bila progresif, ditambah keluaran RGB.
/// Batas atas yang sengaja agak longgar. Contoh: 2000×2000 progresif tiga komponen = 12 + 24 + 12 MB
/// = 48 MB, yang di luar anggaran alokasi PNG lama (32 MiB) tetapi di dalam ANGGARAN_DEKODE_BYTE.
/// TERUKUR pada fixture 2000×2000 progresif 4:4:4 (`tests/fixtures/gambar`): puncak 36.097.488 byte
/// (34,4 MiB) untuk seluruh `periksa_gambar`, jadi perkiraan ini tetap batas atas; tesnya
/// (`a_progressive_four_megapixel_jpeg_peaks_inside_the_budget_and_the_estimate`) gagal bila
/// terukur melampauinya.
fn perkiraan_memori_jpeg(lebar: u32, tinggi: u32, komponen: usize, progresif: bool) -> u64 {
    let piksel = u64::from(lebar) * u64::from(tinggi);
    let komponen = komponen as u64;
    let koefisien = if progresif { piksel * komponen * 2 } else { 0 };
    piksel * komponen + koefisien + piksel * 3
}

/// Ukuran gambar dari kepalanya saja (tanpa mendekode), terhadap batas sisi dan luas, dengan
/// anggaran memori kecil untuk membaca kepala itu sendiri.
fn periksa_dimensi(data: &[u8], format: ImageFormat) -> Result<(u32, u32), AppError> {
    let mut batas = Limits::default();
    batas.max_alloc = Some(ALOKASI_KEPALA_BYTE);
    let mut pembaca = image::ImageReader::with_format(std::io::Cursor::new(data), format);
    pembaca.limits(batas);
    let (lebar, tinggi) = match pembaca.into_dimensions() {
        Ok(d) => d,
        Err(ImageError::Limits(_)) => return Err(galat_terlalu_besar()),
        Err(_) => return Err(galat_rusak()),
    };
    periksa_ukuran(lebar, tinggi)?;
    Ok((lebar, tinggi))
}

/// Ukuran gambar terhadap batas sisi dan luas.
fn periksa_ukuran(lebar: u32, tinggi: u32) -> Result<(), AppError> {
    if lebar > MAKS_SISI_PIKSEL
        || tinggi > MAKS_SISI_PIKSEL
        || u64::from(lebar) * u64::from(tinggi) > MAKS_PIKSEL
    {
        return Err(galat(format!(
            "Dimensi gambar ({lebar}×{tinggi} piksel) melebihi batas: paling banyak \
             {MAKS_SISI_PIKSEL} piksel per sisi dan {} juta piksel seluruhnya (mis. 2000×2000). \
             Perkecil gambarnya lalu coba lagi.",
            MAKS_PIKSEL / 1_000_000
        )));
    }
    Ok(())
}

/// Dekode penuh dengan batas dimensi dan alokasi, lalu kembalikan ukurannya. Gagal berarti
/// peramban pun tak akan dapat menampilkannya. Kepala diperiksa SEBELUM apa pun dialokasikan.
fn dekode(
    data: &[u8],
    format: ImageFormat,
    info_jpeg: Option<&InfoJpeg>,
    anggaran: u64,
) -> Result<(u32, u32), AppError> {
    match format {
        ImageFormat::Png => dekode_png(data, anggaran),
        ImageFormat::Jpeg => {
            let info = info_jpeg.ok_or_else(galat_rusak)?;
            let (lebar, tinggi) = periksa_dimensi(data, format)?;
            // Pendekode JPEG tak punya batas alokasi: anggarannya ditegakkan di sini, dari kepala.
            if perkiraan_memori_jpeg(lebar, tinggi, info.komponen, info.progresif) > anggaran {
                return Err(galat_terlalu_besar());
            }
            dekode_jpeg_ketat(data)
        }
        _ => Err(galat_rusak()),
    }
}

/// Galat pendekode `png`: batas sumber daya berarti "terlalu besar", yang lain berarti rusak.
fn galat_png(e: png::DecodingError) -> AppError {
    match e {
        png::DecodingError::LimitsExceeded => galat_terlalu_besar(),
        _ => galat_rusak(),
    }
}

/// Pendekode `png` yang disetel untuk unggahan: potongan `iCCP` dan teks DILEWATI (tak dipakai
/// menampilkan gambar, dan keduanya dimampatkan: 64 KB bisa mengembang jadi 64 MiB), batas alokasi
/// `anggaran`, dan palet/transparansi DIKEMBANGKAN.
///
/// Pengembangan itu bukan kosmetik. Tanpanya PNG berindeks (tipe warna 3) didekode apa adanya:
/// indeks disalin sebagai "piksel" tanpa pernah menengok palet, jadi berkas yang kehilangan
/// potongan `PLTE` tetap "berhasil" dan menimpa gambar yang berfungsi dengan yang tak dapat
/// ditampilkan peramban. Dengan `EXPAND` pendekode wajib mencari warnanya dan menolak palet yang
/// hilang (`PaletteRequired`). Ukuran buffer keluaran pun ikut terhitung dengan benar (indeks 1
/// byte menjadi RGB/RGBA 3–4 byte), padahal anggaran dibandingkan dengan ukuran itu.
fn pendekode_png(data: &[u8], anggaran: u64) -> png::Decoder<std::io::Cursor<&[u8]>> {
    let batas = png::Limits {
        bytes: usize::try_from(anggaran).unwrap_or(usize::MAX),
    };
    let mut pendekode = png::Decoder::new_with_limits(std::io::Cursor::new(data), batas);
    pendekode.set_ignore_iccp_chunk(true);
    pendekode.set_ignore_text_chunk(true);
    pendekode.set_transformations(png::Transformations::EXPAND);
    pendekode
}

/// Panjang `PLTE` paling banyak menurut spesifikasi: 256 entri RGB.
const PLTE_MAKS_BYTE: usize = 768;

/// Telusuri potongan mentah PNG SEBELUM pendekode menyentuhnya, dan tolak yang membuat crate `png`
/// panik alih-alih mengembalikan galat.
///
/// Crate itu hanya memeriksa panjang `PLTE` di 3..=768; panjang yang bukan kelipatan 3 lolos, lalu
/// saat palet dikembangkan sisa yang kurang dari satu entri diiris sebagai entri utuh
/// (`png-0.18.1/src/decoder/transform/palette.rs:74`, "range end index 3 out of range") dan
/// pendekode PANIK. Profil rilis memakai `panic = "abort"`, jadi satu unggahan oleh admin atau
/// validator pusat mematikan seluruh layanan; `catch_unwind` tak menolong di sana. Karena itu
/// bentuk potongannya dipastikan lebih dulu, tanpa mendekode apa pun.
///
/// Dari tanda tangan, potongan dibaca satu per satu (panjang, tipe, isi, CRC) sampai `IDAT` atau
/// `IEND`: sesudah itu yang dibaca adalah data piksel, urusan pendekode. Semua penjumlahan
/// memakai `checked_*`. Ditolak (`galat_rusak`): potongan yang panjangnya melampaui berkas,
/// berkas yang habis sebelum `IDAT`/`IEND`, `PLTE` yang kosong, bukan kelipatan 3, lebih dari 768
/// byte, atau muncul dua kali, dan (pada gambar berindeks) `tRNS` yang lebih panjang daripada
/// jumlah entri palet, yang oleh spesifikasi dilarang. CRC tidak diperiksa di sini.
fn periksa_potongan_png(data: &[u8]) -> Result<(), AppError> {
    const TANDA_TANGAN: usize = 8;
    const KEPALA: usize = 8;
    const CRC: usize = 4;
    const TIPE_WARNA_BERINDEKS: u8 = 3;
    let mut pos = TANDA_TANGAN;
    let mut tipe_warna: Option<u8> = None;
    let mut entri_palet: Option<usize> = None;
    loop {
        let isi_awal = pos.checked_add(KEPALA).ok_or_else(galat_rusak)?;
        let kepala = data.get(pos..isi_awal).ok_or_else(galat_rusak)?;
        let (panjang, tipe) = kepala.split_at(4);
        if tipe == b"IDAT" || tipe == b"IEND" {
            return Ok(());
        }
        let panjang = <[u8; 4]>::try_from(panjang)
            .ok()
            .map(u32::from_be_bytes)
            .and_then(|n| usize::try_from(n).ok())
            .ok_or_else(galat_rusak)?;
        let isi_akhir = isi_awal.checked_add(panjang).ok_or_else(galat_rusak)?;
        let potongan_akhir = isi_akhir.checked_add(CRC).ok_or_else(galat_rusak)?;
        if potongan_akhir > data.len() {
            return Err(galat_rusak());
        }
        let isi = &data[isi_awal..isi_akhir];
        match tipe {
            b"IHDR" => tipe_warna = isi.get(9).copied(),
            b"PLTE" => {
                if entri_palet.is_some()
                    || isi.is_empty()
                    || !isi.len().is_multiple_of(3)
                    || isi.len() > PLTE_MAKS_BYTE
                {
                    return Err(galat_rusak());
                }
                entri_palet = Some(isi.len() / 3);
            }
            b"tRNS"
                if tipe_warna == Some(TIPE_WARNA_BERINDEKS)
                    && isi.len() > entri_palet.unwrap_or(0) =>
            {
                return Err(galat_rusak());
            }
            _ => {}
        }
        pos = potongan_akhir;
    }
}

/// Ukuran PNG dari kepalanya saja, dibaca dengan anggaran kepala (`ALOKASI_KEPALA_BYTE`, 4 MiB)
/// dan bukan anggaran dekode: IHDR yang menyatakan lebar jutaan piksel ditolak di sini, sebelum
/// pendekode menyiapkan baris sebesar itu. Dikerjakan sebelum dekode penuh, seperti
/// `periksa_dimensi` untuk JPEG.
fn periksa_dimensi_png(data: &[u8]) -> Result<(u32, u32), AppError> {
    let pembaca = pendekode_png(data, ALOKASI_KEPALA_BYTE)
        .read_info()
        .map_err(galat_png)?;
    let (lebar, tinggi) = pembaca.info().size();
    periksa_ukuran(lebar, tinggi)?;
    Ok((lebar, tinggi))
}

/// Dekode PNG langsung dengan crate `png` (bukan lewat `image`), dalam anggaran `anggaran`.
///
/// Lewat `image`, profil warna `iCCP` (dimampatkan: 64 KB bisa mengembang jadi 64 MiB) dikembangkan
/// dengan anggaran tersendiri dan galat batasnya ditelan, sehingga profil itu bisa ada di memori
/// bersamaan dengan buffer piksel dan satu unggahan melampaui anggaran. Di sini kepala dibaca DUA
/// kali: pertama dengan anggaran kepala yang kecil (`periksa_dimensi_png`), baru kemudian dengan
/// anggaran penuh; sesudah itu ukuran buffer piksel dihitung dan dibandingkan dengan anggaran
/// SEBELUM dialokasikan.
fn dekode_png(data: &[u8], anggaran: u64) -> Result<(u32, u32), AppError> {
    periksa_potongan_png(data)?;
    let (lebar, tinggi) = periksa_dimensi_png(data)?;
    let mut pembaca = pendekode_png(data, anggaran)
        .read_info()
        .map_err(galat_png)?;
    let perlu = pembaca
        .output_buffer_size()
        .ok_or_else(galat_terlalu_besar)?;
    if perlu as u64 > anggaran {
        return Err(galat_terlalu_besar());
    }
    let mut buffer = vec![0u8; perlu];
    pembaca.next_frame(&mut buffer).map_err(galat_png)?;
    Ok((lebar, tinggi))
}

/// Apakah `data` — DATA PINDAI sebuah JPEG, tidak pernah ruas metadatanya — memuat kotak `ftyp` MP4
/// (`00 00 00 nn 'f' 't' 'y' 'p'`)? Di dalam data pindai sampai EOI-nya ini berarti sebuah gambar yang TERPOTONG lalu disambung langsung dengan video
/// (foto bergerak): trailer itu punya `FF D9`-nya sendiri, sehingga pembacaan ruas membaca data
/// pindai yang rusak sampai ke dalamnya dan menganggap `FF D9` itu EOI gambar. Pendekode, bahkan
/// dalam mode ketat, tak bisa membedakannya: bit-bit video terbaca sebagai data pindai yang sah dan
/// baris yang hilang terisi sampah (diukur: 300 dari 459 titik potong pada fixture lolos mode
/// ketat saja). Foto bergerak yang LENGKAP tak terkena: gambarnya sudah berakhir di EOI-nya
/// sendiri, sebelum kotak ini, dan hanya bagian itu yang diperiksa. Ruas metadata (APP, COM, ...)
/// dilompati pembacaan ruas karena panjangnya diumumkan, dan boleh memuat byte apa pun, pola ini
/// termasuk; memeriksanya akan menolak JPEG yang utuh.
///
/// Ini aturan khusus untuk trailer MP4, satu-satunya tata letak yang kami kenal; pola empat byte
/// beserta tiga nol di depannya nyaris mustahil muncul di data pindai yang dimampatkan.
fn memuat_kotak_mp4(data: &[u8]) -> bool {
    data.windows(8)
        .any(|w| w[..3] == [0, 0, 0] && &w[4..] == b"ftyp")
}

/// Dekode JPEG dalam mode KETAT. Pendekode `image` bersikap longgar: JPEG yang terpotong di tengah
/// data pindai diterima dan sisanya diisi abu-abu, dan bila yang menyusul sesudah potongan itu
/// adalah trailer kamera (yang punya `FF D9`-nya sendiri), pembacaan ruas pun berhenti di penanda itu
/// dan menganggapnya EOI gambar. Mode ketat menolak data pindai yang berakhir sebelum waktunya.
/// Dimensi sudah diperiksa dari kepala (`periksa_dimensi`) dan dibatasi lagi di sini.
fn dekode_jpeg_ketat(data: &[u8]) -> Result<(u32, u32), AppError> {
    use zune_jpeg::JpegDecoder;
    use zune_jpeg::zune_core::bytestream::ZCursor;
    use zune_jpeg::zune_core::options::DecoderOptions;

    let opsi = DecoderOptions::default()
        .set_strict_mode(true)
        .set_max_width(MAKS_SISI_PIKSEL as usize)
        .set_max_height(MAKS_SISI_PIKSEL as usize);
    let mut pendekode = JpegDecoder::new_with_options(ZCursor::new(data), opsi);
    pendekode.decode().map_err(|_| galat_rusak())?;
    let (lebar, tinggi) = pendekode.dimensions().ok_or_else(galat_rusak)?;
    Ok((
        u32::try_from(lebar).map_err(|_| galat_rusak())?,
        u32::try_from(tinggi).map_err(|_| galat_rusak())?,
    ))
}

/// SHA-256 heksadesimal isi gambar: ETag dan versinya.
pub fn checksum_gambar(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(data))
}

/// Versi pendek yang dibawa daftar referensi (awalan checksum): cukup untuk membedakan dua gambar
/// pada pemilik yang sama dan untuk memecah cache peramban saat gambar diganti.
pub fn versi_dari_checksum(checksum: &str) -> String {
    checksum.chars().take(16).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{DynamicImage, RgbImage};
    use std::io::Cursor;

    /// Mengukur puncak alokasi di utas pemanggil, untuk membuktikan batas memori alih-alih
    /// mengandaikannya. Hanya ada di biner uji pustaka ini.
    mod pengukur {
        use std::alloc::{GlobalAlloc, Layout, System};
        use std::cell::Cell;

        thread_local! {
            static SEKARANG: Cell<usize> = const { Cell::new(0) };
            static PUNCAK: Cell<usize> = const { Cell::new(0) };
        }

        fn catat(selisih: isize) {
            let _ = SEKARANG.try_with(|s| {
                let baru = (s.get() as isize + selisih).max(0) as usize;
                s.set(baru);
                let _ = PUNCAK.try_with(|p| {
                    if baru > p.get() {
                        p.set(baru);
                    }
                });
            });
        }

        pub struct Pengukur;

        // SAFETY: meneruskan setiap panggilan ke `System` apa adanya; hanya menambahkan hitungan
        // di variabel thread-local tanpa destruktor (tak ada alokasi di dalam pencatatan).
        unsafe impl GlobalAlloc for Pengukur {
            unsafe fn alloc(&self, l: Layout) -> *mut u8 {
                let p = unsafe { System.alloc(l) };
                if !p.is_null() {
                    catat(l.size() as isize);
                }
                p
            }
            unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
                let p = unsafe { System.alloc_zeroed(l) };
                if !p.is_null() {
                    catat(l.size() as isize);
                }
                p
            }
            unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
                unsafe { System.dealloc(p, l) };
                catat(-(l.size() as isize));
            }
            unsafe fn realloc(&self, p: *mut u8, l: Layout, baru: usize) -> *mut u8 {
                let q = unsafe { System.realloc(p, l, baru) };
                if !q.is_null() {
                    catat(baru as isize - l.size() as isize);
                }
                q
            }
        }

        /// Jalankan `f` dan kembalikan hasilnya beserta puncak byte yang dialokasikan utas ini.
        pub fn ukur<T>(f: impl FnOnce() -> T) -> (T, usize) {
            SEKARANG.with(|s| s.set(0));
            PUNCAK.with(|p| p.set(0));
            let hasil = f();
            (hasil, PUNCAK.with(Cell::get))
        }
    }

    #[global_allocator]
    static PENGUKUR: pengukur::Pengukur = pengukur::Pengukur;

    fn kodekan(format: ImageFormat, lebar: u32, tinggi: u32) -> Vec<u8> {
        let gambar = DynamicImage::ImageRgb8(RgbImage::from_fn(lebar, tinggi, |x, y| {
            image::Rgb([(x * 7) as u8, (y * 5) as u8, 90])
        }));
        let mut keluar = Cursor::new(Vec::new());
        gambar.write_to(&mut keluar, format).unwrap();
        keluar.into_inner()
    }

    fn png() -> Vec<u8> {
        kodekan(ImageFormat::Png, 40, 30)
    }

    fn jpeg() -> Vec<u8> {
        kodekan(ImageFormat::Jpeg, 40, 30)
    }

    #[test]
    fn a_real_png_and_a_real_jpeg_are_accepted_with_their_derived_type() {
        let a = periksa_gambar("baju.png", Some("image/png"), &png()).unwrap();
        assert_eq!((a.content_type, a.lebar, a.tinggi), ("image/png", 40, 30));
        let b = periksa_gambar("baju.JPG", None, &jpeg()).unwrap();
        assert_eq!(b.content_type, "image/jpeg");
        assert_eq!(periksa_gambar("baju.jpeg", None, &jpeg()).unwrap(), b);
        assert_eq!(b.checksum.len(), 64);
    }

    #[test]
    fn the_extension_must_agree_with_the_content() {
        // A JPEG named .png, a PNG named .jpg: the server policy refuses both.
        for (nama, isi) in [("x.png", jpeg()), ("x.jpg", png())] {
            let e = periksa_gambar(nama, None, &isi).unwrap_err().to_string();
            assert!(e.contains("tidak sesuai dengan ekstensi"), "{nama}: {e}");
        }
        // No extension, or one outside the picture allowlist.
        assert!(periksa_gambar("gambar", None, &png()).is_err());
        let e = periksa_gambar("x.pdf", None, b"%PDF-1.4 isi")
            .unwrap_err()
            .to_string();
        assert!(e.contains("PNG atau JPEG"), "{e}");
        // The client's own claim cannot contradict the name.
        let e = periksa_gambar("x.png", Some("text/html"), &png())
            .unwrap_err()
            .to_string();
        assert!(e.contains("Tipe konten"), "{e}");
    }

    #[test]
    fn webp_svg_gif_and_the_rest_are_refused_whatever_they_are_called() {
        let mut webp = b"RIFF".to_vec();
        webp.extend_from_slice(&[0, 0, 0, 0]);
        webp.extend_from_slice(b"WEBPVP8 ");
        for (nama, isi) in [
            ("x.webp", &webp[..]),
            (
                "x.svg",
                &b"<svg xmlns='http://www.w3.org/2000/svg'><script>alert(1)</script></svg>"[..],
            ),
            ("x.png", b"<html><script>alert(1)</script></html>"),
            ("x.png", b"GIF89a\x01\x00\x01\x00"),
            ("x.png", b"MZ\x90\x00\x03"),
            ("x.gif", b"GIF89a\x01\x00\x01\x00"),
        ] {
            assert!(
                periksa_gambar(nama, None, isi).is_err(),
                "{nama} {:?}",
                &isi[..isi.len().min(8)]
            );
        }
    }

    #[test]
    fn a_file_that_cannot_be_decoded_is_refused_even_with_an_intact_signature() {
        // The reported case: signature in place, image data cut off or never there.
        let mut terpotong = png();
        terpotong.truncate(terpotong.len() / 2);
        let e = periksa_gambar("x.png", None, &terpotong)
            .unwrap_err()
            .to_string();
        assert!(e.contains("rusak atau terpotong"), "{e}");
        let hanya_tanda = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        assert!(periksa_gambar("x.png", None, &hanya_tanda).is_err());
        let mut tanda_jpeg = vec![0xFF, 0xD8, 0xFF, 0xE0, 0, 0x10, b'J', b'F', b'I', b'F'];
        tanda_jpeg.extend_from_slice(&[7; 64]);
        assert!(periksa_gambar("x.jpg", None, &tanda_jpeg).is_err());
        // Garbage after a valid header.
        let mut rusak = png();
        let n = rusak.len();
        for b in &mut rusak[n / 2..] {
            *b = 0xAB;
        }
        assert!(periksa_gambar("x.png", None, &rusak).is_err());
    }

    /// Indeks akhir aliran pertama menurut pembacaan ruas.
    fn akhir_aliran(data: &[u8]) -> Option<usize> {
        analisis_jpeg(data).map(|i| i.akhir)
    }

    /// Sisipkan satu ruas APP1 berisi `isi` tepat sesudah SOI.
    fn dengan_app1(jpeg: &[u8], isi: &[u8]) -> Vec<u8> {
        let mut keluar = jpeg[..2].to_vec();
        keluar.extend_from_slice(&[0xFF, 0xE1]);
        keluar.extend_from_slice(&((isi.len() + 2) as u16).to_be_bytes());
        keluar.extend_from_slice(isi);
        keluar.extend_from_slice(&jpeg[2..]);
        keluar
    }

    #[test]
    fn a_jpeg_cut_off_inside_its_scan_data_is_refused_though_the_decoder_would_accept_it() {
        let utuh = jpeg();
        assert!(periksa_gambar("x.jpg", None, &utuh).is_ok());
        // The premise, shown rather than assumed: for some cuts the decoder ITSELF reports success
        // (the missing rows come back grey), so decoding proves nothing about completeness and the
        // marker walk has to.
        let dekode_menerima = |potong: usize| {
            image::load_from_memory_with_format(&utuh[..potong], ImageFormat::Jpeg).is_ok()
        };
        let diterima: Vec<usize> = (utuh.len() / 2..utuh.len() - 1)
            .filter(|p| dekode_menerima(*p))
            .collect();
        assert!(
            !diterima.is_empty(),
            "the fixture must include a cut the decoder accepts, or this test proves nothing"
        );
        for potong in [
            3,
            10,
            utuh.len() / 4,
            utuh.len() / 2,
            utuh.len() * 9 / 10,
            utuh.len() - 2,
            utuh.len() - 1,
        ]
        .into_iter()
        .chain(diterima.iter().copied())
        {
            let e = periksa_gambar("x.jpg", None, &utuh[..potong])
                .unwrap_err()
                .to_string();
            assert!(e.contains("rusak atau terpotong"), "cut at {potong}: {e}");
        }
    }

    #[test]
    fn a_jpeg_cut_off_inside_its_image_and_followed_by_a_camera_trailer_is_refused_at_every_cut() {
        // The trailer has its own FF D9, so the segment walk reads the damaged scan straight into it
        // and calls that the end of the image; only a strict decode notices the scan ended early.
        const TRAILER: &[u8] = b"\0\0\0\x18ftypmp42\0\0\0\0mp42isom\xFF\xD9";
        let utuh = jpeg();
        let mut diterima = Vec::new();
        for potong in utuh.len() / 2..=utuh.len() - 2 {
            let mut berkas = utuh[..potong].to_vec();
            berkas.extend_from_slice(TRAILER);
            if periksa_gambar("foto.jpg", None, &berkas).is_ok() {
                diterima.push(potong);
            }
        }
        assert!(
            diterima.is_empty(),
            "cut points ({} of {}) that were accepted: {diterima:?}",
            diterima.len(),
            utuh.len() / 2 - 1
        );
        // And the same trailer after the COMPLETE still is the accepted camera layout.
        let mut lengkap = utuh.clone();
        lengkap.extend_from_slice(TRAILER);
        assert_eq!(
            periksa_gambar("foto.jpg", None, &lengkap).unwrap().byte,
            utuh
        );
    }

    #[test]
    fn mp4_looking_bytes_in_metadata_segments_do_not_make_a_complete_jpeg_corrupt() {
        // A COMPLETE 40x30 JPEG whose application metadata happens to hold the eight bytes. The
        // segments are skipped by their declared length, so they are not scan data and must not be
        // searched: the picture decodes fine and has to be accepted, byte for byte.
        let utuh = jpeg();
        let kotak = b"\0\0\0\x18ftypmp42\0\0\0\0mp42isom";
        for kode in [0xE1u8, 0xEF, 0xFE] {
            // APP1, APP15, COM
            let mut berkas = utuh[..2].to_vec();
            berkas.extend_from_slice(&[0xFF, kode]);
            berkas.extend_from_slice(&((kotak.len() + 2) as u16).to_be_bytes());
            berkas.extend_from_slice(kotak);
            berkas.extend_from_slice(&utuh[2..]);
            let info = analisis_jpeg(&berkas).unwrap();
            assert!(!info.kotak_mp4_di_data_pindai, "segment {kode:#x}");
            let sah = periksa_gambar("x.jpg", None, &berkas)
                .unwrap_or_else(|e| panic!("segment {kode:#x} rejected: {e}"));
            assert_eq!((sah.lebar, sah.tinggi), (40, 30));
            assert_eq!(sah.byte, berkas, "stored whole, metadata included");
        }
        // The rejection for a truncated scan + trailer stays (the every-cut test above), and the
        // pattern in the SCAN is what the walk reports.
        let mut potong = utuh[..utuh.len() * 9 / 10].to_vec();
        potong.extend_from_slice(kotak);
        potong.extend_from_slice(&[0xFF, 0xD9]);
        assert!(analisis_jpeg(&potong).unwrap().kotak_mp4_di_data_pindai);
    }

    #[test]
    fn strict_decoding_refuses_damage_inside_the_scan_that_the_lenient_decoder_tolerates() {
        // Shown, not assumed, what the strict decode adds. It does NOT detect truncation once an end
        // marker is present (measured: of the ~300 cut-and-EOI variants none is refused by it; the
        // bits that follow simply read as scan data), which is what the segment walk and the MP4
        // rule are for. It does refuse a marker or a missing run INSIDE the scan, which the lenient
        // decoder shrugs off: those are the fixtures here. Each one passes the walk (no MP4 box,
        // an end marker), decodes in the lenient decoder, and fails only the strict one.
        let utuh = jpeg();
        let sos = utuh.windows(2).position(|w| w == [0xFF, 0xDA]).unwrap();
        let mut variasi: Vec<Vec<u8>> = Vec::new();
        for p in sos + 14..utuh.len() - 2 {
            let mut a = utuh.clone();
            a[p] = 0xFF;
            a[p + 1] = 0xD1;
            variasi.push(a);
            let mut a = utuh.clone();
            a.drain(p..p + 3);
            variasi.push(a);
        }
        let hanya_ketat: Vec<&Vec<u8>> = variasi
            .iter()
            .filter(|b| {
                analisis_jpeg(b).is_some_and(|i| !i.kotak_mp4_di_data_pindai)
                    && image::load_from_memory_with_format(b, ImageFormat::Jpeg).is_ok()
                    && dekode_jpeg_ketat(&b[..analisis_jpeg(b).unwrap().akhir]).is_err()
            })
            .collect();
        assert!(
            !hanya_ketat.is_empty(),
            "the fixture must include damage only the strict decode refuses, or this proves nothing"
        );
        for berkas in hanya_ketat {
            assert!(periksa_gambar("x.jpg", None, berkas).is_err());
        }
    }

    #[test]
    fn decoder_memory_is_estimated_from_the_header_and_held_to_one_budget() {
        // The reviewer's example: a 2000x2000 progressive JPEG with three full-resolution channels.
        let ukuran = perkiraan_memori_jpeg(2000, 2000, 3, true);
        assert_eq!(
            ukuran, 48_000_000,
            "12 MB planes + 24 MB coefficients + 12 MB RGB"
        );
        assert!(
            ukuran > 34 * 1024 * 1024,
            "more than the old 32 MiB allowance would have held"
        );
        assert!(
            ukuran <= ANGGARAN_DEKODE_BYTE,
            "and inside the single budget"
        );
        // The largest accepted area, even as 4-component progressive, still fits; baseline is lighter.
        assert!(perkiraan_memori_jpeg(2000, 2000, 4, true) <= ANGGARAN_DEKODE_BYTE);
        assert!(perkiraan_memori_jpeg(2000, 2000, 3, false) < ukuran);
        // Beyond the area limit the estimate is far over, which is why the area limit exists.
        assert!(perkiraan_memori_jpeg(4000, 4000, 4, true) > ANGGARAN_DEKODE_BYTE);
        // And the budget is ENFORCED before the decode: the same real JPEG under a tiny budget.
        let utuh = jpeg();
        let info = analisis_jpeg(&utuh).unwrap();
        assert!(!info.progresif && info.komponen == 3, "{info:?}");
        assert!(dekode(&utuh, ImageFormat::Jpeg, Some(&info), 1_000_000).is_ok());
        let e = dekode(&utuh, ImageFormat::Jpeg, Some(&info), 1000)
            .unwrap_err()
            .to_string();
        assert!(e.contains("terlalu besar"), "{e}");
        // The same budget bounds PNG through the decoder's own allocation limit.
        let png = png();
        assert!(dekode(&png, ImageFormat::Png, None, ANGGARAN_DEKODE_BYTE).is_ok());
        assert!(dekode(&png, ImageFormat::Png, None, 100).is_err());
        // The pixel buffer is sized from the header and compared with the budget BEFORE it is
        // allocated: a 2000x1000 RGB picture needs 6 MB, which a 1 MB budget refuses and a 10 MB
        // one allows (the decoder's own limit alone would let the 6 MB buffer through).
        let lebar = png_dengan_profil_besar(2000, 1000, 0);
        let e = dekode(&lebar, ImageFormat::Png, None, 1_000_000)
            .unwrap_err()
            .to_string();
        assert!(e.contains("terlalu besar"), "{e}");
        assert!(dekode(&lebar, ImageFormat::Png, None, 10_000_000).is_ok());
    }

    #[test]
    fn the_segment_walk_reads_the_frame_header_for_progressive_and_component_count() {
        // A hand-made frame header is enough for the walk: SOF2, 3 components.
        let mut j = vec![
            0xFF, 0xD8, 0xFF, 0xC2, 0x00, 0x11, 8, 0x07, 0xD0, 0x07, 0xD0, 3,
        ];
        j.extend_from_slice(&[1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1]);
        j.extend_from_slice(&[0xFF, 0xD9]);
        let info = analisis_jpeg(&j).unwrap();
        assert!(info.progresif);
        assert_eq!(info.komponen, 3);
        assert_eq!(info.akhir, j.len());
        // SOF0 is baseline.
        j[3] = 0xC0;
        assert!(!analisis_jpeg(&j).unwrap().progresif);
    }

    #[test]
    fn the_mp4_box_rule_needs_the_whole_pattern_not_just_the_letters() {
        assert!(memuat_kotak_mp4(b"xx\0\0\0\x18ftypmp42"));
        assert!(memuat_kotak_mp4(b"\0\0\0\x1cftypisom"));
        assert!(!memuat_kotak_mp4(b"ftyp"), "the letters alone");
        assert!(
            !memuat_kotak_mp4(b"abcdftypmp42"),
            "no size field before them"
        );
        assert!(!memuat_kotak_mp4(&jpeg()), "an ordinary JPEG");
        assert!(!memuat_kotak_mp4(&dengan_app1(
            &jpeg(),
            b"Exif\0\0metadata"
        )));
    }

    #[test]
    fn a_complete_jpeg_with_camera_data_after_it_is_accepted_and_only_the_still_is_kept() {
        // Motion Photos and some cameras append a video or a trailer after a COMPLETE still. The
        // trailer here even contains FF D9 and a "ftyp" box, like the real thing.
        let utuh = jpeg();
        let mut dengan_trailer = utuh.clone();
        dengan_trailer.extend_from_slice(b"\0\0\0\x18ftypmp42\0\0\0\0mp42isom");
        dengan_trailer.extend_from_slice(&[0xFF, 0xD9, 0xFF, 0xD8, 0x12, 0x34, 0xFF, 0xD9, 0x00]);
        dengan_trailer.extend(std::iter::repeat_n(0xA5u8, 4096));
        let sah = periksa_gambar("foto.jpg", None, &dengan_trailer).unwrap();
        assert_eq!((sah.lebar, sah.tinggi), (40, 30));
        assert_eq!(sah.byte, utuh, "the video/trailer is not stored");
        assert_eq!(sah.checksum, checksum_gambar(&utuh));
        // The same file cut off INSIDE the still is still refused, trailer or not.
        let mut terpotong = utuh[..utuh.len() / 2].to_vec();
        terpotong.extend_from_slice(&dengan_trailer[utuh.len()..]);
        assert!(periksa_gambar("foto.jpg", None, &terpotong).is_err());
    }

    #[test]
    fn an_embedded_thumbnail_with_its_own_end_marker_does_not_fool_the_walk() {
        // EXIF thumbnails are whole JPEGs inside an APP1 segment, each with its own FF D9.
        let utuh = jpeg();
        let mini = jpeg();
        let berminiatur = dengan_app1(&utuh, &mini);
        let sah = periksa_gambar("x.jpg", None, &berminiatur).unwrap();
        assert_eq!(sah.byte, berminiatur);
        // Cut the MAIN image: the thumbnail's FF D9 is still in the file, but it is not the end.
        let potong = berminiatur.len() - 10;
        assert!(periksa_gambar("x.jpg", None, &berminiatur[..potong]).is_err());
        // A segment that claims more bytes than the file has.
        let mut rusak = utuh.clone();
        rusak.truncate(8);
        assert!(periksa_gambar("x.jpg", None, &rusak).is_err());
    }

    #[test]
    fn the_end_of_the_first_stream_is_found_by_walking_the_segments() {
        let utuh = jpeg();
        assert_eq!(akhir_aliran(&utuh), Some(utuh.len()));
        let mut dua = utuh.clone();
        dua.extend_from_slice(&utuh);
        assert_eq!(
            akhir_aliran(&dua),
            Some(utuh.len()),
            "the first stream only"
        );
        assert_eq!(akhir_aliran(&[]), None);
        assert_eq!(akhir_aliran(&[0xFF, 0xD8]), None);
        assert_eq!(akhir_aliran(&[0xFF, 0xD8, 0xFF, 0xD9]), Some(4));
        assert_eq!(akhir_aliran(b"GIF89a"), None);
    }

    /// Satu potongan PNG: panjang, tipe, isi, CRC.
    fn potongan_png(tipe: &[u8; 4], isi: &[u8]) -> Vec<u8> {
        let mut c = (isi.len() as u32).to_be_bytes().to_vec();
        let mut badan = tipe.to_vec();
        badan.extend_from_slice(isi);
        let mut crc = !0u32;
        for b in &badan {
            crc ^= u32::from(*b);
            for _ in 0..8 {
                crc = if crc & 1 == 1 {
                    0xEDB8_8320 ^ (crc >> 1)
                } else {
                    crc >> 1
                };
            }
        }
        c.extend_from_slice(&badan);
        c.extend_from_slice(&(!crc).to_be_bytes());
        c
    }

    /// PNG RGB 8-bit `lebar`×`tinggi` satu warna yang SAH, dengan profil warna `iCCP` yang
    /// mengembang menjadi `profil_mib` MiB nol (puluhan KB di kabel).
    fn png_dengan_profil_besar(lebar: u32, tinggi: u32, profil_mib: usize) -> Vec<u8> {
        use flate2::{Compression, write::ZlibEncoder};
        use std::io::Write;
        let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        let mut ihdr = lebar.to_be_bytes().to_vec();
        ihdr.extend_from_slice(&tinggi.to_be_bytes());
        ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
        png.extend(potongan_png(b"IHDR", &ihdr));
        if profil_mib > 0 {
            let mut profil = b"x\0\0".to_vec();
            let mut z = ZlibEncoder::new(Vec::new(), Compression::best());
            let nol = vec![0u8; 1024 * 1024];
            for _ in 0..profil_mib {
                z.write_all(&nol).unwrap();
            }
            profil.extend_from_slice(&z.finish().unwrap());
            png.extend(potongan_png(b"iCCP", &profil));
        }
        // Setiap baris: byte filter 0 lalu piksel (satu warna).
        let baris = {
            let mut b = vec![0u8];
            b.extend(std::iter::repeat_n([40u8, 90, 140], lebar as usize).flatten());
            b
        };
        let mut idat = ZlibEncoder::new(Vec::new(), Compression::best());
        for _ in 0..tinggi {
            idat.write_all(&baris).unwrap();
        }
        png.extend(potongan_png(b"IDAT", &idat.finish().unwrap()));
        png.extend(potongan_png(b"IEND", &[]));
        png
    }

    #[test]
    fn a_whole_upload_with_a_huge_colour_profile_stays_inside_the_decode_budget() {
        // A VALID 2000x1000 picture carrying a 64 MiB colour profile (a few dozen KB on the wire).
        // Through `image` the profile is expanded with a budget of its own and sits in memory next to
        // the 6 MB pixel buffer; decoded directly with the chunk skipped, only the buffer is held.
        let png = png_dengan_profil_besar(2000, 1000, 64);
        assert!(png.len() < MAKS_BYTE_GAMBAR, "{} bytes", png.len());
        let (hasil, puncak) = pengukur::ukur(|| periksa_gambar("x.png", None, &png));
        let sah = hasil.expect("the picture itself is valid; only its profile is ignored");
        assert_eq!((sah.lebar, sah.tinggi), (2000, 1000));
        // The way this was decoded before: `image`, with the same budget as its allocation limit.
        let (_, puncak_lama) = pengukur::ukur(|| {
            let mut batas = Limits::default();
            batas.max_alloc = Some(ANGGARAN_DEKODE_BYTE);
            let mut pembaca = image::ImageReader::with_format(Cursor::new(&png), ImageFormat::Png);
            pembaca.limits(batas);
            pembaca.decode().ok().map(|g| g.width())
        });
        eprintln!(
            "png-profil-64MiB 2000x1000: puncak sesudah={puncak} sebelum(image)={puncak_lama}"
        );
        assert!(
            puncak <= ANGGARAN_DEKODE_BYTE as usize,
            "the whole upload peaked at {puncak} bytes, over the {ANGGARAN_DEKODE_BYTE} budget"
        );
        assert!(
            puncak < puncak_lama,
            "decoding directly holds less than going through `image` ({puncak} vs {puncak_lama})"
        );
        // A profile that is NOT there peaks no lower: the pixel buffer is what is held.
        let polos = png_dengan_profil_besar(2000, 1000, 0);
        let (_, puncak_polos) = pengukur::ukur(|| periksa_gambar("x.png", None, &polos));
        assert!(
            puncak <= puncak_polos + 1024 * 1024,
            "the ignored profile costs nothing ({puncak} vs {puncak_polos} without it)"
        );
    }

    #[test]
    fn a_progressive_four_megapixel_jpeg_peaks_inside_the_budget_and_the_estimate() {
        // 2000x2000, three full-resolution channels (4:4:4), progressive: the worst case the area
        // limit allows. Made with jpeg-encoder (the `image` encoder cannot write progressive).
        const PROGRESIF: &[u8] =
            include_bytes!("../../../tests/fixtures/gambar/progresif_2000x2000_444.jpg");
        assert!(PROGRESIF.len() < MAKS_BYTE_GAMBAR);
        let info = analisis_jpeg(PROGRESIF).expect("the fixture is a well-formed JPEG");
        assert!(info.progresif && info.komponen == 3, "{info:?}");
        let (hasil, puncak) = pengukur::ukur(|| periksa_gambar("x.jpg", None, PROGRESIF));
        let sah = hasil.expect("a complete progressive JPEG within the limits is accepted");
        assert_eq!((sah.lebar, sah.tinggi), (2000, 2000));
        let perkiraan = perkiraan_memori_jpeg(2000, 2000, 3, true);
        eprintln!("jpeg-progresif 2000x2000 4:4:4: puncak terukur={puncak} perkiraan={perkiraan}");
        assert!(
            puncak <= ANGGARAN_DEKODE_BYTE as usize,
            "measured peak {puncak} over the {ANGGARAN_DEKODE_BYTE} budget"
        );
        assert!(
            puncak as u64 <= perkiraan,
            "the estimate ({perkiraan}) must stay an upper bound on the measured peak ({puncak})"
        );
    }

    #[test]
    fn a_png_colour_profile_bomb_cannot_make_the_header_read_allocate_much() {
        use flate2::{Compression, write::ZlibEncoder};
        use std::io::Write;
        // A valid 1x1 PNG whose iCCP chunk is 64 MiB of zeros once inflated: ~64 KB on the wire.
        // Under the library's default 512 MiB budget the header read would expand all of it
        // before any of our limits applies; with the header budget it is refused.
        let mut profil = b"x\0\0".to_vec();
        let mut z = ZlibEncoder::new(Vec::new(), Compression::best());
        let nol = vec![0u8; 1024 * 1024];
        for _ in 0..64 {
            z.write_all(&nol).unwrap();
        }
        profil.extend_from_slice(&z.finish().unwrap());
        let potong = |tipe: &[u8; 4], isi: &[u8]| {
            let mut c = (isi.len() as u32).to_be_bytes().to_vec();
            let mut badan = tipe.to_vec();
            badan.extend_from_slice(isi);
            let crc = {
                let mut c = !0u32;
                for b in &badan {
                    c ^= u32::from(*b);
                    for _ in 0..8 {
                        c = if c & 1 == 1 {
                            0xEDB8_8320 ^ (c >> 1)
                        } else {
                            c >> 1
                        };
                    }
                }
                !c
            };
            c.extend_from_slice(&badan);
            c.extend_from_slice(&crc.to_be_bytes());
            c
        };
        let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        png.extend(potong(b"IHDR", &[0, 0, 0, 1, 0, 0, 0, 1, 8, 2, 0, 0, 0]));
        png.extend(potong(b"iCCP", &profil));
        let mut idat = ZlibEncoder::new(Vec::new(), Compression::default());
        idat.write_all(&[0, 10, 20, 30]).unwrap();
        png.extend(potong(b"IDAT", &idat.finish().unwrap()));
        png.extend(potong(b"IEND", &[]));
        assert!(png.len() < MAKS_BYTE_GAMBAR, "{} bytes", png.len());
        // Memory, measured: what the header read allocates on this thread at its peak. With the
        // library's default budget the profile is expanded into memory first; with ours it is not.
        let (_, puncak_bawaan) = pengukur::ukur(|| {
            image::ImageReader::with_format(Cursor::new(&png), ImageFormat::Png)
                .into_dimensions()
                .ok()
        });
        let (hasil, puncak) = pengukur::ukur(|| periksa_dimensi(&png, ImageFormat::Png));
        assert!(
            puncak_bawaan > 32 * 1024 * 1024,
            "premise: the default budget allocates the whole profile ({puncak_bawaan} bytes)"
        );
        assert!(
            puncak < 8 * 1024 * 1024,
            "the header budget bounds the read ({puncak} bytes, default {puncak_bawaan})"
        );
        // Whatever the verdict on the picture itself, it is not an allocation of the profile.
        let _ = hasil;
        // Without the bomb the same shape is a fine 1x1 picture.
        let mut bersih = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        bersih.extend(potong(b"IHDR", &[0, 0, 0, 1, 0, 0, 0, 1, 8, 2, 0, 0, 0]));
        let mut idat = ZlibEncoder::new(Vec::new(), Compression::default());
        idat.write_all(&[0, 10, 20, 30]).unwrap();
        bersih.extend(potong(b"IDAT", &idat.finish().unwrap()));
        bersih.extend(potong(b"IEND", &[]));
        assert!(periksa_gambar("x.png", None, &bersih).is_ok());
    }

    /// PNG mentah: IHDR (`kedalaman`, `tipe_warna`), potongan tambahan SEBELUM IDAT, lalu IDAT yang
    /// memampatkan `baris` apa adanya (setiap baris sudah berawalan byte filter).
    fn rakit_png(
        lebar: u32,
        tinggi: u32,
        kedalaman: u8,
        tipe_warna: u8,
        tambahan: &[(&[u8; 4], Vec<u8>)],
        baris: &[u8],
    ) -> Vec<u8> {
        use flate2::{Compression, write::ZlibEncoder};
        use std::io::Write;
        let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        let mut ihdr = lebar.to_be_bytes().to_vec();
        ihdr.extend_from_slice(&tinggi.to_be_bytes());
        ihdr.extend_from_slice(&[kedalaman, tipe_warna, 0, 0, 0]);
        png.extend(potongan_png(b"IHDR", &ihdr));
        for (tipe, isi) in tambahan {
            png.extend(potongan_png(tipe, isi));
        }
        let mut idat = ZlibEncoder::new(Vec::new(), Compression::best());
        idat.write_all(baris).unwrap();
        png.extend(potongan_png(b"IDAT", &idat.finish().unwrap()));
        png.extend(potongan_png(b"IEND", &[]));
        png
    }

    /// PNG berindeks (tipe warna 3, 8-bit) `lebar`×`tinggi`: setiap piksel adalah indeks 0..4.
    fn png_berindeks(lebar: u32, tinggi: u32, tambahan: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
        let mut baris = Vec::new();
        for y in 0..tinggi {
            baris.push(0u8);
            baris.extend((0..lebar).map(|x| ((x + y) % 4) as u8));
        }
        rakit_png(lebar, tinggi, 8, 3, tambahan, &baris)
    }

    fn palet_empat_warna() -> (&'static [u8; 4], Vec<u8>) {
        (b"PLTE", vec![255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 0])
    }

    #[test]
    fn an_indexed_png_without_its_palette_is_refused_though_its_indices_are_intact() {
        // Tipe warna 3 menyimpan indeks, bukan warna. Tanpa potongan PLTE tak ada yang bisa
        // dipetakan: peramban tak dapat menampilkannya. Pendekode memperlakukan indeks sebagai
        // piksel mentah kecuali diminta MENGEMBANGKAN palet, dan baru saat itu palet yang hilang
        // terdeteksi.
        let tanpa_palet = png_berindeks(20, 10, &[]);
        let galat = periksa_gambar("sepatu.png", None, &tanpa_palet)
            .expect_err("an indexed PNG with no palette cannot be shown")
            .to_string();
        assert!(galat.contains("rusak"), "{galat}");
        // Kontrol: gambar yang sama dengan paletnya utuh diterima, juga dengan transparansi (tRNS).
        let sah = periksa_gambar(
            "sepatu.png",
            None,
            &png_berindeks(20, 10, &[palet_empat_warna()]),
        )
        .expect("the same picture with its palette is fine");
        assert_eq!((sah.lebar, sah.tinggi), (20, 10));
        let dengan_trns = png_berindeks(
            20,
            10,
            &[palet_empat_warna(), (b"tRNS", vec![255, 128, 0, 255])],
        );
        assert!(periksa_gambar("sepatu.png", None, &dengan_trns).is_ok());
    }

    /// Jalankan `periksa_gambar` dan KEMBALIKAN panik sebagai nilai, bukan menjatuhkan tes: di profil
    /// rilis (`panic = "abort"`) satu panik mematikan seluruh layanan, jadi panik adalah kegagalan
    /// terburuk, bukan sekadar "galat".
    fn periksa_tanpa_panik(nama: &str, data: &[u8]) -> Result<Result<GambarSah, AppError>, String> {
        std::panic::catch_unwind(|| periksa_gambar(nama, None, data)).map_err(|p| {
            p.downcast_ref::<String>()
                .cloned()
                .or_else(|| p.downcast_ref::<&str>().map(|s| (*s).to_string()))
                .unwrap_or_else(|| "panik tanpa pesan".into())
        })
    }

    #[test]
    fn a_palette_that_is_not_whole_rgb_triples_is_refused_and_never_panics() {
        // Crate `png` hanya memeriksa panjang PLTE di 3..=768, bukan kelipatan 3, lalu mengiris
        // sisa palet sebagai satu entri utuh saat mengembangkannya. Di profil rilis (`panic =
        // "abort"`) satu unggahan semacam itu mematikan seluruh layanan; `catch_unwind` tak
        // menolong di sana. Panjang 1-2 di bawah minimum crate; 4, 5, 7, 10, 766 bukan kelipatan 3.
        let mut panik = Vec::new();
        let mut diterima = Vec::new();
        for panjang in [1usize, 2, 4, 5, 7, 10, 766] {
            let png = png_berindeks(20, 10, &[(b"PLTE", vec![200u8; panjang])]);
            match periksa_tanpa_panik("sepatu.png", &png) {
                Err(pesan) => panik.push(format!("PLTE {panjang} byte: {pesan}")),
                Ok(Ok(_)) => diterima.push(panjang),
                Ok(Err(e)) => assert!(
                    e.to_string().contains("rusak"),
                    "PLTE {panjang} byte ditolak dengan pesan lain: {e}"
                ),
            }
        }
        assert!(panik.is_empty(), "the decoder panicked: {panik:#?}");
        assert!(diterima.is_empty(), "accepted PLTE lengths: {diterima:?}");
    }

    /// Pecah PNG menjadi potongan (tipe, isi); CRC dibuang dan dihitung ulang saat dirakit.
    fn potongan_dari(png: &[u8]) -> Vec<([u8; 4], Vec<u8>)> {
        let mut hasil = Vec::new();
        let mut i = 8;
        while i + 12 <= png.len() {
            let isi = u32::from_be_bytes(png[i..i + 4].try_into().unwrap()) as usize;
            let tipe: [u8; 4] = png[i + 4..i + 8].try_into().unwrap();
            hasil.push((tipe, png[i + 8..i + 8 + isi].to_vec()));
            i += 12 + isi;
        }
        hasil
    }

    fn rakit_dari(potongan: &[([u8; 4], Vec<u8>)]) -> Vec<u8> {
        let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        for (tipe, isi) in potongan {
            png.extend(potongan_png(tipe, isi));
        }
        png
    }

    /// Generator acak deterministik (xorshift64*): tes yang sama menjalankan masukan yang sama.
    struct Acak(u64);
    impl Acak {
        fn berikut(&mut self) -> u64 {
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
        }
        fn sampai(&mut self, n: usize) -> usize {
            (self.berikut() % n.max(1) as u64) as usize
        }
    }

    #[test]
    fn no_mutation_of_a_valid_png_makes_the_decoder_panic() {
        // Bibit: berbagai tipe warna dan kedalaman, berpalet dan ber-tRNS, yang valid. Setiap
        // iterasi merusak SATU hal pada daftar potongannya (isi, panjang, urutan, duplikat,
        // hilang) lalu merakit ulang dengan CRC yang benar, supaya masukan sampai ke pendekode
        // alih-alih berhenti di pemeriksaan CRC. Di profil rilis satu panik mematikan layanan,
        // jadi yang dihitung hanya panik; diterima atau ditolak sama-sama baik.
        let palet: Vec<u8> = (0..30u8).collect();
        let bibit: Vec<Vec<u8>> = vec![
            png_berindeks(20, 10, &[palet_empat_warna()]),
            png_berindeks(
                20,
                10,
                &[palet_empat_warna(), (b"tRNS", vec![255, 128, 0, 255])],
            ),
            rakit_png(
                16,
                4,
                1,
                3,
                &[(b"PLTE", vec![0, 0, 0, 255, 255, 255])],
                &[0, 0xAA, 0x55].repeat(4),
            ),
            rakit_png(
                8,
                4,
                2,
                3,
                &[(b"PLTE", palet[..12].to_vec())],
                &[0, 0x1B, 0xE4].repeat(4),
            ),
            rakit_png(
                8,
                4,
                4,
                3,
                &[(b"PLTE", palet.clone()), (b"tRNS", vec![9, 8, 7])],
                &[0, 1, 2, 3, 4].repeat(4),
            ),
            rakit_png(
                8,
                4,
                8,
                0,
                &[(b"tRNS", vec![0, 7])],
                &[0, 1, 2, 3, 4, 5, 6, 7, 8].repeat(4),
            ),
            rakit_png(4, 2, 16, 0, &[(b"tRNS", vec![0, 7])], &[0u8; 9].repeat(2)),
            rakit_png(
                4,
                2,
                8,
                2,
                &[(b"tRNS", vec![0, 1, 0, 2, 0, 3])],
                &[0u8; 13].repeat(2),
            ),
            rakit_png(4, 2, 16, 6, &[], &[0u8; 33].repeat(2)),
            png(),
        ];
        let mut acak = Acak(0x9E37_79B9_7F4A_7C15);
        let mut panik: Vec<String> = Vec::new();
        let (mut diterima, mut ditolak) = (0usize, 0usize);
        for putaran in 0..6000 {
            let mut p = potongan_dari(&bibit[acak.sampai(bibit.len())]);
            for _ in 0..=acak.sampai(3) {
                let i = acak.sampai(p.len());
                match acak.sampai(7) {
                    0 | 1 => {
                        let n = p[i].1.len();
                        if n > 0 {
                            let k = acak.sampai(n);
                            p[i].1[k] = acak.berikut() as u8;
                        }
                    }
                    2 => {
                        let n = p[i].1.len();
                        p[i].1.truncate(acak.sampai(n + 1));
                    }
                    3 => {
                        let tambah = acak.sampai(40);
                        p[i].1.extend((0..tambah).map(|_| acak.berikut() as u8));
                    }
                    4 => {
                        let salin = p[i].clone();
                        p.insert(i, salin);
                    }
                    5 => {
                        p.remove(i);
                    }
                    _ => {
                        let j = acak.sampai(p.len());
                        p.swap(i, j);
                    }
                }
                if p.is_empty() {
                    break;
                }
            }
            let png = rakit_dari(&p);
            match periksa_tanpa_panik("fuzz.png", &png) {
                Ok(Ok(_)) => diterima += 1,
                Ok(Err(_)) => ditolak += 1,
                Err(pesan) => {
                    eprintln!(
                        "putaran {putaran}: panik; potongan = {:?}",
                        p.iter()
                            .map(|(t, d)| (String::from_utf8_lossy(t).to_string(), d.len()))
                            .collect::<Vec<_>>()
                    );
                    if !panik.contains(&pesan) {
                        panik.push(pesan);
                    }
                }
            }
        }
        eprintln!(
            "fuzz PNG: 6000 putaran, diterima={diterima} ditolak={ditolak} panik={}",
            panik.len()
        );
        assert!(
            diterima > 100,
            "the fuzz must still reach accepted pictures ({diterima})"
        );
        assert!(panik.is_empty(), "panics found: {panik:#?}");
    }

    /// Tanda tangan PNG + potongan IHDR 13 byte (20×10, 8-bit, `tipe_warna`) + `sisa` apa adanya.
    fn png_mentah(tipe_warna: u8, sisa: &[u8]) -> Vec<u8> {
        let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        let mut ihdr = 20u32.to_be_bytes().to_vec();
        ihdr.extend_from_slice(&10u32.to_be_bytes());
        ihdr.extend_from_slice(&[8, tipe_warna, 0, 0, 0]);
        png.extend(potongan_png(b"IHDR", &ihdr));
        png.extend_from_slice(sisa);
        png
    }

    fn ditolak_rusak(png: &[u8]) -> bool {
        match periksa_potongan_png(png) {
            Err(e) => e.to_string().contains("rusak"),
            Ok(()) => false,
        }
    }

    #[test]
    fn the_chunk_walk_refuses_malformed_chunks_and_only_those() {
        let idat = potongan_png(b"IDAT", &[1, 2, 3]);
        let iend = potongan_png(b"IEND", &[]);
        let dengan =
            |tengah: Vec<u8>| png_mentah(3, &[tengah, idat.clone(), iend.clone()].concat());
        let plte = |n: usize| potongan_png(b"PLTE", &vec![9u8; n]);
        let trns = |n: usize| potongan_png(b"tRNS", &vec![200u8; n]);

        // Diterima: palet utuh sampai 256 entri, tRNS sebanyak atau kurang dari entri palet.
        for (nama, tengah) in [
            ("1 entri", plte(3)),
            ("4 entri", plte(12)),
            ("256 entri", plte(768)),
            ("4 entri + tRNS 4", [plte(12), trns(4)].concat()),
            ("4 entri + tRNS 3", [plte(12), trns(3)].concat()),
            ("tidak ada palet", Vec::new()),
        ] {
            assert!(
                periksa_potongan_png(&dengan(tengah)).is_ok(),
                "{nama} must pass the walk"
            );
        }

        // PLTE: kosong, bukan kelipatan 3, lebih dari 768 byte (kelipatan 3 pun), dua kali.
        assert!(ditolak_rusak(&dengan(plte(0))), "empty PLTE");
        for n in [1, 2, 4, 5, 7, 766, 767] {
            assert!(ditolak_rusak(&dengan(plte(n))), "PLTE of {n} bytes");
        }
        assert!(
            ditolak_rusak(&dengan(plte(771))),
            "PLTE of 771 bytes (257 entries)"
        );
        assert!(
            ditolak_rusak(&dengan([plte(12), plte(12)].concat())),
            "two PLTE chunks"
        );

        // tRNS lebih panjang daripada entri palet, atau tanpa palet sama sekali (indeks).
        assert!(
            ditolak_rusak(&dengan([plte(12), trns(5)].concat())),
            "tRNS 5 > 4 entries"
        );
        assert!(
            ditolak_rusak(&dengan(trns(1))),
            "indexed tRNS with no palette"
        );
        // Pada tipe warna lain tRNS bukan tentang palet dan tak dibandingkan dengannya.
        let abu = png_mentah(
            0,
            &[potongan_png(b"tRNS", &[0, 7]), idat.clone(), iend.clone()].concat(),
        );
        let rgb = png_mentah(
            2,
            &[
                potongan_png(b"tRNS", &[0, 1, 0, 2, 0, 3]),
                idat.clone(),
                iend.clone(),
            ]
            .concat(),
        );
        assert!(periksa_potongan_png(&abu).is_ok() && periksa_potongan_png(&rgb).is_ok());
    }

    #[test]
    fn the_chunk_walk_refuses_a_file_that_ends_inside_a_chunk_and_stops_at_the_image_data() {
        let idat = potongan_png(b"IDAT", &[1, 2, 3]);
        let iend = potongan_png(b"IEND", &[]);
        // Panjang yang dinyatakan melampaui berkas, juga yang terbesar yang bisa dinyatakan.
        for panjang in [13u32, 1000, u32::MAX] {
            let mut kepala = panjang.to_be_bytes().to_vec();
            kepala.extend_from_slice(b"PLTE");
            kepala.extend_from_slice(&[7u8; 12]);
            assert!(
                ditolak_rusak(&png_mentah(3, &kepala)),
                "length {panjang} past the file"
            );
        }
        // CRC terpotong: isinya muat, empat byte CRC-nya tidak.
        let mut utuh = potongan_png(b"PLTE", &[9u8; 12]);
        utuh.truncate(utuh.len() - 2);
        assert!(
            ditolak_rusak(&png_mentah(3, &utuh)),
            "PLTE with half its CRC"
        );
        // Berkas habis sebelum IDAT/IEND: kepala potongan terpotong, atau tak ada potongan lagi.
        assert!(
            ditolak_rusak(&png_mentah(3, &[0, 0, 0, 12, b'P'])),
            "cut inside a chunk header"
        );
        assert!(ditolak_rusak(&png_mentah(3, &[])), "ends right after IHDR");
        assert!(
            ditolak_rusak(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]),
            "signature only"
        );
        assert!(ditolak_rusak(&[0x89, b'P']), "shorter than the signature");
        assert!(ditolak_rusak(&[]), "empty");
        // Berhenti di IDAT: yang sesudahnya (di sini PLTE 4 byte dan panjang yang melampaui
        // berkas) adalah urusan pendekode, bukan penelusuran ini. Juga berhenti di IEND.
        let sampah = [
            idat.clone(),
            potongan_png(b"PLTE", &[1, 2, 3, 4]),
            vec![0xFF; 6],
        ]
        .concat();
        assert!(periksa_potongan_png(&png_mentah(3, &sampah)).is_ok());
        assert!(periksa_potongan_png(&png_mentah(3, &[iend, sampah].concat())).is_ok());
    }

    #[test]
    fn a_trns_longer_than_the_palette_is_refused_as_corrupt() {
        // Dilarang spesifikasi ("shall not contain more alpha values than there are palette
        // entries"). Crate `png` 0.18.1 tidak panik di sini (ia mengabaikan tRNS-nya); ia ditolak
        // karena berkas itu rusak menurut spesifikasi, bukan karena pendekode jatuh.
        let kelebihan = png_berindeks(20, 10, &[palet_empat_warna(), (b"tRNS", vec![9u8; 5])]);
        let e = periksa_gambar("sepatu.png", None, &kelebihan)
            .expect_err("5 alpha values for 4 palette entries")
            .to_string();
        assert!(e.contains("rusak"), "{e}");
        let pas = png_berindeks(20, 10, &[palet_empat_warna(), (b"tRNS", vec![9u8; 4])]);
        assert!(periksa_gambar("sepatu.png", None, &pas).is_ok());
    }

    #[test]
    fn the_png_header_is_read_under_the_header_budget_not_the_decode_budget() {
        // IHDR yang menyatakan 3.000.000 piksel selebar satu baris, RGBA 16-bit: satu baris saja
        // 24 MB. Jumlah itu MUAT di anggaran dekode (64 MiB), jadi bila kepala dibaca dengan
        // anggaran itu pendekode menerimanya dan baru batas sisi yang menolak ("Dimensi gambar");
        // dengan anggaran kepala (4 MiB) pendekode sendiri menolaknya lebih dulu ("terlalu besar").
        // Pesannya membedakan keduanya.
        let jahat = rakit_png(3_000_000, 1, 16, 6, &[], &[0u8; 64]);
        assert!(jahat.len() < MAKS_BYTE_GAMBAR);
        assert!(
            pendekode_png(&jahat, ANGGARAN_DEKODE_BYTE)
                .read_info()
                .is_ok(),
            "premise: the decode budget alone lets the header of a 24 MB row through"
        );
        let (hasil, puncak) = pengukur::ukur(|| periksa_gambar("x.png", None, &jahat));
        let galat = hasil
            .expect_err("3.000.000 px wide is over the side limit")
            .to_string();
        assert!(
            galat.contains("terlalu besar untuk diperiksa"),
            "the header budget refuses it before the dimension rule gets to: {galat}"
        );
        eprintln!("png-kepala-jahat 3000000x1 RGBA16: puncak={puncak}");
        assert!(
            puncak < ALOKASI_KEPALA_BYTE as usize,
            "refusing the header allocated {puncak} bytes, over the {ALOKASI_KEPALA_BYTE} header budget"
        );
        // Kepala yang wajar tetap melewati tahap ini dan ditolak/diterima oleh aturan biasa.
        let lebar = rakit_png(5000, 1, 8, 2, &[], &[0u8; 16]);
        let galat = periksa_gambar("x.png", None, &lebar)
            .unwrap_err()
            .to_string();
        assert!(
            galat.contains("Dimensi gambar") && galat.contains("5000×1"),
            "{galat}"
        );
    }

    #[test]
    fn expanding_the_palette_does_not_cost_ordinary_pictures_their_acceptance() {
        // 16-bit RGBA, abu-abu dengan transparansi, dan indeks 1-bit berpalet: semuanya sah dan
        // tetap diterima setelah `EXPAND` (yang hanya mengubah cara indeks/ transparansi dibaca).
        let rgba16 = {
            let g = DynamicImage::ImageRgba16(image::ImageBuffer::from_fn(30, 20, |x, y| {
                image::Rgba([(x * 2000) as u16, (y * 3000) as u16, 40_000, 50_000])
            }));
            let mut k = Cursor::new(Vec::new());
            g.write_to(&mut k, ImageFormat::Png).unwrap();
            k.into_inner()
        };
        let sah = periksa_gambar("a.png", None, &rgba16).expect("16-bit RGBA");
        assert_eq!((sah.lebar, sah.tinggi), (30, 20));
        let abu_trns = rakit_png(8, 4, 8, 0, &[(b"tRNS", vec![0, 7])], &{
            let mut b = Vec::new();
            for _ in 0..4 {
                b.push(0u8);
                b.extend((0..8u8).map(|x| x * 30));
            }
            b
        });
        assert!(
            periksa_gambar("b.png", None, &abu_trns).is_ok(),
            "grayscale + tRNS"
        );
        // Indeks 1-bit (delapan piksel per byte) dengan palet dua warna.
        let satu_bit = rakit_png(
            16,
            2,
            1,
            3,
            &[(b"PLTE", vec![0, 0, 0, 255, 255, 255])],
            &[0, 0b1010_1010, 0b0101_0101, 0, 0b1111_0000, 0b0000_1111],
        );
        assert!(
            periksa_gambar("c.png", None, &satu_bit).is_ok(),
            "1-bit palette"
        );
        let satu_bit_tanpa_palet = rakit_png(
            16,
            2,
            1,
            3,
            &[],
            &[0, 0b1010_1010, 0b0101_0101, 0, 0b1111_0000, 0b0000_1111],
        );
        assert!(
            periksa_gambar("d.png", None, &satu_bit_tanpa_palet).is_err(),
            "1-bit indexed without its palette"
        );
    }

    #[test]
    fn the_total_area_is_bounded_too_not_only_each_side() {
        // 3000 x 3000 = 9 MP: every side is within 4000, the area is over 4 MP. A constant colour
        // compresses to a few KB, so this is small in bytes and large in memory.
        let polos = {
            let g =
                DynamicImage::ImageRgb8(RgbImage::from_pixel(3000, 3000, image::Rgb([9, 9, 9])));
            let mut k = Cursor::new(Vec::new());
            g.write_to(&mut k, ImageFormat::Png).unwrap();
            k.into_inner()
        };
        assert!(polos.len() < MAKS_BYTE_GAMBAR);
        let e = periksa_gambar("x.png", None, &polos)
            .unwrap_err()
            .to_string();
        assert!(
            e.contains("Dimensi gambar") && e.contains("3000×3000"),
            "{e}"
        );
    }

    #[test]
    fn size_and_dimensions_are_bounded_separately() {
        assert!(
            periksa_gambar("x.png", None, &[])
                .unwrap_err()
                .to_string()
                .contains("kosong")
        );
        let mut besar = png();
        besar.resize(MAKS_BYTE_GAMBAR + 1, 0);
        assert!(
            periksa_gambar("x.png", None, &besar)
                .unwrap_err()
                .to_string()
                .contains("1 MB")
        );
        // Tiny in bytes, enormous in pixels: a decompression bomb is refused on its dimensions.
        let bom = kodekan(ImageFormat::Png, MAKS_SISI_PIKSEL + 1, 8);
        assert!(bom.len() < MAKS_BYTE_GAMBAR);
        let e = periksa_gambar("x.png", None, &bom).unwrap_err().to_string();
        assert!(e.contains("Dimensi gambar"), "{e}");
        // Exactly at the limit is fine.
        let pas = kodekan(ImageFormat::Png, MAKS_SISI_PIKSEL, 4);
        assert!(periksa_gambar("x.png", None, &pas).is_ok());
    }

    #[test]
    fn the_checksum_is_stable_and_the_version_is_its_prefix() {
        let a = checksum_gambar(&png());
        assert_eq!(a, checksum_gambar(&png()));
        assert_eq!(a.len(), 64);
        assert_ne!(a, checksum_gambar(b"lain"));
        assert_eq!(versi_dari_checksum(&a), &a[..16]);
    }
}
