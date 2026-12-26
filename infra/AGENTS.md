# 🤖 AGENTS.md - Infrastruktur & DevOps

> **Notice to Agents**: File ini adalah pedoman (Level 2 Archetype) untuk semua operasi terkait Infrastruktur, Deployment, dan DevOps di SIMPEL.

## 📑 Daftar Isi

1. 🗺️ Domain Routing
2. 🌍 Strategi Infrastruktur Global
3. 🔐 Secret Management Zero-Trust (Secreton + Kubernetes Auth)
4. 🛡️ Hardening Opt-in (default OFF)
5. 🔒 TLS Certificate (DigiCert)
6. ⏰ CronJob Schedule (layanan-integrasi)
7. ⚠️ Aturan AI untuk Operasi Infrastruktur

## 🗺️ Domain Routing

- ☸️ **Kubernetes & Deployments (Helm)**: lihat [`infra/helm/README.md`](helm/README.md).
- 📦 **MetalLB IP pools**: lihat [`infra/helm/metallb/`](helm/metallb/).
- 📊 **Monitoring (Prometheus/Grafana)**: ServiceMonitor dirender oleh chart `simpel` saat `monitoring.serviceMonitors.enabled=true`.
- 🌐 **Nginx/Ingress**: routing eksternal lewat Istio Gateway/VirtualService (di-template oleh chart). Sidecar nginx hanya dipakai sebagai static-file server di portal & perlengkapan.

## 🌍 Strategi Infrastruktur Global

Infrastruktur SIMPEL berfokus pada **Keamanan Tingkat Tinggi (Zero-Trust)** dan **Ketersediaan (High Availability)**.

### 1. Prinsip Zero-Trust

- Komunikasi internal antar-layanan WAJIB pakai mTLS (Istio PeerAuthentication; production = STRICT).
- Secret tidak boleh masuk git plain-text. Chart `simpel` **default-nya tidak merender Secret object** (`secrets.bootstrap=false`). Workflow:
  - **Staging**: bootstrap satu kali via `values-secrets.yaml` (gitignored), lalu rotasi manual atau via Secreton SecretSync.
  - **Production**: WAJIB Secreton SecretSync CRD (lihat `layanan/secreton/crates/k8s-operator/README.md`).

### 2. GitOps & Helm

- Seluruh manifest Kubernetes dideklarasikan oleh chart Helm di `infra/helm/`.
  - `infra/helm/simpel/` — chart aplikasi (umbrella).
  - `infra/helm/metallb/` — chart cluster-scoped untuk MetalLB.
- DILARANG mengubah resource langsung di cluster (`kubectl edit`, `kubectl patch`). Semua perubahan WAJIB melalui `values-<env>.yaml` atau template di repo ini, lalu `helm upgrade`.
- Per-MR review apps memakai `./infra/helm/deploy.sh review-<slug> install` (GitLab CI — job `deploy:review` di `.gitlab-ci.yml`; **alur rilis utama staging→prod = GitHub Actions `release.yml`/`promote.yml`**).

### 3. Pemisahan Lingkungan

- **Staging** (`simpelv2-staging`): 1 replica, log `debug`, mTLS PERMISSIVE, image tag **semver immutable** (`v0.1.0`), **tidak di-pin ke satu node** (sama seperti produksi: dua node, scheduler bebas — sebelumnya dipaku ke `simple02`, sehingga hal yang hanya terjadi di node kedua tak pernah teruji sebelum produksi).
- **Production** (`simpelv2-production`): 3 replica HA, log `info`, mTLS STRICT, ResourceQuota & LimitRange aktif, image tag **semver immutable** (`v0.1.0` / `vMAJOR.MINOR.PATCH`), scheduling fleksibel, HTTPS redirect on.

#### Alur deploy WAJIB: staging → promote → production (DILARANG prod-only)

> **Aturan tetap (berlaku untuk AI & kontributor):** JANGAN pernah deploy/`helm upgrade` langsung ke `simpelv2-production` tanpa lebih dulu lolos di `simpelv2-staging`. `simpel.kejaksaan.go.id` adalah sistem pemerintah — perubahan harus tervalidasi di staging dulu.

Urutan baku:

1. **Klik `Prepare Release`** (`prepare-release.yml`) → workflow menghitung `vX.Y.Z-rcN` berikutnya, mengubah `imageTag` staging (rc) dan production (final) dalam satu commit, membuat `values-release-pins.yaml` dari riwayat deployment production + registri (`release-plan.py pins --write`) dan memeriksanya (`release-plan.py check`), lalu membuka PR bump dengan GitHub App token dan mengaktifkan auto-merge. PR itu **satu-satunya** tempat komposisi rilis direview; auto-merge tetap menunggu required checks dan CODEOWNERS.
2. **Merge PR bump** → `tag-on-merge.yml` membuat tag `vX.Y.Z-rcN` di commit merge dengan App token (tag dari `GITHUB_TOKEN` tidak memicu workflow). Tag itu memicu `release.yml`: bangun dan tanda tangani image yang berubah (semver immutable, SBOM + provenance), lalu job `deploy-staging` men-deploy-nya ke `simpelv2-staging` **otomatis** lewat `infra/scripts/deploy/pipeline.py`: `pg_dump` dulu, `helm upgrade`, rollout + smoke + tiap container memakai tag ini, suite e2e Playwright, pemindaian log semua pod, dan **`helm rollback` otomatis ke revisi sebelumnya bila ada yang gagal** (exit 1 = pulih dan terverifikasi; exit 3 = perlu orang, nama dump dicetak). Job berjalan di GitHub Environment `staging`; hasilnya tercatat sebagai _deployment_ GitHub.
3. **Gagal?** Perbaiki, klik `Prepare Release` lagi untuk `rc(N+1)`. RC yang gagal tak pernah dipromosikan.
4. **Staging hijau** → `release.yml` men-dispatch `promote.yml` pada **ref tag rc** (bukan `main`), sehingga workflow dan kode deploy yang dipakai production adalah yang diuji. `promote.yml` memeriksa bahwa rc itu adalah deployment staging **terbaru** dan **sukses**; kalau tidak, ia menolak sebelum apa pun disentuh.
5. **Approval dulu, tag kemudian.** Job `production` berjalan di GitHub Environment `production` dan **menunggu persetujuan pemilik**. Setelah disetujui, ia **memeriksa ulang** riwayat staging (approval bisa lama), me-_retag_ image **yang sama** (digest identik, **tanpa rebuild**), menandatanganinya, **membuat tag final `vX.Y.Z`** di commit rc, lalu deploy production lewat pipeline yang sama (tanpa fixture dan tanpa e2e berautentikasi): upgrade, verifikasi, rollback otomatis. **Hanya upgrade**: instalasi PERTAMA production tetap bootstrap manual (RUNBOOK §1). GitHub Release baru terbit setelah production terverifikasi. **Tidak ada jalur tag final manual**: `promote.yml` tidak lagi dipicu `push: tags`, dan tag final tidak pernah dibuat sebelum approval.

> **Gerbang dini tag final — satu versi, satu jendela promosi.** Dua keadaan membuat sebuah rc mustahil
> dipromosikan: tag final `vX.Y.Z` sudah dibuat (promote menolak tag final yang menunjuk commit lain), atau
> promosi versi yang sama masih menunggu approval (menyetujuinya membuat tag final; men-deploy rc lain ke
> staging lebih dulu membuat approval itu ditolak "staging has moved on"). Keduanya dibaca
> `infra/scripts/check-release-tag-window.py` di tiga titik: di `prepare-release.yml` sebelum PR bump dibuat,
> di job `validate` sebelum image dibangun (`--final-only`), dan di job `preflight` sebelum staging dideploy.
>
> Dua sifat yang membuat gerbang itu benar, dan keduanya dijaga `--check-workflows` di CI:
>
> 1. **Gerbang tidak boleh berada di job ber-`environment:`.** GitHub menulis record deployment staging
>    begitu job ber-`environment: staging` dimulai, sebelum langkah mana pun bisa menolak. Gerbang di dalam
>    job deploy akan menolak rc2 _dan_ meninggalkan rc2 sebagai deployment staging terbaru, sehingga approval
>    rc1 mati. Karena itu gerbang ada di job `preflight` yang tidak menyebut environment.
> 2. **Satu lock menutup gerbang, deploy, dan dispatch promosi.** Ketiganya hidup di reusable workflow
>    `.github/workflows/staging-release.yml`, dan `release.yml` memanggilnya dari job yang memegang
>    concurrency group `deploy-staging`. Job yang memanggil reusable workflow memegang group itu sampai
>    seluruh job di dalamnya selesai, jadi kandidat berikutnya baru boleh memeriksa setelah promosi
>    kandidat ini ter-dispatch _dan terlihat di listing run_ — `infra/scripts/dispatch-promotion.py`
>    menunggu run `promote.yml` muncul di listing yang dibaca gerbang, dan gagal keras kalau tidak muncul,
>    karena jawaban 204 dari dispatch belum berarti run-nya terlihat.
>
> Konsekuensinya: bila rc perlu diganti sementara promosi rc sebelumnya menunggu approval, **batalkan run
> promosi itu dulu** (atau setujui), baru jalankan `Prepare Release`; dan versi yang tag finalnya sudah ada
> tidak bisa dirilis ulang — pakai `--bump patch` untuk versi berikutnya.

6. Kredensial deploy (token ber-umur milik ServiceAccount `release-deployer`, chart `infra/helm/deploy-access`) disimpan sebagai secret **environment**, hanya terbaca job bertag; runner pull request tetap tanpa token. Dipasang/diperbarui dengan `infra/scripts/buat-kredensial-deploy.sh`; `deploy-check.yml` membuktikan sambungannya tanpa deploy apa pun.

**Prasyarat konfigurasi sekali-jalan (tanpa ini, alur satu-klik tidak jalan):**

