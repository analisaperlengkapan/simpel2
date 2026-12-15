# ARC — Ephemeral Autoscaling Runners (Actions Runner Controller)

Migrasi runner CI dari **self-hosted statis** (host `simple02`, yang ikut leak
buildx di `/var`) ke **runner ephemeral autoscaling** di microk8s. Tiap job CI
mendapat **pod baru**; workspace, dockerd (dind), dan buildx hidup di dalam pod
dan **dibuang saat job selesai** → akar masalah leak hilang secara struktural.

## Isi folder

| File | Fungsi |
|------|--------|
| `values-controller.yaml` | Values untuk chart `gha-runner-scale-set-controller`. |
| `values-runner-set.yaml`  | Values untuk satu `gha-runner-scale-set` (runner repo simpel2). |
| `install.sh` | Pemasangan idempotent (`helm upgrade --install`) controller + runner set. |

Chart-nya **upstream OCI** (`ghcr.io/actions/actions-runner-controller-charts/*`),
tidak divendor — kita hanya menyimpan values + skrip agar reproducible & ter-version.

### Isi image runner (`runner-image/Dockerfile`)

Di atas `ghcr.io/actions/actions-runner`: toolchain build workspace (build-essential,
pkg-config, protoc, libssl-dev, cmake, clang, perl), utilitas dasar (curl/wget/git/
unzip/xz/jq/file), **Docker Compose v2** sebagai CLI plugin sistem, dan **toolchain
Rust yang dipatok** (`/opt/rust-toolchain`, lihat di bawah).

