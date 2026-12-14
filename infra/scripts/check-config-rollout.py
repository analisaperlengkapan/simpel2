#!/usr/bin/env python3
"""Setiap beban kerja yang membaca ConfigMap `simpelv2-config` harus ikut bergulir saat isinya berubah.

Variabel lingkungan dari ConfigMap hanya dibaca saat proses mulai. Bila templat pod tidak memuat hash
ConfigMap itu, mengubah satu nilai (mis. `config.activeRoleEnforcement`) membuat `helm upgrade` selesai
"berhasil" sementara pod lama tetap memakai nilai lama. Itu yang hampir terjadi pada penegakan peran aktif.

Pemakaian: check-config-rollout.py RENDER_A.yaml RENDER_B.yaml
dengan dua render chart yang hanya berbeda di satu nilai `config.*`. Cakupan DITURUNKAN dari hasil render
(semua Deployment/StatefulSet yang menyebut `simpelv2-config`), bukan dari daftar tulis-tangan.
Hanya pustaka standar.
"""
import re
import sys

ANOTASI = re.compile(r"^\s*checksum/simpelv2-config:\s*(\S+)\s*$", re.M)
JENIS = re.compile(r"^kind:\s*(Deployment|StatefulSet)\s*$", re.M)
NAMA = re.compile(r"^  name:\s*(\S+)\s*$", re.M)


def pembaca(path):
    """{nama beban kerja: (membaca_configmap, hash atau None)} dari satu hasil render."""
    hasil = {}
    for dok in re.split(r"^---\s*$", open(path, encoding="utf-8").read(), flags=re.M):
        if not JENIS.search(dok):
            continue
        nama = NAMA.search(dok)
        if not nama:
            continue
        cocok = ANOTASI.search(dok)
        hasil[nama.group(1)] = ("name: simpelv2-config" in dok, cocok.group(1) if cocok else None)
    return hasil


def main(a, b):
    ra, rb = pembaca(a), pembaca(b)
    masalah = []
    pembaca_cm = [n for n, (baca, _) in ra.items() if baca]
    if not pembaca_cm:
        masalah.append("tak ada beban kerja yang membaca simpelv2-config di render: pemeriksaan ini buta")
    for nama in pembaca_cm:
        ha, hb = ra[nama][1], rb.get(nama, (False, None))[1]
        if ha is None or hb is None:
            masalah.append(f"{nama}: membaca simpelv2-config tetapi templat pod tak memuat checksum/simpelv2-config")
        elif ha == hb:
            masalah.append(f"{nama}: ConfigMap berubah di antara dua render tetapi hash pod sama; tak akan bergulir")
    if masalah:
        print("::error::" + "\n::error::".join(masalah))
        return 1
    print(f"OK: {len(pembaca_cm)} beban kerja bergulir saat simpelv2-config berubah: {', '.join(sorted(pembaca_cm))}")
    return 0


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit("pemakaian: check-config-rollout.py RENDER_A.yaml RENDER_B.yaml")
    sys.exit(main(sys.argv[1], sys.argv[2]))
