#!/usr/bin/env python3
"""Setiap host eksternal yang dirujuk kode harus diizinkan CSP yang menyajikannya.

Sebuah `<img>` ke host yang tidak ada di `img-src` ditolak browser **tanpa satu
pun pesan yang terlihat pengguna**: tidak ada galat di layar, tidak ada
permintaan gagal di log server, hanya gambar yang tidak muncul. Itu kelas
kegagalan yang sama dengan NetworkPolicy yang menjatuhkan paket diam-diam, dan
sudah berulang di repo ini.

Penjaga ini menurunkan daftar host dari KODE — konstanta `MEDIA_MYSIMKARI` dan
kerabatnya — lalu memastikan tiap host itu muncul di setiap CSP yang menyajikan
frontend. Daftarnya diturunkan, bukan ditulis tangan, karena daftar tulis-tangan
tidak ikut tumbuh saat host baru ditambahkan.

Berkas SUMBER-nya pun kini dipindai, bukan didaftar. Versi pertama menyebut
`lib/ui/src/components/foto_pegawai.rs` secara harfiah, dan modul itu pindah ke
`lib-core` begitu `layanan-integrasi` juga membutuhkannya — memindahkan satu
berkas mematikan penjaganya. Itu cacat yang sama, satu tingkat lebih dalam:
cakupan yang benar dengan daftar tulis-tangan yang tak ikut bergerak.

Kelas yang sama, tanpa host: `<img src="blob:...">`. Gambar yang diambil dengan token
(API tidak publik) lalu ditampilkan dari URL objek ditolak oleh `img-src 'self' data: https:`,
sama diamnya, dan lolos dari semua uji yang tidak memakai CSP asli (build lokal dengan peladen
sendiri; e2e baru menemukannya). Penjaga ini juga mencari berkas sumber yang membuat URL objek
DAN merender `<img`, lalu mewajibkan `blob:` di `img-src` frontend itu.

Hanya pustaka standar: image runner ARC tidak punya PyYAML (exit 127, tiga kali
di job yang sama).
"""

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]

# Sumber host: setiap `pub const X: &str = "https://..."` di pustaka bersama
# dan di kedua frontend — di mana pun berkasnya berada.
HOST_SOURCE_GLOBS = ("lib/*/src/**/*.rs", "antarmuka/*/src/**/*.rs")

# Setiap berkas yang menyetel CSP untuk sebuah frontend.
CSP_FILES = [
    ROOT / "infra/helm/simpel/values.yaml",
    ROOT / "antarmuka/portal/nginx.conf",
    ROOT / "antarmuka/perlengkapan/nginx.conf",
]

# `re.DOTALL` lewat `\s*`: rustfmt memecah konstanta panjang setelah `=`,
# dan versi pertama penjaga ini hanya mencocokkan satu baris — sehingga
# menjalankan `cargo fmt` membuatnya menemukan NOL host, yang tanpa penjagaan
# di bawah akan lulus selamanya.
CONST_RE = re.compile(r'pub const [A-Z_]+: &str =\s*"(https://[^/"]+)')


def hosts() -> set[str]:
    found: set[str] = set()
    scanned = 0
    for glob in HOST_SOURCE_GLOBS:
        for path in ROOT.glob(glob):
            if "target" in path.parts:
                continue
            scanned += 1
            found.update(CONST_RE.findall(path.read_text(encoding="utf-8", errors="replace")))
    if not scanned:
        print(
            "Nol berkas terpindai — glob sumbernya tidak cocok apa pun, jadi "
            "penjaga ini tidak menjaga apa-apa.",
            file=sys.stderr,
        )
        sys.exit(2)
    if not found:
        print(
            "Nol host terturunkan — pola konstanta berubah, dan penjaga yang "
            "tidak menemukan apa pun akan lulus selamanya.",
            file=sys.stderr,
        )
        sys.exit(1)
    return found


def frontend_blob_img() -> dict[str, list[str]]:
    """Frontend (`antarmuka/<app>`) -> berkas sumber yang menampilkan `<img>` dari URL objek.

    Sebuah berkas dihitung bila ia memanggil `create_object_url…` DAN memuat `<img` pada markup
    `view!`. Unduhan (`<a download href=blob:>`) tak terkena `img-src` dan tak dihitung.
    """
    ditemukan: dict[str, list[str]] = {}
    for path in ROOT.glob("antarmuka/*/src/**/*.rs"):
        if "target" in path.parts:
            continue
        text = path.read_text(encoding="utf-8", errors="replace")
        if re.search(r"create_object_url", text) and re.search(r"<img\b", text):
            app = path.relative_to(ROOT).parts[1]
            ditemukan.setdefault(app, []).append(str(path.relative_to(ROOT)))
    return ditemukan


