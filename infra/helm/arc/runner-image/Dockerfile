# Custom ARC runner image untuk simpel2.
# Image actions-runner resmi minimal (tanpa C toolchain) → build Rust gagal
# `linker cc not found`. Tambahkan toolchain build yang dibutuhkan workspace
# (tonic/prost→protoc, aws-lc-sys→cmake/clang, openssl-sys→libssl-dev/pkg-config).
#
# ⚠️ VERSI BASE INI WAJIB DIJAGA TETAP BARU — ia bukan sekadar preferensi.
# GitHub men-deprecate rilis runner lama. Runner yang sudah lewat batas keluar
# dengan **exit code 7**, dan ARC menerjemahkan itu jadi kaskade yang MEMATIKAN
# SELURUH CI, bukan sekadar satu job gagal:
#
#   exit 7 → EphemeralRunner.phase=Outdated → EphemeralRunnerSet.phase=Outdated
#          → AutoscalingRunnerSet.phase=Outdated
#
# Fase terakhir itu **terkunci**: di controller 0.14.2, `outdated` dibaca dari
# status di awal Reconcile, lalu blok `if outdated` merobohkan listener + ERS +
# runner scale set dan `return` sebelum baris yang mengembalikannya ke `Running`.
# Satu-satunya jalan keluar adalah perubahan spec ARS (hash berubah → phase
# direset ke `Pending`) — jadi bump versi di sini sekaligus obat kaskadenya.
#
# Gejalanya menipu: job hanya menggantung `queued`, TIDAK merah, dan GitHub
# membatalkannya diam-diam di jam ke-24 sehingga terbaca seperti dibatalkan
# manusia. INSIDEN NYATA (2×, dan ia berulang ±tiap 3 bulan):
#   - 2.334.0 di-deprecate 2026-08-10 → CI mati total 4 hari tanpa indikator merah.
#   - 2.336.0 di-deprecate 2026-11-05 13:39 UTC → CI mati lagi; ARS `Outdated`,
#     tak ada listener/ERS/runner. ci-heartbeat sudah merah, tetapi tak ada yang
#     membacanya sampai PR lain tak kunjung mendapat check.
# Ruleset `main` mewajibkan `CI Summary` + `Security Summary` (keduanya
# `arc-simpel`) dan tak punya bypass: saat CI mati, TAK ADA PR yang bisa merge,
# termasuk PR yang memperbaikinya. Karena itu image ini dibangun di GitHub-hosted
# (`arc-runner-image.yml`, `workflow_dispatch`), dan obatnya (bump tag ARS lewat
# Helm) tak boleh menunggu merge. Lihat `README.md` di direktori ini.
FROM ghcr.io/actions/actions-runner:2.338.2

