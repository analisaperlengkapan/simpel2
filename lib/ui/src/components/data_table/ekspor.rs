//! Isi ekspor sebuah tabel: satu model, tiga keluaran (CSV, Excel, cetak PDF).
//!
//! Bagian ini murni (tanpa peramban) supaya bisa diuji di host. Yang diekspor adalah **yang tampil di
//! layar**: pemakai menyusun [`TabelEkspor`] dari baris yang lolos pencarian, dengan nilai yang sedang
//! terpampang (termasuk suntingan yang belum tersimpan), bukan dari data mentah di server.
//!
//! ## Keputusan yang perlu diketahui
//!
//! - **CSV memakai titik koma.** Excel berbahasa Indonesia memakai koma sebagai pemisah desimal, sehingga
//!   pemisah daftarnya titik koma; berkas berkoma terbuka sebagai satu kolom panjang. Berkas diberi BOM
//!   UTF-8 supaya huruf bukan-ASCII (nama, gelar) terbaca benar.
//! - **Sel yang bisa dibaca sebagai rumus dinetralkan.** Pegawai, jabatan, dan catatan adalah masukan
//!   manusia; sel yang diawali `=`, `+`, `-`, `@`, tab, atau CR akan dijalankan Excel sebagai rumus
//!   ("CSV injection"). Awalan `'` membuatnya teks. Sel yang murni angka dibiarkan.
//! - **Excel menulis sel sebagai teks, kecuali kolom yang dinyatakan angka.** NIP 18 digit dan nomor lain
//!   tidak boleh berubah jadi angka ilmiah (`1,99E+17`), dan jenis kolom tak bisa ditebak dari isinya, jadi
//!   bawaannya teks. Teks (`inlineStr`) tak pernah dijalankan sebagai rumus, jadi XLSX tak butuh penetral.
//!   Tetapi teks tak bisa dijumlahkan: `SUM` mengabaikannya dan memberi 0. Kolom yang memang untuk
//!   dijumlahkan (jumlah satker, pegawai) dinyatakan lewat [`TabelEkspor::dengan_kolom_angka`]; di kolom itu
//!   sel yang murni angka (lihat [`angka_murni`]) ditulis sebagai angka, yang lain tetap teks.
//! - **Penulis XLSX buatan sendiri, bukan `rust_xlsxwriter`.** Di WASM pustaka itu menambah ±1,7 MB
//!   (530 KB terkompresi, diukur 2026-12-05 dengan `Cargo.lock` repo dan profil rilis) karena membawa
//!   `zip` + `zopfli` + `flate2`, dan juga panik di `wasm32-unknown-unknown` tanpa fiturnya (std tak punya
//!   jam). Berkas di sini satu lembar sel teks dalam zip TANPA kompresi: beberapa ratus baris, jadi ukuran
//!   berkas tak penting, dan kodenya kecil. Bentuknya sama dengan `tests/e2e/helpers/xlsx-mini.ts` yang
//!   sudah dibaca pembaca Excel di server. Bila suatu hari butuh gaya, rumus, atau banyak lembar, pakai
//!   pustaka di SERVER, bukan di WASM.

/// Tabel yang akan diekspor: judul, kepala kolom, dan baris berupa teks yang sudah diformat seperti di layar.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TabelEkspor {
    pub judul: String,
    pub kolom: Vec<String>,
    pub baris: Vec<Vec<String>>,
    /// Indeks kolom (mulai 0) yang berisi angka untuk dijumlahkan; di XLSX sel murni-angka di kolom ini
    /// ditulis sebagai angka. Kosong (bawaan) = semua teks.
    pub kolom_angka: Vec<usize>,
}

impl TabelEkspor {
    pub fn new<S: Into<String>>(
        judul: impl Into<String>,
        kolom: impl IntoIterator<Item = S>,
    ) -> Self {
        Self {
            judul: judul.into(),
            kolom: kolom.into_iter().map(Into::into).collect(),
            baris: Vec::new(),
            kolom_angka: Vec::new(),
        }
    }

    /// Nyatakan kolom yang berisi angka untuk dijumlahkan (indeks mulai 0). Hanya mengubah XLSX.
    pub fn dengan_kolom_angka(mut self, kolom: impl IntoIterator<Item = usize>) -> Self {
        self.kolom_angka = kolom.into_iter().collect();
        self
    }

    /// Tambah satu baris. Baris yang lebih pendek dari kepala diisi sel kosong, yang lebih panjang
    /// dipotong: keluaran selalu berbentuk persegi panjang, kalau tidak CSV dan Excel saling berbeda.
    pub fn tambah<S: Into<String>>(&mut self, sel: impl IntoIterator<Item = S>) {
        let mut baris: Vec<String> = sel.into_iter().map(Into::into).collect();
        baris.resize(self.kolom.len(), String::new());
        self.baris.push(baris);
    }
}

/// Pemisah kolom CSV; alasannya ada di dokumentasi modul.
pub const PEMISAH_CSV: char = ';';