def tanpa_komentar(baris: str) -> str:
    """Bagian nilai sebuah baris: dipotong di `#` pertama (komentar sebaris maupun sebaris penuh).

    Konservatif: `#` di dalam tanda kutip ikut memotong, dan itu hanya bisa membuat penjaga
    menuduh berlebihan, tidak pernah meloloskan. Komentar yang menyebut `blob:` (mis.
    `- "https:" # blob:`) tak boleh dianggap kebijakan: kebijakan yang dirender tetap memblokir.
    """
    return baris.split("#", 1)[0]


def img_src_has(path: Path, token: str) -> bool:
    """Apakah daftar `img-src` di `path` memuat `token` (mis. `blob:`)?

    nginx.conf: direktif `img-src …;` pada kebijakan. values.yaml: butir daftar `imgSrc:` (komentar
    di sekitarnya menyebut `img-src` juga, jadi tak boleh dicocokkan sebagai teks bebas). Yang
    dicocokkan hanya nilainya, tanpa komentar.
    """
    text = path.read_text(encoding="utf-8")
    pola = rf"(?<![\w-]){re.escape(token)}(?![\w-])"
    if path.suffix in (".yaml", ".yml"):
        butir = re.search(r"^[ \t]*imgSrc:[ \t]*\n((?:[ \t]+(?:-[^\n]*|#[^\n]*)\n)+)", text, re.M)
        return bool(butir) and any(
            re.search(pola, tanpa_komentar(baris))
            for baris in butir.group(1).splitlines()
            if baris.lstrip().startswith("-")
        )
    # Direktif berhenti di `;` atau penutup string (kebijakan ditulis di dalam tanda kutip ganda).
    nilai = "\n".join(tanpa_komentar(b) for b in text.splitlines())
    return any(re.search(pola, direktif) for direktif in re.findall(r'img-src[^;"]*', nilai))


def blob_problems() -> list[str]:
    problems = []
    for app, berkas in sorted(frontend_blob_img().items()):
        for csp in (ROOT / "infra/helm/simpel/values.yaml", ROOT / f"antarmuka/{app}/nginx.conf"):
            if not csp.exists():
                problems.append(f"{csp.relative_to(ROOT)}: tidak ada")
            elif not img_src_has(csp, "blob:"):
                problems.append(
                    f"{csp.relative_to(ROOT)}: `{app}` menampilkan <img> dari URL objek "
                    f"({', '.join(berkas)}) tetapi img-src tidak memuat blob:"
                )
    return problems


def main() -> int:
    wanted = hosts()
    problems = blob_problems()
    for path in CSP_FILES:
        if not path.exists():
            problems.append(f"{path.relative_to(ROOT)}: tidak ada")
            continue
        text = path.read_text(encoding="utf-8")
        # `https:` terbuka mengizinkan semuanya; itu dianggap memenuhi, tapi
        # host eksplisit lebih disukai dan tidak dipaksakan di sini.
        #
        # Kelasnya `[^;]` dan BUKAN `[^;"']`: direktif CSP dimulai dengan
        # `'self'`, jadi kelas yang mengecualikan kutip berhenti di karakter
        # pertama dan `https:` yang memang ada tak pernah terlihat. Versi
        # pertama penjaga ini melakukan persis itu dan menuduh dua berkas yang
        # sebenarnya sudah benar.
        if re.search(r"img-src[^;]*\bhttps:(?!//)", text):
            continue
        for host in sorted(wanted):
            if host not in text:
                problems.append(
                    f"{path.relative_to(ROOT)}: {host} dirujuk kode tetapi "
                    f"tidak ada di img-src"
                )
    if problems:
        print("CSP tidak mengizinkan host yang dirujuk kode:", file=sys.stderr)
        for p in problems:
            print(f"  - {p}", file=sys.stderr)
        print(
            "\nBrowser menolak gambar dari host yang tidak diizinkan tanpa "
            "pesan apa pun. Tambahkan hostnya (atau `blob:` untuk gambar dari URL objek), "
            "jangan buka `https:` lebar.",
            file=sys.stderr,
        )
        return 1
    print(f"OK: {len(wanted)} host media diizinkan di {len(CSP_FILES)} berkas CSP.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
