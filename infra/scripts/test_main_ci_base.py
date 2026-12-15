#!/usr/bin/env python3
"""Tests for main-ci-base.py: which commit a push to main is diffed against.

The case that matters (found in review of the cancel-older-main-runs change): two pushes that affect DISJOINT
job sets. Without a trusted base the second run is scoped to its own diff and the first run's tests are lost.

Run: python3 infra/scripts/test_main_ci_base.py
"""

from __future__ import annotations

import importlib.util
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]


def load(name: str, file: str):
    spec = importlib.util.spec_from_file_location(name, HERE / file)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)  # type: ignore[union-attr]
    return mod


base_mod = load("main_ci_base", "main-ci-base.py")
ci_scope = load("ci_scope", "ci-scope.py")


def runs(*shas: str) -> list[dict]:
    return [{"head_sha": s} for s in shas]


class PickBase(unittest.TestCase):
    def test_the_newest_successful_ancestor_is_the_base(self):
        rel = lambda sha, head: "ahead"  # noqa: E731
        self.assertEqual(base_mod.pick_base(runs("c3", "c2"), "c5", rel), "c3")

    def test_the_head_itself_and_non_ancestors_are_skipped(self):
        answers = {"c5": "identical", "x1": "diverged", "c2": "ahead"}
        rel = lambda sha, head: answers.get(sha)  # noqa: E731
        self.assertEqual(base_mod.pick_base(runs("c5", "x1", "c2"), "c5", rel), "c2")

    def test_no_trusted_run_means_no_base(self):
        self.assertIsNone(base_mod.pick_base([], "c5", lambda s, h: "ahead"))
        self.assertIsNone(base_mod.pick_base(runs("x1", "x2"), "c5", lambda s, h: "diverged"))
        # an ancestry answer that could not be obtained is not a yes
        self.assertIsNone(base_mod.pick_base(runs("c2"), "c5", lambda s, h: None))
        self.assertIsNone(base_mod.pick_base([{"conclusion": "success"}], "c5", lambda s, h: "ahead"))


class OnlyPushRunsCount(unittest.TestCase):
    def test_the_history_query_asks_for_push_runs_only(self):
        text = (HERE / "main-ci-base.py").read_text(encoding="utf-8")
        self.assertIn("branch=main&event=push&status=success", text)


class WorkflowWiring(unittest.TestCase):
    """The pieces of ci.yml this fix depends on (text checks: no YAML parser on the runner image)."""

    @classmethod
    def setUpClass(cls):
        cls.ci = (ROOT / ".github/workflows/ci.yml").read_text(encoding="utf-8")

    def test_a_forced_full_run_also_opens_the_path_based_gates(self):
        for flag in ("sql", "docker", "workflows", "helm", "shell", "cargo-manifests", "rust-any"):
            self.assertIn(
                f"      {flag}: ${{{{ steps.changes.outputs.{flag} == 'true' || steps.scope.outputs.fallback == 'true' }}}}",
                self.ci,
                f"detect output `{flag}` ignores the fallback: a docs push after a cancelled migration push would skip it",
            )

    def test_every_full_branch_of_the_scope_step_sets_the_fallback(self):
        self.assertEqual(self.ci.count('echo "fallback=true" >> "$GITHUB_OUTPUT"'), 3)

    def test_the_cache_write_gates_read_the_raw_path_result_not_the_fallback(self):
        # one writer of the shared cache left (the e2e image script); it must read the raw path result
        self.assertGreaterEqual(self.ci.count("needs.detect.outputs.cache-inputs-changed == 'true'"), 1)
        self.assertNotIn("(needs.detect.outputs.cargo-manifests == 'true' ||\n               needs.detect.outputs.docker", self.ci)

    def test_a_manual_dispatch_keeps_its_own_concurrency_group(self):
        self.assertIn("github.event_name == 'workflow_dispatch' && '-dispatch'", self.ci)
        self.assertNotIn("'schedule'", self.ci.split("concurrency:", 1)[1].split("env:", 1)[0])


class ConsecutivePushes(unittest.TestCase):
    """A portal change, then a docs change before the first run finished (and was cancelled)."""

    @classmethod
    def setUpClass(cls):
        cls.cfg = ci_scope.load_config(ROOT)
        cls.graph = ci_scope.load_workspace(ROOT)

    def scope(self, *changed: str) -> dict:
        return ci_scope.compute(list(changed), ROOT, self.cfg, self.graph)

    def test_the_second_push_alone_loses_the_portal_tests(self):
        docs_only = self.scope("docs/ADMIN_GUIDE.md")
        self.assertNotIn("antarmuka-portal", docs_only["units"])  # what a before..after diff would select

    def test_the_diff_since_the_last_success_keeps_them(self):
        # base = the last green main commit, so the file list holds BOTH pushes.
        cumulative = self.scope("antarmuka/portal/src/app.rs", "docs/ADMIN_GUIDE.md")
        self.assertIn("antarmuka-portal", cumulative["units"])

    def test_disjoint_job_sets_both_survive(self):
        cumulative = self.scope("antarmuka/portal/src/app.rs", "layanan/authenc/crates/api/src/lib.rs")
        self.assertIn("antarmuka-portal", cumulative["units"])
        self.assertIn("layanan-authenc", cumulative["units"])


if __name__ == "__main__":
    unittest.main(verbosity=1)
