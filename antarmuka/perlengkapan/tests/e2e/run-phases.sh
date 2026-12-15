#!/bin/sh
# Run the perlengkapan e2e suite in two phases when E2E_WORKERS is above 1, one phase otherwise.
#
#   phase 1  E2E_PHASE=parallel   every project but the exclusive one, E2E_WORKERS specs at once
#   phase 2  E2E_PHASE=exclusive  `perlengkapan-admin-bantuan` alone, one worker
#
# The exclusive project holds the specs that read or change state shared across specs (notification inbox, role
# feature lists, audit counts, helpdesk, sync records); playwright.config.ts explains why. BOTH phases always run:
# a failure in the first must not hide the second, which a project `dependencies` entry would do (it skips the
# dependent project). The exit code is the first failure, 0 only when both passed.
#
# Usage: run-phases.sh [playwright test arguments...]   (e.g. --retries=0 --reporter=line)
set -u

workers="${E2E_WORKERS:-1}"
case "$workers" in '' | *[!0-9]*) workers=1 ;; esac

if [ "$workers" -le 1 ]; then
  exec npx playwright test "$@"
fi

rc=0
E2E_PHASE=parallel npx playwright test --workers="$workers" "$@" || rc=$?
echo "--- phase 2: the specs that share state run alone"
E2E_PHASE=exclusive npx playwright test --workers=1 "$@" || { second=$?; [ "$rc" -ne 0 ] || rc=$second; }
exit "$rc"
