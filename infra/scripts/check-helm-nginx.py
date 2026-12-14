#!/usr/bin/env python3
"""Uji nginx NYATA terhadap ConfigMap `portal-nginx-config` dan `perlengkapan-nginx-config` hasil render Helm.

Helm MENGGANTI nginx.conf di image dengan yang dari ConfigMap, jadi aturan yang hanya ada di
`antarmuka/<aplikasi>/nginx.conf` tak pernah berlaku di staging dan produksi. check-pwa.py dan
check-wasm-compression.py membaca berkas image; skrip ini menjalankan nginx dengan konfigurasi yang
BENAR-BENAR dipasang dan menanyainya.

  * sw.js, daftar-pwa.js dan manifest: `no-cache`, bukan `immutable 1y`, jenis isi benar, header keamanan
    ikut (add_header tidak diwarisi antar location);
  * berkas ber-hash: tetap `immutable`;
  * WASM: matriks pengodean terhadap nginx (br, gzip, br;q=0, identity, tanpa berkas .br, `.wasm.br`
    diminta langsung), termasuk `Vary` dan header keamanan pada jawaban Brotli;
  * Portal diuji pada jalur yang dilihat nginx di klaster: `/sw.js` (Istio membuang `/portal/` sebelum nginx).

Pemakaian: check-helm-nginx.py [--values infra/helm/simpel/values-production.yaml]
Perlu `helm` dan `docker` (image nginxinc/nginx-unprivileged:alpine, sama dengan Dockerfile aplikasi).
"""
import argparse
import re
import subprocess
import sys
import tempfile
import time
from pathlib import Path

RAIZ = Path(__file__).resolve().parents[2]
IMAGE = "nginxinc/nginx-unprivileged:alpine"
HASH = "0123456789abcdef"
galat = []


def gagal(pesan):
    galat.append(pesan)


def render(values):
    out = subprocess.run(
        ["helm", "template", "simpel", str(RAIZ / "infra/helm/simpel"), "-f", values],
        capture_output=True, text=True, check=True,
    ).stdout
    hasil = {}
    for dok in re.split(r"^---\s*$", out, flags=re.M):
        m = re.search(r"^  name:\s*(portal|perlengkapan)-nginx-config\s*$", dok, re.M)
        if m:
            hasil[m.group(1)] = re.search(r"^  nginx\.conf: \|\n((?:    .*\n|\n)+)", dok, re.M).group(1)
    return hasil


def tulis_docroot(akar, awalan_berkas):
    """Berkas tiruan di tempat yang sama dengan image (akar html), tanpa berkas .br/.gz."""
    d = akar / "html" / awalan_berkas.strip("/")
    d.mkdir(parents=True, exist_ok=True)
    (d / "index.html").write_text("<!doctype html><title>SIMPEL</title>")
    (d / "sw.js").write_text("self.addEventListener('fetch',()=>{});")
    (d / "daftar-pwa.js").write_text("/* daftar */")
    (d / "manifest.webmanifest").write_text('{"id":"/x/"}')
    (d / f"app-{HASH}.js").write_text("export default 1;")
    (d / f"app-{HASH}_bg.wasm").write_bytes(b"\0asm\1\0\0\0" + b"\0" * 4096)
    # Berkas pendamping hasil Dockerfile. Isinya bukan Brotli/gzip sungguhan: nginx tak mendekodenya,
    # jadi ukuran berbeda sudah cukup untuk tahu berkas MANA yang dilayani.
    (d / f"app-{HASH}_bg.wasm.br").write_bytes(b"BR" * 40)
    (d / f"app-{HASH}_bg.wasm.gz").write_bytes(b"\x1f\x8b" + b"GZ" * 60)
    # WASM tanpa berkas pendamping apa pun (build yang tak membuat .br/.gz).
    (d / "polos_bg.wasm").write_bytes(b"\0asm\1\0\0\0" + b"\0" * 2048)
    return d