- GitHub App `simpel-release-bot` dengan izin **Contents: read/write** dan **Pull requests: read/write**,
  dipasang di repo; secret `RELEASE_APP_ID` + `RELEASE_APP_PRIVATE_KEY`. App token dipakai untuk membuka
  PR bump dan mendorong tag rc; `GITHUB_TOKEN` tidak memicu workflow lain.
- Environment `production` harus mengizinkan deployment dari tag `v*-rc*`, karena job approval-first
  berjalan pada **ref tag rc** (tag final belum ada). Bila policy-nya hanya `vX.Y.Z`, tambahkan pola
  `v*-rc*` atau buat environment `production-promote` dengan reviewer dan secret yang sama.
- Auto-merge repo harus aktif. CODEOWNERS/required review tetap menahan PR bump sampai disetujui.
  Aktifkan **Require branches to be up to date before merging**. `auto-update-release-bump.yml` memperbarui
  PR bump yang tertinggal setiap kali main bergerak, lalu menjalankan `release-plan.py pins --write`,
  `check`, dan `check-release-manifest.py` pada branch itu, sehingga pin yang berubah karena main ikut
  diperbarui. CI `enforce-versioning` menjalankan `release-plan.py check` untuk setiap PR `release/*`;
  check itu menjadi syarat merge. Kalau PR bump benar-benar konflik dengan main, workflow itu gagal dan
  `Prepare Release` harus dijalankan ulang untuk rc berikutnya.
- Ruleset tag (jika ada) harus mengizinkan App membuat `v*-rc*` dan `promote.yml` membuat `vX.Y.Z`;
  tag protection yang hanya mengizinkan manusia akan menggagalkan langkah tag.

**Pemeriksaan asap produksi harus menuju alamat yang TERJANGKAU runner.** `BASE_URL` produksi
(`https://simpel.kejaksaan.go.id`) hanyalah nama publik: ia ter-resolve ke perangkat di depan klaster, dari dalam klaster
koneksinya timeout (tak ada hairpin), dan ingress klaster menyajikan sertifikat self-signed. Deploy yang memeriksa nama itu
melaporkan `URLError` untuk SEMUA pemeriksaan, menghukum rilis yang sehat, dan rollback-nya pun tak bisa diverifikasi
(`v0.1.1`, 2026-12-03: upgrade, rollout, dan pod lulus; hanya enam pemeriksaan asap yang timeout). Maka variabel
**environment `production` `SMOKE_URL`** (nilainya `http://10.152.183.240`, ClusterIP layanan `istio-ingressgateway`, port 80 plain
HTTP, tanpa NetworkPolicy yang menghalangi) dipakai `promote.yml` sebagai tujuan pemeriksaan, dengan header `Host` = nama di
`BASE_URL` karena gateway dipaku ke satu host (tanpa header itu semua jawabannya 404).
**Harus berupa IP, bukan nama layanan**: pod runner memakai `dnsPolicy: None` dengan resolver publik
(`infra/helm/arc/values-runner-set.yaml`), jadi `*.svc.cluster.local` tidak ter-resolve di runner. Uji pertama workflow
**Smoke production** dengan nama layanan gagal dengan enam `URLError`; dengan `http://10.152.183.240` lulus dari runner
sungguhan; IP LoadBalancer `http://172.15.10.200` juga lulus (cadangan bila ClusterIP berubah). ClusterIP berubah hanya bila Service `istio-ingressgateway` dibuat ulang; bila itu terjadi, jalankan Smoke
production (ia gagal lebih dulu, sebelum rilis berikutnya) dan perbarui `SMOKE_URL`. Tanpa `SMOKE_URL` pipeline kembali ke
`BASE_URL`. Bila suatu hari klaster sendiri yang menghentikan TLS (`httpsRedirect: true`, sertifikat DigiCert di
`istio-system`), `SMOKE_URL` harus diubah ke alamat https yang dipercaya runner. Periksa kapan saja dari runner dengan workflow
manual **Smoke production** atau `pipeline.py smoke --base-url … --host-header …`.

Jalur manual (darurat, atau saat pipeline sendiri rusak) tetap ada di RUNBOOK §0 dan Skill `deploy-to-environment`; langkahnya sama dengan yang diotomatisasi.

> **Skill:** prosedur lengkap + guardrail + perintah ada di Skill
> **`deploy-to-environment`** (`.claude/skills/`). Pakai saat rilis/deploy/promote/rollback.
> Untuk diagnosa/troubleshoot cluster (CrashLoop/Pending/Istio/Calico/ARC/MetalLB/
> Longhorn) → Skill **`kubectl-cluster-ops`** (read/diagnose + emergency; mutasi tetap via Helm).

Prasyarat production sekali-jalan: bootstrap+unseal Secreton, cert DigiCert di `istio-system`, MetalLB IP pool (lihat section terkait di bawah).

#### 🛡️ Keamanan data & lifecycle (WAJIB — insiden 2026-06-17)

> **`helm uninstall` = OPERASI BERBAHAYA, bukan rutin.** Insiden 2026-06-17:
> `helm uninstall simpel -n simpelv2-staging` meng-cascade-delete SELURUH namespace
> dan semua data (chart me-render `templates/namespace.yaml` sbg Namespace ber-manage
> Helm → hapus ns → cascade semua PVC/Secret; Longhorn reclaim=`Delete`; tanpa Velero
> → **tak terpulihkan**). Lihat memori `project-helm-namespace-footgun-safety`.

- **Lifecycle = UPGRADE-ONLY.** Perubahan environment lewat `helm upgrade`; `helm
  uninstall` hanya eksepsional, **selalu didahului backup (Velero/`pg_dump`)**, dan
  untuk production **di-guard** (`deploy.sh uninstall` menolak prod tanpa
  `SIMPEL_CONFIRM_DESTROY=yes`).
- **Sebelum `helm uninstall` apa pun, cek apakah chart me-render Namespace** —
  kalau ya, ns + isinya akan ke-cascade-delete.
- **Proteksi data ber-lapis di chart (sudah terpasang):** namespace.yaml + redis-pvc
  `helm.sh/resource-policy: keep`; postgres+secreton STS
  `persistentVolumeClaimRetentionPolicy: {whenDeleted: Retain, whenScaled: Retain}`.
- **StorageClass `longhorn-retain` (chart `infra/helm/storage`, `deploy.sh <env>
  storage-install`)** — `reclaimPolicy: Retain` + `numberOfReplicas: 2`. Retain
  adalah **satu-satunya** lapisan yang menahan skenario 2026-06-17: dua proteksi
  di atas menahan _Helm_ agar tak menghapus, tapi tak berdaya bila **namespace**-nya
  yang dihapus — cascade delete berjalan di sisi Kubernetes, bukan Helm. Dengan
  Retain, PV berubah jadi `Released` dengan data utuh, bukan lenyap.
- **Kelas penyimpanan ditulis di SATU tempat: `global.storageClass`.** Komponen
  stateful menurunkannya (`_workload.tpl` menyuntikkannya ke `volumeClaimTemplates`
  yang tak menyebutkannya). Dijaga CI: `values*.yaml` chart simpel yang menyebut
  `storageClassName` = job `Helm Lint & kube-linter` merah.
- **Mengganti kelas pada environment yang SUDAH punya PVC = tidak bisa in-place.**
  `volumeClaimTemplates` StatefulSet immutable → `helm upgrade` ditolak API server.
  Peralihan hanya saat bootstrap ulang. Karena itu staging masih `longhorn`
  (pengecualian bertanggal di `values-staging.yaml`) sementara production lahir
  langsung di `longhorn-retain`.
- **Velero + MinIO (chart `infra/helm/backup` + `infra/velero/`)** —
  `deploy.sh <env> backup-install` lalu `infra/velero/install.sh`. Object store
  hidup di namespace **sendiri** (`simpelv2-backup`): kegagalan yang terbukti
  terjadi di sini menghabisi SATU namespace, jadi backup yang tinggal serumah
  dengan datanya akan ikut mati bersama insiden yang seharusnya ia selamatkan.
  Prosedur + jadwal + latihan restore: `infra/helm/RUNBOOK.md` §8.
- **Postgres punya hook pre/post-backup** (`postgres.veleroBackupHook.enabled`):
  `pg_dumpall` konsisten-logis ditulis ke PVC tepat sebelum salinan file-system
  diambil, lalu dibuang lagi. Tanpa itu yang ter-backup hanya direktori data
  crash-consistent — biasanya bisa di-recover, tak pernah dijanjikan bisa.
- **Batas yang jangan dilupakan:** MinIO ini di disk klaster yang sama. Ia
  menahan kesalahan operasi & penghapusan objek Kubernetes, **bukan** hilangnya
  kedua node/site. Ganti `configuration.backupStorageLocation` di
  `infra/velero/values.yaml` begitu ada object store di luar klaster.
- **Latihan restore SUDAH dijalankan 2026-08-18 dan LULUS** — data staging
  kembali utuh, dibuktikan dengan jumlah baris DAN checksum md5 yang identik
  dengan sumber hidupnya, bukan dengan "pod-nya Running". Rincian + tanggal ada
  di `infra/helm/RUNBOOK.md` §8.4. **Ulangi tiap kali topologi penyimpanan
  berubah**; backup yang terakhir diuji berbulan-bulan lalu adalah asumsi.
- **Yang masih belum terbukti:** restore ke namespace ASLI (bukan namespace
  drill), unseal Secreton pasca-restore, dan restore production. Dijadwalkan di
  jendela uji destruktif F5-E — jangan mengaku lebih dari yang sudah dibuktikan.
- **emptyDir dikecualikan dari File System Backup**, diturunkan di
  `_workload.tpl` + ditulis literal pada workload yang merender pod-spec sendiri,
  dijaga `infra/scripts/check-velero-volume-excludes.py`. Alasannya bukan
  penghematan: volume scratch yang ikut ter-backup membuat restore melapor
  `PartiallyFailed` tanpa ada data yang hilang, dan sinyal merah yang tak berarti
  apa-apa adalah sinyal yang akan diabaikan.