Compose dipanggang di sini (#48) karena sebelumnya **tujuh** job di `ci.yml`
masing-masing mengunduh biner yang sama sebelum memakainya: tujuh unduhan per run,
tujuh peluang gagal jaringan, dan tujuh tempat yang harus diingat saat versinya naik.
Image ini hanya dibangun ulang saat berubah — itulah tempat yang tepat untuk
kebutuhan yang tetap.

#### Toolchain Rust di image (`/opt/rust-toolchain`)

Runner efemeral tak membawa Rust, jadi dulu **setiap** job Rust mengunduh rustup +
toolchain + komponen + target (pada run CI 49557147097: 47 dari 293 menit-job, plus 109
menit pemulihan cache Swatinem yang TIDAK dicakup perubahan ini). Sekarang image membawa
toolchain yang dipatok (versi/komponen/target = `ARG RUST_*` di Dockerfile), milik root dan
tak ada di `PATH`. Aksi `.github/actions/setup-rust` (`use-baked-toolchain.sh`) menyalinnya ke
`RUSTUP_HOME`/`CARGO_HOME` **pribadi** milik job — isolasi per-job lama tetap utuh, tak ada job
yang menulis ke pohon bersama — lalu memeriksa versi, komponen, dan target yang diminta.

- **Selalu ada jalan mundur.** Versi lain, komponen/target yang tak dipanggang, image lama,
  salinan gagal, atau `rustc` tak jalan ⇒ aksi membersihkan home-nya dan memasang toolchain
  seperti dulu (`used=false`, tercatat sebagai `::notice::`). Image yang usang atau belum
  di-upgrade membuat CI lebih lambat, tak pernah merah — dan tak ada urutan merge/upgrade
  yang salah.
- **Rilis tak memakainya.** `release.yml` memanggil aksi dengan `baked-toolchain: 'false'`:
  biner yang dikirim ke produksi dibangun dengan toolchain yang dipasang job itu sendiri.
- **Penjaga:** `infra/scripts/check-rust-toolchain-pin.py` (job "Enforce Repo Invariants")
  memerahkan CI bila versi Dockerfile ≠ default aksi, bila `components:`/`targets:` literal
  di workflow tak ada di image, atau bila workflow rilis tak mematikan toolchain-di-image.
  Tanpa itu drift hanya terlihat sebagai CI yang pelan lagi.
- **Menaikkan versi Rust:** ubah `ARG RUST_TOOLCHAIN` DAN default `toolchain` aksi, naikkan tag
  image (kedua tempat di `values-runner-set.yaml`), lalu ikuti prosedur upgrade di bawah.

#### Paket ghcr harus TERTAUT ke repo (kalau tidak, CI tak bisa push)

`ghcr.io/analisaperlengkapan/simpel2-arc-runner` **publik** — disengaja, supaya
pod runner tak bergantung pada kredensial berumur (lihat komentar
`imagePullSecrets` di `values-runner-set.yaml`: PAT `ghcr-pull` pernah mati
diam-diam ~2 bulan). Tapi publik hanya mengatur siapa boleh **menarik**.

Untuk **mendorong**, GITHUB_TOKEN butuh paketnya **tertaut** ke repository ini.
Paket ini lahir dari push tangan saat pemulihan darurat, jadi ia tak tertaut ke
repo mana pun dan setiap push CI ditolak `denied: permission_denied:
write_package`.

```bash
gh api /user/packages/container/simpel2-arc-runner --jq .repository
# null  ⇒ belum tertaut, CI TIDAK bisa push
```

Perbaikannya **hanya lewat UI** (tak ada REST API): Package settings →
_Manage Actions access_ → **Add repository** `analisaperlengkapan/simpel2`,
role **Write**.

Label `org.opencontainers.image.source` **tidak cukup** — ia menautkan paket
hanya saat paket itu pertama kali dibuat. Diuji 2026-08-18: push dengan label
tersebut berhasil lewat PAT, `.repository` tetap `null`.

> **Urutan WAJIB saat menambah alat yang akan dipakai workflow: image dulu, baru
> workflow-nya.** PR di-uji oleh runner yang berjalan di image LAMA, jadi
> menghapus langkah install di `ci.yml` pada PR yang sama dengan yang menambahkan
> alatnya akan gagal dengan `command not found` — dan gagalnya terlihat seperti
> masalah workflow, bukan masalah urutan. Alur benar: (1) PR yang menambah alat +
> menaikkan tag image, merge, biarkan CI mendorong image; (2) `helm upgrade`
> runner set saat antrean kosong; (3) PR terpisah yang mencabut langkah install.

## Prasyarat

1. `kubectl` & `helm` menjangkau cluster: `kubectl get nodes` harus sukses.
2. **PAT GitHub** (akun pemilik repo / student personal — Anda admin repo):
   - Classic PAT: scope `repo`, atau
   - Fine-grained PAT (repo `analisaperlengkapan/simpel2`): **Administration: RW**,
     **Actions: RW**, **Metadata: R**.
   - PAT **tidak** disimpan di repo — hanya jadi Secret `arc-github-token` di cluster.
   - Boleh PAT yang sama dengan `AUTOFIX_PAT`? Sebaiknya PAT terpisah (scope ARC
     berbeda). `AUTOFIX_PAT` cukup Contents/PR/Workflows; ARC butuh Administration.

## Pasang

```bash
GITHUB_PAT=<pat-untuk-arc> ./infra/helm/arc/install.sh
```

Verifikasi:

```bash
kubectl get pods -n arc-systems                       # controller Running
kubectl get autoscalingrunnerset -n arc-runners       # set 'arc-simpel' terdaftar
# GitHub → Settings → Actions → Runners → ada runner scale set 'arc-simpel'
```

Uji: jalankan workflow dengan `runs-on: arc-simpel` → pod `*-runner-*` muncul di
`arc-runners` saat job jalan, lalu hilang setelah selesai.

## Cutover `runs-on` (setelah ARC tervalidasi)

Nama scale set = label `runs-on`. Sengaja **bukan** `self-hosted` (nama reserved &
ambigu dengan runner lama). Setelah ARC terbukti hijau di PR uji:

1. Bulk-ganti `runs-on: self-hosted` → `runs-on: arc-simpel` di `.github/workflows/*`.
2. Merge → pastikan CI berjalan di pod ARC.
3. **Dekomisi runner lama** di `simple02`:

   ```bash
   sudo systemctl stop  actions.runner.* 2>/dev/null || true
   sudo systemctl disable actions.runner.* 2>/dev/null || true
   # lalu hapus registrasi runner di GitHub → Settings → Actions → Runners
   ```

4. Setelah runner lama mati, reaper buildx host-level di `ci.yml`/`maintenance.yml`/
   `release.yml` boleh disederhanakan (sudah tak relevan).

## Keamanan dind privileged (PENTING)

Mode `containerMode: dind` menjalankan sidecar dockerd **privileged** = praktis root
di kernel **node**. Risiko: bila build pod dikompromikan (PR jahat, dependency
beracun), bisa **escape ke node** dan menyentuh workload lain (termasuk produksi).

Mitigasi diterapkan / disarankan:
- **Batasi PR fork**: `autofix.yml` & build sudah `if head.repo == repository`.
- **Isolasi node** (disarankan): taint node build agar runner terpisah dari prod.

  ```bash
  kubectl taint nodes simple02 dedicated=ci:NoSchedule
  ```

  `values-runner-set.yaml` sudah punya `nodeSelector` + `toleration` cocok. Pastikan
  workload prod **tidak** men-toleransi taint ini (default tidak). Bila cluster
  2-node tak bisa benar-benar memisahkan, terima risiko terukur + batasi fork.
- **Alternatif lebih aman** (effort lebih besar): rootless dind, `buildkitd` pod,
  atau `containerMode: kubernetes` (tanpa docker daemon — perlu ganti `buildx`→
  `buildkit`/`kaniko` di workflow). Evaluasi bila kebijakan keamanan menuntut.

PSA: namespace `arc-runners` dilabeli `pod-security.kubernetes.io/enforce=privileged`
oleh `install.sh` agar dind diizinkan (cluster ini tak memaksa PSA `restricted`).

## Cache build (opsional, disarankan)

Runner ephemeral kehilangan `~/.cargo` & `target/` tiap job → build Rust lambat.
Lihat catatan di akhir `values-runner-set.yaml`: buildx **registry cache**
(`--cache-to/from type=registry`) paling robust untuk image; `sccache` untuk objek
Rust; PVC **RWX** (longhorn) bila ingin cache cargo bersama. Aktifkan setelah ARC
stabil.

## CI tidak mengambil job (job menggantung `queued`)

Kegagalan paling berbahaya di sini **tidak terlihat merah**. Tanpa runner, job
tidak gagal — ia menggantung `queued`, lalu GitHub membatalkannya di jam ke-24
sehingga run terbaca `cancelled`, tak terbedakan dari pembatalan manusia.
`required_status_checks` tak bisa menangkapnya: check-nya tak pernah MULAI.
Penjaganya karena itu ada di luar sistem yang sakit —
`.github/workflows/ci-heartbeat.yml`, satu-satunya workflow yang berjalan di
runner GitHub-hosted.

Diagnosis berurutan, dari yang paling sering:

**1. Versi runner di-deprecate → seluruh scale set terkunci mati.**
Ini yang mematikan CI 4 hari pada 2026-08-10. Runner yang lewat batas keluar
dengan **exit code 7**; ARC merantainya jadi
`EphemeralRunner → EphemeralRunnerSet → AutoscalingRunnerSet` berfase `Outdated`,
dan fase terakhir itu **terkunci permanen**: controller membacanya di awal
`Reconcile`, merobohkan listener + ERS + runner scale set, lalu `return` sebelum
baris yang mengembalikannya ke `Running`.

```bash
kubectl get autoscalingrunnerset arc-simpel -n arc-runners -o jsonpath='{.status.phase}'
# "Outdated" ⇒ terkunci
```

Satu-satunya jalan keluar adalah **perubahan spec ARS** (hash berubah ⇒ controller
mereset fase ke `Pending`). Jadi bump versi runner sekaligus obat kaskadenya:

```bash
# 1) infra/helm/arc/runner-image/Dockerfile: FROM ...actions-runner:<versi-baru>
# 2) infra/helm/arc/values-runner-set.yaml: naikkan tag image (KEDUA tempat)
# 3) buka PR → workflow "ARC Runner Image" membangunnya; setelah merge ke main,
#    workflow yang sama mendorong tag baru ke ghcr. Tak ada build tangan.
# 4) baru kemudian, dari host yang bisa menjangkau cluster:
helm upgrade arc-simpel -n arc-runners <chart> -f infra/helm/arc/values-runner-set.yaml
```

> ⚠️ **Langkah (3) buntu bila CI sedang mati** (terjadi 2026-11-05, 2.336.0).
> Ruleset `main` mewajibkan `CI Summary` + `Security Summary`, keduanya `runs-on:
> arc-simpel`, dan tak punya bypass actor. Selama runner mati, **tak ada PR yang bisa
> merge — termasuk PR yang memperbaikinya**, jadi "merge dulu, CI mendorong image"
> tak mungkin. Jalur keluar, berurutan dari yang dianjurkan:
>
> 1. Tautkan paket `simpel2-arc-runner` ke repo (UI saja: Package settings → Manage
>    Actions access → Add repository, role **Write**; `gh api
>    /user/packages/container/simpel2-arc-runner --jq .repository` harus tak `null`).
>    Tanpa tautan itu push dari `GITHUB_TOKEN` ditolak (`permission_denied:
>    write_package`) — celah ini belum tertutup sejak 2026-08-18. Lalu jalankan
>    `gh workflow run arc-runner-image.yml --ref <branch-perbaikan>`: langkah push
>    berlaku untuk setiap event selain `pull_request`, jadi `workflow_dispatch` dari
>    branch pun mendorong image (bangun di GitHub-hosted, jejak commit utuh).
> 2. Build dan push dengan tangan (token `gh` butuh scope `write:packages`):
>    `DOCKER_CONFIG=<dir kosong> docker login ghcr.io` lalu build + push tag baru
>    dengan label OCI `source`/`revision`. Pakai direktori `DOCKER_CONFIG` sementara
>    agar entri ghcr di `~/.docker/config.json` tak tertimpa.
> 3. Pelonggaran ruleset sementara — keputusan pemilik repo, bukan agen.
>
> Setelah image ada: `helm upgrade` (langkah 4) **tidak menunggu merge** — ubah spec
> ARS dari checkout branch perbaikan, CI hidup lagi, baru PR-nya merge seperti biasa.

Langkah (3) berjalan di runner GitHub-hosted, **bukan** `arc-simpel` — kalau
tidak, image yang dibutuhkan untuk memperbaiki runner yang mati hanya bisa
dibangun oleh runner yang mati itu. Workflow-nya juga menolak PR yang mengubah
`runner-image/` tanpa menaikkan tag, jadi tag lama tak bisa tertimpa diam-diam.

⚠️ Jalankan `helm upgrade` **saat tak ada job CI berjalan**: upgrade mengganti
runner scale set, dan runner ephemeral yang sedang mengerjakan job ikut dibuang.

**2. Listener menunjuk EphemeralRunnerSet yang sudah tiada.**
Pod listener crashloop ~5 detik sekali dengan `exit 1`; lognya berakhir di
`could not patch ephemeral runner set ... "arc-simpel-xxxxx" not found`.
Controller tak pernah memperbarui `spec.ephemeralRunnerSetName`, jadi ini tak
pulih sendiri. Bandingkan lalu hapus CR listener-nya (controller membuat ulang
menunjuk ERS yang benar):

```bash
kubectl get autoscalinglistener -n arc-systems -o jsonpath='{.items[0].spec.ephemeralRunnerSetName}'
kubectl get ephemeralrunnerset -n arc-runners -o jsonpath='{.items[0].metadata.name}'
# beda ⇒
kubectl delete autoscalinglistener -n arc-systems <nama>
```

**3. Runner macet ASSIGNED / JIT secret yatim.** Lihat `reaper.yaml`.

Catatan urutan: perbaiki (1) lebih dulu. Selama fase masih `Outdated`, melepas
listener di (2) hanya membeli ~45 detik — runner naik, exit 7 lagi, terkunci lagi.
