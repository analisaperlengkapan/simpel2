/**
 * Berkas `.xlsx` seminimal mungkin untuk e2e: satu lembar, sel teks (`inlineStr`), zip TANPA
 * kompresi. Dirakit di sini supaya spec tak bergantung pada pustaka spreadsheet; yang diuji adalah
 * pembaca di server, yang memang hanya membaca bagian-bagian ini.
 *
 * Semua sel ditulis sebagai TEKS: NIP 18 digit yang ditulis sebagai angka akan dibulatkan Excel
 * (dan ditolak server dengan kalimat khusus), jadi spec tak boleh menulisnya sebagai angka.
 */

import { randomBytes } from "node:crypto";

function crc32(buf: Buffer): number {
  let c = ~0;
  for (const b of buf) {
    c ^= b;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  }
  return ~c >>> 0;
}

/** Zip tanpa kompresi (metode 0): cukup untuk pembaca mana pun, dan tak perlu pustaka. */
export function zipTanpaKompresi(entri: Array<{ nama: string; isi: Buffer }>): Buffer {
  const bagian: Buffer[] = [];
  const pusat: Buffer[] = [];
  let offset = 0;
  for (const { nama, isi } of entri) {
    const namaBuf = Buffer.from(nama, "utf8");
    const crc = crc32(isi);
    const lokal = Buffer.alloc(30);
    lokal.writeUInt32LE(0x04034b50, 0);
    lokal.writeUInt16LE(20, 4); // versi minimum
    lokal.writeUInt16LE(0, 6); // flag
    lokal.writeUInt16LE(0, 8); // metode: disimpan
    lokal.writeUInt16LE(0, 10); // jam
    lokal.writeUInt16LE(0x21, 12); // tanggal: 1980-01-01
    lokal.writeUInt32LE(crc, 14);
    lokal.writeUInt32LE(isi.length, 18);
    lokal.writeUInt32LE(isi.length, 22);
    lokal.writeUInt16LE(namaBuf.length, 26);
    lokal.writeUInt16LE(0, 28); // extra
    bagian.push(lokal, namaBuf, isi);

    const kepala = Buffer.alloc(46);
    kepala.writeUInt32LE(0x02014b50, 0);
    kepala.writeUInt16LE(20, 4); // dibuat oleh
    kepala.writeUInt16LE(20, 6); // versi minimum
    kepala.writeUInt16LE(0, 8);
    kepala.writeUInt16LE(0, 10);
    kepala.writeUInt16LE(0, 12);
    kepala.writeUInt16LE(0x21, 14);
    kepala.writeUInt32LE(crc, 16);
    kepala.writeUInt32LE(isi.length, 20);
    kepala.writeUInt32LE(isi.length, 24);
    kepala.writeUInt16LE(namaBuf.length, 28);
    // extra, komentar, nomor disk, atribut: 0
    kepala.writeUInt32LE(offset, 42);
    pusat.push(kepala, namaBuf);
    offset += 30 + namaBuf.length + isi.length;
  }
  const direktori = Buffer.concat(pusat);
  const akhir = Buffer.alloc(22);
  akhir.writeUInt32LE(0x06054b50, 0);
  akhir.writeUInt16LE(entri.length, 8);
  akhir.writeUInt16LE(entri.length, 10);
  akhir.writeUInt32LE(direktori.length, 12);
  akhir.writeUInt32LE(offset, 16);
  return Buffer.concat([...bagian, direktori, akhir]);
}

function xml(teks: string): string {
  return teks.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
}

/** Nama kolom Excel: 0 → A, 25 → Z, 26 → AA. */
export function hurufKolom(indeks: number): string {
  let n = indeks;
  let hasil = "";
  do {
    hasil = String.fromCharCode(65 + (n % 26)) + hasil;
    n = Math.floor(n / 26) - 1;
  } while (n >= 0);
  return hasil;
}

