#!/usr/bin/env python3
"""Beban kerja yang membaca satu kunci `simpelv2-config` bergulir saat kunci itu berubah, dan hanya itu.

Variabel lingkungan dari ConfigMap hanya dibaca saat proses mulai. Bila templat pod tidak memuat hash,
mengubah satu nilai (mis. `config.activeRoleEnforcement`) membuat `helm upgrade` selesai "berhasil"
sementara pod lama tetap memakai nilai lama. Sebaliknya, hash seluruh ConfigMap memulai ulang beban kerja
yang tak membaca kunci itu, dan untuk Secreton itu berarti tersegel lagi sampai operator membukanya.
Karena itu pemeriksaan ini dua arah:
  - pembaca kunci yang berubah: hash pod HARUS berubah;
  - pembaca ConfigMap yang tak membaca kunci itu: hash pod HARUS sama.

Beban kerja yang sengaja tak ikut bergulir (`rolloutOnConfigChange: false`, mis. Secreton yang tersegel
setelah mulai ulang) disebut eksplisit lewat `--tanpa-gulir=nama1,nama2`: templat pod mereka TIDAK boleh
memuat checksum, dan tak boleh berubah walau kuncinya mereka baca. Daftarnya tak diturunkan otomatis, supaya
beban kerja yang kebetulan kehilangan checksum tetap ketahuan.

Pemakaian: check-config-rollout.py [--tanpa-gulir=nama,...] RENDER_A.yaml RENDER_B.yaml KUNCI
dengan dua render chart yang hanya berbeda di satu nilai `config.*`, dan KUNCI = nama kunci ConfigMap yang
ikut berubah (mis. AUTHENC_ACTIVE_ROLE_ENFORCEMENT). Siapa yang membaca kunci DITURUNKAN dari hasil render
(blok `configMapKeyRef`), bukan dari daftar tulis-tangan. Hanya pustaka standar.
"""
import re
import sys

ANOTASI = re.compile(r"^\s*checksum/simpelv2-config:\s*(\S+)\s*$", re.M)
JENIS = re.compile(r"^kind:\s*(Deployment|StatefulSet)\s*$", re.M)
NAMA = re.compile(r"^  name:\s*(\S+)\s*$", re.M)
# `toYaml` mengurutkan kunci (key, name, optional), tetapi urutannya tak diandalkan: blok dibaca utuh.
BLOK = re.compile(r"configMapKeyRef:\s*\n((?:[ ]+(?:key|name|optional):[^\n]*\n)+)")


def pembaca(path):
    """{nama beban kerja: (kunci yang dibaca dari simpelv2-config, hash atau None)} dari satu render."""
    hasil = {}
    for dok in re.split(r"^---\s*$", open(path, encoding="utf-8").read(), flags=re.M):
        if not JENIS.search(dok):
            continue
        nama = NAMA.search(dok)
        if not nama:
            continue
        kunci = set()
        for blok in BLOK.findall(dok):
            kv = dict(re.findall(r"(\w+):\s*(\S+)", blok))
            if kv.get("name") == "simpelv2-config" and "key" in kv:
                kunci.add(kv["key"])
        cocok = ANOTASI.search(dok)
        hasil[nama.group(1)] = (kunci, cocok.group(1) if cocok else None)
    return hasil


def main(a, b, kunci, dikecualikan=()):
    ra, rb = pembaca(a), pembaca(b)
    masalah = []
    for nama in dikecualikan:
        if nama not in ra:
            masalah.append(f"{nama}: disebut --tanpa-gulir tetapi tak ada di render")
        elif ra[nama][1] is not None or rb.get(nama, (set(), None))[1] is not None:
            masalah.append(f"{nama}: disebut --tanpa-gulir tetapi templat pod memuat checksum/simpelv2-config")
    pemakai = [n for n, (ks, _) in ra.items() if ks and n not in dikecualikan]
    bergulir = [n for n in pemakai if kunci in ra[n][0]]
    if not pemakai:
        masalah.append("tak ada beban kerja yang membaca simpelv2-config di render: pemeriksaan ini buta")
    if not bergulir:
        masalah.append(f"tak ada beban kerja yang membaca {kunci}: pemeriksaan ini buta")
    for nama in pemakai:
        ha, hb = ra[nama][1], rb.get(nama, (set(), None))[1]
        if ha is None or hb is None:
            masalah.append(f"{nama}: membaca simpelv2-config tetapi templat pod tak memuat checksum/simpelv2-config")
        elif nama in bergulir and ha == hb:
            masalah.append(f"{nama}: membaca {kunci}, yang berubah di antara dua render, tetapi hash pod sama; tak akan bergulir")
        elif nama not in bergulir and ha != hb:
            masalah.append(f"{nama}: tak membaca {kunci} tetapi hash pod berubah; akan dimulai ulang tanpa perlu")
    if masalah:
        print("::error::" + "\n::error::".join(masalah))
        return 1
    diam = sorted((set(pemakai) - set(bergulir)) | set(dikecualikan))
    print(f"OK {kunci}: bergulir = {', '.join(sorted(bergulir))}; tidak ikut = {', '.join(diam) or '-'}")
    return 0


if __name__ == "__main__":
    argumen = [x for x in sys.argv[1:] if not x.startswith("--")]
    opsi = [x for x in sys.argv[1:] if x.startswith("--")]
    kecuali = ()
    for o in opsi:
        if o.startswith("--tanpa-gulir="):
            kecuali = tuple(n for n in o.split("=", 1)[1].split(",") if n)
        else:
            sys.exit(f"opsi tak dikenal: {o}")
    if len(argumen) != 3:
        sys.exit("pemakaian: check-config-rollout.py [--tanpa-gulir=nama,...] RENDER_A.yaml RENDER_B.yaml KUNCI")
    sys.exit(main(*argumen, dikecualikan=kecuali))
