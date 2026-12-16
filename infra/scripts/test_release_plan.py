#!/usr/bin/env python3
"""Tests for release-plan.py: which images a release builds and which it reuses.

The path classification runs against the REAL crate graph and ci-scope.json of this checkout (that is the
point: the plan must follow the graph, not a list written here). The baseline logic runs against injected
git functions so no tag has to exist.
"""
from __future__ import annotations

import importlib.util
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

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
            ".github/actions/setup-rust/action.yml", "infra/scripts/release-plan.py",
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


CARGO = """[workspace]
members = ["a"]

[profile.release]
opt-level = 3
lto = true
{extra}
"""
CI_PROFILES = "\n[profile.ci]\ninherits = \"dev\"\nopt-level = 0\n\n[profile.e2e]\ninherits = \"release\"\nopt-level = 0\n"
WORKFLOW = """name: Release
env:
  TRUNK_VERSION: "0.21.4"
  IMAGE_PREFIX: simpelv2

jobs:
  plan:
    runs-on: x
    env:
      IMAGE_CATALOGUE: |
        - { name: antarmuka-portal, dockerfile: antarmuka/portal/Dockerfile, tier: "Microfrontend" }
  build-docker:
    needs: [validate, plan]
    if: needs.plan.outputs.any == 'true'
    strategy:
      matrix: ${{ fromJson(needs.plan.outputs.matrix) }}
    steps:
      # a comment
      - name: Setup
        with:
          driver-opts: |
            image=moby/buildkit:latest

            network=host
      - name: Build
        uses: docker/build-push-action@v7
        with:
          file: ${{ matrix.image.dockerfile }}
          platforms: linux/amd64
          labels: "org.example=a # b"
@@STEP@@
      - name: Attest
        if: github.event.repository.visibility == 'public'
        run: echo attest
  publish:
    runs-on: x
    steps:
      - run: echo @@PUBLISH@@
"""


def reindent(text: str, *, factor: int = 1, shift: int = 0) -> str:
    """The same YAML with every indentation multiplied by `factor` and moved right by `shift` spaces."""
    return "\n".join(
        (" " * ((len(ln) - len(ln.lstrip(" "))) * factor + shift) + ln.lstrip(" ")) if ln.strip() else ln
        for ln in text.split("\n")
    )


def workflow(*, extra_step: str = "", publish: str = "one") -> str:
    return WORKFLOW.replace("@@STEP@@", extra_step).replace("@@PUBLISH@@", publish)


def semantic_show(*, before: dict, after: dict):
    """A `show` for plan(): production values for the baseline, and the two versions of the files under test."""
    base = production("v0.1.6")

    def show(ref, rel, root):
        if rel in (rp.PRODUCTION_REL, rp.PINS_REL):
            return base(ref, rel, root)
        return (before if ref == "sha-v0.1.6" else after).get(rel)
    return show


def affected_by(rel: str, before: str | None, after: str | None) -> list[str]:
    show = semantic_show(before={rel: before} if before is not None else {}, after={rel: after} if after is not None else {})
    return plan(show=show, diff=lambda b, t, r: [rel])["affected"]


