#!/usr/bin/env python3
"""Tests for release-plan.py: which images a release builds and which it reuses.

The path classification runs against the REAL crate graph and ci-scope.json of this checkout (that is the
point: the plan must follow the graph, not a list written here). The baseline logic runs against injected
git functions so no tag has to exist.
"""
from __future__ import annotations

import importlib.util
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
_spec = importlib.util.spec_from_file_location("release_plan", ROOT / "infra" / "scripts" / "release-plan.py")
rp = importlib.util.module_from_spec(_spec)
sys.modules["release_plan"] = rp
_spec.loader.exec_module(rp)  # type: ignore[union-attr]

CAT = rp.catalogue(ROOT)
NAMES = [c["name"] for c in CAT]
KEYS = rp.chart_keys(ROOT)
FRONTENDS = {"antarmuka-portal", "antarmuka-perlengkapan"}


def images(paths: list[str]) -> set[str]:
    return set(rp.images_for_paths(paths, ROOT, CAT))


class PathClassification(unittest.TestCase):
    def test_a_portal_change_builds_only_the_portal(self):
        self.assertEqual(images(["antarmuka/portal/src/app.rs"]), {"antarmuka-portal"})

    def test_a_ui_library_change_builds_both_frontends_and_no_backend(self):
        self.assertEqual(images(["lib/ui/src/lib.rs"]), FRONTENDS)

    def test_the_core_library_builds_everything_that_depends_on_it(self):
        self.assertEqual(images(["lib/core/src/authz.rs"]), set(NAMES))

    def test_root_manifests_and_the_lockfile_build_everything(self):
        for path in ("Cargo.lock", "Cargo.toml", "rust-toolchain.toml", ".dockerignore", ".cargo/config.toml"):
            self.assertEqual(images([path]), set(NAMES), path)

    def test_the_release_workflow_itself_builds_everything(self):
        self.assertEqual(images([".github/workflows/release.yml"]), set(NAMES))

    def test_a_dockerfile_builds_its_own_image(self):
        self.assertEqual(images(["antarmuka/portal/Dockerfile"]), {"antarmuka-portal"})
        self.assertEqual(images(["layanan/authenc/Dockerfile"]), {"layanan-authenc"})

    def test_a_script_a_dockerfile_runs_builds_the_images_that_run_it(self):
        # ci-scope calls these "e2e only"; the frontend Dockerfiles run them.
        self.assertEqual(images(["infra/scripts/csp-script-hashes.py"]), FRONTENDS)
        self.assertEqual(images(["infra/scripts/preseed-trunk-tools.sh"]), FRONTENDS)

    def test_what_never_reaches_an_image_builds_nothing(self):
        for path in (
            "README.md", "docs/adr/0006-frontend-tetap-csr.md", "tests/fixtures/e2e/seed.sql",
            "antarmuka/portal/tests/e2e/portal-pwa.spec.ts", "infra/helm/simpel/values-staging.yaml",
            "infra/scripts/deploy/pipeline.py", ".github/workflows/ci.yml", ".github/workflows/promote.yml",
            ".github/ci-scope.json", "infra/scripts/ci-scope.py",
        ):
            self.assertEqual(images([path]), set(), path)

    def test_an_unclassified_path_builds_everything(self):
        self.assertEqual(images(["weird/thing.bin"]), set(NAMES))

    def test_a_mixed_change_is_the_union(self):
        self.assertEqual(
            images(["antarmuka/portal/src/app.rs", "docs/x.md", "layanan/secreton/secreton.toml"]),
            {"antarmuka-portal", "layanan-secreton"},
        )


def plan(*, show, sha=None, diff=None, baseline="v0.1.6", exists_fn=None):
    sha = sha or (lambda tag, root: f"sha-{tag}")
    diff = diff or (lambda base, target, root: [])
    return rp.make_plan(ROOT, baseline_ref=baseline, diff_fn=diff, sha_fn=sha, show_fn=show, exists_fn=exists_fn)


def production(tag: str, pins: str | None = None):
    def show(ref, rel, root):
        if rel == rp.PRODUCTION_REL:
            return f"global:\n  imageTag: {tag}\n  other: 1\n"
        if rel == rp.PINS_REL:
            return pins
        return None
    return show