- **Data eksternal:** staging pakai data **mock/sintetis** (seed `integrasi.*`,
  sync OFF); token asli MySIMKARI/SIMAN/Monsakti **HANYA di production** (lihat
  memori `project-staging-mock-external-data` + `layanan/integrasi/AGENTS.md`).

#### 🗄️ Ketersediaan database di klaster 2-node (putusan 2026-08-18)

> **HA otomatis TIDAK bisa dicapai di klaster ini, dan tak boleh dijanjikan.**
> Bukan karena Postgres-nya, tapi karena lapisan di bawahnya.

Fakta terverifikasi (`kubectl get nodes -o wide`, 2026-08-18): klaster punya **dua**
node — `simpel.kejaksaan.go.id` (satu-satunya control plane) dan `simple02` (worker).
User mengonfirmasi node ke-3 **tidak memungkinkan saat ini**.

Konsekuensinya berantai:

- microk8s HA butuh **3 control plane** (kuorum dqlite). Dengan 1, hilangnya node
  itu = API server hilang.
- **Semua** operator Postgres HA (CNPG, Patroni, Zalando) memilih primary lewat
  **API Kubernetes**. API server mati ⇒ tak ada yang bisa mempromosikan standby.
  Jadi memasang operator HA di atas 1 control plane = membangun failover otomatis
  yang justru mati bersama penyebab downtime-nya.
- Longhorn `replica-soft-anti-affinity: false` (ketat) ⇒ maksimum 2 replika. Meminta
  3 membuat SETIAP volume permanen `degraded`, sehingga statusnya berhenti jadi
  sinyal. Kelas `longhorn-retain` meminta **2** — lihat bagian di atas. Sejak
  2026-08-18 setelan global `default-replica-count` juga 2 dan ketiga volume live
  sudah `healthy`. **Tapi StorageClass `longhorn` bawaan tetap memaksa 3** lewat
  `parameters.numberOfReplicas` pada dirinya sendiri, dan parameter kelas selalu
  menang atas setelan global — jadi apa pun yang lahir di kelas default masih
  lahir `degraded`. Kelas itu milik rilis Helm `longhorn`; jangan tambal, pakai
  `longhorn-retain`.

**Yang berlaku sekarang (Tahap 0 — durabilitas, bukan ketersediaan):** risiko yang
sudah TERBUKTI di sistem ini adalah **kehilangan data** (insiden 2026-06-17), bukan
downtime. Karena itu urutannya: `longhorn-retain` ✅ → **Velero (#50)** → WAL
archiving/PITR → **latihan restore yang benar-benar dijalankan** (backup yang belum
pernah di-restore belum terbukti jadi backup).

**Kalau nanti butuh lebih:**

| Tahap | Prasyarat | Yang didapat | Yang TIDAK didapat |
|---|---|---|---|
| **0** (sekarang) | — | Data tahan hilangnya 1 node; PV tahan cascade-delete namespace; restore ber-RPO = jarak backup | Failover apa pun |
| **1.5** | node tetap 2 | CNPG 2 instance: replikasi streaming, standby panas, **promosi MANUAL** hitungan detik, RPO≈0 | Promosi otomatis |
| **1** | **node ke-3** | microk8s HA + CNPG 3 instance sinkron, failover otomatis, RPO 0 | — |

**Aturan sampai Tahap 1 tercapai:**

- **`postgres.replicas` WAJIB 1.** Image `postgres` stock tidak mereplikasi; >1
  replica di balik satu Service headless = N database TERPISAH yang bercabang
  diam-diam. Chart sudah `fail` keras kalau dinaikkan (`infrastructure/postgres.yaml`).
- **Jangan pasang scaffolding HA yang tak menyala.** Sisa Patroni (Role/RoleBinding
  `endpoints`+`pods`, port 8008, Service `postgres-replicas`, ServiceMonitor
  `port: patroni`) sudah dihapus 2026-08-18: selama 199 hari ia hanya memberi kesan
  ada HA sekaligus memberi hak tulis API ke SA yang tak memakainya.
- **Kalau pindah ke CNPG**, lakukan **sebelum** production pertama — migrasinya
  dump/restore, dan production belum pernah ter-deploy, jadi sekarang paling murah.
  CRD CNPG **sudah ada** di klaster (tanpa operator); operator Zalando berjalan
  tanpa satu pun cluster — keduanya perlu dibereskan saat keputusan diambil.

#### Release Train — kadens 3-lajur (TARGET-STATE; mekanik di-codify di P3/F-REL)

> **Status:** kebijakan/model di bawah = keputusan arah (2026-06-16). **Mekanik
> persis** (perubahan `release.yml`/`promote.yml`/`train.yml`) di-implement di
> **P3/F-REL — SETELAH staging terbukti manual (P2/F5-E)**, mengikuti disiplin
> _"automate the proven, jangan prove the automated"_. JANGAN tulis otomasi yang
> menyentuh cluster sebelum jalur manualnya hijau sekali. Rilis pertama `v0.1.0`
> tetap lewat jalur manual F5→F6.

Tiga lajur, **kadens memicu, mekanik tetap tag/digest-driven** (kalender hidup di
SATU tempat = "conductor" terjadwal, bukan tersebar di logika deploy):

| Lajur | Kadens | Aksi | Namespace | Tag | Gagal-uji |
|------|--------|------|-----------|-----|-----------|
| **Nightly** | tiap push ke `main` (run malam `ci.yml` dihapus atas keputusan pengguna; penuh lewat `workflow_dispatch`) | per-push = gerbang lantai-CI (blocking, `main` selalu buildable) | — (TIDAK deploy) | — | gate merah = blokir merge / notifikasi |
| **Beta (RC)** | `Prepare Release` (satu klik; bisa dijadwalkan ~2 minggu) | buka PR bump → merge membuat `vX.Y.Z-rcN` → `release.yml` build digest **D** sekali (cosign+SBOM+Trivy) → Velero backup → `helm upgrade` staging by-digest → uji komprehensif **+ destruktif** | `simpelv2-staging` | `vX.Y.Z-rcN` | **auto `helm rollback` staging** + TIDAK ada RC baru + notifikasi; retry dengan `Prepare Release` untuk rc berikutnya; tak sukses → tertunda ke periode berikut |
| **Stable** | setelah staging hijau (approval-gated) | `promote.yml` promote **digest D yang SAMA** (tanpa rebuild), membuat tag final **setelah approval** → `helm upgrade` prod → uji komprehensif **non-destruktif** | `simpelv2-production` | `vX.Y.Z` (final, dibuat **SETELAH approval**) | **IMMEDIATE auto `helm rollback` prod** (DB restore = last-resort; expand/contract membuat rollback app tanpa restore) + TIDAK buat tag stable + toleransi ≤1 minggu → tak sukses → tunda periode berikut |

#### Rilis selektif: hanya image yang berubah yang dibangun dan di-deploy

Satu rilis tidak lagi membangun enam image bila hanya portal yang berubah.

- **Perencana** `infra/scripts/release-plan.py` menurunkan, dari graf crate dan `.github/ci-scope.json`
  (derivasi yang sama dengan CI PR), image mana yang BISA berubah sejak rilis yang sedang berjalan, ditambah
  path repositori yang disebut Dockerfile dan segelintir berkas yang memengaruhi semua image
  (`Cargo.toml`/`Cargo.lock`, toolchain, `.dockerignore`, `release.yml`). Tiap keraguan = bangun image itu.
  Dua dari berkas itu hanya "lebar" bila ISINYA yang berpengaruh ke image berubah (`release_relevant`): `Cargo.toml`
  diperbandingkan terurai tanpa tabel `[profile.ci]`/`[profile.e2e]` (profil CI, tak pernah dipakai rilis), dan
  `release.yml` diperbandingkan pada `env:` serta job `build-docker` saja (tanpa komentar, tanpa `needs`/`if`/matriks
  tingkat job yang hanya memilih image mana yang dibangun, ditambah tabel katalog nama → Dockerfile → tier; dibaca
  menurut struktur YAML, bukan kolom: indentasi dinormalkan, `#` di dalam nilai berkutip atau block scalar adalah
  data, dan kutip yang tak tertutup berarti "tak bisa dibaca" = bangun semuanya). Versi yang tak
  terbaca atau tak terurai = tetap lebar. Yang tak pernah lebar: `.github/actions/setup-rust/**` (CI saja; image
  dikompilasi di Dockerfile) dan `release-plan.py` sendiri. Gunanya: image tak dibangun ulang bila hasilnya pasti sama.
  Baseline = tag final terakhir yang menjadi nenek moyang komit sasaran; tiap image diukur dari tag yang
  benar-benar dijalankannya (pin, atau `global.imageTag` produksi di tag itu).
- **Job `plan` di `release.yml`** menjalankan perencana, MENOLAK rilis bila `values-release-pins.yaml` di
  komit tag tidak sama dengan rencana, lalu menyaring matriks build. Katalog image (satu-satunya daftar) ada di
  job itu. Rilis tidak lagi membangun tarball biner/frontend terpisah: lampiran rilis hanya SBOM per image dan
  changelog, sehingga kode dikompilasi sekali (di Dockerfile), bukan dua kali.
- **Berkas pin** `infra/helm/simpel/values-release-pins.yaml` dipakai BERSAMA oleh staging dan produksi
  (`pipeline.py` dan `verify-images.sh` menambahkannya setelah values lingkungan), jadi keduanya menyusun
  image yang sama. Image yang tak dibangun dipin ke tag final yang sudah ada, dengan digest yang sama;
  Helm hanya me-restart layanan yang tag-nya berubah. Kosong (`{}`) = rilis penuh, seperti dulu.
- **Promote** (`promote.yml`) hanya me-retag image yang TIDAK dipin (`release-plan.py promoted`).
- **PR bump otomatis**: `prepare-release.yml` (satu klik) mengubah `imageTag` staging (rc) dan produksi
  (final), lalu membuat berkas pin dari masukan TERVERIFIKASI dan mengommitnya di PR yang sama. Selama PR
  terbuka, `auto-update-release-bump.yml` memperbarui branch dari `main`, menjalankan ulang
  `pins --write --keep-baseline`, `check`, dan `check-release-manifest.py`, lalu mengommit pin yang
  berubah; konflik = ulangi `Prepare Release`. CI `enforce-versioning` juga menjalankan
  `release-plan.py check` pada setiap PR `release/*`, jadi pin basi tidak bisa lolos ke tag.
  `Prepare Release` mencatat baseline terverifikasi di berkas pin (`# baseline: vX.Y.Z`); `check`, `plan`,
  dan `pins --keep-baseline` membacanya kembali, sehingga rilis production yang terbit saat PR masih
  terbuka tidak menggeser plan di balik check yang sudah hijau. Baseline harus final, terjangkau, dan
  deployment `production`-nya success. Deployment pada ref `vX.Y.Z-rcN` dipetakan ke tag final di commit
  yang sama dan hanya dihitung bila GitHub Release sudah terbit; `bootstrap=true` (tag + image, tanpa
  deploy) tidak pernah menjadi baseline. Image baseline harus ada di registri.
  Workflow memakai `release-plan.py pins --write` (login GHCR + `deployments: read` sudah tersedia di
  runner); tidak ada lagi langkah menyalin artefak dari workflow lain. Berkas itu disalin APA ADANYA:
  daftar image yang dibangun ditentukan perencana, bukan perkiraan siapa pun tentang "hanya frontend yang
  berubah" (v0.1.7-rc1 menambah dua pin dengan tangan dan job `plan` menolak tag itu sebelum membangun
  apa pun). "Tidak bisa memverifikasi" (repo, token, API, login registri) adalah GALAT yang tidak menyentuh
  berkas; hanya catatan yang terbaca dan memang tak berisi rilis yang berhasil menulis `{}` (bangun semua)
  dengan sengaja. Penjaga `check-release-manifest.py` (job `enforce-versioning`, dan `--render` di job Helm)
  menuntut pin hanya ke tag final yang LEBIH LAMA dari tag produksi, rc staging dan tag produksi satu
  versi, dan render Helm yang hanya berubah di image yang dipin.
