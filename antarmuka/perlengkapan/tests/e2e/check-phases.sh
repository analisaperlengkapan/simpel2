#!/bin/sh
# The two phases of run-phases.sh must together be exactly the whole suite, and the specs that share state must be
# in the exclusive one. Asked of Playwright itself (`--list`), not of a parser, so it cannot drift from the config.
set -u
total() { sed -nE 's/^Total: ([0-9]+) tests? in .*/\1/p' | tail -n1; }

all="$(E2E_WORKERS=3 npx playwright test --list 2>&1 | total)"
setup="$(E2E_WORKERS=3 npx playwright test --list --project=setup 2>&1 | total)"
par_out="$(E2E_WORKERS=3 E2E_PHASE=parallel npx playwright test --list 2>&1)"
exc_out="$(E2E_WORKERS=3 E2E_PHASE=exclusive npx playwright test --list 2>&1)"
par="$(printf '%s\n' "$par_out" | total)"
exc="$(printf '%s\n' "$exc_out" | total)"

fail=0
if [ -z "$all" ] || [ -z "$par" ] || [ -z "$exc" ] || [ -z "$setup" ]; then
  echo "::error::could not read the test counts from 'playwright test --list'"
  exit 1
fi
if [ $((par + exc - setup)) -ne "$all" ]; then
  echo "::error::the phases do not add up to the suite: parallel $par + exclusive $exc - setup $setup != $all"
  fail=1
fi
for spec in notifikasi-inbox.spec.ts notifikasi-lonceng.spec.ts otorisasi-audit.spec.ts admin-audit-log.spec.ts; do
  printf '%s\n' "$exc_out" | grep -q "$spec" || { echo "::error::$spec is not in the exclusive phase"; fail=1; }
  if printf '%s\n' "$par_out" | grep -q "$spec"; then echo "::error::$spec is in the parallel phase"; fail=1; fi
done
[ "$fail" -eq 0 ] && echo "phases: $all tests = $par parallel + $exc exclusive (setup $setup counted in both)"
exit "$fail"
