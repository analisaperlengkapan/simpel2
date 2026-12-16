#!/usr/bin/env bash
# Tests for run-e2e-checked.sh with a fake `docker` standing in for the runner.
set -uo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
SCRIPT="$HERE/run-e2e-checked.sh"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
mkdir -p "$WORK/bin"
cat > "$WORK/bin/docker" <<'FAKE'
#!/usr/bin/env bash
# `docker run ... <image> npx playwright test --list` or the real run, told apart by the arguments.
case "$*" in
  *"--list"*"E2E_PHASE=parallel"* | *"E2E_PHASE=parallel"*"--list"*)   printf '%s\n' "${FAKE_LIST_PARALLEL:-$FAKE_LIST_OUTPUT}" ;;
  *"--list"*"E2E_PHASE=exclusive"* | *"E2E_PHASE=exclusive"*"--list"*) printf '%s\n' "${FAKE_LIST_EXCLUSIVE:-$FAKE_LIST_OUTPUT}" ;;
  *"--list"*) printf '%s\n' "$FAKE_LIST_OUTPUT" ;;
  *)          printf '%s\n' "$FAKE_RUN_OUTPUT"; exit "${FAKE_RUN_EXIT:-0}" ;;
esac
FAKE
chmod +x "$WORK/bin/docker"

failures=0
check() { # name want_exit [VAR=value ...]
  local name="$1" want="$2"
  shift 2
  env PATH="$WORK/bin:$PATH" E2E_IMAGE=img BASE_URL=http://x FAKE_LIST_OUTPUT="Total: 5 tests in 2 files" \
    FAKE_RUN_OUTPUT=$'  5 passed (1.0m)' "$@" bash "$SCRIPT" > "$WORK/out" 2>&1
  local got=$?
  if [ "$got" -ne "$want" ]; then
    echo "FAIL $name: exit $got, wanted $want"; sed 's/^/    /' "$WORK/out"; failures=$((failures + 1))
  fi
}

check "every listed test passed" 0
check "skipped tests count as run" 0 FAKE_RUN_OUTPUT=$'  3 passed (1m)\n  2 skipped'
check "exit 0 with nothing run" 1 FAKE_RUN_OUTPUT=$'  0 passed (0s)'
check "exit 0 with fewer tests than listed" 1 FAKE_RUN_OUTPUT=$'  4 passed (1m)'
check "exit 0 with no summary at all" 1 FAKE_RUN_OUTPUT=''
check "a failure reported despite exit 0" 1 FAKE_RUN_OUTPUT=$'  1 failed\n  4 passed (1m)'
check "nothing listed" 1 FAKE_LIST_OUTPUT='Total: 0 tests in 0 files'
check "no list line" 1 FAKE_LIST_OUTPUT='error: no config'
check "the suite's own failure code is kept" 3 FAKE_RUN_EXIT=3 FAKE_RUN_OUTPUT=$'  1 failed\n  4 passed (1m)'
check "two phases: their summaries add up" 0 FAKE_RUN_OUTPUT=$'  3 passed (1m)\n--- phase 2\n  2 passed (30s)'
check "two phases with one failure" 1 FAKE_RUN_OUTPUT=$'  3 passed (1m)\n--- phase 2\n  1 failed\n  1 passed (30s)'
check "colored output is read" 0 FAKE_RUN_OUTPUT=$'\x1b[32m  5 passed\x1b[39m (1m)'

# With more than one worker the suite runs in two phases and `setup` runs in both (rc4: 312 + 48 = 360 run, 353
# listed in all). The listing is asked per phase, so those 360 are what is expected.
check "phased: 312 + 48 listed, 312 + 48 passed (v0.1.6-rc4)" 0 E2E_WORKERS=3 \
  FAKE_LIST_PARALLEL="Total: 312 tests in 40 files" FAKE_LIST_EXCLUSIVE="Total: 48 tests in 6 files" \
  FAKE_RUN_OUTPUT=$'  312 passed (6.7m)\n--- phase 2\n  48 passed (53s)'
check "phased: a phase that ran fewer tests than it lists" 1 E2E_WORKERS=3 \
  FAKE_LIST_PARALLEL="Total: 312 tests in 40 files" FAKE_LIST_EXCLUSIVE="Total: 48 tests in 6 files" \
  FAKE_RUN_OUTPUT=$'  312 passed (6.7m)\n--- phase 2\n  41 passed (53s)'
check "phased: the whole-suite count (353) would be wrong, the per-phase sum (360) is right" 1 E2E_WORKERS=3 \
  FAKE_LIST_PARALLEL="Total: 312 tests in 40 files" FAKE_LIST_EXCLUSIVE="Total: 48 tests in 6 files" \
  FAKE_RUN_OUTPUT=$'  305 passed (6.7m)\n--- phase 2\n  48 passed (53s)'
check "phased: a phase that lists nothing" 1 E2E_WORKERS=3 \
  FAKE_LIST_PARALLEL="Total: 312 tests in 40 files" FAKE_LIST_EXCLUSIVE="error: no config" \
  FAKE_RUN_OUTPUT=$'  312 passed (6.7m)'
check "phased: a failure despite exit 0" 1 E2E_WORKERS=3 \
  FAKE_LIST_PARALLEL="Total: 312 tests in 40 files" FAKE_LIST_EXCLUSIVE="Total: 48 tests in 6 files" \
  FAKE_RUN_OUTPUT=$'  1 failed\n  311 passed (6.7m)\n--- phase 2\n  48 passed (53s)'
check "one worker is not phased: the plain list is the expectation" 0 E2E_WORKERS=1 \
  FAKE_LIST_OUTPUT="Total: 353 tests in 46 files" FAKE_RUN_OUTPUT=$'  353 passed (19m)'
check "a worker count that is not a number is not phased either" 0 E2E_WORKERS=abc \
  FAKE_LIST_OUTPUT="Total: 353 tests in 46 files" FAKE_RUN_OUTPUT=$'  353 passed (19m)'

if [ "$failures" -ne 0 ]; then echo "test_run_e2e_checked: $failures failure(s)"; exit 1; fi
echo "test_run_e2e_checked: all cases passed"