const BOM: &str = "\u{feff}";

/// Sel yang murni angka ("-12", "3,5", "1.250.000", "+62") tidak berbahaya dan harus tetap angka.
fn murni_angka(sel: &str) -> bool {
    let s = sel.trim();
    let isi = s.strip_prefix(['+', '-']).unwrap_or(s);
    !isi.is_empty()
        && isi.chars().any(|c| c.is_ascii_digit())
        && isi
            .chars()
            .all(|c| c.is_ascii_digit() || c == '.' || c == ',')
}

/// Netralkan sel yang akan dijalankan sebagai rumus oleh aplikasi lembar kerja.
pub fn netralkan_rumus(sel: &str) -> String {
    let awal = sel.chars().next();
    let berbahaya = matches!(awal, Some('=' | '+' | '-' | '@' | '\t' | '\r'));
    if berbahaya && !murni_angka(sel) {
        format!("'{sel}")
    } else {
        sel.to_string()
    }
}

fn sel_csv(sel: &str) -> String {
    let aman = netralkan_rumus(sel);
    if aman.contains([PEMISAH_CSV, '"', '\n', '\r']) {
        format!("\"{}\"", aman.replace('"', "\"\""))
    } else {
        aman
    }
}

/// CSV berakhiran CRLF, diawali BOM, sel dikutip bila perlu.
pub fn csv(tabel: &TabelEkspor) -> String {
    let mut keluar = String::from(BOM);
    let tulis = |keluar: &mut String, sel: &[String]| {
        let baris: Vec<String> = sel.iter().map(|s| sel_csv(s)).collect();
        keluar.push_str(&baris.join(&PEMISAH_CSV.to_string()));
        keluar.push_str("\r\n");
    };
    tulis(&mut keluar, &tabel.kolom);
    for baris in &tabel.baris {
        tulis(&mut keluar, baris);
    }
    keluar
}

/// Nama lembar Excel: paling banyak 31 karakter, tanpa `[ ] : * ? / \`, tak boleh kosong.
pub fn nama_lembar(judul: &str) -> String {
    let bersih: String = judul
        .chars()
        .map(|c| if "[]:*?/\\".contains(c) { ' ' } else { c })
        .collect();
    let bersih = bersih.split_whitespace().collect::<Vec<_>>().join(" ");
    let potong: String = bersih.chars().take(31).collect();
    let potong = potong.trim().to_string();
    if potong.is_empty() {
        "Data".to_string()
    } else {
        potong
    }
}

/// Lebar kolom Excel dalam karakter: selebar isi terpanjang, dibatasi supaya satu catatan panjang
/// tak membuat kolom selebar layar.
fn lebar_kolom(tabel: &TabelEkspor, i: usize) -> f64 {
    let terpanjang = std::iter::once(tabel.kolom.get(i).map(String::as_str).unwrap_or(""))
        .chain(
            tabel
                .baris
                .iter()
                .map(|b| b.get(i).map(String::as_str).unwrap_or("")),
        )
        .map(|s| s.chars().count())
        .max()
        .unwrap_or(0);
    (terpanjang as f64 + 2.0).clamp(8.0, 60.0)
}

/// Batas format xlsx: 1.048.576 baris (termasuk kepala), 16.384 kolom, 32.767 karakter per sel.
const MAKS_BARIS: usize = 1_048_576;
const MAKS_KOLOM: usize = 16_384;
const MAKS_SEL: usize = 32_767;

/// Huruf kolom gaya Excel: 0 → A, 25 → Z, 26 → AA, 701 → ZZ, 702 → AAA.
fn huruf_kolom(mut i: usize) -> String {
    let mut huruf = Vec::new();
    loop {
        huruf.push(b'A' + (i % 26) as u8);
        if i < 26 {
            break;
        }
        i = i / 26 - 1;
    }
    huruf.reverse();
    String::from_utf8(huruf).unwrap_or_default()
}

/// Karakter yang sah di XML 1.0. Yang lain (mis. `\u{1}` dari tempelan) membuat Excel menolak seluruh
/// berkas sebagai rusak, jadi dibuang.
fn sah_di_xml(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | '\u{20}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..='\u{10FFFF}')
}

fn escape_xml(teks: &str) -> String {
    let mut keluar = String::with_capacity(teks.len());
    for c in teks.chars().filter(|c| sah_di_xml(*c)) {
        match c {
            '&' => keluar.push_str("&amp;"),
            '<' => keluar.push_str("&lt;"),
            '>' => keluar.push_str("&gt;"),
            '"' => keluar.push_str("&quot;"),
            '\'' => keluar.push_str("&apos;"),
            _ => keluar.push(c),
        }
    }
    keluar
}

