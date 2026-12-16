#!/usr/bin/env python3
"""Tests for prepare-release.py: version selection and the narrow values-file edit."""
from __future__ import annotations

import importlib.util
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("prepare_release", ROOT / "infra" / "scripts" / "prepare-release.py")
pr = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(pr)


class VersionTests(unittest.TestCase):
    def test_latest_final_ignores_rc_and_unrelated_tags(self):
        tags = ["v0.1.6", "v0.1.7-rc2", "nightly", "v0.1.7", "v0.2.0-rc1"]
        self.assertEqual(pr.latest_final(tags), "v0.1.7")

    def test_bump(self):
        self.assertEqual(pr.bump_version("0.1.7", "patch"), "0.1.8")
        self.assertEqual(pr.bump_version("0.1.7", "minor"), "0.2.0")
        self.assertEqual(pr.bump_version("0.1.7", "major"), "1.0.0")

    def test_next_rc_counts_only_the_same_base(self):
        tags = ["v0.1.8-rc1", "v0.1.8-rc3", "v0.1.9-rc9"]
        self.assertEqual(pr.next_rc(tags, "0.1.8"), 4)
        self.assertEqual(pr.next_rc(tags, "0.2.0"), 1)


class ValuesTests(unittest.TestCase):
    def test_replaces_only_global_image_tag_and_keeps_comment(self):
        text = (
            "global:\n"
            "  environment: staging\n"
            "  # a note\n"
            "  imageTag: v0.1.7-rc2  # trailing note\n"
            "  imagePullPolicy: IfNotPresent\n"
            "other:\n"
            "  imageTag: untouched\n"
        )
        out, ok = pr.set_global_image_tag(text, "v0.1.8-rc1")
        self.assertTrue(ok)
        self.assertIn("  imageTag: v0.1.8-rc1  # trailing note\n", out)
        self.assertIn("  imageTag: untouched\n", out)
        self.assertNotIn("v0.1.7-rc2", out)

    def test_refuses_a_file_without_global_image_tag(self):
        out, ok = pr.set_global_image_tag("other:\n  imageTag: v1.0.0\n", "v1.0.1-rc1")
        self.assertFalse(ok)
        self.assertEqual(out, "other:\n  imageTag: v1.0.0\n")

    def test_does_not_cross_into_the_next_top_level_key(self):
        text = "global:\n  environment: staging\nnamespace:\n  imageTag: nope\n"
        out, ok = pr.set_global_image_tag(text, "v1.0.1-rc1")
        self.assertFalse(ok)
        self.assertEqual(out, text)


if __name__ == "__main__":
    unittest.main()