class BaselineLogic(unittest.TestCase):
    def test_nothing_changed_reuses_every_image_at_its_baseline_tag(self):
        p = plan(show=production("v0.1.6"))
        self.assertEqual(p["affected"], [])
        self.assertEqual(p["reuse"], {n: "v0.1.6" for n in NAMES})

    def test_a_portal_only_change_builds_one_image_and_reuses_five(self):
        p = plan(show=production("v0.1.6"), diff=lambda b, t, r: ["antarmuka/portal/src/app.rs"])
        self.assertEqual(p["affected"], ["antarmuka-portal"])
        self.assertEqual(set(p["reuse"]), set(NAMES) - {"antarmuka-portal"})
        self.assertTrue(all(tag == "v0.1.6" for tag in p["reuse"].values()))

    def test_each_image_is_measured_from_the_release_it_actually_runs(self):
        pins = rp.render_pins({"layanan-integrasi": "v0.1.5"}, KEYS)
        seen: dict[str, list[str]] = {}

        def diff(base, target, root):
            seen.setdefault(base, [])
            return {"sha-v0.1.5": ["layanan/secreton/secreton.toml"], "sha-v0.1.6": []}[base]

        p = plan(show=production("v0.1.6", pins), diff=diff)
        # integrasi runs v0.1.5, so the change since v0.1.5 is judged for IT; the rest run v0.1.6.
        self.assertEqual(set(seen), {"sha-v0.1.5", "sha-v0.1.6"})
        self.assertEqual(p["affected"], [])
        self.assertEqual(p["reuse"]["layanan-integrasi"], "v0.1.5")
        self.assertEqual(p["reuse"]["antarmuka-portal"], "v0.1.6")

    def test_no_baseline_builds_everything(self):
        p = rp.make_plan(ROOT, baseline_ref=None, show_fn=production("v0.1.6"))
        self.assertEqual(p["affected"], NAMES)
        self.assertEqual(p["reuse"], {})

    def test_an_unreadable_baseline_builds_everything(self):
        p = plan(show=lambda ref, rel, root: None)
        self.assertEqual(p["affected"], NAMES)

    def test_broken_pins_in_the_baseline_build_everything(self):
        p = plan(show=production("v0.1.6", "not a pins file\n"))
        self.assertEqual(p["affected"], NAMES)

    def test_a_baseline_that_is_not_a_final_git_tag_builds_the_image(self):
        p = plan(show=production("v0.1.6-rc1"))
        self.assertEqual(p["affected"], NAMES)

    def test_a_baseline_tag_git_does_not_know_builds_the_image(self):
        p = plan(show=production("v0.1.6"), sha=lambda tag, root: None)
        self.assertEqual(p["affected"], NAMES)

    def test_a_docs_only_release_builds_nothing(self):
        p = plan(show=production("v0.1.6"), diff=lambda b, t, r: ["docs/x.md", "README.md"])
        self.assertEqual(p["affected"], [])


def fake_github(deployments: dict[str, list[tuple[int, str]]]):
    """A GitHub API stand-in. `deployments` maps a ref to its runs, NEWEST FIRST, as (id, status state)."""
    flat = []
    states = {}
    for ref, runs in deployments.items():
        for dep_id, state in runs:
            flat.append((dep_id, ref))
            states[dep_id] = state
    flat.sort(reverse=True)  # the API lists the newest deployment first

    def get(path: str):
        if "/deployments?environment=production" in path:
            return [{"id": i, "ref": ref} for i, ref in flat]
        dep_id = int(path.split("/deployments/")[1].split("/")[0])
        return [{"state": states[dep_id]}]

    return get