- Belum dikerjakan: verifikasi staging terskala (suite e2e yang terdampak saja). Staging tetap menjalankan
  suite penuh.

Prinsip yang ditegakkan (selain "Alur deploy WAJIB" di atas):

- **Build-once / promote-digest:** RC build digest D; prod pakai D identik, tanpa rebuild.
- **Tag IMMUTABLE, tak pernah dihapus:** tag final `vX.Y.Z` **dibuat oleh `promote.yml` setelah
  approval**, bukan didorong manual; tidak ada `push: tags` yang memicunya. GitHub Release baru terbit
  setelah prod terverifikasi. Gagal di prod = rollback otomatis + fix-forward dengan versi baru (tag final
  yang gagal dibiarkan tanpa Release).
- **Auto-rollback = YA; auto-bikin-stable = TIDAK.** Kegagalan uji staging/prod →
  `helm rollback` otomatis (deterministik). Tapi **menerbitkan stable baru WAJIB
  human-gate** (GitHub Environment required reviewers) — `simpel.kejaksaan.go.id`
  sistem pemerintah, jangan full-auto ke prod.
- **Grace/defer TIDAK di-hardcode** sebagai logika kalender stateful di CI. Conductor
  _attempt + notify_; sukses → artefak; gagal → tak ada artefak (defer alami). Retry =
  dispatch manual dalam masa toleransi.
- **Jalur hotfix off-cycle** WAJIB tetap ada (security tak menunggu triwulan).
- Lajur "nightly" kini hanya per-push (gerbang merge cepat); run malam komprehensif `ci.yml` sudah tidak ada
  (penuh hanya lewat `workflow_dispatch`). Lokal/CI saja (tanpa deploy namespace).