/// Bilangan polos yang aman ditulis sebagai angka di lembar kerja: tanda minus opsional, digit, dan
/// bagian pecahan opsional dengan titik. Selebihnya tetap teks: nol di depan ("007") akan hilang, lebih dari
/// 15 digit kehilangan ketelitian di Excel (NIP), dan "1.250.000" atau "80%" bukan bilangan polos.
pub fn angka_murni(sel: &str) -> Option<&str> {
    let s = sel.trim();
    let isi = s.strip_prefix('-').unwrap_or(s);
    let (bulat, pecahan) = match isi.split_once('.') {
        Some((b, p)) => (b, Some(p)),
        None => (isi, None),
    };
    let digit = |t: &str| !t.is_empty() && t.bytes().all(|c| c.is_ascii_digit());
    let sah = digit(bulat)
        && pecahan.is_none_or(digit)
        && (bulat.len() == 1 || !bulat.starts_with('0'))
        && bulat.len() + pecahan.map_or(0, str::len) <= 15;
    sah.then_some(s)
}

fn sel_angka_xlsx(ref_sel: &str, gaya: u8, nilai: &str) -> String {
    format!("<c r=\"{ref_sel}\" s=\"{gaya}\"><v>{nilai}</v></c>")
}

fn sel_xlsx(ref_sel: &str, gaya: u8, teks: &str) -> String {
    let potong: String = teks.chars().take(MAKS_SEL).collect();
    format!(
        "<c r=\"{ref_sel}\" s=\"{gaya}\" t=\"inlineStr\"><is><t xml:space=\"preserve\">{}</t></is></c>",
        escape_xml(&potong)
    )
}

const BAGIAN_TIPE: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/><Override PartName=\"/xl/worksheets/sheet1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/><Override PartName=\"/xl/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml\"/></Types>";
const RELASI_UTAMA: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>";
const RELASI_BUKU: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet1.xml\"/><Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/></Relationships>";
/// Gaya 0 = biasa, gaya 1 = tebal (kepala kolom).
const GAYA: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<styleSheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><fonts count=\"2\"><font><sz val=\"11\"/><name val=\"Calibri\"/></font><font><b/><sz val=\"11\"/><name val=\"Calibri\"/></font></fonts><fills count=\"2\"><fill><patternFill patternType=\"none\"/></fill><fill><patternFill patternType=\"gray125\"/></fill></fills><borders count=\"1\"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs><cellXfs count=\"2\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\"/><xf numFmtId=\"0\" fontId=\"1\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyFont=\"1\"/></cellXfs><cellStyles count=\"1\"><cellStyle name=\"Normal\" xfId=\"0\" builtinId=\"0\"/></cellStyles></styleSheet>";

fn lembar_xlsx(tabel: &TabelEkspor) -> String {
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">",
    );
    if !tabel.kolom.is_empty() {
        // Kepala tetap terlihat saat menggulir.
        xml.push_str("<sheetViews><sheetView workbookViewId=\"0\"><pane ySplit=\"1\" topLeftCell=\"A2\" activePane=\"bottomLeft\" state=\"frozen\"/><selection pane=\"bottomLeft\"/></sheetView></sheetViews><sheetFormatPr defaultRowHeight=\"15\"/><cols>");
        for i in 0..tabel.kolom.len() {
            xml.push_str(&format!(
                "<col min=\"{n}\" max=\"{n}\" width=\"{}\" customWidth=\"1\"/>",
                lebar_kolom(tabel, i),
                n = i + 1
            ));
        }
        xml.push_str("</cols>");
    }
    xml.push_str("<sheetData>");
    if !tabel.kolom.is_empty() {
        xml.push_str("<row r=\"1\">");
        for (c, kepala) in tabel.kolom.iter().enumerate() {
            xml.push_str(&sel_xlsx(&format!("{}1", huruf_kolom(c)), 1, kepala));
        }
        xml.push_str("</row>");
    }
    for (r, baris) in tabel.baris.iter().enumerate() {
        let nomor = r + 2;
        xml.push_str(&format!("<row r=\"{nomor}\">"));
        for (c, sel) in baris.iter().enumerate() {
            let ref_sel = format!("{}{nomor}", huruf_kolom(c));
            match tabel
                .kolom_angka
                .contains(&c)
                .then(|| angka_murni(sel))
                .flatten()
            {
                Some(angka) => xml.push_str(&sel_angka_xlsx(&ref_sel, 0, angka)),
                None => xml.push_str(&sel_xlsx(&ref_sel, 0, sel)),
            }
        }
        xml.push_str("</row>");
    }
    xml.push_str("</sheetData></worksheet>");
    xml
}

const fn tabel_crc() -> [u32; 256] {
    let mut tabel = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 == 1 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
            k += 1;
        }
        tabel[i] = c;
        i += 1;
    }
    tabel
}

static TABEL_CRC: [u32; 256] = tabel_crc();

fn crc32(isi: &[u8]) -> u32 {
    let mut c = !0u32;
    for &b in isi {
        c = TABEL_CRC[((c ^ u32::from(b)) & 0xFF) as usize] ^ (c >> 8);
    }
    !c
}