class VerifiedBaseline(unittest.TestCase):
    """A final git tag only TRIGGERS promotion. The baseline is the newest one production actually took."""

    TAGS = ["v0.1.8", "v0.1.7", "v0.1.6", "v0.1.5"]  # newest first, all reachable

    def tags(self, target, root):
        return list(self.TAGS)

    def test_a_newer_tag_whose_promotion_failed_is_not_the_baseline(self):
        get = fake_github({
            "v0.1.8": [(80, "failure")],
            "v0.1.7": [(70, "error")],
            "v0.1.6": [(60, "success")],
            "v0.1.5": [(50, "success")],
        })
        ok = rp.production_succeeded_tags("o/r", get)
        self.assertEqual(ok, {"v0.1.6", "v0.1.5"})
        self.assertEqual(rp.latest_final_tag("HEAD", None, ROOT, verified=ok.__contains__, tags_fn=self.tags), "v0.1.6")

    def test_nothing_promoted_means_no_baseline_and_everything_is_built(self):
        ok = rp.production_succeeded_tags("o/r", fake_github({"v0.1.8": [(80, "failure")]}))
        self.assertEqual(ok, set())
        tag = rp.latest_final_tag("HEAD", None, ROOT, verified=ok.__contains__, tags_fn=self.tags)
        self.assertIsNone(tag)
        p = rp.make_plan(ROOT, baseline_ref=tag, show_fn=production("v0.1.6"))
        self.assertEqual(p["affected"], NAMES)

    def test_only_the_newest_deployment_of_a_tag_counts(self):
        # v0.1.7 succeeded once, then a re-run failed and rolled back: it is not what production runs.
        get = fake_github({"v0.1.7": [(72, "failure"), (71, "success")], "v0.1.6": [(60, "success")]})
        self.assertEqual(rp.production_succeeded_tags("o/r", get), {"v0.1.6"})

    def test_an_unreadable_deployment_record_means_no_baseline(self):
        def broken(path):
            raise OSError("network down")

        class Args:
            baseline = None
            target = "HEAD"
            exclude_tag = None
            no_verify = False

        import os
        saved = os.environ.get("GITHUB_REPOSITORY")
        os.environ["GITHUB_REPOSITORY"] = "o/r"
        try:
            tag, note = rp.resolve_baseline(Args(), ROOT, get=broken)
        finally:
            if saved is None:
                del os.environ["GITHUB_REPOSITORY"]
            else:
                os.environ["GITHUB_REPOSITORY"] = saved
        self.assertIsNone(tag)
        self.assertIn("building everything", note)

    def test_an_unverifiable_environment_means_no_baseline(self):
        self.assertIsNone(rp.latest_final_tag("HEAD", None, ROOT, verified=None, tags_fn=self.tags))

    def test_the_version_being_released_is_never_its_own_baseline(self):
        tag = rp.latest_final_tag("HEAD", "v0.1.8", ROOT, verified=lambda t: True, tags_fn=self.tags)
        self.assertEqual(tag, "v0.1.7")

    def test_an_explicit_baseline_is_verified_too(self):
        class Args:
            baseline = "v0.1.7"
            target = "HEAD"
            exclude_tag = None
            no_verify = False

        import os
        os.environ["GITHUB_REPOSITORY"] = "o/r"
        try:
            tag, note = rp.resolve_baseline(Args(), ROOT, get=fake_github({"v0.1.7": [(70, "failure")]}))
        finally:
            del os.environ["GITHUB_REPOSITORY"]
        self.assertIsNone(tag)
        self.assertIn("no successful production deployment", note)

    def test_a_baseline_image_missing_from_the_registry_is_built(self):
        gone = {("layanan-authenc", "v0.1.6")}
        p = plan(show=production("v0.1.6"), exists_fn=lambda name, tag: (name, tag) not in gone)
        self.assertEqual(p["affected"], ["layanan-authenc"])
        self.assertIn("not in the registry", p["images"]["layanan-authenc"]["reason"])
        self.assertEqual(set(p["reuse"]), set(NAMES) - {"layanan-authenc"})


class PinsFile(unittest.TestCase):
    def test_render_and_parse_round_trip(self):
        reuse = {"antarmuka-portal": "v0.1.6", "layanan-integrasi": "v0.1.5"}
        text = rp.render_pins(reuse, KEYS)
        self.assertIn("portal:\n  image:\n    tag: v0.1.6\n", text)
        self.assertIn("layananIntegrasi:\n  image:\n    tag: v0.1.5\n", text)
        self.assertEqual(rp.parse_pins(text, KEYS), reuse)

    def test_an_empty_plan_renders_an_empty_mapping(self):
        text = rp.render_pins({}, KEYS)
        self.assertIn("\n{}\n", text)
        self.assertEqual(rp.parse_pins(text, KEYS), {})

    def test_a_key_the_chart_does_not_have_is_refused(self):
        with self.assertRaises(rp.PlanError):
            rp.parse_pins("nonsense:\n  image:\n    tag: v0.1.5\n", KEYS)

    def test_a_stray_line_is_refused(self):
        with self.assertRaises(rp.PlanError):
            rp.parse_pins("portal:\n  image:\n    tag: v0.1.5\n  replicas: 3\n", KEYS)

    def test_the_committed_pins_file_parses(self):
        self.assertIsInstance(rp.committed_pins(ROOT), dict)


class Catalogue(unittest.TestCase):
    def test_every_image_has_a_chart_key_and_a_unit(self):
        cfg = rp.ci_scope.load_config(ROOT)
        for name in NAMES:
            self.assertIn(name, KEYS)
            self.assertIn(name, cfg["units"])

    def test_the_github_outputs_carry_a_matrix_of_exactly_the_built_images(self):
        p = plan(show=production("v0.1.6"), diff=lambda b, t, r: ["antarmuka/portal/src/app.rs"])
        lines = dict(line.split("=", 1) for line in rp.github_lines(p))
        self.assertEqual(lines["any"], "true")
        self.assertEqual(lines["frontend"], "true")
        self.assertEqual(lines["backend"], "false")
        self.assertIn('"antarmuka-portal"', lines["matrix"])
        self.assertNotIn("layanan-authenc", lines["matrix"])


if __name__ == "__main__":
    unittest.main(verbosity=1)
