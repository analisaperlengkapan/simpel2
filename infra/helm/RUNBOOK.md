# SIMPEL Helm RUNBOOK

> Operational runbook untuk deployment, rollback, dan troubleshooting Helm chart `simpel` di staging & production.

## 📑 Daftar Isi

1. [Release Flow (rc → promote)](#0-release-flow-rc--promote)
2. [Fresh Deploy ke Production](#1-fresh-deploy-ke-production)
3. [Deploy / Upgrade ke Staging](#2-deploy--upgrade-ke-staging)
4. [Rollback](#3-rollback)
5. [Manual Trigger Sync Integrasi (staging)](#4-manual-trigger-sync-integrasi-staging)
6. [Rotasi Secret](#5-rotasi-secret)
7. [TLS Cert Renewal (DigiCert)](#6-tls-cert-renewal-digicert)
8. [Bootstrap Secreton (one-shot)](#7-bootstrap-secreton-one-shot)
9. [Backup & Restore (Velero + MinIO)](#8-backup--restore-velero--minio)
10. [Troubleshooting](#9-troubleshooting)

---

## 0. Release Flow (rc → promote)

> Pattern: **"build once, promote artifact"**. Image yang lulus QA staging =
> image identik di-deploy production. Cegah cache miss / non-determinism.
>
> **Sekarang otomatis dan approval-first.** Klik `Prepare Release` (Actions) untuk membuka PR bump
> (`values-staging.yaml` = rc, `values-production.yaml` = final, `values-release-pins.yaml` dihitung dari
> riwayat deployment production + registri) dengan auto-merge. Merge PR membuat tag `vX.Y.Z-rcN`; tag itu
> membangun image lalu men-deploy staging dengan verifikasi dan rollback otomatis. Kalau staging hijau,
> `release.yml` men-dispatch `promote.yml` pada **ref tag rc**; job production menunggu approval Environment
> `production`, lalu **membuat tag final `vX.Y.Z`**, me-retag image dengan digest yang sama, dan men-deploy
> production. **Tag final tidak pernah dibuat manual** — `promote.yml` tidak punya trigger `push: tags`.
> Semuanya dijalankan `infra/scripts/deploy/pipeline.py` (lihat `infra/AGENTS.md` → "Alur deploy WAJIB").
> Prasyarat sekali: `infra/scripts/buat-kredensial-deploy.sh` (kredensial + GitHub Environments) dan install
> production pertama secara manual (§1). Bagian 0.1-0.5 di bawah adalah ringkasan alur otomatis; jangan
> membuat tag final dengan tangan.
>
> **Prasyarat Environment `production`:** izinkan deployment dari tag `v*-rc*`. Job approval-first
> berjalan pada ref tag rc (tag final belum ada), jadi policy yang hanya mengizinkan `vX.Y.Z` akan
> memblokirnya. Alternatif: environment `production-promote` dengan reviewer dan secret yang sama.
> Secret `RELEASE_APP_ID` + `RELEASE_APP_PRIVATE_KEY` (GitHub App dengan Contents dan Pull requests
> read/write) juga wajib ada agar PR bump dan tag rc memicu workflow.
>
> **PR bump tertinggal.** `auto-update-release-bump.yml` memperbarui branch PR bump dari `main` setiap kali
> `main` bergerak (dan setelah `Prepare Release` selesai), lalu menghitung ulang dan memverifikasi
> `values-release-pins.yaml` terhadap baseline yang tercatat di berkas itu. CI `enforce-versioning`
> menjalankan `release-plan.py check` untuk setiap PR `release/*`, jadi pin basi tidak bisa lolos ke tag.
> Kalau update gagal karena konflik, jangan merge paksa: jalankan `Prepare Release` lagi untuk rc berikutnya.
>
> **Batas rollback otomatis.** `helm rollback` hanya aman karena migrasi bersifat aditif (expand/contract).
> Rilis dengan migrasi destruktif butuh restore dump manual: dump pra-upgrade ada di volume postgres
> (`/var/lib/postgresql/data/pre-upgrade/<env>-<tag>-<waktu>.dump`, 3 terbaru), namanya dicetak pipeline
> dan dicatat di ringkasan job. Restore: `pg_restore` dari berkas itu ke `dbsimpelv2`.
>
> **Kredensial kedaluwarsa.** Token deploy ber-umur (default 1 tahun); skrip pemasangnya mencetak
> tanggalnya. Token basi menggagalkan job di langkah "Cluster access" dengan pesan yang menunjuk skrip itu,
> sebelum ada yang berubah. Ulangi skripnya sebelum tanggal itu.

### 0.1 Prepare release candidate (satu klik)

Actions → **Prepare Release** → Run workflow:

- `version`: base version (mis. `0.1.8`), atau
- `bump`: `patch` / `minor` / `major` dari tag final terakhir,
- `rc`: opsional; default rc berikutnya untuk base itu.

Workflow membuka PR bump dengan GitHub App token dan mengaktifkan auto-merge. PR tetap menunggu required
checks dan CODEOWNERS. **Merge PR = keputusan memotong rc.**

### 0.2 Build + staging (otomatis)

Merge PR bump → `tag-on-merge.yml` membuat `vX.Y.Z-rcN` → `release.yml` membangun image yang berubah, lalu
`deploy-staging` menjalankan `pipeline.py`: `pg_dump`, `helm upgrade`, rollout/smoke, e2e, scan log, dan
`helm rollback` otomatis bila gagal. Pantau run **Release**; ringkasan job mencetak nama dump dan hasil
verifikasi.

### 0.3 Promote (otomatis setelah staging hijau)

`release.yml` men-dispatch `promote.yml` pada ref tag rc. `promote.yml` memeriksa bahwa rc itu adalah
deployment staging **terbaru** dan **sukses**. Job `production` masuk ke Environment `production` dan
menunggu approval pemilik. **Tag final belum ada sampai approval diberikan.** Kalau dispatch otomatis
gagal, dispatch manual pada ref rc yang sama — tetap butuh approval:
`gh workflow run promote.yml --ref vX.Y.Z-rcN`.

### 0.4 Production (setelah approval)

Setelah disetujui, job `production`:

1. memeriksa ulang riwayat staging (approval bisa lama),
2. me-retag image rc → final (digest identik, tanpa rebuild) dan menandatanganinya,
3. membuat tag final `vX.Y.Z` di commit rc,
4. `helm upgrade` production + verifikasi + rollback otomatis,
5. menerbitkan GitHub Release.

Tidak ada langkah `git tag vX.Y.Z` manual. Bila production gagal, rollback otomatis dan rilis diperbaiki
dengan versi baru (fix-forward).

### 0.5 Kalau staging gagal

Perbaiki, lalu klik **Prepare Release** lagi untuk `rc(N+1)` dengan base version yang sama. RC yang gagal
tidak pernah dipromosikan; tag final tidak pernah dibuat.

Lihat [Lihat lebih jauh §1 untuk first-time production deploy.](#1-fresh-deploy-ke-production)

---

## 1. Fresh Deploy ke Production

> **Install PERTAMA ke namespace yang sudah berpenghuni.** `simpelv2-production`
> dibuat dengan `kubectl apply` sebelum chart ini ada; ia berisi sisa workload mati,
> PVC `Lost`, dan satu VirtualService lama. `helm install` biasa gagal ("invalid
> ownership metadata"). Urutan di bawah sudah memperhitungkannya. Semua langkah
> sebelum 1.7 TIDAK mengubah apa pun yang melayani pengguna.
>
> Prasyarat gerbang rilis (harus hijau SEBELUM mulai): rc terpilih lulus e2e di
> staging **dan** di rehearsal produksi (§1.9), dan sudah di-`promote` ke tag final.

### 1.0 Daftar bahan (milik operator, TIDAK ada di repo)

| Bahan | Dipakai untuk | Cara membuat |
|---|---|---|
| Sertifikat + kunci DigiCert `simpel.kejaksaan.go.id` | TLS gateway produksi | §1.3 |
| PAT GitHub `read:packages` | `ghcr-pull` | §1.2 |
| `values-secrets.yaml` (di LUAR repo, mode 600) | Secret aplikasi | §1.4 |
| Token MySIMKARI / SIMAN / MonSAKTI **asli** | sinkron data induk (§1.7b); tanpa MySIMKARI tak ada NIP yang ditemukan | pemilik tiap API |
| NIP + sandi awal administrator pertama | `secrets.authencBootstrapAdmin` | §1.4 |

### 1.1 Prasyarat klaster (sekali per klaster)

```bash
./infra/helm/deploy.sh production storage-install     # StorageClass longhorn-retain
kubectl get sc longhorn-retain \
  -o custom-columns='NAME:.metadata.name,RECLAIM:.reclaimPolicy,REPL:.parameters.numberOfReplicas'
# harapan: longhorn-retain   Retain   2
```

`volumeClaimTemplates` StatefulSet immutable — kelas yang salah berarti membongkar
volume. Replika Longhorn global (klaster 2-node) sudah dirapikan sejak 2026-08-18;
bila ragu, periksa `kubectl -n longhorn-system get volumes.longhorn.io` (semua `healthy`, REPL=2).

### 1.2 Kosongkan sisa pra-Helm, lalu siapkan `ghcr-pull`

```bash
# 1) DRY-RUN dulu: cetak daftar yang akan dihapus (diturunkan dari cluster, bukan hafalan).
./infra/helm/cutover-production.sh
# 2) Baca daftarnya. Skrip menolak jalan bila sudah ada rilis Helm `simpel`, atau bila ada
#    PVC Bound (itu data). Lalu:
SIMPEL_CONFIRM_CUTOVER=yes ./infra/helm/cutover-production.sh --apply
```

Ini satu-satunya tempat `kubectl delete` menyentuh produksi, karena objeknya bukan milik
rilis Helm mana pun. Namespace-nya sendiri dan Secret `ghcr-pull` tidak disentuh.

```bash
kubectl -n simpelv2-production create secret docker-registry ghcr-pull \
  --docker-server=ghcr.io --docker-username=<github-user> \
  --docker-password=<PAT-read:packages> --docker-email=<email>
```

### 1.3 Sertifikat TLS (gateway produksi memakai Secret-nya SENDIRI)

Gateway produksi (`simpelv2-prod-gateway`) terpisah dari gateway staging dan memakai Secret
`simpelv2-prod-tls`. Kunci privat tidak boleh lewat Helm/values:

```bash
openssl x509 -in fullchain.pem -noout -subject -issuer -dates   # CN/SAN = simpel.kejaksaan.go.id, sisa > 30 hari
kubectl -n istio-system create secret tls simpelv2-prod-tls --cert=fullchain.pem --key=private-key.pem
```

Tanpa Secret ini listener HTTPS produksi tidak naik. (`simpelv2-tls-secret` milik staging
sengaja tidak dipakai: ia self-signed.)

### 1.4 Rahasia aplikasi

```bash
cp infra/helm/simpel/values-secrets.example.yaml ~/values-secrets-production.yaml && chmod 600 ~/values-secrets-production.yaml
$EDITOR ~/values-secrets-production.yaml     # isi SEMUA REPLACE_ME; password postgres: openssl rand -hex 24
```

`secrets.authencBootstrapAdmin` = administrator pertama. Job `authenc-bootstrap`
mematikan akun seed migrasi (superuser `admin` dan NIP `199203142014031001` yang sandinya
NIP itu sendiri — terlihat di repo publik) lalu membuat akun ini dengan peran `admin` dan
**wajib ganti sandi di login pertama**. Berikan sandi awalnya lewat saluran terpisah.
Hanya untuk pemasangan dari nol: produksi yang sudah berjalan mematikan Job ini (`authenc.bootstrapAdmin.enabled:
false` di `values-production.yaml`), karena pada setiap upgrade ia menimpa sandi akun bila NIP seed dipakai sebagai
administrator pertama.

Aturan sandi awal (ditegakkan job, `bootstrap_admin.rs::validate_initial_password`): minimal 12
karakter, TIDAK boleh sama dengan atau memuat NIP-nya, bukan satu karakter berulang. Pelanggarannya
membuat hook `post-install` gagal, jadi `helm install` produksi gagal. NIP `199203142014031001` (akun
seed) BOLEH dipilih sebagai administrator pertama — akunnya direklamasi dengan sandi baru — tetapi
sandinya tidak boleh `199203142014031001` (itu kredensial publik yang justru dipensiunkan job ini).
Acak saja: `head -c 24 /dev/urandom | base64 | tr -d '/+=\n' | cut -c1-24`.

**Kunci JWT authenc** (`secrets.authencJwtSecret`, opsional): kunci yang menandatangani SEMUA sesi pengguna.
Dibiarkan kosong, chart menerbitkannya sendiri pada instalasi pertama (Secret `authenc-jwt`, 256-bit,
`helm.sh/resource-policy: keep`) dan memakainya ulang di setiap `helm upgrade`. Isi sendiri (64 hex,
`openssl rand -hex 32`) bila kuncinya harus dipegang operator. Semua replika authenc WAJIB berbagi satu
kunci — tanpa itu token satu replika ditolak yang lain dan authenc menolak start di staging/produksi.
Rotasi: lihat §5.y.

### 1.5 Pre-render & validasi

```bash
helm lint infra/helm/simpel -f infra/helm/simpel/values-production.yaml -f infra/helm/simpel/values-release-pins.yaml -f ~/values-secrets-production.yaml
./infra/helm/deploy.sh production template > /tmp/prod-rendered.yaml
python3 infra/scripts/check-route-parity.py && python3 infra/scripts/check-chart-release-images.py
```

### 1.6 Image final harus ada

```bash
# Bootstrap PERTAMA saja: dispatch pada ref tag rc dengan bootstrap=true.
gh workflow run promote.yml --ref v0.1.0-rcN -f bootstrap=true
# Setujui Environment production. Workflow membuat tag final v0.1.0, retag + sign,
# dan TIDAK men-deploy (instalasi pertama tetap manual di §1.7).
# lalu per image: digest :v0.1.0-rcN == :v0.1.0
```

Tag final dibuat dengan `GITHUB_TOKEN`, jadi TIDAK memicu `release.yml` (tak ada build ulang).
Verifikasi digest identik sebelum lanjut. Untuk rilis berikutnya, jangan pakai `bootstrap=true`:
alur normal selalu men-deploy setelah approval. Setelah instalasi manual §1.7 dan verifikasi, jalankan
`promote.yml` lagi pada rc yang sama **tanpa** `bootstrap` untuk upgrade/verifikasi dan menerbitkan
GitHub Release pertama.

### 1.7 Helm install (tanpa `--wait`, tanpa `--atomic`)

```bash
helm upgrade --install simpel infra/helm/simpel \
  -f infra/helm/simpel/values-production.yaml -f infra/helm/simpel/values-release-pins.yaml -f ~/values-secrets-production.yaml \
  --set secrets.bootstrap=true \
  --namespace simpelv2-production --timeout 20m
```

Tanpa `--set` untuk tag/namespace: keduanya dicatat di `values-production.yaml`. `--atomic`
pada install pertama berarti uninstall otomatis bila gagal — dan uninstall chart ini adalah
operasi berbahaya. Hook berurutan: `db-create` → `integrasi-migrate` → `authenc-migrate` →
`authenc-bootstrap`. perlengkapan migrasi sendiri saat boot dan boleh crashloop singkat.

```bash
kubectl -n simpelv2-production get pods,jobs
kubectl -n simpelv2-production logs job/simpel-authenc-bootstrap   # "seeded accounts disabled ... done"
```

### 1.7b Sinkron pertama data induk (setelah 1.7, sebelum pengguna diarahkan)

Form v2 tidak meminta data pegawai atau aset diketik: pegawai dicari dari NIP di
`integrasi.mysimkari_pegawai`/`mysimkari_satker`, aset dari `integrasi.siman_aset`. Pada instalasi baru
ketiga tabel itu KOSONG, jadi tak satu NIP pun ditemukan sampai sinkron pertama selesai. Menunggu jadwal
(`mysimkari` tiap 6 jam, `siman` Minggu 04.00 WIB) bisa berarti berhari-hari. Jalankan sekali dengan
tangan, MySIMKARI dulu (tanpa satker dan pegawai, aset pun tak bisa dikaitkan ke siapa pun). Syaratnya
token asli sudah ada di `secrets.integration` (§1.4). `monsakti` tetap di-suspend karena API-nya tidak
aktif.

```bash
NS=simpelv2-production
J=first-mysimkari-$(date +%s)
kubectl -n $NS create job --from=cronjob/layanan-integrasi-mysimkari $J
# `wait --for=condition=complete` menunggu sampai habis waktu bila Job GAGAL; tunggu salah satunya:
until kubectl -n $NS get job $J -o jsonpath='{.status.conditions[?(@.status=="True")].type}' \
      | grep -qwE 'Complete|Failed'; do sleep 15; done
kubectl -n $NS get job $J -o jsonpath='{.status.conditions[?(@.status=="True")].type}{"\n"}'
kubectl -n $NS logs -l job-name=$J --prefix --tail=40    # pod tetap ada setelah Failed (§1.9 butir 5)
```

Ulangi dengan `layanan-integrasi-siman` (register ratusan ribu baris, jauh lebih lama). Hasil yang
dihitung adalah BARIS DI TABEL yang dibaca perlengkapan, bukan exit code (perintahnya sama dengan
[§4](#4-manual-trigger-sync-integrasi-staging)):

```bash
kubectl -n $NS exec -i postgres-0 -c postgres -- sh -c 'psql -U "$POSTGRES_USER" -d dbsimpelv2' <<'SQL'
SELECT 'mysimkari_satker' AS tabel, count(*) AS baris, max(updated_at) AS terakhir FROM integrasi.mysimkari_satker
UNION ALL
SELECT 'mysimkari_pegawai ' || coalesce(status_pegawai, '(null)'), count(*), max(updated_at)
  FROM integrasi.mysimkari_pegawai GROUP BY status_pegawai
UNION ALL
SELECT 'siman_aset ' || coalesce(jenis_aset, '(null)'), count(*), max(synced_at)
  FROM integrasi.siman_aset GROUP BY jenis_aset
ORDER BY 1;
SQL
```

Sebagai pembanding, staging (data mock) berisi `mysimkari_satker` 545 dan `mysimkari_pegawai aktif`
21.328. Lalu ketik satu NIP nyata di form pemakaian BMN: identitas pegawai harus terisi sendiri.

`Failed` aman diulang. Run MySIMKARI yang tidak lengkap (daftar satker gagal atau kosong, roster satu
satker gagal, satu baris gagal disimpan) berhenti SEBELUM menonaktifkan pegawai mana pun. Run SIMAN yang
terputus membuang baris barunya sendiri, dan salinan lama kategori itu tetap utuh. Jangan "membereskan"
hasilnya dengan SQL: baca alasannya di log, perbaiki penyebabnya (token, egress, API), lalu jalankan lagi.

### 1.8 Verifikasi

```bash
curl -sI https://simpel.kejaksaan.go.id/ | head -3                    # 200/30x, sertifikat DigiCert
curl -s -o /dev/null -w '%{http_code}\n' http://simpel.kejaksaan.go.id/   # 301 -> https
```

Login dengan administrator pertama, ganti sandi, lalu **cabut sandi awalnya dari values-secrets**.
`secretonAuth.enabled` tetap `false` (blocker F6-A: Secreton belum menyimpan state; lihat §7).

### 1.8b Akun bawaan migrasi (WAJIB, sebelum pengguna diarahkan ke host)

Migrasi authenc `002_seed.sql` membuat dua akun di database produksi, dan keduanya diketahui
siapa pun yang membaca repo (repo ini publik):

| Akun | Keadaan awal | Tindakan |
|---|---|---|
| `199203142014031001` (administrator pertama) | **Sandi awalnya sama dengan NIP-nya sendiri.** Ditandai wajib ganti sandi: konsol admin menolak (`403`) sampai sandi diganti. Terverifikasi pada database baru. | Login pertama **sebelum host dijangkau pihak lain**: dari dalam klaster (`kubectl port-forward`) atau sebelum DNS/gateway diarahkan. Ganti sandi lewat *Ubah Kata Sandi*. Sandi baru dipegang pemilik akun saja: tidak ditulis di chat, git, atau berkas values. Siapa yang login lebih dulu menentukan sandinya, jadi inilah jendela risikonya. |
| `admin` (`admin@authenc.local`, satker `UNKNOWN`) | Aktif, bukan akun orang. Sandinya tidak diverifikasi. | Setelah login langkah di atas: Portal → Admin → Pengguna → **Nonaktifkan** `admin` (atau `PUT /api/v1/iam/users/{id}` `{"enabled":false}`). Lakukan setelah administrator pertama berhasil login dan konsol admin terbuka: menonaktifkan akun tidak dicegah bila ia satu-satunya administrator (hanya pencabutan *peran* admin dari administrator terakhir yang ditolak, dengan `409`). |

Akun fixture e2e (`2000000000000000NN`) tidak dibuat oleh migrasi dan hanya ada di staging; bila ikut terbawa
ke produksi lewat salinan database, nonaktifkan semuanya sebelum host dibuka.

Verifikasi: `GET /api/v1/iam/users` sebagai administrator pertama hanya menampilkan akun nyata yang
berstatus aktif, dan login `admin` ditolak dengan "Akun Anda telah dinonaktifkan".

Akun yang dibuat admin dari portal mendapat sandi sementara acak yang ditampilkan **sekali** dan wajib diganti saat
login pertama (sebelumnya semua akun baru memakai sandi tetap yang sama).

### 1.9 Rehearsal produksi di cluster staging (WAJIB sebelum 1.7)

Staging memakai profil lain (1 replika, mTLS PERMISSIVE, fixture, cron di-suspend). Yang hanya terbukti
bila profil PRODUKSI dijalankan sungguhan: HA + PDB + HPA + kuota + NetworkPolicy, Job bootstrap (akun seed
mati, administrator pertama bisa login), mTLS gRPC STRICT pada replika produksi, dan CronJob integrasi.
Bukti nilainya: rehearsal + pemindaian log 2026-11-09/10 menemukan 10 cacat (rc41 → rc45) yang e2e 218/218 di staging tidak
lihat. Gateway/TLS DigiCert tak bisa dilatih di sini (butuh sertifikat asli).

Pasang `values-production.yaml` ke namespace buangan lewat Helm, rilis `simpel-rehearsal` yang DISIMPAN di
namespace `default` (rilis tak boleh hidup di namespace yang ia hapus sendiri). Chart-nya dari
`git archive <tag> infra/helm` (rilis persis yang akan dipromosikan), bukan checkout kerja:

```bash
helm upgrade --install simpel-rehearsal <chart>/simpel \
  -f <chart>/simpel/values-production.yaml -f <chart>/simpel/values-release-pins.yaml -f <secrets-tiruan.json> \
  -n default --timeout 20m --set global.imageTag=<tag> --set secrets.bootstrap=true \
  --set namespace.create=true --set namespace.name=simpel-rehearsal --set namespace.retain=false \
  --set istio.gateway.name=simpelv2-rehearsal-gateway --set 'istio.gateway.hosts={rehearsal.simpel.invalid}' \
  --set istio.gateway.tls.enabled=false --set istio.gateway.httpsRedirect=false \
  --set istio.virtualService.name=simpelv2-rehearsal-routes \
  --set 'istio.virtualService.hosts={rehearsal.simpel.invalid}' \
  --set priorityClass.name=simpelv2-rehearsal-default --set global.storageClass=longhorn
```

- Gateway/VirtualService TETAP dirender, tetapi dengan nama dan host SENDIRI (`simpelv2-rehearsal-*`,
  `rehearsal.simpel.invalid`, tanpa TLS): keduanya hidup di `istio-system` dan dipakai bersama, jadi memakai
  nama produksi (`simpelv2-prod-routes` masih dimiliki relik produksi) akan menimpa milik orang lain.
  Menonaktifkannya (`enabled=false`) menghapus Gateway dari uji. Uji lewat `kubectl exec`/`port-forward`.
- `priorityClass.name=…rehearsal…`: PriorityClass bersifat cluster-scoped; nama produksi dibiarkan bebas
  untuk instalasi sungguhan.
- `global.storageClass=longhorn`: kelas `longhorn-retain` milik produksi MENAHAN volume, jadi uninstall
  meninggalkan PV yatim. Rehearsal harus bersih tanpa sisa.
- `namespace.retain=false`: satu-satunya pemakai opsi ini. Tanpa itu `helm uninstall` meninggalkan
  Namespace (anotasi `helm.sh/resource-policy: keep`). CI menolaknya di values-staging/production.
- `<secrets-tiruan.json>` = overlay rahasia staging (`helm get values simpel -n simpelv2-staging -o json | jq
  '{secrets: (.secrets + {authencBootstrapAdmin: {…}})}'`, mode 600 di `/run/user/<uid>`, di luar repo,
  `shred -u` sesudahnya) + `secrets.authencBootstrapAdmin` berisi NIP dan sandi ACAK sekali pakai (aturan di
  §1.4). Jangan pernah memakai token asli. SELALU saring `helm get values` (`jq 'del(.secrets)'`/`keys`):
  keluaran mentahnya memuat sandi.
- `ghcr-pull` harus ada di `simpel-rehearsal` sebelum image bisa ditarik, dan salin dari `simpelv2-staging`
  (namespace yang sungguh menarik image ini), BUKAN dari `arc-runners`: itu kredensial lain yang lebih tua dan
  ghcr.io menjawab 403 untuk paket-paket ini. Namespace baru lahir saat `helm` jalan, jadi salin begitu muncul
  (`kubectl create`, tanpa menampilkan isinya), lalu hapus pod yang terjebak `ImagePullBackOff`.
- Muat: ±4,5 CPU / 9 GiB request. `kubectl describe node` dulu — saat CI penuh, pod menunggu
  (PriorityClass `preemptionPolicy: Never` tidak menggusur runner).

**Langkah WAJIB — semuanya, bukan sebagian** (tiap butir pernah menangkap cacat nyata):

1. `helm install` BERSIH (bukan upgrade). Semua pod Ready; `kubectl -n simpel-rehearsal get
   hpa,pdb,resourcequota,networkpolicy`; hook `db-create` → `integrasi-migrate` → `authenc-migrate` →
   `authenc-bootstrap` berhasil.
2. Administrator pertama: log Job `authenc-bootstrap` (akun seed `admin` dan NIP `199203142014031001`
   nonaktif); login berhasil; sandi awal WAJIB diganti; sandi lama ditolak; login akun seed GAGAL.
3. Matriks token 3×3: token yang diterbitkan tiap replika authenc diterima tiap replika lain dan tiap
   konsumen (200); token dirusak → 401.
4. Hop gRPC pada namespace STRICT: permintaan nyata yang menyeberangi tiap hop (login → authenc;
   pencarian pegawai/aset → integrasi; authenc → integrasi) tanpa galat TLS di log.
5. CronJob integrasi dijalankan manual (`kubectl create job --from=cronjob/<nama>`), satu per satu.
   Terhadap URL `.invalid`: `mysimkari`, `monsakti`, `siman` HARUS berakhir `Failed` (exit non-nol) dan
   `snapshot-refresh` `Complete`. Job yang `Complete` padahal sinkronisasinya gagal = cacat (rc43/rc44).
   Setelah tiap Job `Failed`, `kubectl -n simpel-rehearsal logs -l job-name=<job> --prefix` HARUS masih
   menampilkan alasannya (dua pod: `backoffLimit: 1` = dua percobaan). "No resources found" = cacat
   (rc47): di produksi pukul 02.00 tak ada yang mengikuti log saat Job berjalan.
6. Pemindaian log SEMUA pod setelah beban: kelompokkan baris ERROR per pesan (angka dinormalkan, jangan
   dibuang hitungannya) dan jelaskan tiap kelompok. Periksa juga bahwa pod server `layanan-integrasi` TIDAK
   mencetak `scheduled data fetch` sepanjang ≥ 2 kelipatan 15 menit (daemon scheduler dalam-proses harus
   mati; CronJob satu-satunya penjadwal — cacat rc44).
7. Bersihkan, dan buktikan tak ada sisa: `helm uninstall simpel-rehearsal -n default`, lalu pastikan
   `kubectl get ns simpel-rehearsal`, `kubectl get priorityclass simpelv2-rehearsal-default`,
   `kubectl -n istio-system get gateway simpelv2-rehearsal-gateway`, `… virtualservice
   simpelv2-rehearsal-routes` sama-sama NotFound, dan tak ada PV yatim (`kubectl get pv | grep
   simpel-rehearsal`). Lalu `shred -u` berkas overlay dan sandi administrator rehearsal.

---

## 2. Deploy / Upgrade ke Staging

```bash
kubectl config use-context <staging-context>
./infra/helm/deploy.sh staging template > /tmp/staging-rendered.yaml
helm diff upgrade simpel infra/helm/simpel \
  -f infra/helm/simpel/values-staging.yaml -f infra/helm/simpel/values-release-pins.yaml \
  --namespace simpelv2-staging || true

helm upgrade --install simpel infra/helm/simpel \
  -f infra/helm/simpel/values-staging.yaml -f infra/helm/simpel/values-release-pins.yaml \
  --namespace simpelv2-staging --create-namespace \
  --atomic --timeout 15m \
  --history-max 10
```

CronJob staging by default `suspend: true`. Untuk testing, lihat [§4 Manual Trigger Sync](#4-manual-trigger-sync-integrasi-staging).

---

## 3. Rollback

```bash
# Lihat history
helm history simpel -n simpelv2-<env>

# Rollback ke revision sebelumnya
helm rollback simpel <REVISION> -n simpelv2-<env> --wait

# Last resort: uninstall + reinstall (state lost!)
helm uninstall simpel -n simpelv2-<env>
kubectl delete namespace simpelv2-<env>   # ⚠️ destroys PVCs
```

> **Authenc migration 007 (jendela peran).** Image authenc pra-007 tidak
> memfilter `valid_from`/`valid_until`; grant sementara akan dianggap permanen.
> Selain itu, guard IAM pra-007 mempercayai klaim `admin` di token, jadi
> menghapus grant saja tidak cukup — token user yang terdampak harus dicabut.
>
> ```bash
> # 1) Hentikan authenc (dan HPA) agar tidak ada grant baru saat cleanup.
> kubectl -n simpelv2-<env> delete hpa authenc-hpa --ignore-not-found
> kubectl -n simpelv2-<env> scale deployment/authenc --replicas=0
> # Tunggu sampai status.replicas dan readyReplicas 0 DAN pod authenc hilang.
> kubectl -n simpelv2-<env> get deployment authenc \
>   -o jsonpath='{.spec.replicas} {.status.replicas} {.status.readyReplicas}'
> kubectl -n simpelv2-<env> get pods -l app.kubernetes.io/name=authenc
>
> # 2) Cabut grant berjendela DAN token user yang terdampak.
> kubectl -n simpelv2-<env> exec -i postgres-0 -c postgres -- \
>   sh -c 'psql -U "$POSTGRES_USER" -d dbsimpelv2 -v ON_ERROR_STOP=1' \
>   < layanan/authenc/migrations/007_role_validity_window_rollback.sql
>
> # 3) Rollback; revisi sebelumnya mengembalikan replika/HPA DAN Secret JWT lama.
> helm rollback simpel <REVISION> -n simpelv2-<env> --wait
>
> # 4) Rotasi kunci SETELAH rollback (rollback mengembalikan Secret lama).
> #    Jika `secrets.authencJwtSecret` di-pin, rollback harus ditolak; rotasi
> #    nilai itu dulu. Pipeline memeriksa ini sebelum mematikan authenc.
> NEW_JWT=$(openssl rand -hex 32)
> kubectl -n simpelv2-<env> create secret generic authenc-jwt \
>   --from-literal=JWT_SECRET="$NEW_JWT" --dry-run=client -o yaml | kubectl apply -f -
> kubectl -n simpelv2-<env> rollout restart deployment/authenc
> kubectl -n simpelv2-<env> rollout status deployment/authenc --timeout=300s
>
> # 5) Jalankan guard sekali lagi dan pastikan tidak ada jendela tersisa.
> kubectl -n simpelv2-<env> exec -i postgres-0 -c postgres -- \
>   sh -c 'psql -U "$POSTGRES_USER" -d dbsimpelv2 -v ON_ERROR_STOP=1' \
>   < layanan/authenc/migrations/007_role_validity_window_rollback.sql
> kubectl -n simpelv2-<env> exec postgres-0 -c postgres -- \
>   sh -c 'psql -U "$POSTGRES_USER" -d dbsimpelv2 -tA -c \
>   "SELECT count(*) FROM authenc.user_roles WHERE valid_until IS NOT NULL OR (valid_from IS NOT NULL AND valid_from > now())"'
> ```
>
> Grant permanen (kedua bound `NULL`) tidak tersentuh. Rotasi kunci JWT
> membuat semua pengguna harus login ulang; itu yang menutup token admin
> sementara yang masih hidup di image pra-007. Jika langkah 5 mengembalikan
> nilai selain `0`, jangan anggap rollback pulih: eskalasi. Rotasi harus
> SETELAH rollback karena rollback menerapkan ulang manifest lama beserta
> Secret JWT-nya.

---

## 4. Manual Trigger Sync Integrasi (staging)

Staging CronJob `suspend: true` (cegah rate-limit token API). Untuk testing UI/API yang butuh data segar:

```bash
# Trigger MySIMKARI (paling cepat)
kubectl -n simpelv2-staging create job \
  --from=cronjob/layanan-integrasi-mysimkari \
  manual-mysimkari-$(date +%s)

# Tunggu selesai
kubectl -n simpelv2-staging wait \
  --for=condition=complete \
  job/manual-mysimkari-XXXXX \
  --timeout=10m

# Cek log
kubectl -n simpelv2-staging logs \
  -l job-name=manual-mysimkari-XXXXX --tail=200
```

Bila Job **gagal**, `wait --for=condition=complete` hanya akan habis waktu — periksa `kubectl -n
simpelv2-staging get job manual-mysimkari-XXXXX`. Pod-nya TETAP ADA (fase `Error`, satu pod per
percobaan) dan perintah `logs` di atas tetap menjawab; itulah satu-satunya catatan alasan kegagalan,
karena sinkronisasi yang gagal belum menulis apa pun ke `integrasi.sync_status`/`api_log`. Hapus Job
manual itu sendiri setelah dibaca (`kubectl delete job`).

Verifikasi data masuk DB: hitung baris di tabel yang dibaca perlengkapan (`shared/pegawai_ref.rs`
membaca `mysimkari_pegawai`/`mysimkari_satker`; bank aset dan pemilihan aset membaca `siman_aset`).

```bash
kubectl -n simpelv2-staging exec -i postgres-0 -c postgres -- sh -c 'psql -U "$POSTGRES_USER" -d dbsimpelv2' <<'SQL'
SELECT 'mysimkari_satker' AS tabel, count(*) AS baris, max(updated_at) AS terakhir FROM integrasi.mysimkari_satker
UNION ALL
SELECT 'mysimkari_pegawai ' || coalesce(status_pegawai, '(null)'), count(*), max(updated_at)
  FROM integrasi.mysimkari_pegawai GROUP BY status_pegawai
UNION ALL
SELECT 'siman_aset ' || coalesce(jenis_aset, '(null)'), count(*), max(synced_at)
  FROM integrasi.siman_aset GROUP BY jenis_aset
ORDER BY 1;
SQL
```

Perintah yang dulu tertulis di sini (`psql -U postgres -d integrasi … v_recent_successful_calls`) tak
pernah bisa jalan: di chart ini tidak ada database `integrasi` (skema `integrasi` ada di `dbsimpelv2`),
tidak ada role `postgres`, dan view itu tidak didefinisikan di mana pun. Exit code Job juga bukan bukti:
sampai #1092, CronJob MySIMKARI berakhir `Complete` sambil mengisi tabel `mysimkari_*_satker`/`*_pegawai`
yang tak dibaca siapa pun.

---

## 5. Rotasi Secret

### 5.1 Token API eksternal (SIMAN/MonSAKTI/MySIMKARI)

```bash
SECRETON_TOKEN=<service-token-with-write> \
  ./scripts/migrate-env-to-secreton.sh \
  --env-file <(echo "SIMAN_CLIENT_SECRET=<new-secret>") \
  --kv-prefix integrasi/tokens/siman
```

CronJob berikutnya akan pakai secret baru otomatis (token TTL 1 jam, renewal pull config terbaru).

### 5.3 PostgreSQL password

Multi-step (butuh koordinasi):

1. `ALTER USER <db-user> WITH PASSWORD '<new>';` di Postgres.
2. Perbarui Secret Kubernetes `postgres-credentials`, sumber `DATABASE_URL` setiap layanan (key
   `url`, dan `secreton-url` untuk secreton), lewat jalur yang sama dengan bootstrap: nilai baru di
   `values-secrets` (`secrets.postgresCredentials.password`) lalu `helm upgrade` dengan overlay itu.
   Selama `secretonAuth.enabled=false` (saat ini), Secreton BUKAN sumbernya. Jalur Secreton
   `postgres/simpelv2` dulu hanya dibaca init container SIMPEL v1, yang sudah dihapus. Langkah ini
   belum dilatih di staging: latih dulu sebelum dipakai di produksi.
3. Rolling restart consumer service: `kubectl rollout restart deploy/<service>`.

---

### 5.y Kunci JWT authenc (`authenc-jwt`)

authenc menandatangani dan memverifikasi token dengan SATU kunci dari Secret `authenc-jwt` (key `JWT_SECRET`,
64 hex; `templates/secrets/authenc-jwt.yaml`). `helm upgrade` biasa memakai ulang Secret yang ada, jadi sesi
bertahan melewati rilis dan restart. Secret ini ber-`resource-policy: keep`: rollback dan uninstall tidak
menghapusnya. Masukkan ke cakupan backup Velero namespace.

```bash
# Rotasi (semua sesi aktif berakhir; pengguna login ulang). Pilih satu:
#  a) biarkan chart menerbitkan yang baru:
kubectl -n simpelv2-<env> delete secret authenc-jwt && helm upgrade simpel ...   # perintah §1.7 / §2
#  b) tetapkan sendiri: isi secrets.authencJwtSecret di berkas values-secrets, lalu helm upgrade.
kubectl -n simpelv2-<env> rollout restart deploy/authenc    # kunci dibaca saat start
```

Gejala kunci yang TIDAK dibagi: `Token validation failed` / HTTP 401 yang muncul-hilang pada token yang baru
diterbitkan, hanya saat authenc punya >1 replika; log authenc memuat `Signature verification failed`. Periksa
`kubectl logs deploy/authenc | grep -c 'JWT_SECRET not set'` — harus 0 (authenc kini menolak start tanpa kunci
di staging/produksi, tetapi cek ini menangkap lingkungan lain).

### 5.x Rotasi PKI gRPC (mTLS antar-layanan)

Hop gRPC (authenc `:9088`, secreton `:9000`, layanan-integrasi `:50051`) memakai mTLS dengan PKI yang
**diterbitkan chart sendiri** (`backendConfig.grpcTls`, `templates/secrets/grpc-pki.yaml`): satu CA
(`grpc-pki-ca`) + satu Secret per identitas (`grpc-tls-authenc|secreton|layanan-integrasi|layanan-perlengkapan|gateway`,
berisi sertifikat+kunci workload itu saja). Render berikutnya MEMAKAI ULANG Secret yang ada (`lookup`), jadi
`helm upgrade` biasa tidak menerbitkan ulang apa pun. Ini PKI internal — terpisah dari sertifikat DigiCert (§6).

```bash
# Kapan kedaluwarsa? (CA 10 tahun, daun 3 tahun sejak terbit)
for s in authenc secreton layanan-integrasi layanan-perlengkapan gateway; do
  printf '%-22s ' $s; kubectl -n simpelv2-<env> get secret grpc-tls-$s -o jsonpath='{.data.tls\.crt}' | base64 -d | openssl x509 -noout -enddate
done

# Rotasi (jadwalkan SEBELUM kedaluwarsa; sertifikat yang basi memutus hop tanpa pesan yang jelas):
kubectl -n simpelv2-<env> delete secret grpc-pki-ca grpc-tls-authenc grpc-tls-secreton \
  grpc-tls-layanan-integrasi grpc-tls-layanan-perlengkapan
helm upgrade simpel ...   # perintah §1.7 / §2 yang sama; Helm membuat ulang Secret yang hilang
for d in authenc layanan-integrasi layanan-perlengkapan; do kubectl -n simpelv2-<env> rollout restart deploy/$d; done
kubectl -n simpelv2-<env> rollout restart statefulset/secreton
```

Berkas dibaca saat start, jadi restart wajib. Semua pod harus memakai CA yang SAMA — jangan restart sebagian.

## 6. TLS Cert Renewal (DigiCert)

DigiCert cert berlaku 1 tahun. Reminder rotate H-30 sebelum expire.

```bash
# Verify current expiry
kubectl -n istio-system get secret simpelv2-tls-secret -o jsonpath='{.data.tls\.crt}' \
  | base64 -d | openssl x509 -noout -dates

# Apply new PEM (Istio gateway hot-reload via SDS, no restart needed)
kubectl -n istio-system create secret tls simpelv2-tls-secret \
  --cert=/path/to/new-fullchain.pem \
  --key=/path/to/new-private-key.pem \
  --dry-run=client -o yaml | kubectl apply -f -

# Verify
curl -vI https://simpel.kejaksaan.go.id 2>&1 | grep -E '(SSL|expire)'
```

---

## 7. Bootstrap Secreton (one-shot)

```bash
# 7.1 Pastikan secreton pod sudah running tapi sealed
kubectl -n simpelv2-<env> get pod -l app.kubernetes.io/name=secreton

# 7.2 Port-forward. TIDAK ADA biner `secreton` di image (cuma `api_server`) —
#     semua operasi lewat REST :8200. Port-forward, bukan `kubectl exec`, supaya
#     key material tidak melewati scrollback exec dan supaya jq ada di tangan.
kubectl -n simpelv2-<env> port-forward svc/secreton 8200:8200 >/dev/null 2>&1 &
PF=$!; trap 'kill $PF' EXIT
until curl -fsS http://127.0.0.1:8200/v1/sys/seal-status >/dev/null 2>&1; do sleep 1; done
curl -fsS http://127.0.0.1:8200/v1/sys/seal-status | jq   # pastikan initialized=false

# 7.3 Init Secreton (sekali per fresh cluster)
curl -fsS -X POST http://127.0.0.1:8200/v1/sys/init \
  -H 'Content-Type: application/json' \
  -d '{"secret_shares":5,"secret_threshold":3}' | jq
# OUTPUT: Simpan 5 unseal keys & root token OFFLINE — satu-satunya saat keduanya
# ada, tidak bisa dipulihkan. Distribusi keys ke 5 holder berbeda (Shamir).

# 7.4 Unseal × 3 (threshold)
#
# Progress dibaca dari /sys/seal-status, BUKAN dari respons unseal. Ketiga
# endpoint seal memakai amplop berbeda: /sys/seal-status dan /sys/init
# mengembalikan objek telanjang, sedangkan /sys/unseal membungkusnya dalam
# ApiResponse -> field seal-nya ada di `.data.sealed`, jadi `.sealed` di respons
# unseal SELALU null. Versi lama blok ini membaca `.sealed` langsung dan
# mencetak "null" tiga kali; syarat berhenti "ulangi sampai sealed=false" tak
# pernah bisa terpenuhi. secreton-ci-bootstrap.sh tidak pernah menangkap ini
# karena ia membuang respons unseal (>/dev/null) lalu memverifikasi lewat
# seal-status — CI hijau tanpa menguji prosedur yang ditulis di sini.
for key in <key1> <key2> <key3>; do
  curl -fsS -X POST http://127.0.0.1:8200/v1/sys/unseal \
    -H 'Content-Type: application/json' \
    -d "$(jq -nc --arg k "$key" '{key:$k}')" >/dev/null
  curl -fsS http://127.0.0.1:8200/v1/sys/seal-status | jq -c '{sealed,progress,t}'
done
curl -fsS http://127.0.0.1:8200/v1/sys/seal-status | jq -r '.initialized, .sealed'

# 7.5 Migrasi .env → Secreton (sekali per file)
SECRETON_TOKEN=<root-from-7.3> \
  ./layanan/secreton/scripts/migrate-env-to-secreton.sh \
  --env-file layanan/integrasi/.env \
  --kv-prefix integrasi/tokens

# 7.6 Bootstrap auth backend & policies + roles
#     (script ini sudah pakai port-forward + curl /v1/... sendiri)
SECRETON_TOKEN=<root-from-7.3> \
  ./infra/helm/bootstrap-secreton.sh <staging|production>

# 7.7 Verify (REST)
curl -fsS -H "X-Secreton-Token: <root>" http://127.0.0.1:8200/v1/sys/auth | jq 'keys'
curl -fsS -H "X-Secreton-Token: <root>" http://127.0.0.1:8200/v1/sys/policies | jq

# 7.8 Revoke root token (cleanup)
SECRETON_TOKEN=<root> \
  ./infra/helm/bootstrap-secreton.sh <env> --revoke-root
```

---

## 8. Backup & Restore (Velero + MinIO)

> **Backup yang belum pernah di-restore belum terbukti jadi backup.** Bagian
> restore di bawah bukan lampiran — ia bagian dari pemasangan.

Arsitektur: Velero (namespace `velero`) menulis ke MinIO (namespace
`simpelv2-backup`) lewat API S3. Datanya disalin per-file dengan kopia
(File System Backup), bukan snapshot CSI — snapshot CSI butuh
snapshot-controller + VolumeSnapshotClass Longhorn yang belum terpasang.

Namespace object store sengaja terpisah dari namespace aplikasi. Kegagalan yang
sudah terbukti terjadi di klaster ini menghabisi **satu** namespace; backup yang
tinggal di namespace yang sama akan ikut mati bersama data yang seharusnya ia
selamatkan.

**Batasnya, ditulis supaya tak dilupakan:** MinIO ini berdiri di atas disk
klaster yang sama. Ia melindungi dari kesalahan operasi dan penghapusan objek
Kubernetes, **tidak** dari hilangnya kedua node atau site. Pindah ke object store
di luar klaster = ubah `configuration.backupStorageLocation` di
`infra/velero/values.yaml` lalu jalankan ulang `install.sh`.

### 8.1 Pasang (sekali per klaster)

```bash
# 1. Kredensial MinIO — bangkitkan, jangan karang.
cp infra/helm/backup/values-secrets.example.yaml infra/helm/backup/values-secrets.yaml
openssl rand -base64 36          # tempel ke rootPassword; file ini ter-gitignore

# 2. Object store + bucket
./infra/helm/deploy.sh production backup-install \
  -f infra/helm/backup/values-secrets.yaml --set secrets.bootstrap=true
kubectl -n simpelv2-backup rollout status statefulset/minio --timeout=5m
kubectl -n simpelv2-backup get job minio-bucket-init

# 3. Velero (pakai kredensial yang SAMA)
MINIO_ROOT_USER=<user> MINIO_ROOT_PASSWORD=<password> ./infra/velero/install.sh
```

`install.sh` berhenti dengan galat kalau BackupStorageLocation tidak mencapai
`Available`. Itu disengaja: BSL yang `Unavailable` membuat SETIAP backup gagal,
dan bentuk kegagalan itu mudah tak terlihat karena yang merah adalah objek
Velero, bukan deploy-nya.

### 8.2 Backup manual sebelum operasi berisiko

Wajib sebelum `helm uninstall`, migrasi besar, atau uji destruktif.

```bash
velero backup create pra-<alasan>-$(date +%Y%m%d-%H%M) \
  --include-namespaces simpelv2-production --wait
velero backup describe <nama> --details
```

Perhatikan `Phase`. `PartiallyFailed` **bukan** sukses — paling sering artinya
hook `pg_dumpall` gagal, jadi yang tersimpan hanya direktori data
crash-consistent tanpa dump logis.

### 8.3 Verifikasi terjadwal

```bash
velero schedule get
velero backup get
kubectl -n velero get backupstoragelocation default \
  -o custom-columns='NAME:.metadata.name,PHASE:.status.phase,LAST:.status.lastValidationTime'
```

Jadwal: staging 01:00 WIB (simpan 14 hari), production 00:00 WIB (simpan 30 hari).

### 8.4 Latihan restore (WAJIB, dan wajib DIULANG)

Restore ke namespace **baru**, jangan ke namespace hidup — tujuannya membuktikan
backup-nya utuh, bukan mempertaruhkan yang sedang berjalan.

```bash
velero restore create drill-$(date +%Y%m%d) \
  --from-backup <nama-backup> \
  --namespace-mappings simpelv2-production:simpelv2-restore-drill --wait

velero restore describe drill-<tanggal> --details
kubectl -n simpelv2-restore-drill get pods,pvc

# Bukti yang sebenarnya: datanya ADA, bukan sekadar pod-nya Running.
kubectl -n simpelv2-restore-drill exec statefulset/postgres -- \
  psql -U <POSTGRES_USER> -d dbsimpelv2 -c '\dt perlengkapan.*'
kubectl -n simpelv2-restore-drill exec statefulset/postgres -- \
  ls -la /var/lib/postgresql/data/backup/dumpall.sql

# Bersihkan setelah selesai.
kubectl delete namespace simpelv2-restore-drill
```

Catat tanggal latihan terakhir. Backup yang terakhir diuji berbulan-bulan lalu
adalah asumsi, bukan jaminan.

**Latihan terakhir: 2026-08-18 — LULUS.** Bukti, bukan kesan:

| Yang diuji | Hasil |
|---|---|
| Backup `simpelv2-staging` | `Completed`, 139/139 item, 0 error, 0 warning |
| Restore → `simpelv2-restore-drill` | PVC ter-bind ke PV BARU, ukuran benar (20/5/10Gi) |
| Database yang kembali | `dbsimpelv1`, `dbsimpelv2`, `postgres`, `secreton` |
| Jumlah baris vs sumber hidup | `authenc.users` 2, `mysimkari_satker` 539, `siman_aset` **624.528**, 47 tabel `perlengkapan` — **identik** |
| Checksum isi (md5 atas 539 baris satker) | `34335b79…` di **kedua** sisi |
| Staging setelah drill dibongkar | 12 pod Running, 3 PV asli utuh |

**Restore dilaporkan `PartiallyFailed`, dan itu BUKAN kehilangan data.** 19 dari 74
PodVolumeRestore dibatalkan; semuanya volume scratch (`istio-envoy`,
`nginx-cache`, `var-run`, …) yang pod pembantunya ditolak saat klaster sibuk.
Nol volume data gagal. Sejak itu chart mengecualikan seluruh emptyDir dari
File System Backup dan CI menjaganya (`infra/scripts/check-velero-volume-excludes.py`),
supaya `PartiallyFailed` kembali berarti "ada yang salah".

**Yang BELUM diuji** — jangan mengaku lebih dari yang dibuktikan:

- restore ke namespace ASLI (bencana sungguhan), bukan ke namespace drill;
- unseal Secreton setelah restore;
- restore production (belum pernah ada backup production).

Jadwalkan ketiganya di jendela uji destruktif F5-E.

### 8.5 Restore sungguhan

Sama seperti latihan, tanpa `--namespace-mappings`, dan **hanya** setelah
namespace tujuan benar-benar kosong (Velero tidak menimpa objek yang sudah ada).
Untuk kehilangan data logis (bukan hilangnya seluruh namespace), lebih cepat dan
lebih aman: restore ke namespace drill, ambil `dumpall.sql` dari sana, `psql`
kembali ke database yang hidup.

---

## 9. Troubleshooting

### 9.1 Pod CrashLoopBackOff

```bash
kubectl -n simpelv2-<env> logs <pod> --previous --tail=100
kubectl -n simpelv2-<env> describe pod <pod>
kubectl -n simpelv2-<env> get events --sort-by='.lastTimestamp' | tail -50
```

Common causes:

- Image pull error → cek `ghcr-pull` secret di namespace.
- Secret fetch error → cek Secreton sealed/unsealed status, cek SA annotation.
- Health probe failed → cek path & port di values, lihat container log.

### 9.2 Helm install / upgrade gagal

```bash
helm history simpel -n simpelv2-<env>
# JANGAN `helm get values` mentah: keluarannya memuat seluruh `secrets.*` (sandi, token).
helm get values simpel -n simpelv2-<env> -o json | jq 'del(.secrets)'
helm get manifest simpel -n simpelv2-<env> | head -100
# Hook yang gagal (db-create, integrasi-migrate, authenc-migrate, authenc-bootstrap): Job dan pod-nya
# disimpan 24 jam, jadi alasannya masih terbaca setelah `helm` keluar. Baca SEBELUM mengulang
# `helm upgrade`: percobaan berikutnya menghapus Job hook yang lama (`before-hook-creation`).
kubectl -n simpelv2-<env> get jobs
kubectl -n simpelv2-<env> logs -l job-name=simpel-authenc-migrate --prefix --tail=200
```

Jika `--atomic` rollback otomatis: cek `kubectl events` untuk root cause.

### 9.3 Secreton sealed setelah restart

```bash
kubectl -n simpelv2-<env> exec secreton-0 -- secreton status
# Jika Sealed: true, unseal × 3 (lihat §7.3)
```

### 9.4 Token API rate-limit

Cek log integrasi:

```bash
kubectl -n simpelv2-production logs deploy/layanan-integrasi --tail=200 | grep -iE 'rate|429|throttle'
```

Action: tunda manual trigger staging, contact provider untuk increase quota.

### 9.5 Frontend not reachable

```bash
kubectl get gw,vs,dr -A
kubectl -n istio-system get pods -l app=istio-ingressgateway
# Cek listener
kubectl -n istio-system exec deploy/istio-ingressgateway -- \
  pilot-agent request GET listeners | jq '.[] | select(.name == "https.443.https")'
```

---

## Referensi

- [ADR-0001 Secret Zero-Trust](../../docs/adr/0001-secret-management-zero-trust.md)
- [ADR-0002 Helm Refactor](../../docs/adr/0002-helm-refactor.md)
- [infra/AGENTS.md](../AGENTS.md)
- [Plan deployment](../../.claude/plans/build-dan-deploy-antarmuka-portal-peaceful-cocke.md) — internal
