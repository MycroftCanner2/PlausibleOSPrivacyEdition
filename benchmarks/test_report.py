"""Regression checks for the recorded run and the public report generator."""
import csv
import hashlib
import json
import os
from pathlib import Path
import statistics
import tempfile
import unittest
from xml.etree import ElementTree

from analyze import summarize
from fixture import bitmap
from report import make_report
from run import HERE, PROFILES, MODES
import viewport


RECORD = Path(os.environ.get("PLAUSIBLEOS_TEST_RECORD", HERE / "results/m4-max.json"))


class TestReport(unittest.TestCase):
    def setUp(self):
        self.data = json.loads(RECORD.read_text())

    def test_input_bytes(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            (root / "BENCH.BMP").write_bytes(bitmap())
            viewport.make(root, 128)
            for path in root.iterdir():
                digest = hashlib.sha256(path.read_bytes()).hexdigest()
                self.assertEqual(digest, self.data["meta"]["sha256"][path.name])

    def test_no_warmup_or_slow_profile_in_headline(self):
        summary = summarize(self.data)
        for mode in MODES:
            def median(host):
                return statistics.median(row["ns"] for row in self.data["rows"]
                                         if row["round"] > 0 and row["host"] == host
                                         and row["mode"] == mode)
            task = summary["tasks"][mode]
            best_ns = min(median(host) for host in PROFILES)
            self.assertAlmostEqual(best_ns / median("native"), task["speed"][task["best"]])
        for row in self.data["rows"]:
            if not row["round"] and row["host"] == "native":
                row["ns"] = 10**12
        self.assertEqual(summary["tasks"], summarize(self.data)["tasks"])

    def test_reject_incomplete_or_changed_run(self):
        dropped = self.data["rows"].pop()
        with self.assertRaisesRegex(ValueError, "samples"):
            summarize(self.data)
        self.data["rows"].append(dropped)
        row = next(r for r in self.data["rows"] if r["mode"] == "GDI")
        row["image"]["probes_sha256"] = "0" * 64
        with self.assertRaisesRegex(ValueError, "frame or probes"):
            summarize(self.data)

    def test_reject_clock_and_application_errors(self):
        row = next(r for r in self.data["rows"] if r["mode"] == "NP" and r["host"] in PROFILES)
        previous = row["poll_ns"]
        row["poll_ns"] = 0
        with self.assertRaisesRegex(ValueError, "Clock disagreement"):
            summarize(self.data)
        row["poll_ns"] = previous
        row["result"]["PASS"] = "0"
        with self.assertRaisesRegex(ValueError, "NP failed"):
            summarize(self.data)

    def test_all_exports(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            make_report(RECORD, root)
            page = (root / "Benchmark.html").read_text()
            self.assertNotIn("{{", page)
            self.assertIn("DOSBox-X", page)
            raw = page.split('id="raw">', 1)[1].split("</script>", 1)[0]
            self.assertEqual(json.loads(raw), self.data)
            self.assertEqual(json.loads((root / "Benchmark.json").read_text()), self.data)
            with (root / "Benchmark.csv").open() as stream:
                samples = list(csv.DictReader(stream))
            self.assertEqual([int(row["wall_ns"]) for row in samples],
                             [row["ns"] for row in self.data["rows"]])
            chart = root / "Benchmark.svg"
            ElementTree.parse(chart)
            if RECORD == HERE / "results/m4-max.json":
                self.assertEqual(chart.read_bytes(), RECORD.with_suffix(".svg").read_bytes())


if __name__ == "__main__":
    unittest.main()