def pinta(cid, path, header=None):
    """Satu GET ke nginx DARI DALAM kontainernya (`docker exec wget`): (status, header huruf kecil, panjang isi).

    Tanpa port yang dibuka dan tanpa bind mount, supaya jalan juga di runner CI yang memakai daemon Docker
    jauh (dind): di sana port kontainer bukan `127.0.0.1` runner dan berkas runner tak terlihat daemon."""
    perintah = ["docker", "exec", cid, "wget", "-S", "-q", "-O", "-", "-T", "10", "--tries=1"]
    for k, v in (header or {}).items():
        perintah += ["--header", f"{k}: {v}"]
    perintah.append(f"http://127.0.0.1:8080{path}")
    r = subprocess.run(perintah, capture_output=True, timeout=30)
    status, headers = None, {}
    for baris in r.stderr.decode("utf-8", "replace").splitlines():
        baris = baris.strip()
        m = re.match(r"HTTP/\d(?:\.\d)?\s+(\d{3})", baris)
        if m:
            status, headers = int(m.group(1)), {}  # redirect/ulang: yang terakhir yang berlaku
        elif ":" in baris and status is not None:
            k, _, v = baris.partition(":")
            headers[k.strip().lower()] = v.strip()
    if status is None:
        raise RuntimeError(f"tak ada jawaban HTTP untuk {path}: {r.stderr.decode('utf-8', 'replace')[-200:]}")
    return status, headers, len(r.stdout)


def tanya(cid, path, header=None):
    status, headers, _ = pinta(cid, path, header)
    return status, headers


def jalankan(nama, conf, awalan_berkas, pemeriksaan):
    with tempfile.TemporaryDirectory() as t:
        akar = Path(t)
        (akar / "nginx.conf").write_text(conf)
        tulis_docroot(akar, awalan_berkas)
        for f in [akar, *akar.rglob("*")]:
            f.chmod(0o755 if f.is_dir() else 0o644)
        # create + cp + start, bukan `run -v`: berkas dikirim lewat API daemon, jadi daemon jauh pun melihatnya.
        dibuat = subprocess.run(
            ["docker", "create", "--tmpfs", "/run:mode=1777", IMAGE], capture_output=True, text=True
        )
        if dibuat.returncode != 0:
            gagal(f"[{nama}] docker create gagal: {(dibuat.stdout + dibuat.stderr).strip()[-300:]}")
            return
        cid = dibuat.stdout.strip()
        try:
            for sumber, tujuan in ((f"{akar}/nginx.conf", "/etc/nginx/nginx.conf"), (f"{akar}/html/.", "/usr/share/nginx/html/")):
                salin = subprocess.run(["docker", "cp", sumber, f"{cid}:{tujuan}"], capture_output=True, text=True)
                if salin.returncode != 0:
                    gagal(f"[{nama}] docker cp gagal: {salin.stderr.strip()[-300:]}")
                    return
            mulai = subprocess.run(["docker", "start", cid], capture_output=True, text=True)
            if mulai.returncode != 0:
                gagal(f"[{nama}] docker start gagal: {mulai.stderr.strip()[-300:]}")
                return
            for _ in range(50):
                try:
                    tanya(cid, "/health")
                    break
                except Exception:  # noqa: BLE001
                    time.sleep(0.2)
            else:
                logs = subprocess.run(["docker", "logs", cid], capture_output=True, text=True)
                gagal(f"[{nama}] nginx tidak mau menyala: {(logs.stdout + logs.stderr).strip()[-300:]}")
                return
            pemeriksaan(nama, cid)
        finally:
            subprocess.run(["docker", "rm", "-f", cid], capture_output=True)


def periksa_pwa(nama, port, jalur):
    for berkas, jenis in (("sw.js", "javascript"), ("daftar-pwa.js", "javascript"), ("manifest.webmanifest", "manifest+json")):
        for awalan in jalur:
            path = f"{awalan}{berkas}"
            st, h = tanya(port, path)
            if st != 200:
                gagal(f"[{nama}] {path} -> {st}")
                continue
            cc = h.get("cache-control", "")
            if "no-cache" not in cc or "immutable" in cc:
                gagal(f"[{nama}] {path}: Cache-Control={cc!r}; harus no-cache, bukan immutable")
            if jenis not in h.get("content-type", ""):
                gagal(f"[{nama}] {path}: Content-Type={h.get('content-type')!r}, harus memuat {jenis!r}")
            for wajib in ("content-security-policy", "strict-transport-security", "x-content-type-options"):
                if wajib not in h:
                    gagal(f"[{nama}] {path}: header {wajib} hilang (add_header per-location tidak diwarisi)")
    # Kontrol: berkas ber-hash tetap immutable (aturan berkas statis tidak ikut rusak).
    st, h = tanya(port, f"{jalur[0]}app-{HASH}.js")
    if st != 200 or "immutable" not in h.get("cache-control", ""):
        gagal(f"[{nama}] berkas ber-hash seharusnya immutable: {st} {h.get('cache-control')!r}")


