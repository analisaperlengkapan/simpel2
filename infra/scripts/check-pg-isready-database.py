#!/usr/bin/env python3
"""Setiap `pg_isready` di chart WAJIB menyebut database lewat `-d`.

Tanpa `-d`, `pg_isready` bertanya ke server tentang database yang bernama sama dengan USER-nya. Di
staging dan produksi user-nya `simpelv2` dan database-nya `dbsimpelv2`, jadi database itu tidak ada. `pg_isready`
tetap menjawab "accepting connections" (exit 0), tetapi server mencatat

    FATAL:  database "simpelv2" does not exist

untuk setiap panggilan. Itu bukan kegagalan dan tak mengganggu apa pun, kecuali satu hal: pindai log
pipeline deploy menolak setiap baris `FATAL`, karena `FATAL` yang sungguhan harus tak mungkin tenggelam
di antara yang palsu.

Ini sudah terjadi dua kali, dan keduanya dengan penyebab yang sama:

* rc48: probe liveness/readiness StatefulSet postgres mencatatnya 18 kali semenit di staging. Probe itu
  diperbaiki dengan `-d "$POSTGRES_DB"`.
* v0.1.2 (2026-12-08): keempat Job hook (db-create, authenc-bootstrap, authenc-migrate, integrasi-migrate)
  menunggu postgres dengan `pg_isready -h postgres -U <user>` tanpa `-d`. Di produksi satu baris
  `FATAL:  database "simpelv2" does not exist` muncul di tiap upgrade (05:28:52 dan 05:36:13, empat sampai
  enam detik setelah `helm upgrade` mulai), dan pindai log menggagalkan rilis yang sehat lalu memutarnya
  kembali. Staging hanya punya dua dari empat hook itu dan tak pernah mencatatnya. Job hook dihapus setelah
  sukses, jadi hook mana yang menjadi sumbernya tak bisa dibuktikan; keempatnya punya cacat yang sama.
  Mekanismenya diuji di staging: `pg_isready -h 127.0.0.1 -U simpelv2` mencatat tepat satu baris FATAL itu,
  `pg_isready ... -d postgres` tidak. Perbaikan probe rc48 tak pernah menjangkau empat tempat itu karena tak
  ada yang menjaga TEMPAT KELIMA.

CAKUPAN DITURUNKAN, BUKAN DAFTAR TULIS TANGAN: guard ini memindai SEMUA berkas di bawah `templates/`
(bukan lima nama berkas yang dihafal), jadi `pg_isready` baru di tempat baru ikut terjaga pada hari ia
ditambahkan. Baris komentar tidak dihitung, supaya prosa penjelasan yang menyebut `pg_isready` tak
menjadi temuan.

Sengaja TIDAK memakai PyYAML: image runner ARC tak menyediakannya dan itu sudah menjatuhkan job lain.

Pakai: python3 infra/scripts/check-pg-isready-database.py
"""
import pathlib
import re
import sys

TEMPLATES = pathlib.Path("infra/helm/simpel/templates")
SEBUT_DB = re.compile(r"(?<![\w-])-d(?:\s|=|\"|')|--dbname")


def tanpa_komentar(teks: str) -> str:
    """Buang komentar Go-template `{{/* ... */}}` dan baris komentar YAML."""
    teks = re.sub(r"\{\{-?\s*/\*.*?\*/\s*-?\}\}", "", teks, flags=re.S)
    return "\n".join("" if l.lstrip().startswith("#") else l for l in teks.split("\n"))


def temuan(teks: str) -> list[tuple[int, str]]:
    """(nomor baris, isi baris) tiap pemanggilan `pg_isready` yang tak menyebut database."""
    out = []
    for no, baris in enumerate(tanpa_komentar(teks).split("\n"), 1):
        # `{{ ... | quote }}` memuat `|` yang BUKAN pemisah perintah shell: ganti dulu seluruh aksi template.
        baris = re.sub(r"\{\{.*?\}\}", "TPL", baris)
        # Hanya PEMANGGILAN: kata itu sebagai perintah, bukan bagian dari nama lain.
        for m in re.finditer(r"(?<![\w-])pg_isready(?![\w-])", baris):
            sisa = baris[m.end():]
            # Argumen berhenti di pemisah perintah berikutnya.
            sisa = re.split(r"\s*(?:;|&&|\|\||\|)\s*|>\s*/dev/null|\n", sisa, maxsplit=1)[0]
            if not SEBUT_DB.search(" " + sisa):
                out.append((no, baris.strip()))
    return out


def main() -> int:
    if not TEMPLATES.is_dir():
        sys.stderr.write(f"tidak menemukan {TEMPLATES} — jalankan dari root repo\n")
        return 1

    jumlah, buruk = 0, []
    for path in sorted(TEMPLATES.rglob("*")):
        if not path.is_file() or path.suffix not in {".yaml", ".yml", ".tpl"}:
            continue
        teks = path.read_text()
        jumlah += len(re.findall(r"(?<![\w-])pg_isready(?![\w-])", tanpa_komentar(teks)))
        for no, baris in temuan(teks):
            buruk.append((path, no, baris))

    if jumlah == 0:
        sys.stderr.write(
            "GAGAL: tidak ada satu pun `pg_isready` yang terdeteksi di chart.\n"
            "Itu bukan 'bersih' — itu penjaga yang buta (templatenya pindah atau polanya tak cocok lagi).\n"
        )
        return 1

    for path, no, baris in buruk:
        sys.stderr.write(
            f"{path}:{no}: pg_isready tanpa -d\n"
            f"  {baris}\n"
            f"  Tanpa -d, server mencatat `FATAL: database \"<user>\" does not exist` dan pindai log deploy\n"
            f"  menolaknya. Tambahkan `-d postgres` (selalu ada) atau `-d \"$POSTGRES_DB\"`. Lihat docstring berkas ini.\n"
        )
    if buruk:
        return 1

    print(f"OK: {jumlah} pemanggilan pg_isready, semuanya menyebut database lewat -d")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