Prasyarat make-or-break: **Velero** (#50) terpasang; **disiplin migrasi expand/contract**
(#52 ✅) agar `helm rollback` tak butuh restore DB.

#### Produksi: yang berbeda dari staging dan KENAPA (install pertama, 2026-11-08)

Produksi belum pernah punya rilis Helm, jadi selisihnya dengan staging tak pernah diuji siapa pun.
Pemeriksaan pertama menemukan hal-hal yang akan menggagalkan hari pertama:

- **Gateway sendiri.** `simpelv2-gateway` dimiliki rilis Helm staging; chart produksi yang merender
  nama sama ditolak ("invalid ownership metadata"). Produksi memakai `simpelv2-prod-gateway`, host
  dipaku ke `simpel.kejaksaan.go.id`, TLS dari Secret `simpelv2-prod-tls` (DigiCert, dibuat operator —
  kunci privat tak lewat Helm). `hosts: ["*"]` dilarang.
- **Tabel rute = tabel staging.** Dulu produksi membawa salinan pra-F5 tanpa satu pun rute authenc
  (login mustahil). `infra/scripts/check-route-parity.py` (CI) menggagalkan PR bila keduanya menyimpang.
- **`promote.yml` meng-re-tag SEMUA image yang dibangun `release.yml`** — dulu 7 dari 9; `layanan-gateway`
  (sidecar simpelv1) dan `app-2026` tak punya tag final ⇒ pod ImagePullBackOff di produksi.
  `check-chart-release-images.py` kini membandingkan chart ↔ release ↔ promote.
- **Sisa pra-Helm** di `simpelv2-production` (34 objek bentrok nama dengan chart) dikosongkan oleh
  `infra/helm/cutover-production.sh` — daftarnya DITURUNKAN dari cluster, default dry-run, menolak
  bila ada rilis Helm atau PVC Bound. Ini satu-satunya `kubectl delete` yang diizinkan ke produksi.
- **Akun seed migrasi** (`admin`, NIP `199203142014031001` bersandi NIP itu sendiri) dimatikan oleh
  Job hook `authenc-bootstrap` (`authenc.bootstrapAdmin.enabled`), yang juga membuat administrator
  pertama. Dinyalakan hanya saat pemasangan produksi dari nol pada database kosong; sejak 2026-12-12 produksi
  yang sudah berjalan mematikannya, karena Job itu menimpa sandi akun pemilik pada setiap upgrade. Staging
  mematikannya karena fixture e2e memakai akun-akun itu.
- **`app-2026` dihapus** (chart, matrix rilis, CI, `monolith/APP-2026/`) atas perintah pemilik sistem.
- **Rehearsal produksi** (`RUNBOOK.md` §1.9) memasang profil produksi ke namespace buangan lewat Helm dan
  menghapusnya dengan `helm uninstall`. Itu satu-satunya pemakai `namespace.retain=false`; tanpanya Namespace
  tak ikut terhapus (`helm.sh/resource-policy: keep`). `check-namespace-retained.py` (CI) menolak opsi itu
  di `values-staging.yaml`/`values-production.yaml`.
- **SIMPEL v1 dihapus dari repo (2026-11-16)** atas keputusan pemilik sistem, beserta gateway sidecar-nya,
  `dbsimpelv1`, rute `/perlengkapan/simpel/v1`, dan job CI-nya; tak ada data yang perlu dimigrasi. Salinan lokal
  di `monolith/` (termasuk dump data asli) diabaikan git lewat `/monolith/` di `.gitignore`.
- **ServiceMonitor mati** (`monitoring.serviceMonitors.enabled: false`): CRD prometheus-operator tidak terpasang di
  klaster, dan merender objeknya menggagalkan `helm install` ("no matches for kind ServiceMonitor").
- **mTLS gRPC** (authenc, secreton, layanan-integrasi) — `backendConfig.grpcTls.enabled: true` di staging DAN
  produksi, `grpcAllowInsecure: "false"`. Dulu staging memakai opt-out `GRPC_ALLOW_INSECURE=true`, jadi jalur
  yang diwajibkan produksi (authenc & secreton MENOLAK start tanpa materi mTLS) tak pernah dijalankan siapa pun.
  PKI diterbitkan chart (`templates/secrets/grpc-pki.yaml`, sprig `genCA`/`genSignedCert`, dipakai-ulang lewat
  `lookup`); tiap workload hanya memasang sertifikat+kuncinya sendiri; klien memakai `lib_backend::grpc::client`
  (fail-closed: konfigurasi setengah-jadi atau `http://` dengan materi TLS ditolak saat start). Service port gRPC
  jadi `appProtocol: tls` (Envoy tak boleh mem-parse TLS sebagai HTTP/2). `check-grpc-tls-wiring.py` (CI) memeriksa
  lima titik itu dari hasil render. Rotasi: `RUNBOOK.md` §5.x.
- **Kunci JWT authenc = SATU untuk semua replika** (`templates/secrets/authenc-jwt.yaml`, Secret `authenc-jwt`, env
  `JWT_SECRET`). Tanpa itu tiap replika mengundi kuncinya sendiri: token satu replika ditolak yang lain
  (`Token validation failed` muncul-hilang) dan tiap restart mengakhiri semua sesi. Tak ada yang merah karena HPA
  staging bertahan di SATU replika — rc40 naik ke dua dan 20 dari 218 e2e gagal. authenc kini menolak start di
  `APP_ENVIRONMENT=staging|production` tanpa kunci; Secret ber-`resource-policy: keep` + `lookup` (upgrade tak merotasi).
  `check-authenc-jwt-wiring.py` (CI) memeriksanya dari render. Rotasi: `RUNBOOK.md` §5.y.
- **Aplikasi menunggu sidecar** (`proxy.istio.io/config: holdApplicationUntilProxyStarts`, `_helpers.tpl`): tanpa
  itu sambungan keluar pertama aplikasi ditolak (iptables sudah mengalihkan ke Envoy yang belum mendengar).
  Klien gRPC ke layanan lain dibangun **lazy** (`connect_lazy`), bukan `connect()` sekali-jadi: klien eager yang
  gagal saat boot membuat pod melayani tanpa klien seumur hidupnya.
- **Setiap pod klien postgres harus dicakup `allow-backend-to-postgres`** (`templates/network/policies.yaml`).
  `default-deny-ingress` menutup semua pod; yang terlewat tidak gagal dengan galat, koneksinya hanya MENUNGGU.
  Terjadi dua kali dari satu sebab: hook `db-create` (`component=database`) membuat `helm install` produksi habis
  waktu 600s, dan CronJob integrasi (`component=scheduler`) gagal ~10 detik tiap jadwal di staging tanpa sinyal merah
  (`lastSuccessfulTime` kosong). Pod/Job/CronJob baru yang memakai `DATABASE_URL`/`PG*`/`postgres-credentials`/`pg_isready`
  wajib dicakup salah satu peer `from` — `check-netpol-postgres-reach.py` (CI) menurunkannya dari render.
  Jalur yang MATI di staging (`dbCreateJob.enabled: false`) hanya teruji lewat rehearsal produksi (RUNBOOK §1.9).
- **Bentuk produksi ≠ bentuk staging di tiga tempat, dan e2e tak melihat satu pun** (ditemukan rehearsal produksi
  2026-11-09): (1) namespace **STRICT** vs PERMISSIVE — klien tanpa sidecar (authenc) ke server di mesh
  (layanan-integrasi:50051) melihat `UnknownIssuer` karena Envoy menjawab dengan CA Istio; pengecualian per-port di
  `mtls.portExceptions`. (2) **Job/CronJob wajib menyatakan `sidecar.istio.io/inject`** (cron default `false`): tanpa
  itu percobaan pertama bertabrakan dengan Envoy dan `backoffLimit: 1` menandai Job GAGAL walau selesai. (3) pod
  `component=scheduler` butuh egress 443 sendiri (`layanan-integrasi-scheduler-egress`); policy lama hanya memilih
  Deployment. `check-mesh-strict-reach.py` (CI) menurunkan (1) dan (2) dari render.

Dua kelas cacat lagi yang HANYA tampak di profil produksi, keduanya ditemukan saat SIMPEL v1 pertama kali
dinyalakan di rehearsal (2026-11-10), karena v1 tak pernah berjalan di profil itu: (a) **LimitRange menolak POD,
bukan Deployment** — init container `nginx-dirs` meminta 16Mi, minimum produksi 32Mi, jadi `simpelv1` hidup 0/3 tanpa
satu pun pod dan tanpa galat selain event `FailedCreate` pada ReplicaSet; staging tak punya LimitRange.
`check-limitrange-bounds.py` (CI) membaca batasnya dari render. (b) **Klaster produksi hanya DUA node**:
`podAntiAffinity: required` per host dengan 3 replika membuat pod ke-3 `Pending` selamanya, PDB `minAvailable: 2`
menutup semua gangguan, dan rolling update macet (maxUnavailable 25% dari 3 = 0). Pakai `preferred`; `required`
hanya bila replika ≤ jumlah node.

**Job yang gagal harus meninggalkan pod-nya — pod itulah log-nya** (rehearsal produksi rc47, 2026-11-11). Klaster
ini tak punya pengumpul log. `restartPolicy: OnFailure` membuat Job controller MENGHAPUS pod saat `backoffLimit`
habis (perilaku terdokumentasi, bukan bug): tiga sinkronisasi gagal, lalu `kubectl logs -l job-name=…` menjawab
"No resources found", `integrasi.api_log` 0 baris, `sync_status` tetap `pending`. `ttlSecondsAfterFinished` pendek
dan `failedJobsHistoryLimit: 0` berakibat sama. Wajib untuk SETIAP Job/CronJob: `restartPolicy: Never` (tiap
percobaan = pod sendiri yang tetap ada, fase Failed), riwayat gagal ≥ 1, TTL ≥ 86400 atau tak ditulis.
`check-failed-job-keeps-its-log.py` (CI) memeriksa setiap Job/CronJob di tiap render chart dan tiap manifest mentah
di `infra/helm/`.

Urutan lengkap: `infra/helm/RUNBOOK.md` §1.

### 4. Image Registry & Tag

- **Registry resmi**: `ghcr.io/analisaperlengkapan/simpel2/<service>`. Pull dengan k8s Secret `ghcr-pull` (docker-registry type) per namespace; PAT scope `read:packages`.
- **Tag**: WAJIB SemVer `vMAJOR.MINOR.PATCH` (mis. `v0.1.0`). DILARANG mutable tag (`latest`, `stag`, `prod`, kosong).
- **`imagePullPolicy`**: `IfNotPresent` di staging & production. **`Never` DILARANG** — bukan sekadar "di-deprecate".

**Dua lapis penegak (2026-08-18), karena satu lapis sebelumnya bocor:**

| Lapis | Menangkap | Tak bisa menangkap |
|---|---|---|
| `values.schema.json` (saat `helm lint`) | tag mutable di `global.imageTag` **dan** di `<komponen>.image.tag`; `pullPolicy: Never` di kedua tempat | literal yang di-hardcode di dalam template |
| `check-image-mutability.py` atas **rendered manifest** (`security.yml`) | semua di atas **plus** literal di template, image pihak ketiga, initContainer & sidecar | — |

Sebelum tanggal itu AGENTS ini mengklaim schema "reject mutable tag saat `helm lint`". Klaim itu
hanya benar untuk `global.imageTag`. Diuji dengan kenari: `--set authenc.image.tag=prod` dan
`--set global.imagePullPolicy=Never` **keduanya LOLOS** `helm lint` — `definitions.workload.image.tag`
tak punya `pattern` sama sekali, dan enum `pullPolicy` justru mendaftarkan `Never` sebagai nilai sah.
Schema kini menegakkan keduanya; pembedaan first-party vs upstream diturunkan dari bentuk yang sudah
dipakai chart (`image.name` = first-party ghcr ⇒ wajib semver; `image.repository` = upstream di-pin
apa adanya ⇒ `16-alpine` tetap sah).

> ⚠️ **Kenapa `Never` diperlakukan sekeras ini.** Namespace **`simpelv2-production` hari ini berjalan
> persis dengan pola terlarang itu** — `localhost:32000/...:prod` + `imagePullPolicy: Never`, warisan
> era `kubectl apply` pra-Helm (ia **tidak ada** di `helm list -A`). Akibatnya bukan teoretis: 8 dari 10
> workload di sana nol replica, dan root `simpel.kejaksaan.go.id` sudah **503 sekitar 30 hari**,
> sementara `/APP-2026` tetap 200 karena pod-nya kebetulan belum pernah kehilangan image-nya
> (Deployment+Service `app-2026` itu dihapus dari produksi pada 2026-11-08 atas perintah pemilik sistem,
> dan blok `app-2026` di chart, matrix rilis, dan `monolith/APP-2026/` ikut dihapus; kebutuhan pendataannya
> kini dilayani modul pakaian dinas).
> `Never` berarti kubelet tak pernah menarik; tag yang bisa bergerak berarti tak ada catatan isi mana
> yang seharusnya ada. Sekali image hilang dari disk node, pod itu **tak bisa dijadwalkan lagi DAN tak
> ada yang tahu apa yang harus dibangun ulang**. Pemulihannya = jalur F6 (deploy via Helm dari image
> ghcr ber-digest), bukan menambal namespace itu.

- **Klien postgres di job/initContainer** (`psql`/`pg_isready`) diturunkan dari
  `.Values.postgres.image` lewat helper `simpel.postgresClientImage` — sumber yang sama dengan
  server. Sebelumnya empat template menuliskan `postgres:15-alpine` sebagai literal sementara
  server-nya `16-alpine`; skew itu belum menggigit (keduanya hanya `psql`/`pg_isready`) tapi akan
  FATAL begitu ada job ber-`pg_dump`, yang menolak jalan bila server lebih baru daripada dirinya.
- **Build**: Tag git `v*.*.*` → `release.yml` GitHub Actions matrix build & push 6 image (portal, perlengkapan, authenc, layanan-integrasi, layanan-perlengkapan, secreton) dengan SBOM + provenance.
- **Image runner ARC** (`simpel2-arc-runner`) di luar matrix itu — ia bukan bagian rilis produk, tapi tetap dibangun CI (`arc-runner-image.yml`), **bukan tangan**. Tag diturunkan dari `infra/helm/arc/values-runner-set.yaml`; workflow menolak PR yang mengubah `runner-image/` tanpa menaikkan tag. Prosedur bump + alasan versinya kritis: `infra/helm/arc/README.md`. Image juga memanggang **toolchain Rust yang dipatok** (`/opt/rust-toolchain`) yang disalin `.github/actions/setup-rust` ke home pribadi tiap job (jalan mundur = memasang seperti dulu; `release.yml` memakai `baked-toolchain: 'false'`); versi/komponen/target dijaga `infra/scripts/check-rust-toolchain-pin.py`.

### 5. Profil Cargo untuk CI (hemat) vs rilis (penuh)

CI memakai dua profil di `Cargo.toml` root yang hanya ada supaya kompilasi murah. Tidak satu pun dipakai oleh
sesuatu yang dideploy.

| Profil | Dipakai oleh | Isi |
|---|---|---|
| `ci` | semua `cargo test` dan build sanity di `ci.yml` | turunan `dev`, opt-level 0, debuginfo `line-tables-only` |
| `e2e` | image e2e (`e2e-build-images`: kompilasi backend dan `trunk build` di dalam Dockerfile), di SEMUA pemicu `ci.yml` tanpa pengecualian | turunan **release** (panic abort, overflow-checks off) dengan opt-level 0, tanpa LTO |
| `release` | hanya `release.yml` dan `promote.yml` | tidak berubah: opt-level 3, LTO penuh |

- **Satu-satunya yang tetap release penuh** adalah kompilasi yang menghasilkan image/artefak yang dideploy ke
  staging dan produksi (`release.yml`, `promote.yml`). Di `ci.yml` tidak ada profil release atau dev sama sekali,
  pada pemicu apa pun (pull request, push `main`, `workflow_dispatch`). Tidak ada lagi run malam di `ci.yml`
  (keputusan pengguna): jaring "semua jalan sekali semalam" bagi salah klasifikasi `ci-scope` ikut hilang; gantinya
  `workflow_dispatch` pada `ci.yml` (selalu penuh, `ci-scope.py --full`). Kerusakan khusus-release (LTO, wasm-opt)
  kini baru terlihat saat `release.yml` membangun tag rc.
- Terukur pada build bersih `layanan-perlengkapan` (4 job, tanpa cache): build backend 750 detik menjadi 181 detik,
  kompilasi tes 740 detik menjadi 242 detik, WASM 696 detik menjadi 298 detik. Memori puncak tetap 2,5-4,8 GB.
- Crate kripto dan codec (argon2, bcrypt, blake2, sha2, ed25519, aws-lc, zip, image, ...) tetap teroptimasi di
  kedua profil: pada opt-level 0, hashing sandi puluhan kali lebih lambat dan login e2e kena batas waktu.
  `infra/scripts/check-ci-profiles.py` menjaga daftar itu sama, nyata di `Cargo.lock`, memastikan setiap pemilihan
  profil di `ci.yml` literal (`ci` atau `e2e`, tak ada pemilihan saat run), setiap `cargo test`/`cargo build` memakai
  `--profile`, semua Dockerfile berbawaan `ARG CARGO_PROFILE=release`, dan `release.yml` tidak menyebut profil hemat.
- Yang sengaja tidak diubah: `cargo check`/`clippy`/`cargo fix` (tak menghasilkan kode mesin, jadi opt-level tak
  berpengaruh), `cargo install` alat (trunk, cargo-audit, cargo-outdated: dikompilasi sekali dan di-cache),
  `docker-compose.build.yml` (pembantu manual untuk mendorong image, bukan CI).
- Image e2e tak pernah dideploy, jadi prinsip "build once, promote the same digest" hanya berlaku untuk image rilis.
  Layer profil `e2e` ada di cache registri `cache/<nama>-e2e:main`: ditulis HANYA oleh `ci-build-e2e-images.sh` pada
  push ke `main` yang mengubah manifest Cargo/Dockerfile/workflow (atau `refresh_cache`), diimpor hanya oleh skrip itu (tak ada job lain di
  `ci.yml` yang membaca atau menulis cache itu). `release.yml` tidak mengimpor dan tidak menulis cache apa pun. `check-image-build-scope.py` menjaga hal itu.
- Worker e2e: semua `docker run` Playwright di `ci.yml` menerima `E2E_WORKERS` dari variabel repositori yang sama
  dengan staging (`vars.E2E_WORKERS`, bawaan 1). Job e2e-perlengkapan menjalankan SEMUA proyeknya dalam satu
  pemanggilan Playwright (enam dari sebelas proyek hanya berisi satu berkas spek, jadi worker tak berguna bila tiap
  proyek dijalankan terpisah); `perlengkapan-admin-bantuan` otomatis menunggu proyek lain bila worker lebih dari 1.

## 🔐 Secret Management Zero-Trust (Secreton + Kubernetes Auth)

> **Source of truth produksi & staging**: `kv/<service>/...` di Secreton. **DILARANG** menyimpan secret di k8s Secret object atau `.env` di repo.

### Arsitektur (PR 3, default OFF, opt-in via `secretonAuth.enabled=true` di values)

- Setiap service punya **ServiceAccount** di namespace, dengan annotation `secreton.simpel.io/role: <name>`.
- Pod project SA token via `projected.serviceAccountToken` (audience `secreton`, TTL 3600s) ke `/var/run/secrets/tokens/secreton-token`.
- Service authenticate ke Secreton via `POST /v1/auth/kubernetes/login` dengan JWT projected token → terima Secreton client token (renewable).
- Service fetch secret pakai client token tsb dari path yang diizinkan policy (lihat `values.yaml` `secretonAuth.policies`).

### Bootstrap (sekali per environment)

1. Helm install dengan `secretonAuth.enabled=false` dulu (default).
2. Init Secreton lewat **REST**, bukan CLI (lihat kotak di bawah). Port-forward
   `svc/secreton 8200:8200`, lalu `POST /v1/sys/init` dengan
   `{"secret_shares":5,"secret_threshold":3}` → simpan `keys[]` + `root_token`
   **OFFLINE**; itu satu-satunya saat keduanya ada.
3. Unseal: `POST /v1/sys/unseal` `{"key":"<key>"}` × 3, sampai
   `GET /v1/sys/seal-status` melaporkan `"sealed": false`.
4. Migrasi `.env` ke Secreton: `SECRETON_TOKEN=<root> ./layanan/secreton/scripts/migrate-env-to-secreton.sh --env-file <path> --kv-prefix <prefix>`.
5. Bootstrap auth backend + role + policy: `SECRETON_TOKEN=<root> ./infra/helm/bootstrap-secreton.sh <staging|production>`.
6. Flip `secretonAuth.enabled=true` & `helm upgrade` → service mulai pakai SA token, k8s Secret `integration-secrets` di-deprecate.
7. Revoke root token: `./infra/helm/bootstrap-secreton.sh <env> --revoke-root`.

> ⚠️ **Tidak ada biner `secreton` di mana pun.** Dockerfile Secreton hanya
> membangun `api_server` (`cargo build -p secreton-api --bin api_server`) dan
> runtime stage hanya menyalin biner itu. Diverifikasi di pod staging yang
> hidup: isi `/app` cuma `api_server`, dan tak ada `secreton` di `PATH`. Semua
> baris `secreton operator …` / `secreton kv …` yang dulu ada di file ini,
> di `infra/helm/RUNBOOK.md`, dan di skill `secreton-ops` adalah **prosedur
> yang tak pernah dijalankan** — hasilnya `command not found`, dan itu
> memblokir bootstrap produksi (F6-A). Semua operasi Secreton lewat REST
> `:8200`; image-nya memang punya `curl` (dipakai healthcheck container).
> `infra/helm/bootstrap-secreton.sh` sudah memakai pola yang benar
> (port-forward + `curl /v1/...`) — ikuti pola itu.

### Yang masih k8s Secret (unavoidable)

- `ghcr-pull` (image pull) — kubelet butuh sebelum pod start.
- `simpelv2-tls-secret` di `istio-system` — Istio gateway baca dari k8s Secret.
- Bootstrap unseal keys → **TIDAK** disimpan di k8s; offline-only (password manager / KMS terpisah).

### Rotasi Secret Runtime (F2H 2H-B)

Tujuan: kredensial berputar **tanpa** secret statik berumur panjang, dan rotasi
tidak mematikan layanan.

- **Rust services (perlengkapan dulu, pola sama utk lainnya) — dynamic DB
  credentials (Vault-style lease).** Set env `SECRETON_DB_ROLE=<role>` (opsional
  `SECRETON_DB_TTL_SECONDS`) → saat start service memanggil
  `GenerateDatabaseCredentials` → bangun pool dari DSN dinamis. Background task
  memperpanjang lease (`RenewLease`) di **½ TTL**; perpanjangan menjaga role
  Postgres yang sama tetap valid sehingga pool jalan terus **tanpa swap** (tiap
  service memegang clone `Pool`, jadi hot-swap in-process = rewrite besar — sengaja
  dihindari). Di **batas rotasi keras** (max renewals tercapai / renew gagal)
  proses **exit** → Kubernetes restart pod → `main` ambil kredensial baru.
  **Prasyarat F6 (secreton-side):** `ConfigureDatabaseConnection` + `CreateDatabaseRole`
  untuk role tsb, lalu set `SECRETON_DB_ROLE` di `values.yaml` (`<svc>.env`).
  Tanpa `SECRETON_DB_ROLE` → tetap pakai `DATABASE_URL` statik (perilaku lama).

## 🛡️ Hardening Opt-in (default OFF)

Tiga kontrol berikut **sengaja mati secara default**: menyalakannya mengubah perilaku
runtime (CSP browser, mount volume, akses jaringan), jadi harus melewati alur
**staging → promote → production** seperti perubahan lain — nyalakan di
`values-staging.yaml`, verifikasi, baru `values-production.yaml`. Semuanya lewat
Helm; jangan `kubectl edit`.

### CSP `script-src` berbasis hash (`CSP_HASH_MODE`)

- **Masalah**: `script-src 'unsafe-inline'` membiarkan `<script>` sisipan apa pun
  berjalan. Trunk memang butuh skrip inline untuk boot WASM, tetapi yang dibutuhkan
  hanya skrip itu — bukan semua skrip.
- **Cara kerja**: saat build image, `infra/scripts/csp-script-hashes.py` menghitung
  SHA-256 tiap `<script>` inline di `dist/index.html` (nama berkas Trunk berhash
  konten, jadi hash berubah tiap build) → `/usr/share/nginx/csp-script-hashes.txt`.
  Bila `CSP_HASH_MODE=true`, entrypoint menulis `/tmp/csp-script-hashes.conf` dan
  nginx memakai hash itu menggantikan `'unsafe-inline'` (map `$csp_script_inline`).
  Tanpa berkas itu, CSP jatuh kembali ke `'unsafe-inline'`.
- **Nyalakan**: set env `CSP_HASH_MODE` = `"true"` pada `portal` dan/atau
  `perlengkapan` (`values.yaml`). Entrypoint **gagal keras** bila mode ini aktif
  tetapi berkas hash tak ada / `/tmp` tak bisa ditulis — bukan diam-diam kembali ke
  kebijakan longgar.
- **Verifikasi di staging**: buka portal dan perlengkapan, pastikan splash hilang
  dan WASM ter-mount; cek konsol browser bebas pelanggaran CSP; `curl -sI` harus
  menampilkan `script-src 'self' 'sha256-…' 'wasm-unsafe-eval'`.
- **Belum dicakup**: `style-src 'unsafe-inline'` tetap (atribut `style=` dipakai luas
  di komponen); `connect-src` tetap longgar (`ws: wss: https:`) pada nginx in-image.

### Penyimpanan dokumen (`layananPerlengkapan.persistence`)

- **Masalah**: tanpa `DOCUMENT_STORAGE_PATH`, dokumen unggahan (konsep SK, surat,
  lampiran) ditulis ke `/tmp/perlengkapan/docs` — emptyDir yang **hilang saat pod
  diganti dan tak terlihat oleh replika lain**, sementara tautannya sudah tersimpan
  di database. Dengan >1 replika, unduhan menjawab 500 `No such file or directory`
  pada replika yang tak menulisnya (terukur di staging rc32).
- **Nyalakan**: `layananPerlengkapan.persistence.enabled: true`. Membuat PVC
  `perlengkapan-documents` (`helm.sh/resource-policy: keep`, kelas dari
  `global.storageClass`), me-mount-nya, dan mengarahkan `DOCUMENT_STORAGE_PATH`.
  Staging **dan** produksi menyalakannya.
- **Mode akses = `ReadWriteMany`** (default chart). RWO hanya bisa dipasang pada satu
  node: dengan HPA replika kedua Pending dan `RollingUpdate` terjebak
  "Multi-Attach error"; menguncinya ke 1 replika + `Recreate` hanya menyembunyikan
  masalah dan membuat tiap deploy **downtime**. Longhorn menyajikan RWX lewat
  share-manager (NFS) ⇒ **setiap node wajib punya `nfs-common`**. Bila pod Pending
  di `ContainerCreating` dengan event `mount.nfs ... not found`, itulah sebabnya.
- **`accessModes` PVC tak dapat diubah** setelah dibuat. Klaim RWO lama
  (`perlengkapan-documents-pvc`, `resource-policy: keep`) TIDAK ikut berganti —
  itu sebabnya klaim RWX bernama baru. Hapus klaim lama setelah volume baru
  terverifikasi (isinya hanya berkas uji staging).
- **Bukti di staging**: replika didorong ke node berbeda (`podAntiAffinity: preferred`
  — bukan `required`: dengan 2 node, surge RollingUpdate membuat pod ke-3 tak punya
  tempat). Scheduler tak menjanjikan sebaran; catat node tiap replika di catatan
  rilis, dan anggap RWX lintas-node belum terbukti bila keduanya jatuh di satu node.
- **Ukuran**: staging 5Gi, produksi 20Gi (`longhorn-retain`). Belum ada angka
  pemakaian nyata; volume Longhorn dapat diperluas tanpa dibuat ulang.
- PVC ikut Velero FS backup (bukan scratch).

### Allowlist API IAM (`istio.iamAllowlist`)

- **Masalah**: `/api/v1/iam/*` (kelola pengguna, peran, reset MFA, klien OAuth) dan
  `/api/v1/perlengkapan/iam/*` (buat pengguna, cari pegawai; diteruskan ke Authenc)
  terjangkau dari seluruh jaringan yang bisa mencapai gateway; satu-satunya pagar
  adalah kredensial `admin`.
- **Nyalakan**: `istio.iamAllowlist.enabled: true` + `cidrs: [...]` (jaringan
  admin/VPN). Merender `AuthorizationPolicy` DENY di ingress gateway untuk path IAM
  saja; `cidrs` kosong saat enabled ⇒ render **gagal** (mencegah mengunci semua orang).
- **Wajib diverifikasi**: `remoteIpBlocks` memakai IP klien asli, benar hanya bila
  gateway dipasang dengan `externalTrafficPolicy: Local` atau `numTrustedProxies`
  yang sesuai. Uji dari luar CIDR di staging — harus `403`.
- mTLS: `mtls.mode` sudah berupa nilai Helm (`PERMISSIVE` default; `STRICT` di
  production setelah semua workload ber-sidecar).

## 🔒 TLS Certificate (DigiCert)

- **Source**: Sertifikat DigiCert untuk `simpel.kejaksaan.go.id` disimpan di luar repo (private, oleh tim SecOps).
- **Apply ke cluster**:

  ```bash
  kubectl -n istio-system create secret tls simpelv2-tls-secret \
    --cert=/path/to/digicert-fullchain.pem \
    --key=/path/to/private-key.pem \
    --dry-run=client -o yaml | kubectl apply -f -
  ```

- **Verifikasi sebelum apply**:

  ```bash
  openssl x509 -in /path/to/digicert-fullchain.pem -noout -subject -issuer -dates
  ```

- **Rotation**: Re-apply secret dengan PEM baru (Istio gateway pickup hot-reload via SDS, tidak perlu restart pod). Reminder rotate H-30 sebelum expire.
- **Staging**: pakai self-signed atau biarkan plain HTTP via `10.1.7.121` (httpsRedirect: false di gateway).

## ⏰ CronJob Schedule (layanan-integrasi)

`layanan-integrasi` punya **gRPC server** (Deployment, selalu jalan) + **scheduler binary** yang dipanggil per-provider via K8s CronJob:

| Provider | Schedule | Time Zone | Staging | Production |
|----------|----------|-----------|---------|------------|
| **SIMAN** | `0 4 * * 0` (Minggu 04:00 WIB) | Asia/Jakarta | `suspend: true` | `suspend: false` |
| **MySIMKARI** | `0 */6 * * *` (tiap 6 jam) | Asia/Jakarta | `suspend: true` | `suspend: false` |
| **MonSAKTI** | `0 3 * * *` (tiap hari 03:00 WIB) | Asia/Jakarta | `suspend: true` | `suspend: false` |

**Alasan suspend di staging**: rate-limit token API eksternal yang dipakai bersama dengan production scheduler. Penarikan data di staging dilakukan **manual** untuk testing:

```bash
kubectl -n simpelv2-staging create job --from=cronjob/layanan-integrasi-mysimkari manual-$(date +%s)
kubectl -n simpelv2-staging logs job/manual-XXXX --tail=200
```

**Status keluar proses = satu-satunya sinyal CronJob.** Job controller hanya melihat kode keluar binary: `Complete`
→ `lastSuccessfulTime` maju, `Failed` → terlihat. `scheduler --source X` dulu mencatat `❌ Manual sync failed` lalu
`return Ok(())`, jadi sinkronisasi yang tak pernah berhasil (token kedaluwarsa, API mati, URL salah) tetap `Complete`
tanpa satu pun sinyal merah (ditemukan 2026-11-09 di rehearsal produksi). Binary apa pun yang dijalankan CronJob WAJIB
keluar non-nol saat kerjanya gagal; `layanan/integrasi/tests/scheduler_exit_status.rs` menjalankan binary sungguhan.
Akibatnya `backoffLimit: 1` mengulang SATU kali: gagal = paling banyak dua panggilan API per jadwal (lihat RUNBOOK §9.4
bila rate-limit).

Loop yang **melanjutkan** setelah satu item gagal (10 kategori SIMAN, sampel pegawai MySIMKARI) tetap menyelesaikan
semua item supaya satu yang buruk tak menyembunyikan sisanya, tetapi RUN gagal bila ada satu item pun yang gagal
(`fail_if_any` di `layanan/integrasi/src/scheduler.rs`). Cukup `warn!` lalu `Ok(())` pernah membuat Job `siman` berakhir
`Complete` dengan 10 dari 10 kategori gagal (rehearsal rc43). Perilaku ini belum diuji terhadap API asli: bila satu
kategori SIMAN sah mengembalikan galat tiap run, cron akan merah terus, dan itu harus diputuskan (tangani kategorinya,
jangan kembalikan `Ok(())` secara buta).

Override schedule per-env di `values-staging.yaml` / `values-production.yaml`:

```yaml
layananIntegrasi:
  cronjobs:
    siman:     { suspend: false, schedule: "0 4 * * 0" }
    mysimkari: { suspend: false }
    monsakti:  { suspend: false }
```

## ⚠️ Aturan AI untuk Operasi Infrastruktur

❌ **DON'T:**

- Tambahkan secret sensitif sebagai plaintext ke `values.yaml` mana pun yang akan di-commit. **Migrasi ke Secreton** (lihat section "Secret Management Zero-Trust").
- Edit chart lewat `kubectl edit` di cluster. Lakukan perubahan di `values-*.yaml` lalu `helm upgrade`.
- Buat manifest plain YAML baru di luar chart (mis. `kubectl apply -f foo.yaml`). Pendekatan plain-yaml/standalone sudah dihapus saat migrasi dari Kustomize.
- Hardcode tag image di template; set lewat `global.imageTag` atau `<komponen>.image.tag`.
- **Pakai mutable image tag** (`latest`, `stag`, `prod`, kosong) **atau `imagePullPolicy: Never`.** Ditolak dua lapis: `values.schema.json` saat `helm lint`, dan `check-image-mutability.py` atas rendered manifest di `security.yml`. Kombinasi keduanya = pod yang tak bisa dipulihkan; lihat "Image Registry & Tag" untuk apa yang sedang terjadi di `simpelv2-production`.
- **Loloskan temuan `kube-linter`.** Job `Helm Lint & kube-linter` (`security.yml`) = **BLOCKING** (di set `BLOCKING` Security Summary, path-gated `infra/helm/**`): `helm lint` + `kube-linter` atas rendered manifest (staging+production) WAJIB 0 temuan. Tiap workload WAJIB liveness+readiness (boot-lambat → startupProbe via `_probes.tpl`+values), `resources.requests/limits`, securityContext non-root + `readOnlyRootFilesystem` (scratch via emptyDir) + drop ALL caps + seccomp, PDB ber-`unhealthyPodEvictionPolicy`, anti-affinity (soft di single-node), tanpa mutable tag. **False-positive di-suppress per-objek** via annotation `ignore-check.kube-linter.io/<check>: "alasan"` di template (BUKAN blanket `exclude` di `infra/lint/.kube-linter.yaml`). Cek lokal: `helm template … | kube-linter lint`.
- **Pakai k8s Secret untuk APP_KEY / token API** saat `secretonAuth.enabled=true`. Secret production WAJIB dari Secreton.
- **Deploy langsung ke production tanpa lewat staging.** Patuhi alur staging → promote → production (lihat "Pemisahan Lingkungan" → "Alur deploy WAJIB").
- **Taruh penjaga di atas hal yang ia jaga.** Setiap workflow di repo ini `runs-on: arc-simpel`, jadi apa pun yang memantau kesehatan CI harus `runs-on: ubuntu-latest` — kalau tidak, ia mati bersama yang dipantaunya dan diam. Insiden 2026-08-10: runner yang di-deprecate mengunci ARC, job hanya menggantung `queued` (tak pernah merah — `required_status_checks` tak bisa menilai check yang tak pernah mulai), dan CI mati **4 hari tanpa satu pun indikator**. Berlaku sama untuk `ci-heartbeat.yml` dan `arc-runner-image.yml`.
- **Anggap kredensial yang hanya dipakai saat cache-miss sebagai teruji.** `imagePullPolicy: IfNotPresent` berarti `imagePullSecrets` hanya benar-benar dijalankan sekali, saat image pertama mendarat di node. Kredensial yang kedaluwarsa setelah itu tak terlihat sampai bump image berikutnya — lalu SEMUA runner `ImagePullBackOff` sekaligus, tepat di tengah pemulihan. Bila sebuah paket boleh publik (image tanpa kode SIMPel), lebih baik publik daripada memelihara PAT yang tak pernah diuji.

✅ **DO:**

- `./infra/helm/deploy.sh staging template` sebelum `install` untuk meninjau diff.
- `./infra/helm/deploy.sh staging diff` (helm-diff plugin) sebelum apply ke production.
- Patuhi label standar Kubernetes (`app.kubernetes.io/{name,component,part-of,managed-by,version,environment}`); chart `simpel` sudah meng-injectnya via `_helpers.tpl`.
- `helm rollback simpel -n simpelv2-<env>` saat regresi.
- Jalankan `bootstrap-secreton.sh` SEKALI per env saat fresh deploy (sebelum flip `secretonAuth.enabled=true`).
- Pakai semver tag (`v0.1.0`, `v1.2.3-rc1`); release via tag `git push origin v<MAJOR>.<MINOR>.<PATCH>` → trigger `release.yml`.

## 📋 Common Tasks

### 1. Deploy ke environment microk8s baru

Prerequisite di host: microk8s ≥ 1.30, kubectl alias, snap `helm`,
plugin `helm-diff`.

```bash
# 1. Enable addons (dns/storage/istio/metallb/longhorn cukup untuk staging)
microk8s enable dns storage istio metallb:10.64.140.43-10.64.140.49

# 2. MetalLB pre-bootstrap (chart-driven, idempoten)
./infra/helm/deploy.sh staging metallb-install

# 3. Helm install — values-staging.yaml dengan `secretonAuth.enabled=false`
#    untuk first boot (bootstrap loop)
#
#    SIMPEL_HELM_WAIT=false WAJIB di langkah ini: Secreton lahir SEALED dan tak
#    pernah Ready sampai langkah 5 meng-unseal-nya, jadi install yang menunggu
#    kesiapan pasti timeout — lalu membatalkan rilis yang justru dibutuhkan
#    unseal itu. Urutan di bawah mustahil dijalankan tanpa flag ini.
./infra/helm/deploy.sh staging template     # ← review dulu
SIMPEL_HELM_WAIT=false ./infra/helm/deploy.sh staging install

# 4. Tunggu sampai pods selain secreton Ready (secreton tetap sealed di sini)
kubectl -n simpelv2-staging get pods -w

# 5. Bootstrap Secreton (init + unseal + K8s auth + seed KV)
./infra/helm/bootstrap-secreton.sh staging

# 6. Flip `secretonAuth.enabled=true` di values-staging.yaml lalu upgrade
#    (di sini `--wait` sudah benar: semuanya seharusnya bisa Ready. Default
#    timeout 20m; naikkan dgn SIMPEL_HELM_TIMEOUT bila image belum ter-cache.)
./infra/helm/deploy.sh staging upgrade

# 7. Verify zero-trust: pods restart, log "fetched secret from secreton"
kubectl -n simpelv2-staging logs deploy/layanan-perlengkapan | grep -i secreton
```

Production identik kecuali: backup 5 Shamir share **dulu** ke 5 lokasi
terpisah sebelum `bootstrap-secreton.sh` dijalankan; revoke root
token hanya setelah konfirmasi unseal share tersimpan dengan benar.

### 2. Rollback Helm release

```bash
# Lihat history:
helm history simpel -n simpelv2-staging

# Rollback ke revision tertentu (nilai dari history --output table):
helm rollback simpel <revision> -n simpelv2-staging --wait

# Atau ke previous revision saja:
helm rollback simpel -n simpelv2-staging --wait
```

CronJob, scheduler, dan StatefulSet (`secreton`, `postgres`) di-roll
dengan PVC tetap utuh — rollback tidak menghapus data, hanya
mengembalikan spek manifest.

#### 🔒 Migrasi WAJIB expand/contract (agar `helm rollback` aman tanpa restore DB)

> **Prinsip (F-REL):** **app rollback = `helm rollback`** (revisi N→N-1);
> **DB restore = LAST RESORT manual** (Velero / `pg_dump`, human-gated). Agar
> rollback aplikasi **tak pernah** butuh restore DB, **setiap migrasi WAJIB
> expand/contract** — additive & backward-compatible dalam satu rilis.

- **Expand dulu (rilis ini):** hanya perubahan **aditif & kompatibel-mundur** —
  `ADD COLUMN` nullable / ber-default, tabel/index baru, `CREATE … IF NOT EXISTS`.
  Kode versi LAMA (target rollback) **harus tetap jalan** di atas skema BARU.
- **Contract nanti (rilis BERIKUTNYA):** perubahan destruktif (`DROP COLUMN`,
  `NOT NULL`, rename, `DROP TABLE`) hanya **setelah** versi yang masih memakainya
  tak lagi di-deploy/di-rollback-able. Pisahkan minimal satu rilis.
- **DILARANG** menggabung expand+contract destruktif dalam rilis yang sama —
  itu membuat `helm rollback` butuh restore DB (= jalur kehilangan data).
- **Rename = 3 langkah lintas-rilis:** (1) add kolom baru + dual-write; (2)
  backfill + baca kolom baru; (3) drop kolom lama. Bukan `ALTER … RENAME` sekali jalan.
- **Migrasi idempotent + reversibel-secara-data:** hook `*-migrate-job.yaml` boleh
  jalan ulang; jangan ada operasi yang merusak saat re-run. **Lifecycle-nya
  `post-install,pre-upgrade`** — post- saat install pertama (postgres baru ada
  setelah fase pre-install), pre- saat upgrade (skema WAJIB mendarat sebelum pod
  baru rollout). Baris ini sempat benar sementara chart-nya `post-upgrade`;
  disamakan 2026-08-26.
- Konsekuensi: pada rollback app, **JANGAN** rollback DB. Skema BARU (aditif)
  tetap kompatibel dengan kode LAMA. Restore DB hanya bila migrasi melanggar aturan
  ini (insiden) — gunakan Velero/`pg_dump` terbaru, dengan human gate.
- Aturan **authoring** migrasi (file `V###`/baseline, no-ALTER-after-merge,
  search_path, penamaan) ada di Skill `add-backend-feature` + `layanan/AGENTS.md`.

### 3. Update values tanpa restart workload yang tidak butuh

Default `helm upgrade` me-rolling-restart semua Deployment yang
manifest-nya berubah. Untuk perubahan **ConfigMap saja** (mis. update
log level, feature flag) yang sudah punya hot-reload, hindari restart
dengan template hook eksplisit:

```yaml
# Di template Deployment, hapus checksum annotation untuk komponen yang
# punya reload:
metadata:
  annotations:
    # checksum/config: {{ include (print $.Template.BasePath "/configmap.yaml") . | sha256sum }}
```

Hapus baris ini supaya ubah ConfigMap tidak men-trigger pod hash
mismatch. Lebih aman: simpan dynamic config di Secreton dan baca via
client polling (`SecretonClient::get_secret`) — pod tidak perlu
restart sama sekali.

### 4. Debug pod yang gagal start setelah deploy

```bash
# Step 1: lihat events scheduler-level (image pull, OOM, dll)
kubectl -n simpelv2-<env> describe pod <pod-name> | tail -40

# Step 2: log init container (kebanyakan masalah di sini — migration)
kubectl -n simpelv2-<env> logs <pod-name> -c <init-container-name>

# Step 3: main container
kubectl -n simpelv2-<env> logs <pod-name>

# Step 4: jika layanan gagal karena Secreton sealed, unseal dulu
# (REST — tak ada CLI di image):
kubectl -n simpelv2-<env> port-forward svc/secreton 8200:8200 &
curl -fsS -X POST http://127.0.0.1:8200/v1/sys/unseal \
  -H 'Content-Type: application/json' -d '{"key":"<unseal-key>"}' | jq -r '.sealed'
```
