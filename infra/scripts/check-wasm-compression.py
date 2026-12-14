#!/usr/bin/env python3
"""Penjaga kompresi WASM untuk `antarmuka/portal` dan `antarmuka/perlengkapan`.

WASM adalah >99% byte yang diunduh pengguna (15,0 MB dan 8,5 MB mentah). Diukur pada build rilis
Perlengkapan: gzip level 1 (bawaan nginx dinamis) 4,83 MB, gzip -9 4,10 MB, Brotli q11 2,29 MB.
Image nginx tidak punya modul Brotli, jadi Dockerfile memampatkan berkasnya dan nginx menegosiasikan
`.br` sendiri. Tak satu pun dari yang berikut menggagalkan build; semuanya hanya membuat pengguna
mengunduh dua kali lebih banyak, atau lebih buruk:

  * Dockerfile berhenti membuat `.br`/`.gz` ⇒ pemeriksaan `-f` di nginx menyajikan berkas asli (aman,
    tapi boros); tanpa pemeriksaan itu nginx menjawab 404 dan aplikasi tak mau terbuka;
  * `.wasm.br` tidak `internal` ⇒ bisa diminta langsung;
  * `Content-Encoding: br` hilang ⇒ peramban menerima bita Brotli sebagai WASM mentah;
  * `gzip off` hilang di lokasi `.br` ⇒ nginx bisa menggzip ulang berkas yang sudah Brotli;
  * penolakan eksplisit `br;q=0` dilayani Brotli.
"""
import re
import sys
from pathlib import Path

RAIZ = Path(__file__).resolve().parents[2]
galat = []


def gagal(app, pesan):
    galat.append(f"[{app}] {pesan}")


for app, csp in (("portal", "$portal_csp"), ("perlengkapan", "$perlengkapan_csp")):
    d = (RAIZ / "antarmuka" / app / "Dockerfile").read_text()
    n = (RAIZ / "antarmuka" / app / "nginx.conf").read_text()

    if not re.search(r"brotli -q 11 -k", d) or not re.search(r"gzip -9 -k", d):
        gagal(app, "Dockerfile tak memampatkan dist/*.wasm (brotli -q 11 -k dan gzip -9 -k)")
    if "install -y --no-install-recommends brotli" not in d:
        gagal(app, "Dockerfile tak memasang paket brotli di tahap builder")

    m = re.search(r"location\s+~\*\s+\\\.wasm\\\.br\$\s*\{(.*?)\n        \}", n, re.S)
    if not m:
        gagal(app, "nginx.conf tanpa `location ~* \\.wasm\\.br$`")
    else:
        b = m.group(1)
        for perlu, alasan in (
            ("internal;", "harus internal: bukan untuk diminta langsung"),
            ('Content-Encoding "br"', "tanpa Content-Encoding br peramban membaca bita Brotli sebagai WASM"),
            ("gzip off;", "tanpa gzip off nginx bisa menggzip ulang berkas yang sudah Brotli"),
            ("default_type application/wasm;", "jenis isi harus application/wasm (ekstensi .br tak punya jenis)"),
            ('Vary "Accept-Encoding"', "tanpa Vary, cache perantara menyajikan Brotli ke klien yang tak bisa membacanya"),
            (f"Content-Security-Policy {csp}", "header CSP harus diulang di lokasi ini"),
        ):
            if perlu not in b:
                gagal(app, f".wasm.br: {alasan} (tak ditemukan `{perlu}`)")

    m = re.search(r"location\s+~\*\s+\\\.wasm\$\s*\{(.*?)\n        \}", n, re.S)
    if not m:
        gagal(app, "nginx.conf tanpa `location ~* \\.wasm$`")
    else:
        b = m.group(1)
        if "if (!-f $request_filename.br)" not in b:
            gagal(app, ".wasm: tanpa pemeriksaan keberadaan `.br` (-f): berkas tanpa .br dijawab 404")
        if "gzip_static on;" not in b:
            gagal(app, ".wasm: tanpa gzip_static on (jalur cadangan .gz)")
        if "rewrite" not in b or ".br last" not in b:
            gagal(app, ".wasm: tanpa rewrite ke .br")
    if not re.search(r"br\\s\*;\\s\*q=0", n):
        gagal(app, "peta $terima_br tak menolak `br;q=0` (penolakan eksplisit klien)")
    pos_q0 = n.find(r"q=0(")
    pos_umum = n.find(r'br\s*(;|,|$)" 1;')
    if pos_q0 == -1 or pos_umum == -1 or pos_q0 > pos_umum:
        gagal(app, "aturan `br;q=0` harus SEBELUM aturan umum br di peta (regex pertama yang cocok menang)")
    pos_wasm = n.find(r"location ~* \.wasm$")
    pos_statis = n.find(r"location ~* \.(wasm|js|css")
    if pos_statis != -1 and (pos_wasm == -1 or pos_wasm > pos_statis):
        gagal(app, "lokasi .wasm harus SEBELUM blok regex berkas statis")

if galat:
    print("check-wasm-compression: GAGAL")
    for g in galat:
        print("  -", g)
    sys.exit(1)
print("check-wasm-compression: kedua aplikasi memampatkan WASM (br + gz) dan nginx menegosiasikannya dengan aman")