/// Zip tanpa kompresi (metode 0): sah untuk Excel dan pembaca zip mana pun, tanpa pustaka kompresi.
fn zip_tanpa_kompresi(entri: &[(&str, Vec<u8>)]) -> Result<Vec<u8>, String> {
    const TERLALU_BESAR: &str = "Tabel terlalu besar untuk satu berkas Excel.";
    let mut keluar: Vec<u8> = Vec::new();
    let mut pusat: Vec<u8> = Vec::new();
    for (nama, isi) in entri {
        let (nama, panjang) = (
            nama.as_bytes(),
            u32::try_from(isi.len()).map_err(|_| TERLALU_BESAR)?,
        );
        let offset = u32::try_from(keluar.len()).map_err(|_| TERLALU_BESAR)?;
        let crc = crc32(isi);
        let u16le = |v: u16| v.to_le_bytes();
        let u32le = |v: u32| v.to_le_bytes();
        // Tanggal DOS 1980-01-01 (0x0021), jam 0: berkas tak membawa waktu pembuatan.
        let umum = |buf: &mut Vec<u8>| {
            buf.extend_from_slice(&u16le(0)); // flag
            buf.extend_from_slice(&u16le(0)); // metode: disimpan
            buf.extend_from_slice(&u16le(0)); // jam
            buf.extend_from_slice(&u16le(0x21)); // tanggal
            buf.extend_from_slice(&u32le(crc));
            buf.extend_from_slice(&u32le(panjang));
            buf.extend_from_slice(&u32le(panjang));
            buf.extend_from_slice(&u16le(nama.len() as u16));
            buf.extend_from_slice(&u16le(0)); // extra
        };
        keluar.extend_from_slice(&u32le(0x0403_4b50));
        keluar.extend_from_slice(&u16le(20));
        umum(&mut keluar);
        keluar.extend_from_slice(nama);
        keluar.extend_from_slice(isi);

        pusat.extend_from_slice(&u32le(0x0201_4b50));
        pusat.extend_from_slice(&u16le(20)); // dibuat oleh
        pusat.extend_from_slice(&u16le(20)); // versi minimum
        umum(&mut pusat);
        pusat.extend_from_slice(&u16le(0)); // komentar
        pusat.extend_from_slice(&u16le(0)); // nomor disk
        pusat.extend_from_slice(&u16le(0)); // atribut dalam
        pusat.extend_from_slice(&u32le(0)); // atribut luar
        pusat.extend_from_slice(&u32le(offset));
        pusat.extend_from_slice(nama);
    }
    let mulai_pusat = u32::try_from(keluar.len()).map_err(|_| TERLALU_BESAR)?;
    let ukuran_pusat = u32::try_from(pusat.len()).map_err(|_| TERLALU_BESAR)?;
    keluar.extend_from_slice(&pusat);
    keluar.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    keluar.extend_from_slice(&0u16.to_le_bytes()); // disk ini
    keluar.extend_from_slice(&0u16.to_le_bytes()); // disk direktori pusat
    keluar.extend_from_slice(&(entri.len() as u16).to_le_bytes());
    keluar.extend_from_slice(&(entri.len() as u16).to_le_bytes());
    keluar.extend_from_slice(&ukuran_pusat.to_le_bytes());
    keluar.extend_from_slice(&mulai_pusat.to_le_bytes());
    keluar.extend_from_slice(&0u16.to_le_bytes()); // komentar
    Ok(keluar)
}

/// Berkas `.xlsx`: satu lembar, semua sel teks, kepala tebal dan beku, lebar kolom menurut isi.
pub fn xlsx(tabel: &TabelEkspor) -> Result<Vec<u8>, String> {
    if tabel.kolom.len() > MAKS_KOLOM || tabel.baris.len() + 1 > MAKS_BARIS {
        return Err("Tabel melebihi batas satu lembar Excel.".to_string());
    }
    let buku = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><sheets><sheet name=\"{}\" sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>",
        escape_xml(&nama_lembar(&tabel.judul))
    );
    zip_tanpa_kompresi(&[
        ("[Content_Types].xml", BAGIAN_TIPE.as_bytes().to_vec()),
        ("_rels/.rels", RELASI_UTAMA.as_bytes().to_vec()),
        ("xl/workbook.xml", buku.into_bytes()),
        (
            "xl/_rels/workbook.xml.rels",
            RELASI_BUKU.as_bytes().to_vec(),
        ),
        ("xl/styles.xml", GAYA.as_bytes().to_vec()),
        ("xl/worksheets/sheet1.xml", lembar_xlsx(tabel).into_bytes()),
    ])
}