def tanya_baca(port, path, header):
    """Seperti `tanya`, tetapi juga mengembalikan panjang isi yang diterima apa adanya (tanpa dekode)."""
    req = urllib.request.Request(f"http://127.0.0.1:{port}{path}", headers=header)
    try:
        with urllib.request.urlopen(req, timeout=10) as r:
            return r.status, {k.lower(): v for k, v in r.headers.items()}, len(r.read())
    except urllib.error.HTTPError as e:
        return e.code, {k.lower(): v for k, v in e.headers.items()}, 0


def periksa_wasm(nama, port, awalan):
    wasm = f"{awalan}app-{HASH}_bg.wasm"
    kasus = [
        # (Accept-Encoding, Content-Encoding yang diharapkan, panjang isi yang diharapkan)
        ("br", "br", 80),
        ("gzip, deflate, br", "br", 80),
        ("GZIP, BR", "br", 80),
        ("br;q=0, gzip", "gzip", 122),
        ("gzip;q=1.0, br;q=0", "gzip", 122),
        ("gzip", "gzip", 122),
        ("identity", None, 4104),
    ]
    for ae, ce, panjang in kasus:
        st, h, n = tanya_baca(port, wasm, {"Accept-Encoding": ae})
        if st != 200:
            gagal(f"[{nama}] WASM dengan Accept-Encoding={ae!r} -> {st}")
            continue
        if h.get("content-encoding") != ce:
            gagal(f"[{nama}] Accept-Encoding={ae!r}: Content-Encoding={h.get('content-encoding')!r}, seharusnya {ce!r}")
        if n != panjang:
            gagal(f"[{nama}] Accept-Encoding={ae!r}: {n} byte diterima, seharusnya {panjang} (berkas pendamping yang salah)")
        if "application/wasm" not in h.get("content-type", ""):
            gagal(f"[{nama}] Accept-Encoding={ae!r}: Content-Type={h.get('content-type')!r}")
        if "immutable" not in h.get("cache-control", ""):
            gagal(f"[{nama}] Accept-Encoding={ae!r}: Cache-Control={h.get('cache-control')!r}")
        if ce == "br":
            if "accept-encoding" not in h.get("vary", "").lower():
                gagal(f"[{nama}] jawaban Brotli tanpa Vary: Accept-Encoding")
            for wajib in ("content-security-policy", "strict-transport-security", "x-content-type-options"):
                if wajib not in h:
                    gagal(f"[{nama}] jawaban Brotli tanpa header {wajib}")
    # Tanpa berkas .br: tak pernah mengiklankan br, berkas asli tetap tersaji.
    st, h, n = tanya_baca(port, f"{awalan}polos_bg.wasm", {"Accept-Encoding": "br"})
    if st != 200 or h.get("content-encoding") == "br":
        gagal(f"[{nama}] WASM tanpa .br: {st}, Content-Encoding={h.get('content-encoding')!r} (tak boleh br)")
    # `.wasm.br` hanya untuk dialihkan nginx.
    st, _, _ = tanya_baca(port, f"{wasm}.br", {"Accept-Encoding": "br"})
    if st != 404:
        gagal(f"[{nama}] .wasm.br bisa diminta langsung ({st})")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--values", default=str(RAIZ / "infra/helm/simpel/values-production.yaml"))
    a = ap.parse_args()
    conf = render(a.values)
    if set(conf) != {"portal", "perlengkapan"}:
        sys.exit(f"ConfigMap nginx tak lengkap di hasil render: {sorted(conf)}")
    jalankan("portal", conf["portal"], "", lambda n, p: (periksa_pwa(n, p, ["/"]), periksa_wasm(n, p, "/")))
    jalankan("perlengkapan", conf["perlengkapan"], "perlengkapan/simpel", lambda n, p: (periksa_pwa(n, p, ["/perlengkapan/simpel/"]), periksa_wasm(n, p, "/perlengkapan/simpel/")))
    if galat:
        print("check-helm-nginx: GAGAL")
        for g in galat:
            print("  -", g)
        return 1
    print("check-helm-nginx: nginx dengan konfigurasi Helm menyajikan PWA dengan benar di kedua aplikasi")
    return 0


if __name__ == "__main__":
    sys.exit(main())
