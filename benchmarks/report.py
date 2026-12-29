#!/usr/bin/env python3
"""Build a standalone comparison, a spreadsheet-friendly CSV and a raw data export."""
import argparse
import base64
import csv
import json
from pathlib import Path
from analyze import summarize, console
from run import ROOT, HERE
from viewport import reference
from card import chart


def make_report(record, output):
    data = json.loads(record.read_text())
    result = summarize(data)
    output.mkdir(parents=True, exist_ok=True)
    logo = base64.b64encode((ROOT / "assets/brand/Janus.png").read_bytes()).decode("ascii")
    payload = json.dumps(result, separators=(",", ":")).replace("<", r"\u003c")
    raw = json.dumps(data, separators=(",", ":")).replace("<", r"\u003c")
    template = (HERE / "report.html").read_text()
    page = template.replace("{{JANUS}}", logo).replace("{{SUMMARY}}", payload).replace("{{RAW}}", raw)
    pixels, _ = reference(result["meta"]["frames"])
    page = page.replace("{{REFERENCE}}", base64.b64encode(pixels).decode("ascii"))
    (output / "Benchmark.svg").write_text(chart(result))
    (output / "Benchmark.html").write_text(page)
    (output / "Benchmark.json").write_text(record.read_text())
    with (output / "Benchmark.csv").open("w", newline="") as stream:
        writer = csv.writer(stream)
        writer.writerow(["round", "warmup", "batch", "system", "core", "cycles", "wall_ns",
                         "poll_ns", "guest_ms", "pixels_verified", "probes_verified"])
        for row in data["rows"]:
            config = result["meta"]["profiles"].get(row["host"], {})
            image = row.get("image", {})
            writer.writerow([row["round"], int(row["round"] == 0), row["mode"], row["host"],
                             config.get("core"), config.get("cycles"), row["ns"], row.get("poll_ns"),
                             row.get("result", {}).get("GUEST_MS"), image.get("pixels"),
                             image.get("probes")])
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("record", type=Path)
    parser.add_argument("--out", type=Path, default=ROOT / "dist")
    args = parser.parse_args()
    console(make_report(args.record, args.out))