class ChangesThatCannotReachAnImage(unittest.TestCase):
    """Cargo.toml and release.yml are wide only when what an image is built from changed (the notes at RELEASE_WIDE)."""

    def test_a_cargo_toml_change_confined_to_the_ci_profiles_builds_nothing(self):
        self.assertEqual(affected_by("Cargo.toml", CARGO.format(extra=""), CARGO.format(extra=CI_PROFILES)), [])

    def test_a_cargo_toml_change_to_the_release_profile_builds_everything(self):
        changed = CARGO.format(extra="").replace("opt-level = 3", "opt-level = 2")
        self.assertEqual(affected_by("Cargo.toml", CARGO.format(extra=""), changed), NAMES)

    def test_a_cargo_toml_change_next_to_the_ci_profiles_builds_everything(self):
        changed = CARGO.format(extra=CI_PROFILES).replace('members = ["a"]', 'members = ["a", "b"]')
        self.assertEqual(affected_by("Cargo.toml", CARGO.format(extra=""), changed), NAMES)

    def test_a_cargo_toml_that_cannot_be_read_or_parsed_builds_everything(self):
        self.assertEqual(affected_by("Cargo.toml", None, CARGO.format(extra="")), NAMES)
        self.assertEqual(affected_by("Cargo.toml", CARGO.format(extra=""), "not [ toml"), NAMES)

    def test_a_release_workflow_change_outside_the_image_build_builds_nothing(self):
        before = workflow()
        after = workflow(publish="two").replace("# a comment", "# another comment\n\n")
        self.assertEqual(affected_by(rp.RELEASE_REL, before, after), [])

    def test_choosing_which_images_the_job_builds_builds_nothing(self):
        before = workflow()
        after = before.replace("needs: [validate, plan]", "needs: validate").replace(
            "    if: needs.plan.outputs.any == 'true'\n", "").replace(
            "matrix: ${{ fromJson(needs.plan.outputs.matrix) }}",
            "matrix:\n        image:\n          - { name: antarmuka-portal, dockerfile: antarmuka/portal/Dockerfile, tier: \"Microfrontend\" }")
        self.assertEqual(affected_by(rp.RELEASE_REL, before, after), [])

    def test_a_change_to_how_the_image_is_built_builds_everything(self):
        before = workflow()
        for after in (
            workflow(extra_step="          build-args: FOO=1"),
            before.replace("linux/amd64", "linux/arm64"),
            before.replace('TRUNK_VERSION: "0.21.4"', 'TRUNK_VERSION: "0.22.0"'),
            before.replace("github.event.repository.visibility == 'public'", "always()"),
            before.replace("antarmuka/portal/Dockerfile", "antarmuka/portal/Other.Dockerfile"),
        ):
            self.assertEqual(affected_by(rp.RELEASE_REL, before, after), NAMES, after)

    def test_comments_do_not_count_wherever_they_are(self):
        before = workflow()
        for after in (
            before.replace("platforms: linux/amd64", "platforms: linux/amd64 # ARC runs amd64"),
            before.replace("  build-docker:\n", "  build-docker:   # the image build\n"),
            before.replace("  publish:\n", "  publish:   # after the build\n"),
            before.replace("\nenv:\n", "\nenv:  # shared\n"),
            before.replace("needs: [validate, plan]", "needs: [validate, plan]  # the plan decides"),
            before.replace('tier: "Microfrontend" }', 'tier: "Microfrontend" } # label only'),
            before.replace("    steps:\n", "    steps:\n      # a whole-line comment\n\n"),
            before.replace("file: ${{ matrix.image.dockerfile }}", "file: ${{ matrix.image.dockerfile }}  # per image"),
        ):
            self.assertEqual(affected_by(rp.RELEASE_REL, before, after), [], after)

    def test_a_hash_that_is_data_counts(self):
        before = workflow()
        for after in (
            before.replace('"org.example=a # b"', '"org.example=a # c"'),
            before.replace("network=host", "network=host # not a comment: this is the value"),
            before.replace("image=moby/buildkit:latest\n\n", "image=moby/buildkit:latest\n# a line of the value\n"),
            before.replace("image=moby/buildkit:latest\n\n", "image=moby/buildkit:latest\n"),
            before.replace('tier: "Microfrontend"', 'tier: "Micro # frontend"'),
        ):
            self.assertEqual(affected_by(rp.RELEASE_REL, before, after), NAMES, after)

    def test_a_hash_inside_a_quoted_value_hides_nothing_after_it(self):
        """A step before the image build edits a file the image copies; the edit is after a ` #` that is data."""
        def step(run: str) -> str:
            return f"      - name: Prepare\n        run: {run}"
        cases = {
            # an escaped double quote does not close the value, so the ` #` after it is still inside
            "escaped double quote": (
                step('"echo \\"Portal # build configuration\\"; sed -i s/65/30/ antarmuka/portal/nginx.conf"'),
                step('"echo \\"Portal # build configuration\\"; sed -i s/65/45/ antarmuka/portal/nginx.conf"'),
            ),
            # a quoted value that continues on the next line: that line is data from its first character
            "quoted continuation line": (
                step('"echo start\n          # data, not a comment: sed -i s/65/30/ nginx.conf"'),
                step('"echo start\n          # data, not a comment: sed -i s/65/45/ nginx.conf"'),
            ),
            "single quotes with an escaped quote": (
                step("'it''s # data: sed -i s/65/30/ nginx.conf'"),
                step("'it''s # data: sed -i s/65/45/ nginx.conf'"),
            ),
            "quoted continuation with a blank line in it": (
                step('"echo start\n\n          # data: 30"'),
                step('"echo start\n\n          # data: 45"'),
            ),
        }
        for name, (before, after) in cases.items():
            self.assertEqual(
                affected_by(rp.RELEASE_REL, workflow(extra_step=before), workflow(extra_step=after)), NAMES, name
            )

    def test_a_comment_after_the_closing_quote_still_does_not_count(self):
        for quoted in ('"echo \\"a # b\\""', '"echo\n          continues # data"', "'it''s # data'"):
            before = f"      - name: Prepare\n        run: {quoted}"
            after = before + "  # a real comment"
            self.assertEqual(
                affected_by(rp.RELEASE_REL, workflow(extra_step=before), workflow(extra_step=after)), [], quoted
            )

    def test_a_quote_that_never_closes_means_the_workflow_cannot_be_read(self):
        broken = workflow(extra_step='      - name: Prepare\n        run: "never closed')
        self.assertIsNone(rp.release_relevant_workflow(broken))
        self.assertEqual(affected_by(rp.RELEASE_REL, workflow(), broken), NAMES)

    # ── indentation: the comparison follows the structure, not the spaces ─────────────────────────────
    def test_a_workflow_indented_differently_but_consistently_changes_nothing(self):
        before = workflow()
        self.assertEqual(affected_by(rp.RELEASE_REL, before, reindent(before, factor=2)), [])
        self.assertEqual(affected_by(rp.RELEASE_REL, before, reindent(before, shift=2)), [])
        self.assertEqual(affected_by(rp.RELEASE_REL, reindent(before, factor=2), reindent(before, factor=2, shift=4)), [])
        self.assertEqual(affected_by(rp.RELEASE_REL, before, reindent(before, factor=3)), [])

    def test_the_selection_lines_are_found_by_position_not_by_column(self):
        before = workflow()
        chosen = before.replace("needs: [validate, plan]", "needs: validate").replace(
            "    if: needs.plan.outputs.any == 'true'\n", "")
        for how in (dict(), dict(factor=2), dict(shift=2), dict(factor=2, shift=2), dict(factor=4)):
            self.assertEqual(affected_by(rp.RELEASE_REL, reindent(before, **how), reindent(chosen, **how)), [], how)

    def test_a_steps_if_is_not_the_jobs_if_wherever_the_file_is_indented(self):
        before = workflow()
        changed = before.replace("github.event.repository.visibility == 'public'", "always()")
        for how in (dict(), dict(factor=2), dict(shift=2), dict(factor=2, shift=6)):
            self.assertEqual(affected_by(rp.RELEASE_REL, reindent(before, **how), reindent(changed, **how)), NAMES, how)

    def test_the_nested_parts_of_a_selection_go_with_it(self):
        before = workflow()
        chosen = before.replace("needs: [validate, plan]", "needs:\n      - validate\n      - plan\n      - other").replace(
            "    if: needs.plan.outputs.any == 'true'\n",
            "    if: >-\n      needs.plan.outputs.any == 'true' &&\n      github.ref != 'x'\n").replace(
            "      matrix: ${{ fromJson(needs.plan.outputs.matrix) }}",
            "      matrix:\n        include:\n          - { name: antarmuka-portal, dockerfile: antarmuka/portal/Dockerfile, tier: \"Microfrontend\" }\n"
            "        other: [1, 2]")
        self.assertEqual(affected_by(rp.RELEASE_REL, before, chosen), [])
        self.assertEqual(affected_by(rp.RELEASE_REL, reindent(before, factor=2), reindent(chosen, factor=2, shift=2)), [])

    def test_a_strategy_key_next_to_the_matrix_still_counts(self):
        before = workflow()
        self.assertEqual(affected_by(rp.RELEASE_REL, before, before.replace("    strategy:\n", "    strategy:\n      fail-fast: false\n")), NAMES)

    def test_a_matrix_or_needs_that_is_not_the_jobs_own_still_counts(self):
        before = workflow()
        deeper = before.replace("          file: ${{ matrix.image.dockerfile }}", "          file: ${{ matrix.image.dockerfile }}\n          matrix: 1\n          needs: 1")
        self.assertEqual(affected_by(rp.RELEASE_REL, before, deeper), NAMES)
        self.assertEqual(affected_by(rp.RELEASE_REL, deeper, deeper.replace("matrix: 1", "matrix: 2")), NAMES)

    def test_a_block_scalar_keeps_its_own_relative_indentation(self):
        before = workflow(extra_step="      - name: Run\n        run: |\n          if x; then\n            echo one\n          fi")
        after = before.replace("            echo one", "          echo one")
        self.assertEqual(affected_by(rp.RELEASE_REL, before, after), NAMES)
        self.assertEqual(affected_by(rp.RELEASE_REL, before, reindent(before, shift=2)), [])

    def test_an_escaped_space_at_the_end_of_a_quoted_line_is_part_of_the_value(self):
        """`\\` then a newline joins the lines (`somedir`); `\\` then a space keeps the space (`some  dir`)."""
        def step(text: str) -> str:
            return "      - name: Prepare\n        run: " + text
        joined, spaced = step('"some\\\n          dir"'), step('"some\\ \n          dir"')
        a, b = workflow(extra_step=joined), workflow(extra_step=spaced)
        self.assertNotEqual(rp.release_relevant_workflow(a), rp.release_relevant_workflow(b))
        self.assertEqual(affected_by(rp.RELEASE_REL, a, b), NAMES)

    def test_explicit_indentation_is_read_from_its_header_not_from_the_first_line(self):
        run = "      - name: Write\n        run: |2\n{body}"
        lines = ["          cat > f <<EOF", "          x", "          EOF"]
        before = workflow(extra_step=run.replace("{body}", "\n".join(lines)))
        # the lines alone move two spaces right: they now start with two spaces the shell receives
        content_only = workflow(extra_step=run.replace("{body}", "\n".join("  " + ln for ln in lines)))
        self.assertEqual(affected_by(rp.RELEASE_REL, before, content_only), NAMES)
        # the whole file moves: the header moves with the lines, so nothing changed
        self.assertEqual(affected_by(rp.RELEASE_REL, before, reindent(before, shift=2)), [])
        self.assertEqual(affected_by(rp.RELEASE_REL, content_only, reindent(content_only, shift=4)), [])
        # one line alone
        one_line = workflow(extra_step=run.replace("{body}", "\n".join([lines[0], "  " + lines[1], lines[2]])))
        self.assertEqual(affected_by(rp.RELEASE_REL, before, one_line), NAMES)

    def test_explicit_indentation_of_a_list_entry_and_with_chomping(self):
        entry = "      - name: Write\n        run:\n          - |3-\n{body}"
        lines = ["            one", "            two"]
        before = workflow(extra_step=entry.replace("{body}", "\n".join(lines)))
        shifted = workflow(extra_step=entry.replace("{body}", "\n".join("  " + ln for ln in lines)))
        self.assertEqual(affected_by(rp.RELEASE_REL, before, shifted), NAMES)
        self.assertEqual(affected_by(rp.RELEASE_REL, before, reindent(before, shift=2)), [])

    def test_explicit_indentation_in_a_compact_sequence_entry(self):
        # `- run: |2` puts the key two columns after the dash, and the content two columns after the key
        entry = "      - run: |2\n{body}"
        lines = ["          echo one", "          echo two"]
        before = workflow(extra_step=entry.replace("{body}", "\n".join(lines)))
        shifted = workflow(extra_step=entry.replace("{body}", "\n".join("  " + ln for ln in lines)))
        self.assertEqual(affected_by(rp.RELEASE_REL, before, shifted), NAMES)
        self.assertEqual(affected_by(rp.RELEASE_REL, before, reindent(before, shift=2)), [])

    def test_an_indentation_indicator_it_cannot_place_means_cannot_tell(self):
        bare = workflow(extra_step="      - name: Write\n        run:\n          |2\n            text")
        self.assertIsNone(rp.release_relevant_workflow(bare))
        self.assertEqual(affected_by(rp.RELEASE_REL, workflow(), bare), NAMES)
        # a line indented less than the declared content column
        short = workflow(extra_step="      - name: Write\n        run: |4\n          text")
        self.assertIsNone(rp.release_relevant_workflow(short))

    def test_a_change_after_a_block_scalar_is_still_seen(self):
        # the job used to be cut at the first blank line inside a block scalar, so nothing after it was compared
        before = workflow()
        self.assertEqual(affected_by(rp.RELEASE_REL, before, before.replace("linux/amd64", "linux/arm64")), NAMES)
        self.assertIn("          platforms: linux/amd64", rp.release_relevant_workflow(before))

    def test_a_workflow_that_changed_shape_builds_everything(self):
        before = workflow()
        self.assertEqual(affected_by(rp.RELEASE_REL, before, before.replace("  build-docker:", "  build-images:")), NAMES)

    def test_the_real_workflow_and_manifest_of_this_checkout_parse(self):
        real = rp.release_relevant_workflow((ROOT / rp.RELEASE_REL).read_text(encoding="utf-8"))
        self.assertIsNotNone(real)
        # the whole build job is compared, down to the step that names the platform
        self.assertTrue(any("platforms:" in ln for ln in real), "the comparison stops before the build step")
        self.assertIsNotNone(rp.release_relevant_cargo((ROOT / "Cargo.toml").read_text(encoding="utf-8")))

    def test_the_other_changes_of_the_same_release_still_count(self):
        show = semantic_show(before={"Cargo.toml": CARGO.format(extra="")}, after={"Cargo.toml": CARGO.format(extra=CI_PROFILES)})
        p = plan(show=show, diff=lambda b, t, r: ["Cargo.toml", "antarmuka/portal/src/app.rs"])
        self.assertEqual(p["affected"], ["antarmuka-portal"])


