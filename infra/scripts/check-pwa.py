#!/usr/bin/env python3
"""Penjaga PWA untuk `antarmuka/portal` dan `antarmuka/perlengkapan`.

Setiap kegagalan di bawah ini pernah atau mudah terjadi dan TIDAK menggagalkan build:

  * service worker disajikan `immutable` setahun oleh aturan berkas statis nginx (`.js`) ⇒
    versi yang rusak tak bisa diganti pengguna sampai ia menghapus data situs;
  * manifest menunjuk ikon yang tak ada / ukurannya tak sesuai klaimnya ⇒ Chrome menolak
    memasang, tanpa pesan di aplikasi;
  * `index.html` lupa menautkan manifest atau menyalin berkasnya ke `dist/` (Trunk `copy-file`);
  * service worker menyimpan `/api/` (data pegawai/aset dan token masuk ke cache peramban);
  * dua salinan `sw.js`/`daftar-pwa.js` (satu per aplikasi) menyimpang;
  * `id` manifest relatif ("./"): peramban membacanya terhadap ASAL start_url, jadi di domain bersama
    kedua aplikasi mendapat identitas yang sama dan yang kedua dianggap sudah terpasang;
  * service worker tak mengisi cache saat dipasang: peluncuran luring pertama menampilkan halaman galat.

Berjalan tanpa dependensi di luar pustaka standar.
"""
import json
import re
import struct
import sys
from pathlib import Path

RAIZ = Path(__file__).resolve().parents[2]
APLIKASI = {
    "portal": {"awalan": r"(?:/portal)?/", "csp": "$portal_csp", "id": "/portal/"},
    "perlengkapan": {"awalan": "/perlengkapan/simpel/", "csp": "$perlengkapan_csp", "id": "/perlengkapan/simpel/"},
}
WAJIB_MANIFEST = ["id", "name", "short_name", "start_url", "scope", "display", "icons", "theme_color", "background_color"]
galat = []


def gagal(app, pesan):
    galat.append(f"[{app}] {pesan}")


def ukuran_png(p):
    d = p.read_bytes()[:24]
    if d[:8] != b"\x89PNG\r\n\x1a\n":
        return None
    return struct.unpack(">II", d[16:24])