/// Nama berkas unduhan: judul tanpa karakter terlarang, spasi jadi tanda hubung, ditambah tanggal
/// (`yyyy-mm-dd`, supaya urut) dan ekstensi.
pub fn nama_berkas(judul: &str, tanggal: &str, ekstensi: &str) -> String {
    let dasar: String = judul
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                ' '
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("-");
    let dasar = if dasar.is_empty() {
        "Data".into()
    } else {
        dasar
    };
    format!("{dasar}_{tanggal}.{ekstensi}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contoh() -> TabelEkspor {
        let mut t = TabelEkspor::new("Ukuran pegawai", ["Nama", "NIP", "Ukuran"]);
        t.tambah(["Budi Santoso", "199203142014031001", "L"]);
        t.tambah(["Sari; \"Dewi\"", "198801012010012002", "M"]);
        t
    }

    #[test]
    fn csv_starts_with_bom_uses_semicolons_and_crlf() {
        let s = csv(&contoh());
        assert!(s.starts_with('\u{feff}'));
        let isi = s.trim_start_matches('\u{feff}');
        assert_eq!(isi.lines().next().unwrap(), "Nama;NIP;Ukuran");
        assert!(isi.ends_with("\r\n"));
        assert_eq!(
            isi.matches("\r\n").count(),
            3,
            "kepala + 2 baris, masing-masing CRLF"
        );
    }

    #[test]
    fn csv_quotes_cells_holding_the_separator_or_quotes() {
        let isi = csv(&contoh());
        assert!(
            isi.contains("\"Sari; \"\"Dewi\"\"\";198801012010012002;M"),
            "{isi}"
        );
    }

    #[test]
    fn csv_quotes_a_cell_holding_only_a_quote_and_doubles_it() {
        // RFC 4180: sel berisi tanda kutip dikutip dan kutipnya digandakan, kalau tidak sel yang DIAWALI
        // kutip dibaca sebagai awal sel berkutip. Tak ada pemisah atau baris baru di sini.
        let mut t = TabelEkspor::new("x", ["A"]);
        t.tambah(["\"Budi\" Santoso", "Budi \"Si Jaksa\""]);
        let isi = csv(&t);
        assert!(isi.contains("\r\n\"\"\"Budi\"\" Santoso\"\r\n"), "{isi}");
        let mut t = TabelEkspor::new("x", ["A"]);
        t.tambah(["Budi \"Si Jaksa\""]);
        assert!(csv(&t).contains("\"Budi \"\"Si Jaksa\"\"\""));
    }

    #[test]
    fn csv_quotes_a_cell_with_a_line_break() {
        let mut t = TabelEkspor::new("x", ["Catatan"]);
        t.tambah(["baris satu\nbaris dua"]);
        assert!(csv(&t).contains("\"baris satu\nbaris dua\""));
    }

    #[test]
    fn a_cell_that_would_run_as_a_formula_becomes_text() {
        for jahat in [
            "=HYPERLINK(\"http://x\",\"y\")",
            "+cmd|' /C calc'!A0",
            "-2+3",
            "@SUM(A1:A9)",
            "\t=1+1",
            "\r=1+1",
        ] {
            let aman = netralkan_rumus(jahat);
            assert!(aman.starts_with('\''), "{jahat:?} → {aman:?}");
            assert_eq!(&aman[1..], jahat);
        }
    }

    #[test]
    fn plain_numbers_and_ordinary_text_are_left_alone() {
        for biasa in [
            "-12",
            "3,5",
            "1.250.000",
            "+62",
            "Budi",
            "199203142014031001",
            "",
            "L",
        ] {
            assert_eq!(netralkan_rumus(biasa), biasa);
        }
        // Bukan angka murni: tanda minus di depan huruf tetap dinetralkan.
        assert_eq!(netralkan_rumus("-abc"), "'-abc");
        assert_eq!(netralkan_rumus("-"), "'-");
    }

    #[test]
    fn the_neutralised_cell_survives_csv_quoting() {
        let mut t = TabelEkspor::new("x", ["A"]);
        t.tambah(["=1;2"]);
        assert!(csv(&t).contains("\"'=1;2\""));
    }

    #[test]
    fn rows_are_squared_to_the_header_width() {
        let mut t = TabelEkspor::new("x", ["A", "B", "C"]);
        t.tambah(["1"]);
        t.tambah(["1", "2", "3", "4"]);
        assert_eq!(t.baris[0], vec!["1", "", ""]);
        assert_eq!(t.baris[1], vec!["1", "2", "3"]);
    }

    #[test]
    fn a_sheet_name_is_valid_for_excel() {
        assert_eq!(
            nama_lembar("Ukuran: Pakaian [PDH]/2026?"),
            "Ukuran Pakaian PDH 2026"
        );
        assert_eq!(nama_lembar("").as_str(), "Data");
        assert_eq!(nama_lembar("   ///   "), "Data");
        let panjang = nama_lembar(&"a".repeat(80));
        assert_eq!(panjang.chars().count(), 31);
    }

    #[test]
    fn a_column_is_as_wide_as_its_longest_cell_within_bounds() {
        let mut t = TabelEkspor::new("x", ["A", "Nama lengkap pegawai", "C"]);
        t.tambah(["1", "Budi", &"x".repeat(200)]);
        assert_eq!(lebar_kolom(&t, 0), 8.0, "kolom sempit tetap terbaca");
        assert_eq!(lebar_kolom(&t, 1), 22.0, "selebar kepala (20) + 2");
        assert_eq!(
            lebar_kolom(&t, 2),
            60.0,
            "satu catatan panjang tak membuat kolom selebar layar"
        );
    }

    /// Sel lembar pertama sebagai `(ref, gaya, teks)`, dibaca dengan pembaca XML yang ketat (menolak
    /// karakter terlarang dan tag yang tak seimbang, seperti Excel).
    fn sel_lembar(bytes: &[u8]) -> Vec<(String, String, String)> {
        let xml = isi_zip(bytes, "xl/worksheets/sheet1.xml");
        let dok = roxmltree::Document::parse(&xml).expect("sheet1.xml adalah XML sah");
        dok.descendants()
            .filter(|n| n.has_tag_name("c"))
            .map(|c| {
                assert_eq!(
                    c.attribute("t"),
                    Some("inlineStr"),
                    "setiap sel adalah teks"
                );
                (
                    c.attribute("r").unwrap().to_string(),
                    c.attribute("s").unwrap().to_string(),
                    c.descendants()
                        .find(|n| n.has_tag_name("t"))
                        .and_then(|t| t.text())
                        .unwrap_or("")
                        .to_string(),
                )
            })
            .collect()
    }

    #[test]
    fn the_workbook_is_a_zip_that_opens_back_with_the_same_cells() {
        let bytes = xlsx(&contoh()).expect("xlsx");
        assert_eq!(&bytes[..4], b"PK\x03\x04", "xlsx adalah arsip zip");
        let sel = sel_lembar(&bytes);
        let teks = |ref_sel: &str| {
            sel.iter()
                .find(|(r, _, _)| r == ref_sel)
                .map(|(_, _, t)| t.as_str())
        };
        assert_eq!(teks("A1"), Some("Nama"));
        assert_eq!(teks("C1"), Some("Ukuran"));
        assert_eq!(teks("A2"), Some("Budi Santoso"));
        assert_eq!(
            teks("B2"),
            Some("199203142014031001"),
            "NIP utuh sebagai teks, bukan 1,99E+17"
        );
        assert_eq!(
            teks("A3"),
            Some("Sari; \"Dewi\""),
            "tanda kutip dan titik koma kembali apa adanya"
        );
        assert_eq!(sel.len(), 3 + 2 * 3, "kepala 3 + dua baris 3");
    }

    #[test]
    fn the_header_is_bold_and_the_body_is_plain() {
        let sel = sel_lembar(&xlsx(&contoh()).expect("xlsx"));
        assert!(
            sel.iter()
                .filter(|(r, _, _)| r.ends_with('1'))
                .all(|(_, g, _)| g == "1")
        );
        assert!(
            sel.iter()
                .filter(|(r, _, _)| !r.ends_with('1'))
                .all(|(_, g, _)| g == "0")
        );
        let gaya = isi_zip(&xlsx(&contoh()).expect("xlsx"), "xl/styles.xml");
        assert!(gaya.contains("<b/>"), "gaya 1 memakai huruf tebal");
    }

    #[test]
    fn every_part_is_wellformed_xml_and_the_zip_checksums_hold() {
        let bytes = xlsx(&contoh()).expect("xlsx");
        let mut arsip = zip::ZipArchive::new(std::io::Cursor::new(&bytes[..])).expect("zip");
        let nama: Vec<String> = arsip
            .file_names()
            .map(|n| n.expect("nama entri").to_string())
            .collect();
        for wajib in [
            "[Content_Types].xml",
            "_rels/.rels",
            "xl/workbook.xml",
            "xl/_rels/workbook.xml.rels",
            "xl/styles.xml",
            "xl/worksheets/sheet1.xml",
        ] {
            assert!(nama.iter().any(|n| n == wajib), "{wajib} tak ada: {nama:?}");
        }
        for n in &nama {
            // `read_to_string` memeriksa CRC-32: salah hitung membuat pembacaan gagal.
            let isi = isi_zip(&bytes, n);
            roxmltree::Document::parse(&isi).unwrap_or_else(|e| panic!("{n} bukan XML sah: {e}"));
        }
        for i in 0..arsip.len() {
            assert_eq!(
                arsip.by_index(i).unwrap().compression(),
                zip::CompressionMethod::Stored
            );
        }
    }

    #[test]
    fn the_workbook_names_its_sheet_safely() {
        let mut t = TabelEkspor::new("Pegawai & <Ukuran> \"2026\"", ["A"]);
        t.tambah(["x"]);
        let bytes = xlsx(&t).expect("xlsx");
        let buku = isi_zip(&bytes, "xl/workbook.xml");
        let dok = roxmltree::Document::parse(&buku).expect("workbook.xml adalah XML sah");
        let lembar = dok.descendants().find(|n| n.has_tag_name("sheet")).unwrap();
        assert_eq!(
            lembar.attribute("name"),
            Some("Pegawai & <Ukuran> \"2026\"")
        );
    }

    #[test]
    fn markup_and_control_characters_in_a_cell_cannot_break_the_file() {
        let mut t = TabelEkspor::new("x", ["A", "B", "C"]);
        t.tambah([
            "<script>&</script>",
            "a\u{1}b\u{0}c\u{b}d",
            "baris 1\nbaris 2",
        ]);
        let sel = sel_lembar(&xlsx(&t).expect("xlsx"));
        let teks = |r: &str| {
            sel.iter()
                .find(|(x, _, _)| x == r)
                .map(|(_, _, v)| v.clone())
        };
        assert_eq!(
            teks("A2").as_deref(),
            Some("<script>&</script>"),
            "tampil sebagai teks, bukan markup"
        );
        assert_eq!(
            teks("B2").as_deref(),
            Some("abcd"),
            "karakter kendali dibuang, bukan membuat berkas rusak"
        );
        assert_eq!(teks("C2").as_deref(), Some("baris 1\nbaris 2"));
    }

    #[test]
    fn an_xlsx_never_turns_a_formula_looking_cell_into_a_formula() {
        let mut t = TabelEkspor::new("x", ["A"]);
        t.tambah(["=1+1"]);
        let bytes = xlsx(&t).expect("xlsx");
        let lembar = isi_zip(&bytes, "xl/worksheets/sheet1.xml");
        assert!(
            !lembar.contains("<f>") && !lembar.contains("<f "),
            "sel menjadi rumus: {lembar}"
        );
        assert!(sel_lembar(&bytes).iter().any(|(_, _, t)| t == "=1+1"));
    }

    #[test]
    fn a_cell_over_the_excel_limit_is_cut_not_rejected() {
        let mut t = TabelEkspor::new("x", ["A"]);
        t.tambah(["x".repeat(40_000)]);
        let sel = sel_lembar(&xlsx(&t).expect("xlsx"));
        assert_eq!(sel[1].2.chars().count(), 32_767);
    }

    #[test]
    fn column_letters_follow_excel() {
        for (i, h) in [
            (0, "A"),
            (25, "Z"),
            (26, "AA"),
            (51, "AZ"),
            (52, "BA"),
            (701, "ZZ"),
            (702, "AAA"),
            (16_383, "XFD"),
        ] {
            assert_eq!(huruf_kolom(i), h, "kolom ke-{i}");
        }
    }

    #[test]
    fn the_checksum_matches_the_standard_check_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
    }

    /// Sel lembar pertama sebagai `(ref, tipe, isi)`; tipe `"inlineStr"` untuk teks, `"n"` untuk angka
    /// (atribut `t` tak ada = angka, bawaan OOXML).
    fn sel_bertipe(bytes: &[u8]) -> Vec<(String, String, String)> {
        let xml = isi_zip(bytes, "xl/worksheets/sheet1.xml");
        let dok = roxmltree::Document::parse(&xml).expect("sheet1.xml adalah XML sah");
        dok.descendants()
            .filter(|n| n.has_tag_name("c"))
            .map(|c| {
                let isi = c
                    .descendants()
                    .find(|n| n.has_tag_name("v") || n.has_tag_name("t"))
                    .and_then(|n| n.text())
                    .unwrap_or("")
                    .to_string();
                (
                    c.attribute("r").unwrap().to_string(),
                    c.attribute("t").unwrap_or("n").to_string(),
                    isi,
                )
            })
            .collect()
    }

    fn jenis_sel(bytes: &[u8], ref_sel: &str) -> (String, String) {
        sel_bertipe(bytes)
            .into_iter()
            .find(|(r, _, _)| r == ref_sel)
            .map(|(_, t, i)| (t, i))
            .unwrap_or_else(|| panic!("sel {ref_sel} tidak ada"))
    }

    #[test]
    fn a_declared_numeric_column_is_written_as_numbers_a_spreadsheet_can_add() {
        let mut t = TabelEkspor::new("Progres", ["Wilayah", "Satker"]).dengan_kolom_angka([1]);
        t.tambah(["Kejati Bali", "3"]);
        t.tambah(["Kejati Jawa Timur", "5"]);
        let bytes = xlsx(&t).expect("xlsx");
        assert_eq!(jenis_sel(&bytes, "B2"), ("n".into(), "3".into()));
        assert_eq!(jenis_sel(&bytes, "B3"), ("n".into(), "5".into()));
        assert_eq!(
            jenis_sel(&bytes, "A2").0,
            "inlineStr",
            "kolom yang tak dinyatakan angka tetap teks"
        );
        assert_eq!(
            jenis_sel(&bytes, "B1").0,
            "inlineStr",
            "kepala kolom angka tetap teks"
        );
    }

    #[test]
    fn a_numeric_column_keeps_what_is_not_a_plain_number_as_text() {
        let mut t = TabelEkspor::new("x", ["Angka"]).dengan_kolom_angka([0]);
        for sel in [
            "0",
            "-4",
            "3.5",
            "",
            "-",
            "007",
            "1.250.000",
            "80%",
            "12abc",
            "1e5",
            "199203142014031001",
            "3,5",
            " 7 ",
        ] {
            t.tambah([sel]);
        }
        let bytes = xlsx(&t).expect("xlsx");
        let tipe = |n: usize| jenis_sel(&bytes, &format!("A{}", n + 2)).0;
        let angka = ["0", "-4", "3.5"];
        for (i, sel) in [
            "0",
            "-4",
            "3.5",
            "",
            "-",
            "007",
            "1.250.000",
            "80%",
            "12abc",
            "1e5",
            "199203142014031001",
            "3,5",
            " 7 ",
        ]
        .iter()
        .enumerate()
        {
            let seharusnya = if angka.contains(sel) || *sel == " 7 " {
                "n"
            } else {
                "inlineStr"
            };
            assert_eq!(tipe(i), seharusnya, "sel {sel:?}");
        }
        assert_eq!(
            jenis_sel(&bytes, "A12").1,
            "199203142014031001",
            "NIP utuh sebagai teks, bukan 1,99E+17"
        );
        assert_eq!(
            jenis_sel(&bytes, "A14"),
            ("n".into(), "7".into()),
            "spasi tepi dipangkas"
        );
    }

    #[test]
    fn a_table_without_numeric_columns_is_text_only_whatever_its_cells_look_like() {
        // Jaring pengaman NIP: tanpa pernyataan eksplisit, angka yang kebetulan panjang tak disentuh.
        let bytes = xlsx(&contoh()).expect("xlsx");
        assert!(sel_bertipe(&bytes).iter().all(|(_, t, _)| t == "inlineStr"));
        let mut angka = TabelEkspor::new("x", ["Jumlah"]);
        angka.tambah(["12"]);
        assert_eq!(jenis_sel(&xlsx(&angka).expect("xlsx"), "A2").0, "inlineStr");
    }

    #[test]
    fn numeric_columns_do_not_change_the_csv() {
        let mut t = TabelEkspor::new("x", ["Wilayah", "Satker"]);
        t.tambah(["Bali", "3"]);
        let tanpa = csv(&t);
        assert_eq!(csv(&t.clone().dengan_kolom_angka([1])), tanpa);
    }

    #[test]
    fn a_table_beyond_one_excel_sheet_is_refused_with_a_sentence() {
        let lebar = TabelEkspor {
            judul: "x".into(),
            kolom: vec![String::new(); MAKS_KOLOM + 1],
            baris: Vec::new(),
            kolom_angka: Vec::new(),
        };
        assert!(xlsx(&lebar).unwrap_err().contains("batas"));
    }

    #[test]
    fn an_empty_table_still_produces_a_valid_workbook() {
        let t = TabelEkspor::new("kosong", ["A", "B"]);
        let bytes = xlsx(&t).expect("xlsx");
        assert_eq!(&bytes[..2], b"PK");
        assert_eq!(sel_lembar(&bytes).len(), 2, "hanya kepala");
        let kosong = xlsx(&TabelEkspor::default()).expect("xlsx");
        assert!(sel_lembar(&kosong).is_empty());
        for n in ["xl/workbook.xml", "xl/worksheets/sheet1.xml"] {
            roxmltree::Document::parse(&isi_zip(&kosong, n)).expect("XML sah");
        }
    }

    #[test]
    fn the_header_row_is_frozen_and_each_column_has_a_width() {
        let lembar = isi_zip(&xlsx(&contoh()).expect("xlsx"), "xl/worksheets/sheet1.xml");
        assert!(lembar.contains("state=\"frozen\"") && lembar.contains("ySplit=\"1\""));
        assert_eq!(lembar.matches("<col ").count(), 3);
    }

    #[test]
    fn a_file_name_has_no_forbidden_characters_and_carries_the_date() {
        assert_eq!(
            nama_berkas("Ukuran Pakaian Dinas: Satker A/B", "2026-12-05", "xlsx"),
            "Ukuran-Pakaian-Dinas-Satker-A-B_2026-12-05.xlsx"
        );
        assert_eq!(
            nama_berkas("///", "2026-12-05", "csv"),
            "Data_2026-12-05.csv"
        );
    }

    /// Isi satu berkas dari arsip zip sebuah xlsx (dependensi uji `zip`).
    fn isi_zip(bytes: &[u8], nama: &str) -> String {
        use std::io::Read;
        let mut arsip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("zip");
        let mut berkas = arsip
            .by_name(nama)
            .unwrap_or_else(|_| panic!("{nama} tak ada"));
        let mut s = String::new();
        berkas.read_to_string(&mut s).expect("utf8");
        s
    }
}
