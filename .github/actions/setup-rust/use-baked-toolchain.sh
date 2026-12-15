#!/usr/bin/env bash
# Use the Rust toolchain that is already inside the runner image instead of
# downloading it again in every job.
#
# Why this exists: ARC runners are ephemeral and the image had no Rust, so every
# job ran rustup-init + `rustup toolchain install` over a slow link (measured on
# run 49557147097: 40 minutes of job time on the toolchain install and 7 more on
# the rustup bootstrap, out of 293). The image (infra/helm/arc/runner-image) now
# carries the pinned toolchain under /opt/rust-toolchain, root-owned and never on
# PATH.
#
# What this script does: copy that tree into the job's PRIVATE RUSTUP_HOME and
# CARGO_HOME (the per-job isolation in action.yml stays exactly as it was: a job
# never writes to anything another job can see), select the toolchain, and check
# that what the job asked for is really there.
#
# This is an accelerator, never a gate. ANY doubt (no baked toolchain, another
# version, a missing component or target, a copy that fails, a compiler that does
# not run) ends in `used=false` with the job's Rust home wiped, and action.yml then
# installs the toolchain the old way. A stale or missing image therefore costs
# time, never a red build.
#
# Inputs (environment): TOOLCHAIN, TARGETS, COMPONENTS (comma/space separated),
# CARGO_HOME, RUSTUP_HOME (the per-job ones). Optional: SIMPEL_BAKED_RUST_HOME
# (default /opt/rust-toolchain; the tests point it at a fake tree).
# Outputs: `used=true|false` on $GITHUB_OUTPUT.
set -uo pipefail

BAKED="${SIMPEL_BAKED_RUST_HOME:-/opt/rust-toolchain}"
GITHUB_OUTPUT="${GITHUB_OUTPUT:-/dev/null}"
GITHUB_ENV="${GITHUB_ENV:-/dev/null}"

: "${TOOLCHAIN:?TOOLCHAIN is required}"
: "${CARGO_HOME:?CARGO_HOME is required}"
: "${RUSTUP_HOME:?RUSTUP_HOME is required}"

fallback() {
  echo "::notice::baked Rust toolchain not used ($1); installing ${TOOLCHAIN} the usual way"
  # Leave the exact state action.yml created: empty, private, ready for rustup.
  rm -rf "$CARGO_HOME" "$RUSTUP_HOME"
  mkdir -p "$CARGO_HOME/bin" "$RUSTUP_HOME"
  echo "used=false" >> "$GITHUB_OUTPUT"
  exit 0
}

# One word per line, ALWAYS newline-terminated: `read` drops an unterminated last line,
# which silently skipped the last component/target of the list.
split_words() { printf '%s\n' "${1:-}" | sed 's/[,[:space:]][,[:space:]]*/\n/g' | sed '/^$/d'; }

[ -f "$BAKED/MANIFEST" ] || fallback "no ${BAKED}/MANIFEST in this image"
[ -d "$BAKED/rustup/toolchains" ] && [ -d "$BAKED/cargo/bin" ] || fallback "${BAKED} is incomplete"

baked_version="$(sed -n 's/^toolchain=//p' "$BAKED/MANIFEST" | head -1)"
[ -n "$baked_version" ] || fallback "MANIFEST has no toolchain line"
[ "$baked_version" = "$TOOLCHAIN" ] || fallback "image has ${baked_version}, job wants ${TOOLCHAIN}"

start="$(date +%s)"
rm -rf "$CARGO_HOME" "$RUSTUP_HOME"
mkdir -p "$CARGO_HOME" "$RUSTUP_HOME"
# -a keeps the rustup proxy links (cargo, rustc, ... -> rustup) as links. Ownership
# cannot be preserved by an unprivileged user and is not wanted: the copy belongs to
# the job user, so rustup can update it if it ever has to.
cp -a "$BAKED/rustup/." "$RUSTUP_HOME/" || fallback "copying the rustup home failed"
cp -a "$BAKED/cargo/." "$CARGO_HOME/" || fallback "copying the cargo home failed"

export PATH="$CARGO_HOME/bin:$PATH"
rustup default "$TOOLCHAIN" >/dev/null 2>&1 || fallback "rustup could not select ${TOOLCHAIN}"

# Verify against what is actually installed, not against the MANIFEST's say-so.
rustc --version >/dev/null 2>&1 || fallback "rustc does not run"
cargo --version >/dev/null 2>&1 || fallback "cargo does not run"
actual="$(rustc --version | awk '{print $2}')"
[ "$actual" = "$TOOLCHAIN" ] || fallback "rustc reports ${actual}, not ${TOOLCHAIN}"

host="$(rustc -vV | sed -n 's/^host: //p')"
installed_components="$(rustup component list --installed --toolchain "$TOOLCHAIN" 2>/dev/null)" \
  || fallback "could not list installed components"
installed_targets="$(rustup target list --installed --toolchain "$TOOLCHAIN" 2>/dev/null)" \
  || fallback "could not list installed targets"

while IFS= read -r component; do
  # rustup lists `clippy-<host>` / `rustfmt-<host>` with the triple, but `rust-src`
  # without it; accept either spelling.
  printf '%s\n' "$installed_components" | grep -qx -- "${component}-${host}" \
    || printf '%s\n' "$installed_components" | grep -qx -- "$component" \
    || fallback "component ${component} is not in the image"
done < <(split_words "${COMPONENTS:-}")

while IFS= read -r target; do
  printf '%s\n' "$installed_targets" | grep -qx -- "$target" \
    || fallback "target ${target} is not in the image"
done < <(split_words "${TARGETS:-}")

# What dtolnay/rust-toolchain exports after an install; the rest of that action is
# version-specific workarounds for cargo older than 1.72.
if [ -z "${CARGO_INCREMENTAL+set}" ]; then echo "CARGO_INCREMENTAL=0" >> "$GITHUB_ENV"; fi
if [ -z "${CARGO_TERM_COLOR+set}" ]; then echo "CARGO_TERM_COLOR=always" >> "$GITHUB_ENV"; fi

echo "used=true" >> "$GITHUB_OUTPUT"
echo "::notice::baked Rust toolchain ${TOOLCHAIN} copied into the job in $(( $(date +%s) - start ))s (no download)"
