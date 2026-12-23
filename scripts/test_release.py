#!/usr/bin/env python3
"""Tests for release.py: python scripts/test_release.py"""
import argparse
import json
import pathlib
import sys
import tempfile
import unittest

sys.dont_write_bytecode = True  # importing release.py must not leave a cache folder in the repository

import release  # noqa: E402


def row(**changes):
    base = {"id": "ticks", "what": "tick loop", "runs": 5, "median_ms": 12.3, "budget_ms": 3000}
    return {**base, "tick_ms": 0.006, "ran": True, "ok": True, "baseline_median_ms": None, **changes}


def report(**changes):
    return {"cpu": "Test CPU", "threads": 4, "targets": [row(**changes)]}


class Notes(unittest.TestCase):
    def write(self, folder, version, **changes):
        for p in release.PLATFORMS:
            (folder / f"playground-{version}-{p}.zip").write_bytes(b"zip")
            (folder / f"bench-{p}.json").write_text(json.dumps(report(**changes)))

    def run_notes(self, folder, version="m9.9"):
        release.notes(argparse.Namespace(version=version, dist=str(folder), previous="m9.8"))
        return (folder / "RELEASE_NOTES.md").read_text()

    def test_every_platform_is_listed_with_its_numbers(self):
        with tempfile.TemporaryDirectory() as tmp:
            folder = pathlib.Path(tmp)
            self.write(folder, "m9.9")
            text = self.run_notes(folder)
            self.assertIn("| tick loop | 12.3 | 12.3 | 12.3 | 3,000 |", text)
            self.assertIn("| tick loop | 0.006 | 0.006 | 0.006 |", text)
            self.assertNotIn("Percentages compare", text)
            for p in release.PLATFORMS:
                self.assertIn(f"/releases/download/m9.9/playground-m9.9-{p}.zip", text)
            self.assertEqual(len((folder / "SHA256SUMS.txt").read_text().splitlines()), 3)

    def test_a_missing_platform_or_failed_benchmark_stops_the_release(self):
        with tempfile.TemporaryDirectory() as tmp:
            folder = pathlib.Path(tmp)
            self.write(folder, "m9.9", ran=False, ok=False)
            with self.assertRaisesRegex(SystemExit, "failed to run: ticks on"):
                self.run_notes(folder)
            (folder / "bench-macos-arm64.json").unlink()
            with self.assertRaisesRegex(SystemExit, "missing: bench-macos-arm64.json"):
                self.run_notes(folder)

    def test_cells_show_the_change_and_a_missed_budget(self):
        self.assertEqual(release.bench_cell(row(median_ms=110, baseline_median_ms=100.0)), "110 (+10%)")
        self.assertEqual(release.bench_cell(row(median_ms=4000.0, ok=False)), "4,000 (over budget)")
        self.assertEqual(release.bench_cell(None), "-")

    def test_release_names_are_plain(self):
        self.assertEqual(release.check_version("m2.8"), "m2.8")
        for bad in ("", "../m1", "m1 x", "m1/x", "-m1"):
            with self.assertRaises(SystemExit):
                release.check_version(bad)


class Notices(unittest.TestCase):
    def test_licence_files_are_recognised(self):
        for name in ("LICENSE", "LICENSE-MIT", "license.txt", "COPYING", "NOTICE", "OFL.txt", "UFL.txt",
                     "emoji-icon-font-mit-license.txt", "LICENSE_APACHE.md"):
            self.assertTrue(release.LICENCE_FILE.match(name), name)
        for name in ("README.md", "lib.rs", "licensing_notes.txt"):
            self.assertFalse(release.LICENCE_FILE.match(name), name)

    def test_only_what_is_linked_into_the_game_is_listed(self):
        def pkg(name, source="registry"):
            return {"id": name, "name": name, "version": "1.0.0", "source": source}

        def dep(name, kind=None):
            return {"pkg": name, "dep_kinds": [{"kind": kind}]}

        metadata = {
            "packages": [pkg("pg-app", None), pkg("pg-core", None), pkg("a"), pkg("b"), pkg("tests"), pkg("other")],
            "resolve": {"nodes": [
                {"id": "pg-app", "deps": [dep("pg-core"), dep("tests", "dev")]},
                {"id": "pg-core", "deps": [dep("a")]},
                {"id": "a", "deps": [dep("b", "build")]},
                {"id": "b", "deps": []}, {"id": "tests", "deps": []}, {"id": "other", "deps": []},
            ]},
        }
        self.assertEqual([p["name"] for p in release.shipped_crates(metadata)], ["a", "b"])


if __name__ == "__main__":
    unittest.main()