def fake_github(deployments: dict[str, list[tuple[int, str]]], releases=()):
    """A GitHub API stand-in. `deployments` maps a ref to its runs, NEWEST FIRST, as (id, status state).
    `releases` is the set of tags with a published GitHub Release."""
    flat = []
    states = {}
    for ref, runs in deployments.items():
        for dep_id, state in runs:
            flat.append((dep_id, ref))
            states[dep_id] = state
    flat.sort(reverse=True)  # the API lists the newest deployment first
    published = set(releases)

    def get(path: str):
        if "/deployments?environment=production" in path:
            return [{"id": i, "ref": ref} for i, ref in flat]
        if "/releases/tags/" in path:
            tag = path.rsplit("/", 1)[1]
            if tag in published:
                return {"tag_name": tag}
            raise RuntimeError(f"GitHub API /repos/o/r/releases/tags/{tag}: HTTP 404")
        dep_id = int(path.split("/deployments/")[1].split("/")[0])
        return [{"state": states[dep_id]}]

    return get


class Args:
    """What the command line hands to resolve_baseline."""

    def __init__(self, baseline=None, repo=None, no_verify=False):
        self.baseline, self.repo, self.no_verify = baseline, repo, no_verify
        self.target, self.exclude_tag = "HEAD", None


class Nothing:
    """A subprocess stand-in for "git remote and gh find nothing"."""

    returncode = 1
    stdout = ""
    stderr = ""


