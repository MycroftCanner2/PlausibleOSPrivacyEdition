"""Validate the complete run, then compare medians with the fastest guest for each task."""
import argparse
import hashlib
import json
import statistics
from pathlib import Path

from guest import check, validate_app
from run import MODES, PROFILES, FRAMES, ROOT, SEED, schedule, digest
import viewport


def validate(data, check_sources=True):
    m, rows = data["meta"], data["rows"]
    check(m["profiles"] == PROFILES and m["seed"] == SEED, "Unknown run configuration")
    check(m["frames"] == FRAMES and m["arch"] == "arm64", "Wrong workload or architecture")
    check(m["rounds"] > 0, "No measured rounds")
    check(m["calc_diagnostic"]["native"] == m["calc_diagnostic"]["win16"] == "579.",
          "Calculator diagnostic failed")
    if check_sources:
        for path, sha in m["harness_sha256"].items():
            file = (ROOT / path).resolve()
            check(file.is_relative_to(ROOT) and file.is_file() and digest(file) == sha,
                  f"Benchmark file differs from recorded run: {path}")
    expected = list(schedule(m["rounds"], "control" in m))
    check(len(rows) == len(expected), f"Expected {len(expected)} samples, got {len(rows)}")
    frame, probes = viewport.reference(FRAMES)
    reference = dict(pixels=len(frame), probes=len(probes),
                     frame_sha256=hashlib.sha256(frame).hexdigest(),
                     probes_sha256=hashlib.sha256(probes).hexdigest())
    for row, task in zip(rows, expected):
        r, mode, host = task
        check((row["round"], row["mode"], row["host"]) == task, f"Expected {task}")
        ns = row["ns"]
        check(type(ns) is int and ns > 0, f"Invalid time: {task}")
        if mode == "GDI":
            check(row["image"] == reference, f"Incorrect frame or probes: {task}")
        if host in PROFILES:
            check(set(row["interrupts"]) <= {"68", "5C"} and row["int_0d"] == 0,
                  f"Unexpected guest interrupt: {task}")
            check(abs(row["poll_ns"] - ns) < max(10_000_000, ns // 10),
                  f"Clock disagreement: {task}")
            result = row["result"]
            if mode == "GDI":
                check(result["MODE"] == mode and result["PHASE"] == "done"
                      and result["PASS"] == "1" and result["OBSERVED"] == "320x200"
                      and int(result["ITERATIONS"]) == int(result["PROBES"]) == FRAMES
                      and int(result["ACTIONS"]) == FRAMES * 3, f"Invalid GDI sample: {task}")
            else:
                validate_app(mode, result)
    return reference


def distribution(values):
    deciles = statistics.quantiles(values, n=10, method="inclusive") if len(values) > 1 else values
    return {"median": statistics.median(values), "p10": deciles[0], "p90": deciles[-1],
            "min": min(values), "max": max(values), "values": values}


def summarize(data):
    reference = validate(data)
    meta = data["meta"]
    hosts = ["native"] + (["control"] if "control" in meta else []) + list(PROFILES)
    timed = [r for r in data["rows"] if r["round"] > 0]

    def group(mode, host):
        values = [r["ns"] / 1e6 for r in timed if r["mode"] == mode and r["host"] == host]
        return distribution(values)

    empty = {p: group("EMPTY", p) for p in PROFILES}
    tasks = {}
    for mode in MODES:
        series = {h: group(mode, h) for h in hosts}
        best = min(PROFILES, key=lambda h: series[h]["median"])
        speed = {h: s["median"] / series["native"]["median"] for h, s in series.items()}
        # A deliberately adverse comparison over all observations, not a confidence interval.
        floor = min(series[h]["min"] for h in PROFILES) / series["native"]["max"]
        tasks[mode] = dict(series=series, best=best, speed=speed, slowest_vs_fastest=floor)
    clocks = [abs(r["poll_ns"] - r["ns"]) / 1e6 for r in timed
              if r["host"] in PROFILES and r["mode"] != "EMPTY"]
    return dict(meta=meta, tasks=tasks, empty=empty, reference=reference,
                samples=len(timed), max_clock_difference_ms=max(clocks))


def console(summary):
    print("Wall-clock milliseconds per batch. Each guest column is a separate DOSBox-X setting.")
    hosts = list(summary["tasks"]["GDI"]["series"])
    print(f"{'batch':>9s}", *(f"{h:>13s}" for h in hosts), "   best/native    min/max")
    for mode in (*MODES, "EMPTY"):
        task = summary["tasks"].get(mode)
        series = task["series"] if task else summary["empty"]
        columns = [f"{series[h]['median']:13.4f}" if h in series else " " * 13 for h in hosts]
        print(f"{mode:>9s}", *columns,
              f"{task['speed'][task['best']]:13.2f}x {task['slowest_vs_fastest']:9.2f}x" if task else "")
    print("Verified", summary["samples"], "measured batches plus one warmup round.")


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("record", type=Path)
    args = p.parse_args()
    console(summarize(json.loads(args.record.read_text())))