def periksa(app, cfg):
    dasar = RAIZ / "antarmuka" / app
    index = (dasar / "index.html").read_text()
    nginx = (dasar / "nginx.conf").read_text()

    if not re.search(r'<link\s+rel="manifest"\s+href="manifest\.webmanifest"', index):
        gagal(app, 'index.html tidak menautkan <link rel="manifest" href="manifest.webmanifest">')
    for berkas in ("manifest.webmanifest", "sw.js", "daftar-pwa.js"):
        if not re.search(rf'data-trunk\s+rel="copy-file"\s+href="pwa/{re.escape(berkas)}"', index):
            gagal(app, f"index.html tidak menyalin pwa/{berkas} ke dist (Trunk copy-file)")
        if not (dasar / "pwa" / berkas).is_file():
            gagal(app, f"antarmuka/{app}/pwa/{berkas} tidak ada")
    if not re.search(r'<script\s+src="daftar-pwa\.js"', index):
        gagal(app, "index.html tidak memuat daftar-pwa.js")
    if "theme-color" not in index:
        gagal(app, "index.html tanpa <meta name=theme-color>")
    if "apple-touch-icon" not in index or "simpel-pwa-192.png" not in index:
        gagal(app, "apple-touch-icon harus memakai simpel-pwa-192.png (latar putih; ikon transparan jadi hitam di iOS)")

    # --- manifest
    try:
        m = json.loads((dasar / "pwa" / "manifest.webmanifest").read_text())
    except Exception as e:  # noqa: BLE001
        gagal(app, f"manifest.webmanifest bukan JSON sah: {e}")
        return
    for k in WAJIB_MANIFEST:
        if k not in m:
            gagal(app, f"manifest tanpa kunci '{k}'")
    if m.get("display") not in ("standalone", "fullscreen", "minimal-ui"):
        gagal(app, f"manifest display={m.get('display')!r}: harus standalone/fullscreen/minimal-ui agar bisa dipasang")
    if m.get("id") != cfg["id"]:
        gagal(app, f"manifest id={m.get('id')!r}: harus {cfg['id']!r} (alamat mutlak khas aplikasi; id relatif jatuh ke akar situs)")
    ada = {(i.get("sizes"), i.get("purpose", "any")) for i in m.get("icons", [])}
    for butuh in (("192x192", "any"), ("512x512", "any"), ("512x512", "maskable")):
        if butuh not in ada:
            gagal(app, f"manifest tanpa ikon {butuh[0]} purpose={butuh[1]}")
    for ik in m.get("icons", []):
        f = dasar / ik["src"]
        if not f.is_file():
            gagal(app, f"ikon {ik['src']} tidak ada")
            continue
        wh = ukuran_png(f)
        w, h = (int(x) for x in ik["sizes"].split("x"))
        if wh != (w, h):
            gagal(app, f"ikon {ik['src']} berukuran {wh}, manifest menyebut {ik['sizes']}")

    # --- nginx: sw.js/manifest tak boleh ikut aturan berkas statis immutable
    awalan = cfg["awalan"]
    pola_sw = re.compile(r"location\s+~\s+\^" + re.escape(awalan) + r"\(\?:sw\\\.js\|daftar-pwa\\\.js\)\$")
    pola_mf = re.compile(r"location\s+~\s+\^" + re.escape(awalan) + r"manifest\\\.webmanifest\$")
    pos_statis = nginx.find(r"location ~* \.(wasm|js|css")
    for nama, pola in (("sw.js/daftar-pwa.js", pola_sw), ("manifest.webmanifest", pola_mf)):
        mt = pola.search(nginx)
        if not mt:
            gagal(app, f"nginx.conf tanpa location khusus {nama}: ia jatuh ke aturan `immutable 1y` dan tak bisa diperbarui")
            continue
        if pos_statis != -1 and mt.start() > pos_statis:
            gagal(app, f"location {nama} berada SESUDAH blok regex berkas statis: nginx memakai regex pertama yang cocok")
        blok = nginx[mt.start(): mt.start() + 1200].split("\n        }", 1)[0]
        if "no-cache" not in blok or "expires 0" not in blok:
            gagal(app, f"location {nama} tanpa Cache-Control no-cache + expires 0")
        if f"Content-Security-Policy {cfg['csp']}" not in blok:
            gagal(app, f"location {nama} tak mengulang header CSP (add_header per-location membatalkan yang tingkat server)")

    # --- sw.js: tidak menyimpan API / data
    sw = (dasar / "pwa" / "sw.js").read_text()
    if "'/api/'" not in sw:
        gagal(app, "sw.js tak mengecualikan '/api/'")
    if "config.json" not in sw:
        gagal(app, "sw.js tak mengecualikan config.json")
    if "async function prasimpan" not in sw or "prasimpan()" not in sw:
        gagal(app, "sw.js tak mengisi cache saat install (prasimpan): peluncuran luring pertama gagal")
    # Hash berkas Trunk = bilangan 64-bit heksadesimal tanpa nol di depan, jadi panjangnya 1..16 digit
    # (15 digit pada 1 dari 16 build). Pola `{16}` pernah membuat WASM satu build tak diprasimpan.
    pola_hash = re.search(r"const BERHASH = /(.+)/;", sw)
    if not pola_hash:
        gagal(app, "sw.js tanpa BERHASH: berkas ber-hash tak dikenali")
    else:
        berhash = re.compile(pola_hash.group(1))
        for nama in ("app-0123456789abcdef_bg.wasm", "app-a0658f1c1623e83_bg.wasm", "app-a0658f1c1623e83.js", "t-4d2c295199686ce6.css"):
            if not berhash.search(nama):
                gagal(app, f"sw.js BERHASH tak mengenali {nama}: berkas dari build dengan hash lebih pendek dari 16 digit tak diprasimpan")
        if berhash.search("main.js") or berhash.search("sw.js"):
            gagal(app, "sw.js BERHASH mengenali berkas tanpa hash: ia akan disimpan abadi")
    if "req.method !== 'GET'" not in sw:
        gagal(app, "sw.js tak membatasi pada GET")
    if "url.origin !== self.location.origin" not in sw:
        gagal(app, "sw.js tak membatasi pada satu origin")


for app, cfg in APLIKASI.items():
    periksa(app, cfg)

for berkas in ("sw.js", "daftar-pwa.js"):
    a = (RAIZ / "antarmuka/portal/pwa" / berkas).read_text()
    b = (RAIZ / "antarmuka/perlengkapan/pwa" / berkas).read_text()
    if a != b:
        galat.append(f"{berkas} menyimpang antara portal dan perlengkapan: harus identik")
for ik in sorted((RAIZ / "antarmuka/portal/assets").glob("simpel-pwa-*.png")):
    if (RAIZ / "antarmuka/perlengkapan/assets" / ik.name).read_bytes() != ik.read_bytes():
        galat.append(f"{ik.name} menyimpang antara portal dan perlengkapan")

if galat:
    print("check-pwa: GAGAL")
    for g in galat:
        print("  -", g)
    sys.exit(1)
print("check-pwa: kedua aplikasi lengkap (manifest, ikon, service worker, nginx tanpa cache untuk sw.js)")