/** Penanda yang ditulis server di lembar tersembunyi `Meta` pada berkas unduhan. */
export interface Penanda {
  pengajuanSatkerId: string;
  satkerKode: string;
  pengajuanNama: string;
}

export interface OpsiXlsx {
  namaLembar?: string;
  /** Tanpa penanda, server menolak berkas seluruhnya: berkas buatan sendiri tak didukung. */
  penanda?: Penanda;
  /** Byte acak yang tak bisa dimampatkan, disimpan sebagai entri zip yang TAK DIBACA pembaca:
   * membuat berkasnya besar tanpa mengubah isinya (mis. untuk melewati batas 1 MiB nginx). */
  ganjalByte?: number;
}

/** Satu lembar bernama `namaLembar`; `baris[0]` adalah baris judul. Sel kosong dilewati. */
export function buatXlsx(baris: string[][], opsi: OpsiXlsx = {}): Buffer {
  const namaLembar = opsi.namaLembar ?? "Ukuran";
  const dataBaris = baris
    .map((sel, r) => {
      const isi = sel
        .map((teks, c) =>
          teks === ""
            ? ""
            : `<c r="${hurufKolom(c)}${r + 1}" t="inlineStr"><is><t xml:space="preserve">${xml(teks)}</t></is></c>`,
        )
        .join("");
      return `<row r="${r + 1}">${isi}</row>`;
    })
    .join("");
  const ns = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
  const rel = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
  const bagian: Array<[string, string]> = [
    [
      "[Content_Types].xml",
      `<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>${opsi.penanda ? `<Override PartName="/xl/worksheets/sheet2.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>` : ""}</Types>`,
    ],
    [
      "_rels/.rels",
      `<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="${rel}/officeDocument" Target="xl/workbook.xml"/></Relationships>`,
    ],
    [
      "xl/workbook.xml",
      `<?xml version="1.0" encoding="UTF-8" standalone="yes"?><workbook xmlns="${ns}" xmlns:r="${rel}"><sheets><sheet name="${xml(namaLembar)}" sheetId="1" r:id="rId1"/>${opsi.penanda ? `<sheet name="Meta" sheetId="2" state="hidden" r:id="rId2"/>` : ""}</sheets></workbook>`,
    ],
    [
      "xl/_rels/workbook.xml.rels",
      `<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="${rel}/worksheet" Target="worksheets/sheet1.xml"/>${opsi.penanda ? `<Relationship Id="rId2" Type="${rel}/worksheet" Target="worksheets/sheet2.xml"/>` : ""}</Relationships>`,
    ],
    [
      "xl/worksheets/sheet1.xml",
      `<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="${ns}"><sheetData>${dataBaris}</sheetData></worksheet>`,
    ],
  ];
  if (opsi.penanda) {
    const p = opsi.penanda;
    const meta: string[][] = [
      ["pengajuan_satker_id", p.pengajuanSatkerId],
      ["satker_kode", p.satkerKode],
      ["pengajuan_nama", p.pengajuanNama],
    ];
    const barisMeta = meta
      .map(
        (sel, r) =>
          `<row r="${r + 1}">${sel
            .map(
              (teks, c) =>
                `<c r="${hurufKolom(c)}${r + 1}" t="inlineStr"><is><t xml:space="preserve">${xml(teks)}</t></is></c>`,
            )
            .join("")}</row>`,
      )
      .join("");
    bagian.push([
      "xl/worksheets/sheet2.xml",
      `<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="${ns}"><sheetData>${barisMeta}</sheetData></worksheet>`,
    ]);
  }
  const entri = bagian.map(([nama, isi]) => ({ nama, isi: Buffer.from(isi, "utf8") }));
  if (opsi.ganjalByte) {
    entri.push({ nama: "xl/media/ganjal.bin", isi: randomBytes(opsi.ganjalByte) });
  }
  return zipTanpaKompresi(entri);
}
