#!/usr/bin/env python3
"""Preserve LibreWolf's signed-package policies and apply the I2P restrictions."""
import argparse
import json
from pathlib import Path


def merge(vendor, overlay):
    if not isinstance(vendor, dict) or not isinstance(vendor.get("policies"), dict):
        raise ValueError("LibreWolf vendor policies are missing or malformed")
    if not isinstance(overlay, dict) or not isinstance(overlay.get("policies"), dict):
        raise ValueError("I2P route restrictions are missing or malformed")
    result = dict(vendor)
    policies = dict(vendor["policies"])
    for name, value in overlay["policies"].items():
        # Replace whole network policies, so vendor bypass lists or alternate
        # proxies cannot survive. Merge individual preference locks only.
        previous = policies.get(name, {})
        if name == "Preferences":
            if not isinstance(previous, dict) or not isinstance(value, dict):
                raise ValueError("invalid preference policy")
            policies[name] = previous | value
        elif name not in {"Proxy", "WebsiteFilter", "DNSOverHTTPS", "Homepage"} and isinstance(previous, dict) and isinstance(value, dict):
            # Retain unrelated vendor flags (e.g. FirefoxHome Weather and
            # Stories). Only the explicitly supplied restriction wins.
            policies[name] = previous | value
        else:
            policies[name] = value
    result["policies"] = policies
    return result


def main():
    parser = argparse.ArgumentParser(__doc__)
    parser.add_argument("vendor", type=Path)
    parser.add_argument("overlay", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    result = merge(json.loads(args.vendor.read_text()), json.loads(args.overlay.read_text()))
    args.output.write_text(json.dumps(result, indent=2, sort_keys=True) + "\n")
    args.output.chmod(0o644)


if __name__ == "__main__":
    main()
