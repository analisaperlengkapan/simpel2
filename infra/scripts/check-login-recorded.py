#!/usr/bin/env python3
"""Setiap handler authenc yang menerbitkan token akses setelah membuktikan siapa pemanggilnya HARUS
mencatat login (`catat_login`), supaya `authenc.users.last_login_at` dan `login_count` terisi.

Kedua kolom itu sempat TIDAK PERNAH ditulis (0 dari 43.431 akun di produksi), karena fungsi pencatatnya
tak dipanggil siapa pun. Laporan akhir peran sementara dan penguncian akun bergantung padanya. Tak ada yang
gagal saat pencatat terlewat: login tetap berhasil, kolomnya hanya kosong, dan tak ada yang melihatnya
sampai dipakai.

Cakupan DITURUNKAN dari kode (fungsi yang memanggil `generate_access_token_with_claims`), bukan daftar
tulis-tangan: handler login baru yang menerbitkan token tanpa pencatat akan gagal di sini. Fungsi yang
memang bukan login dicantumkan di PENGECUALIAN dengan alasannya.
"""
import re
import sys
from pathlib import Path

RAIZ = Path(__file__).resolve().parents[2]
HANDLERS = RAIZ / "layanan/authenc/crates/api/src/handlers"
PENGECUALIAN = {
    # (berkas, fungsi): alasan
    ("auth.rs", "refresh_token_handler"): "menerbitkan ulang token dari refresh token; bukan login baru",
    ("active_role.rs", "switch"): "mengganti peran aktif pada sesi yang sudah ada; bukan login baru",
}
galat = []
dipindai = 0
tempat_ditemukan = set()

for berkas in sorted(HANDLERS.glob("*.rs")):
    teks = berkas.read_text()
    # Potong di bagian uji: fungsi di `#[cfg(test)]` bukan handler.
    teks = teks.split("#[cfg(test)]")[0]
    for m in re.finditer(r"^(?:pub )?(?:async )?fn (\w+)", teks, re.M):
        mulai = m.start()
        # tubuh = sampai fungsi berikutnya di kolom 0
        berikut = re.search(r"^(?:pub(?:\(crate\))? )?(?:async )?fn \w+", teks[m.end():], re.M)
        akhir = m.end() + (berikut.start() if berikut else len(teks) - m.end())
        tubuh = teks[mulai:akhir]
        if "generate_access_token_with_claims(" not in tubuh:
            continue
        dipindai += 1
        nama = m.group(1)
        kunci = (berkas.name, nama)
        tempat_ditemukan.add(kunci)
        if kunci in PENGECUALIAN:
            continue
        if "catat_login(" not in tubuh:
            galat.append(f"{berkas.name}::{nama} menerbitkan token akses tapi tak memanggil catat_login(...)")

for kunci in PENGECUALIAN:
    if kunci not in tempat_ditemukan:
        galat.append(f"pengecualian {kunci[0]}::{kunci[1]} sudah tak ada atau tak lagi menerbitkan token: hapus dari daftar")

if dipindai < 4:
    galat.append(f"hanya {dipindai} penerbit token ditemukan (diharapkan >= 4): cakupan pemindaian rusak")

if galat:
    print("check-login-recorded: GAGAL")
    for g in galat:
        print("  -", g)
    sys.exit(1)
print(f"check-login-recorded: {dipindai} penerbit token dipindai; semuanya mencatat login atau berpengecualian beralasan")