USER root
RUN apt-get update && apt-get install -y --no-install-recommends \
      build-essential \
      pkg-config \
      protobuf-compiler \
      libssl-dev \
      cmake \
      clang \
      libclang-dev \
      perl \
      curl wget git unzip xz-utils jq file ca-certificates \
 && rm -rf /var/lib/apt/lists/*

# Toolchain Rust yang dipatok, dipanggang ke image (/opt/rust-toolchain).
#
# Runner ARC efemeral dan image ini dulu tak punya Rust, jadi SETIAP job Rust
# mengunduh rustup + toolchain + komponen + target lewat jaringan yang lambat
# (~0,6 MB/s dari runner): pada run CI 49557147097 langkah itu memakan 47 dari 293
# menit-job, belum termasuk 109 menit pemulihan cache Swatinem. Sekarang aksi
# `.github/actions/setup-rust` menyalin pohon ini ke RUSTUP_HOME/CARGO_HOME PRIBADI
# milik job (isolasi per-job tidak berubah) dan hanya memasang yang kurang.
#
# Pohon ini milik root dan TIDAK ada di PATH: job berjalan sebagai `runner`, jadi
# tak ada job yang bisa mengubahnya; yang ia ubah hanyalah salinannya sendiri.
# Rilis (release.yml, promote.yml) tetap memasang toolchain-nya sendiri
# (`baked-toolchain: 'false'`): yang dikirim ke produksi tidak dibangun dengan
# toolchain yang datang dari image runner.
#
# Versi, komponen, dan target HARUS cocok dengan `toolchain` default aksi dan dengan
# semua `components:`/`targets:` literal di workflow; `check-rust-toolchain-pin.py`
# menegakkannya di CI. Kalau tak cocok aksi tetap jalan (memasang yang kurang),
# hanya lebih lambat.
#
# rustup-init diverifikasi sha256-nya; komponen toolchain-nya diverifikasi rustup
# terhadap manifest kanal lewat HTTPS, sama seperti yang selama ini terjadi di
# setiap job. Menaikkan versi = ubah ARG di sini DAN default `toolchain` aksi,
# lalu naikkan tag image di values-runner-set.yaml.
ARG RUST_TOOLCHAIN=1.97.1
ARG RUST_COMPONENTS="clippy rustfmt"
ARG RUST_TARGETS="wasm32-unknown-unknown"
ARG RUSTUP_VERSION=1.28.2
ARG RUSTUP_INIT_SHA256=20a06e644b0d9bd2fbdbfd52d42540bdde820ea7df86e92e533c073da0cdd43c
RUN set -eux; \
    export RUSTUP_HOME=/opt/rust-toolchain/rustup CARGO_HOME=/opt/rust-toolchain/cargo; \
    curl --proto '=https' --tlsv1.2 -fsSL \
      "https://static.rust-lang.org/rustup/archive/${RUSTUP_VERSION}/x86_64-unknown-linux-gnu/rustup-init" \
      -o /tmp/rustup-init; \
    echo "${RUSTUP_INIT_SHA256}  /tmp/rustup-init" | sha256sum -c -; \
    chmod 0755 /tmp/rustup-init; \
    args=""; \
    for c in ${RUST_COMPONENTS}; do args="${args} -c ${c}"; done; \
    for t in ${RUST_TARGETS}; do args="${args} -t ${t}"; done; \
    /tmp/rustup-init -y --no-modify-path --profile minimal \
      --default-toolchain "${RUST_TOOLCHAIN}" ${args}; \
    rm -f /tmp/rustup-init; \
    PATH="${CARGO_HOME}/bin:${PATH}"; \
    rustc --version; cargo --version; \
    test "$(rustc --version | awk '{print $2}')" = "${RUST_TOOLCHAIN}"; \
    for c in ${RUST_COMPONENTS}; do \
      rustup component list --installed | grep -q "^${c}-"; \
    done; \
    for t in ${RUST_TARGETS}; do \
      rustup target list --installed | grep -qx "${t}"; \
    done; \
    { echo "toolchain=${RUST_TOOLCHAIN}"; \
      echo "components=${RUST_COMPONENTS}"; \
      echo "targets=${RUST_TARGETS}"; \
      echo "rustc=$(rustc -vV | sed -n 's/^commit-hash: //p')"; \
    } > /opt/rust-toolchain/MANIFEST; \
    cat /opt/rust-toolchain/MANIFEST; \
    rm -rf "${CARGO_HOME}/registry" "${CARGO_HOME}/git" "${RUSTUP_HOME}/downloads" "${RUSTUP_HOME}/tmp"

# Docker Compose v2 sebagai CLI plugin (#48).
#
# Sebelum ini, TUJUH job di ci.yml masing-masing mengunduh biner yang sama ke
# `$HOME/.docker/cli-plugins` sebelum bisa memakainya. Artinya tujuh unduhan
# GitHub Releases per run, tujuh peluang gagal karena jaringan, dan tujuh tempat
# yang harus diingat saat versinya naik — sementara image runner-nya sendiri,
# yang HANYA dibangun ulang saat berubah, adalah tempat yang tepat untuk itu.
#
# Dipasang ke path plugin SISTEM (bukan $HOME) supaya berlaku untuk user mana
# pun yang menjalankan job. Versi dipertahankan persis seperti yang selama ini
# diunduh ci.yml (v2.32.4) agar perubahan ini murni "pindah tempat", bukan
# sekaligus naik versi; menaikkannya kini cukup satu baris di sini.
#
# Checksum diverifikasi: unduhan tak-terverifikasi di dalam image CI = jalur
# supply-chain yang diam-diam dipercaya oleh setiap job.
ARG COMPOSE_VERSION=v2.32.4
ARG COMPOSE_SHA256=ed1917fb54db184192ea9d0717bcd59e3662ea79db48bff36d3475516c480a6b
RUN set -eux; \
    mkdir -p /usr/local/lib/docker/cli-plugins; \
    curl -fsSL \
      "https://github.com/docker/compose/releases/download/${COMPOSE_VERSION}/docker-compose-linux-x86_64" \
      -o /usr/local/lib/docker/cli-plugins/docker-compose; \
    echo "${COMPOSE_SHA256}  /usr/local/lib/docker/cli-plugins/docker-compose" | sha256sum -c -; \
    chmod 0755 /usr/local/lib/docker/cli-plugins/docker-compose; \
    /usr/local/lib/docker/cli-plugins/docker-compose version

USER runner