def no_tools(cmd, **kw):
    return Nothing()


def answering(stdout: str, code: int = 0, stderr: str = ""):
    out = type("Done", (), {"returncode": code, "stdout": stdout, "stderr": stderr})
    return lambda cmd, **kw: out()


class TagLookup(unittest.TestCase):
    def test_annotated_and_lightweight_tags_at_the_same_commit_are_found(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            run = lambda *args: subprocess.run(  # noqa: E731
                ["git", *args], cwd=root, check=True, capture_output=True, text=True
            )
            run("init", "-q")
            run("config", "user.email", "test@example.com")
            run("config", "user.name", "test")
            (root / "f").write_text("x", encoding="utf-8")
            run("add", "f")
            run("commit", "-qm", "c")
            sha = run("rev-parse", "HEAD").stdout.strip()
            run("tag", "-a", "v0.1.8", "-m", "annotated")
            run("tag", "v0.1.7")
            self.assertEqual(rp.final_tags_at(sha, root), {"v0.1.8", "v0.1.7"})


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

    def test_a_successful_rc_deployment_verifies_the_final_tag_at_the_same_commit(self):
        get = fake_github({"v0.1.8-rc1": [(81, "success")]}, releases={"v0.1.8"})
        ok = rp.production_succeeded_tags(
            "o/r",
            get,
            sha_fn=lambda ref, root: "sha-8",
            tags_at=lambda sha, root: {"v0.1.8"} if sha == "sha-8" else set(),
        )
        self.assertEqual(ok, {"v0.1.8"})
        self.assertEqual(
            rp.latest_final_tag("HEAD", None, ROOT, verified=ok.__contains__, tags_fn=self.tags),
            "v0.1.8",
        )

    def test_a_bootstrap_rc_success_without_a_release_is_not_a_baseline(self):
        get = fake_github({"v0.1.8-rc1": [(81, "success")]})  # tag + images, no deploy, no release
        ok = rp.production_succeeded_tags(
            "o/r",
            get,
            sha_fn=lambda ref, root: "sha-8",
            tags_at=lambda sha, root: {"v0.1.8"},
        )
        self.assertEqual(ok, set())

    def test_a_failed_rc_deployment_does_not_verify_its_final_tag(self):
        get = fake_github({"v0.1.8-rc1": [(81, "failure")]}, releases={"v0.1.8"})
        ok = rp.production_succeeded_tags(
            "o/r",
            get,
            sha_fn=lambda ref, root: "sha-8",
            tags_at=lambda sha, root: {"v0.1.8"},
        )
        self.assertEqual(ok, set())

    def test_a_legacy_final_ref_success_still_counts(self):
        self.assertEqual(
            rp.production_succeeded_tags("o/r", fake_github({"v0.1.8": [(80, "success")]})),
            {"v0.1.8"},
        )

    def test_an_unverifiable_environment_means_no_baseline(self):
        self.assertIsNone(rp.latest_final_tag("HEAD", None, ROOT, verified=None, tags_fn=self.tags))

    def test_the_version_being_released_is_never_its_own_baseline(self):
        tag = rp.latest_final_tag("HEAD", "v0.1.8", ROOT, verified=lambda t: True, tags_fn=self.tags)
        self.assertEqual(tag, "v0.1.7")

    def test_an_explicit_baseline_is_verified_too(self):
        tag, note = rp.resolve_baseline(
            Args(baseline="v0.1.6"), "o/r", ROOT, get=fake_github({"v0.1.6": [(60, "failure")]}), env={}
        )
        self.assertIsNone(tag)
        self.assertIn("no successful production deployment", note)

    def test_a_recorded_baseline_is_used_instead_of_a_newer_release(self):
        get = fake_github({"v0.1.6": [(60, "success")], "v0.1.7": [(70, "success")]})
        tag, note = rp.resolve_baseline(
            Args(), "o/r", ROOT, get=get, env={}, forced_baseline="v0.1.6"
        )
        self.assertEqual(tag, "v0.1.6")
        self.assertIn("verified against", note)

    def test_a_recorded_baseline_must_be_reachable_and_not_the_tag_being_released(self):
        get = fake_github({"v0.1.6": [(60, "success")]})
        tag, note = rp.resolve_baseline(
            Args(), "o/r", ROOT, get=get, env={}, forced_baseline="v0.1.6",
            ancestor_fn=lambda *args: False,
        )
        self.assertIsNone(tag)
        self.assertIn("not reachable", note)
        a = Args()
        a.exclude_tag = "v0.1.6"
        tag, note = rp.resolve_baseline(
            a, "o/r", ROOT, get=get, env={}, forced_baseline="v0.1.6"
        )
        self.assertIsNone(tag)
        self.assertIn("tag being released", note)

    def test_a_baseline_image_missing_from_the_registry_is_built(self):
        gone = {("layanan-authenc", "v0.1.6")}
        p = plan(show=production("v0.1.6"), exists_fn=lambda name, tag: (name, tag) not in gone)
        self.assertEqual(p["affected"], ["layanan-authenc"])
        self.assertIn("not in the registry", p["images"]["layanan-authenc"]["reason"])
        self.assertEqual(set(p["reuse"]), set(NAMES) - {"layanan-authenc"})


class PinsFile(unittest.TestCase):
    def test_render_and_parse_round_trip(self):
        reuse = {"antarmuka-portal": "v0.1.6", "layanan-integrasi": "v0.1.5"}
        text = rp.render_pins(reuse, KEYS, "v0.1.5")
        self.assertIn("# baseline: v0.1.5\n", text)
        self.assertIn("portal:\n  image:\n    tag: v0.1.6\n", text)
        self.assertIn("layananIntegrasi:\n  image:\n    tag: v0.1.5\n", text)
        self.assertEqual(rp.parse_pins(text, KEYS), reuse)
        self.assertEqual(rp.parse_baseline(text), "v0.1.5")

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


class RecordedBaseline(unittest.TestCase):
    def args(self, cmd="check"):
        return type(
            "A",
            (),
            {
                "cmd": cmd,
                "target": "HEAD",
                "repo": "o/r",
                "baseline": None,
                "exclude_tag": None,
                "check_images": False,
                "no_verify": False,
                "keep_baseline": False,
            },
        )()

    def test_check_uses_the_baseline_recorded_in_the_pins(self):
        captured = {}

        def fake_resolve(a, repo, root, **kw):
            captured.update(kw)
            return "v0.1.6", "verified"

        with (
            mock.patch.object(rp, "committed_baseline", return_value="v0.1.6"),
            mock.patch.object(rp, "resolve_baseline", side_effect=fake_resolve),
            mock.patch.object(rp, "require_repo", return_value="o/r"),
            mock.patch.object(rp, "registry_probe", return_value=None),
            mock.patch.object(rp, "make_plan", return_value={"baseline": "v0.1.6", "reuse": {}}),
        ):
            rp.build_plan(self.args(), get=lambda path: [])
        self.assertEqual(captured["forced_baseline"], "v0.1.6")

    def test_an_unusable_recorded_baseline_fails_instead_of_building_everything(self):
        with (
            mock.patch.object(rp, "committed_baseline", return_value="v0.1.6"),
            mock.patch.object(rp, "resolve_baseline", return_value=(None, "not reachable")),
            mock.patch.object(rp, "require_repo", return_value="o/r"),
            mock.patch.object(rp, "registry_probe", return_value=None),
        ):
            with self.assertRaises(rp.PlanError):
                rp.build_plan(self.args(), get=lambda path: [])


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




class CannotVerifyIsAnError(unittest.TestCase):
    """"No promoted baseline" (the record was read) builds everything on purpose; "could not read the record" is
    an error. Treating a missing credential as an empty baseline wrote empty pins that the release job refused."""

    def test_no_repository_is_an_error_not_an_empty_baseline(self):
        with self.assertRaises(rp.Unverifiable):
            rp.require_repo(None, {}, no_tools)

    def test_no_token_is_an_error(self):
        with self.assertRaises(rp.Unverifiable) as ctx:
            rp.resolve_baseline(Args(), "o/r", ROOT, env={}, run=no_tools)
        self.assertIn("token", str(ctx.exception))

    def test_an_api_failure_is_an_error(self):
        def broken(path):
            raise OSError("network down")

        with self.assertRaises(rp.Unverifiable) as ctx:
            rp.resolve_baseline(Args(), "o/r", ROOT, get=broken, env={}, run=no_tools)
        self.assertIn("cannot read the production deployments", str(ctx.exception))

    def test_a_record_that_was_read_and_holds_no_success_builds_everything_on_purpose(self):
        tag, note = rp.resolve_baseline(
            Args(), "o/r", ROOT, get=fake_github({"v0.1.5": [(50, "failure")]}), env={}, run=no_tools
        )
        self.assertIsNone(tag)
        self.assertIn("building everything", note)
        p = rp.make_plan(ROOT, baseline_ref=tag, show_fn=lambda *a: None)
        self.assertEqual(p["reuse"], {})
        self.assertIn("\n{}\n", rp.render_pins(p["reuse"], KEYS))

    def test_pins_write_without_credentials_fails_and_leaves_the_file_alone(self):
        import os

        path = ROOT / rp.PINS_REL
        before = path.read_text(encoding="utf-8")
        saved = {k: os.environ.pop(k, None) for k in ("GITHUB_REPOSITORY", "GITHUB_TOKEN", "GH_TOKEN")}
        try:
            code = rp.main(["pins", "--write"], run=no_tools)
        finally:
            for k, v in saved.items():
                if v is not None:
                    os.environ[k] = v
            if path.read_text(encoding="utf-8") != before:
                path.write_text(before, encoding="utf-8")
                self.fail("pins --write overwrote the pins file although it could not verify the baseline")
        self.assertEqual(code, 1)

    def test_check_runs_to_the_end_with_matching_pins_and_fails_with_different_ones(self):
        """The `check` branch of main: it names the baseline in both of its messages (a name left undefined
        there raised NameError and blocked every release build, whether or not the pins matched)."""
        import contextlib
        import io
        from unittest import mock

        have = rp.committed_pins(ROOT)
        plan = {"baseline": "v0.1.5", "reuse": dict(have), "affected": ["antarmuka-portal"]}
        out = io.StringIO()
        with mock.patch.object(rp, "build_plan", return_value=plan), contextlib.redirect_stdout(out):
            code = rp.main(["check"], run=no_tools)
        self.assertEqual(code, 0, out.getvalue())
        self.assertIn("against v0.1.5", out.getvalue())

        other = {"baseline": "v0.1.5", "reuse": {"antarmuka-portal": "v0.1.5"}, "affected": []}
        out = io.StringIO()
        with mock.patch.object(rp, "build_plan", return_value=other), contextlib.redirect_stdout(out):
            code = rp.main(["check"], run=no_tools)
        if have == other["reuse"]:
            self.skipTest("the committed pins happen to equal the canned plan")
        self.assertEqual(code, 1)
        self.assertIn("against v0.1.5", out.getvalue())

    def test_the_repository_is_found_from_the_flag_then_the_environment_then_origin_then_gh(self):
        self.assertEqual(rp.discover_repo("a/b", {"GITHUB_REPOSITORY": "c/d"}, no_tools), "a/b")
        self.assertEqual(rp.discover_repo(None, {"GITHUB_REPOSITORY": "c/d"}, no_tools), "c/d")
        self.assertEqual(rp.discover_repo(None, {}, answering("https://github.com/e/f.git\n")), "e/f")
        self.assertEqual(rp.discover_repo(None, {}, answering("git@github.com:g/h.git\n")), "g/h")
        calls = []

        def run(cmd, **kw):
            calls.append(cmd[0])
            return answering("" if cmd[0] == "git" else "i/j\n")(cmd)

        self.assertEqual(rp.discover_repo(None, {}, run), "i/j")
        self.assertEqual(calls, ["git", "gh"])
        self.assertIsNone(rp.discover_repo(None, {}, no_tools))

    def test_the_token_comes_from_the_environment_then_gh(self):
        self.assertEqual(rp.discover_token({"GITHUB_TOKEN": "t1", "GH_TOKEN": "t2"}, no_tools), "t1")
        self.assertEqual(rp.discover_token({"GH_TOKEN": "t2"}, no_tools), "t2")
        self.assertEqual(rp.discover_token({}, answering("t3\n")), "t3")
        self.assertIsNone(rp.discover_token({}, no_tools))


class RegistryProbe(unittest.TestCase):
    def test_found_missing_and_unknown_are_three_different_answers(self):
        self.assertTrue(rp.registry_has("o", "antarmuka-portal", "v0.1.5", answering("")))
        self.assertFalse(rp.registry_has("o", "antarmuka-portal", "v0.1.5", answering("", 1, "manifest unknown")))
        self.assertFalse(rp.registry_has("o", "antarmuka-portal", "v0.1.5", answering("", 1, "no such manifest: ghcr.io/o/x")))
        with self.assertRaises(rp.Unverifiable) as ctx:
            rp.registry_has("o", "antarmuka-portal", "v0.1.5", answering("", 1, "unauthorized: authentication required"))
        self.assertIn("docker login ghcr.io", str(ctx.exception))

    def test_no_docker_is_an_error_not_a_missing_image(self):
        def gone(cmd, **kw):
            raise FileNotFoundError("docker")

        with self.assertRaises(rp.Unverifiable):
            rp.registry_has("o", "antarmuka-portal", "v0.1.5", gone)

    def test_an_empty_or_malformed_owner_is_an_error_never_a_broken_reference(self):
        calls = []

        def spy(cmd, **kw):
            calls.append(cmd)
            return answering("")(cmd)

        for owner in ("", "-bad", "a/b", "has space"):
            with self.assertRaises(rp.Unverifiable, msg=owner):
                rp.registry_has(owner, "antarmuka-portal", "v0.1.5", spy)
        self.assertEqual(calls, [], "no docker command may be run with an invalid owner")
        with self.assertRaises(rp.Unverifiable):
            rp.owner_of("no-slash")
        with self.assertRaises(rp.Unverifiable):
            rp.owner_of("/name")
        self.assertEqual(rp.owner_of("analisaperlengkapan/simpel2"), "analisaperlengkapan")


class OwnerIsFoundOnce(unittest.TestCase):
    """Without any Actions variable the owner comes from the same discovery as the repository: the image
    references the registry probe builds must carry it."""

    def run_pins(self, origin: str):
        docker_calls: list[str] = []

        def run(cmd, **kw):
            if cmd[:3] == ["git", "remote", "get-url"]:
                return answering(origin + "\n")(cmd)
            if cmd[:3] == ["gh", "auth", "token"]:
                return answering("token-from-gh\n")(cmd)
            if cmd[:2] == ["docker", "manifest"]:
                docker_calls.append(cmd[3])
                return answering("")(cmd)
            return Nothing()

        args = type("A", (), {"cmd": "pins", "baseline": "v0.1.6", "target": "HEAD", "exclude_tag": None,
                              "no_verify": False, "repo": None, "check_images": False})()
        saved = {k: __import__("os").environ.pop(k, None) for k in ("GITHUB_REPOSITORY", "GITHUB_REPOSITORY_OWNER", "GITHUB_TOKEN", "GH_TOKEN")}
        try:
            plan = rp.build_plan(
                args, run=run, env={}, get=fake_github({"v0.1.6": [(60, "success")]}),
                diff_fn=lambda b, t, r: ["antarmuka/portal/src/app.rs"],
                sha_fn=lambda tag, root: f"sha-{tag}", show_fn=production("v0.1.6"),
            )
        finally:
            for k, v in saved.items():
                if v is not None:
                    __import__("os").environ[k] = v
        return plan, docker_calls

    def check(self, origin: str):
        plan, docker_calls = self.run_pins(origin)
        self.assertEqual(plan["affected"], ["antarmuka-portal"])
        self.assertEqual(len(docker_calls), 5, "one probe per unchanged image")
        for image in docker_calls:
            self.assertTrue(image.startswith("ghcr.io/analisaperlengkapan/simpelv2-"), image)
            self.assertNotIn("ghcr.io//", image)
            self.assertTrue(image.endswith(":v0.1.6"), image)
        # and the pins file is written from that plan
        import tempfile

        with tempfile.TemporaryDirectory() as tmp:
            target = Path(tmp) / "pins.yaml"
            target.write_text(rp.render_pins(plan["reuse"], KEYS), encoding="utf-8")
            self.assertEqual(len(rp.parse_pins(target.read_text(encoding="utf-8"), KEYS)), 5)

    def test_an_https_origin_without_any_actions_variable(self):
        self.check("https://github.com/analisaperlengkapan/simpel2.git")

    def test_an_ssh_origin_without_any_actions_variable(self):
        self.check("git@github.com:analisaperlengkapan/simpel2.git")

    def test_an_origin_that_is_not_github_stops_before_any_probe(self):
        with self.assertRaises(rp.Unverifiable):
            self.run_pins("https://gitlab.example.com/x/y.git")


if __name__ == "__main__":
    unittest.main(verbosity=1)
