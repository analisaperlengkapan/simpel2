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
ditambahkan. Yang diperiksa adalah PERINTAH shell yang sebenarnya, bukan baris teks: baris yang diakhiri
backslash disambung (blok skalar YAML pada hook db-create melintasi beberapa baris), komentar shell
dipotong dengan memperhatikan kutip, dan argumennya di-token per pemanggilan sampai pemisah perintah.
`-d` harus datang BERSAMA nilainya dalam pemanggilan yang sama. (Review #1203: versi pertama memeriksa baris
fisik, jadi `-d` di baris sambungan ditolak padahal shell meneruskannya, dan `# TODO: tambah -d` lolos.)

Sengaja TIDAK memakai PyYAML: image runner ARC tak menyediakannya dan itu sudah menjatuhkan job lain.

Pakai: python3 infra/scripts/check-pg-isready-database.py   (`--self-test` menjalankan kasus ujinya)
"""
import pathlib
import re
import sys

TEMPLATES = pathlib.Path("infra/helm/simpel/templates")
KATA = re.compile(r"(?<![\w-])pg_isready(?![\w-])")


def baris_logis(teks: str) -> list[tuple[int, str]]:
    """(nomor baris fisik pertama, perintah) setelah menyiapkan teks template untuk dibaca sebagai shell.

    Yang dilakukan: komentar Go-template dibuang; aksi `{{ ... }}` (yang boleh memuat `|`) diganti satu kata
    `TPL`; baris komentar YAML dibuang; dan baris yang diakhiri `\\` DISAMBUNG dengan baris berikutnya,
    karena itulah yang dilakukan shell. Satu perintah bisa melintasi beberapa baris fisik (blok skalar YAML
    pada hook db-create); memeriksa baris fisik satu per satu menolak `-d` yang dipindah ke baris sambungan
    (temuan review #1203).
    """
    teks = re.sub(r"\{\{-?\s*/\*.*?\*/\s*-?\}\}", "", teks, flags=re.S)
    teks = re.sub(r"\{\{.*?\}\}", "TPL", teks, flags=re.S)
    hasil, saat_ini, mulai = [], "", 0
    for no, baris in enumerate(teks.split("\n"), 1):
        if baris.lstrip().startswith("#") and not saat_ini:
            continue
        akhiran = len(baris) - len(baris.rstrip("\\"))
        sambung = akhiran % 2 == 1
        if not saat_ini:
            mulai = no
        saat_ini += (baris[:-1] if sambung else baris) + (" " if sambung else "")
        if not sambung:
            hasil.append((mulai, saat_ini))
            saat_ini = ""
    if saat_ini:
        hasil.append((mulai, saat_ini))
    return hasil


def tanpa_komentar_shell(perintah: str) -> str:
    """Potong komentar shell: `#` di awal kata di luar kutip sampai akhir baris."""
    kutip, awal_kata = None, True
    for i, c in enumerate(perintah):
        if kutip:
            if c == kutip:
                kutip = None
            continue
        if c in "'\"":
            kutip, awal_kata = c, False
        elif c == "#" and awal_kata:
            return perintah[:i]
        else:
            awal_kata = c.isspace()
    return perintah


def argumen(sisa: str) -> list[str]:
    """Argumen SATU pemanggilan: token yang sadar kutip, berhenti di pemisah perintah (`;`, `&&`, `||`, `|`,
    `&`), di penutup daftar flow YAML (`]`), atau di komentar. Pengalihan (`>/dev/null`, `2>&1`) bukan argumen."""
    token, kata, ada, kutip, i = [], [], False, None, 0
    while i < len(sisa):
        c = sisa[i]
        if kutip:
            if c == kutip:
                kutip = None
            else:
                kata.append(c)
            i += 1
            continue
        if c in "'\"":
            kutip, ada = c, True
        elif c == "\\" and i + 1 < len(sisa):
            kata.append(sisa[i + 1])
            ada = True
            i += 1
        elif c.isspace():
            if ada:
                token.append("".join(kata))
            kata, ada = [], False
        elif c in ";|&]":
            break
        elif c in "<>":
            # Pengalihan: angka di depannya (`2>&1`) dan seluruh sasarannya bukan argumen.
            if not ada or "".join(kata).isdigit():
                kata, ada = [], False
            elif ada:
                token.append("".join(kata))
                kata, ada = [], False
            # Operator dan sasarannya dibaca TERPISAH, dan pemisah perintah sesudahnya dibiarkan untuk
            # putaran luar: `>/dev/null; psql -d x` memberi `-d` kepada psql, bukan kepada pg_isready
            # (review #1203: pemindaian lama menelan `;` bersama `/dev/null`).
            j = i + 1
            while j < len(sisa) and sisa[j] in "<>":
                j += 1
            if j < len(sisa) and sisa[j] == "&":  # penggandaan fd: `>&1`, `>&2`, `>&-` (tanpa sasaran berkas)
                j += 1
                while j < len(sisa) and (sisa[j].isdigit() or sisa[j] == "-"):
                    j += 1
            else:
                while j < len(sisa) and sisa[j].isspace():
                    j += 1
                while j < len(sisa) and not sisa[j].isspace() and sisa[j] not in ";|&]":
                    j += 1
            i = j - 1
        else:
            kata.append(c)
            ada = True
        i += 1
    if ada:
        token.append("".join(kata))
    return token


def menyebut_database(token: list[str]) -> bool:
    """Ada opsi database beserta nilainya: `-d nilai`, `-dnilai`, `--dbname nilai`, atau `--dbname=nilai`."""
    for i, t in enumerate(token):
        if t in ("-d", "--dbname"):
            if i + 1 < len(token) and token[i + 1] and not token[i + 1].startswith("-"):
                return True
        elif t.startswith("--dbname="):
            if len(t) > len("--dbname="):
                return True
        elif t.startswith("-d") and not t.startswith("--") and len(t) > 2:
            return True
    return False


def panggilan(teks: str) -> list[tuple[int, str, list[str]]]:
    """Tiap pemanggilan `pg_isready` yang BUKAN bagian komentar: (baris, isi perintah, argumennya)."""
    out = []
    for no, perintah in baris_logis(teks):
        perintah = tanpa_komentar_shell(perintah)
        for m in KATA.finditer(perintah):
            out.append((no, perintah.strip(), argumen(perintah[m.end():])))
    return out


def temuan(teks: str) -> list[tuple[int, str]]:
    """(nomor baris, perintah) tiap pemanggilan `pg_isready` yang tak menyebut database lewat opsi `-d`."""
    return [(no, perintah) for no, perintah, token in panggilan(teks) if not menyebut_database(token)]


# Kasus uji: (teks template, jumlah temuan yang diharapkan). Dua bentuk yang dikeluhkan review #1203 ada di sini.
KASUS = [
    ("until pg_isready -h postgres -U u -d postgres >/dev/null 2>&1; do sleep 2; done", 0, "bentuk biasa"),
    ("pg_isready -h postgres -U u >/dev/null 2>&1", 1, "tanpa -d"),
    ("pg_isready -h postgres \\\n    -d postgres", 0, "-d pada baris sambungan (shell tetap meneruskannya)"),
    ("pg_isready -h postgres -U u \\\n    >/dev/null", 1, "baris sambungan tanpa -d"),
    ('pg_isready -h postgres -U "$PGUSER" # TODO: tambah -d postgres', 1, "-d hanya di komentar shell"),
    ('pg_isready -U "x -d y"', 1, "-d di dalam string berkutip bukan opsi"),
    ("pg_isready -U u -d", 1, "-d tanpa nilai"),
    ("pg_isready -U u -d >/dev/null", 1, "-d diikuti pengalihan, bukan nilai"),
    ("pg_isready --dbname=postgres -U u", 0, "--dbname=nilai"),
    ("pg_isready -dpostgres -U u", 0, "-dnilai menempel"),
    ("pg_isready -U u | grep -d x", 1, "-d milik perintah lain sesudah pipa"),
    ("pg_isready -U u; psql -d postgres", 1, "-d milik perintah lain sesudah titik koma"),
    ("pg_isready -U {{ .Values.a | quote }} -d postgres", 0, "aksi template berpipa"),
    ("command: [/bin/sh, -c, pg_isready -U \"$U\" -d \"$DB\"]", 0, "daftar flow YAML"),
    ("command: [/bin/sh, -c, pg_isready -U \"$U\"]", 1, "daftar flow YAML tanpa -d"),
    ("# pg_isready tanpa argumen itu salah", 0, "hanya disebut di komentar"),
    ("echo pg_isready-x -U u", 0, "bagian dari kata lain"),
    ("pg_isready -U u && echo \"-d\"", 1, "-d sesudah && bukan opsi pg_isready"),
    ("pg_isready >/dev/null; psql -d postgres", 1, "pemisah menempel pada sasaran pengalihan (review #1203)"),
    ("pg_isready -U u 2>&1; psql -d postgres", 1, "2>&1 lalu titik koma, -d milik perintah berikutnya"),
    ("pg_isready -U u >/dev/null && psql -d postgres", 1, "pemisah && sesudah pengalihan"),
    ("pg_isready -U u > /dev/null; psql -d postgres", 1, "pengalihan dengan spasi lalu titik koma"),
    ("pg_isready -d postgres >/dev/null 2>&1; psql", 0, "-d milik pg_isready sebelum dua pengalihan"),
    ("pg_isready -d postgres 2>&1 | tee log", 0, "-d sebelum pengalihan dan pipa"),
    ("pg_isready -U u 2>&1 -d postgres", 0, "-d sesudah 2>&1 tetap argumen pg_isready (shell mengizinkannya)"),
]


def uji_mandiri() -> int:
    gagal = 0
    for teks, harap, nama in KASUS:
        dapat = len(temuan(teks))
        ok = dapat == harap
        gagal += not ok
        print(f"  {'ok  ' if ok else 'FAIL'} {nama}" + ("" if ok else f" (harap {harap}, dapat {dapat})"))
    print("SELF-TEST " + ("OK" if not gagal else f"GAGAL: {gagal} kasus"))
    return 1 if gagal else 0


def main() -> int:
    if "--self-test" in sys.argv:
        return uji_mandiri()
    if not TEMPLATES.is_dir():
        sys.stderr.write(f"tidak menemukan {TEMPLATES} — jalankan dari root repo\n")
        return 1

    jumlah, buruk = 0, []
    for path in sorted(TEMPLATES.rglob("*")):
        if not path.is_file() or path.suffix not in {".yaml", ".yml", ".tpl"}:
            continue
        teks = path.read_text()
        jumlah += len(panggilan(teks))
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
