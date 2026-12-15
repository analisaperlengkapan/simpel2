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

if [ "$failures" -ne 0 ]; then echo "test_run_e2e_checked: $failures failure(s)"; exit 1; fi
echo "test_run_e2e_checked: all cases passed"
