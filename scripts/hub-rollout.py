#!/usr/bin/env python3
"""Opt-in file adapter for a self-hosted service. No listener, hooks or sends."""
import argparse
from fractions import Fraction
import importlib.util
import os
from pathlib import Path
import re
import stat
import sys

# Load only the adjacent, operator-installed verifier. No module paths from
# policies, documents, experiment output, environment variables or feedback.
spec = importlib.util.spec_from_file_location("experiment", Path(__file__).resolve().with_name("hub-experiment.py"))
exp = importlib.util.module_from_spec(spec)
spec.loader.exec_module(exp)
require = exp.require
LABELS = ("errorIncreaseBps", "latencyIncreaseMs", "passDropBps", "negativeIncreaseBps")
STATE = "service-rollout.json"


def owned(path, readonly=False):
    info = path.lstat()
    require(info.st_uid == os.geteuid() and stat.S_ISREG(info.st_mode)
            and info.st_nlink == 1 and stat.S_IMODE(info.st_mode) in ((0o400,) if readonly else (0o400, 0o600)),
            "Expected a private owner-controlled file")


def number(n, lo, hi):
    return type(n) is int and lo <= n <= hi


def policy(path, root):
    parent = path.parent.resolve(strict=True)
    info = parent.stat()
    require(not parent.is_relative_to(root) and info.st_uid == os.geteuid()
            and stat.S_IMODE(info.st_mode) == 0o700, "Policy requires a separate private directory")
    owned(path, True)
    raw = exp.read(path, 16384)
    p = exp.parse(raw)
    exp.exact(p, "schema task approval file maxPercent buckets dependents minSamples thresholds")
    require(p["schema"] == "openlark.rollout.v1" and exp.valid_hash(p["approval"]),
            "Invalid rollout policy")
    exp.safe_path(p["file"])
    require(p["file"].lower().endswith((".json", ".toml", ".ini", ".yaml", ".yml",
                                        ".conf", ".md", ".txt", ".rst")), "Unsupported file format")
    cap, buckets = p["maxPercent"], p["buckets"]
    require(number(cap, 1, 100) and type(buckets) is list and len(buckets) == cap
            and all(number(b, 0, 99) for b in buckets) and len(set(buckets)) == cap,
            "Specify a distinct rollout bucket per approved percentage point")
    deps = p["dependents"]
    require(type(deps) is list and 0 < len(deps) <= 64 and len(set(deps)) == len(deps)
            and all(re.fullmatch(r"(project|report):[A-Za-z0-9][A-Za-z0-9_.-]{0,63}", d) for d in deps),
            "Expected unique registered projects or reports")
    require(number(p["minSamples"], 1, 10**7), "Invalid sample threshold")
    exp.exact(p["thresholds"], " ".join(LABELS))
    for k in LABELS:
        require(number(p["thresholds"][k], 0, 60000 if k == "latencyIncreaseMs" else 10000),
                "Invalid regression tolerance")
    return p, exp.sha(raw)


def verify(root, p):
    s = exp.parse(exp.read(root / "state.json", 16384))
    exp.exact(s, "proposal candidate planSha256 baselineDigest candidateDigest baseline candidateMetrics rollout")
    exp.validate_proposal(s["proposal"])
    require(p["task"] == s["proposal"]["task"] and exp.fingerprint(s) == p["approval"],
            "Wrong experiment, version or approval")
    raw = exp.read(root / "plan.json")
    require(exp.sha(raw) == s["planSha256"], "Plan changed")
    plan = exp.parse(raw)
    exp.validate_plan(plan)
    exp.check_state(s, plan)
    require(s["rollout"]["decision"] != "rejected" and p["file"] in plan["files"],
            "No approved file for this experiment")
    return s, plan


def summary(row):
    exp.exact(row, "requests errors passed latencyTotalMs negative")
    n = row["requests"]
    require(number(n, 1, 10**9) and number(row["errors"], 0, n) and number(row["negative"], 0, n)
            and number(row["passed"], 0, n - row["errors"]) and number(row["latencyTotalMs"], 0, n * 10**6),
            "Invalid measurement counts")
    return [Fraction(row[key] * factor, n) for key, factor in
            (("errors", 10000), ("latencyTotalMs", 1), ("passed", -10000), ("negative", 10000))]


def outcome(metrics, p):
    exp.exact(metrics, "schema approval window percent baseline candidate")
    require(metrics["schema"] == "openlark.metrics.v1" and metrics["approval"] == p["approval"]
            and number(metrics["window"], 1, 10**9)
            and number(metrics["percent"], 1, p["maxPercent"]), "Wrong observation scope")
    old, new = summary(metrics["baseline"]), summary(metrics["candidate"])
    deltas = {k: b - a for k, a, b in zip(LABELS, old, new)}
    failed = [key for key, value in deltas.items() if value > p["thresholds"][key]]
    if min(metrics[k]["requests"] for k in ("baseline", "candidate")) < p["minSamples"]:
        failed.append("insufficientSamples")
    return {"measurements": metrics, "failed": failed,
            "deltas": {k: round(float(v), 4) for k, v in deltas.items()}}


def event(state, reason, percent, comparison=None):
    events = state["events"]
    row = {"seq": len(events) + 1, "reason": reason, "percent": percent,
           "suspendExperience": percent == 0, "comparison": comparison}
    if comparison:
        state["window"] = comparison["measurements"]["window"]
    state["percent"] = percent
    events.append(row)


def validate(state, p, digest):
    exp.exact(state, "schema policySha256 approval task percent window events")
    require(state["schema"] == "openlark.rollout.state.v1" and state["policySha256"] == digest
            and state["approval"] == p["approval"] and state["task"] == p["task"]
            and type(state["events"]) is list and 1 <= len(state["events"]) <= 512,
            "Invalid state or policy change")
    # Reconstruct transitions so a stale or corrupt pointer cannot open buckets.
    percent, window, passed = 0, 0, False
    for i, row in enumerate(state["events"]):
        exp.exact(row, "seq reason percent suspendExperience comparison")
        reason, next_percent, result = row["reason"], row["percent"], row["comparison"]
        require(row["seq"] == i + 1 and number(next_percent, 0, p["maxPercent"])
                and row["suspendExperience"] is (next_percent == 0), "Invalid event")
        if i == 0:
            require(reason == "activated" and 1 <= next_percent <= 25 and result is None,
                    "Expected initial canary")
        else:
            require(percent > 0, "Already rolled back")
            if result is not None:
                m = result["measurements"]
                require(outcome(m, p) == result and m["window"] == window + 1
                        and m["percent"] == percent, "Invalid comparison")
                window += 1
                passed = not result["failed"]
                require((reason, next_percent) == (("healthy", percent) if passed else ("regression", 0)),
                        "Unexpected comparison outcome")
            elif reason == "advanced":
                require(passed and next_percent > percent, "Missing successful comparison")
                passed = False
            else:
                require(reason in ("manual", "withdrawn", "integrity", "capacity") and next_percent == 0,
                        "Invalid rollback")
        percent = next_percent
    require(number(state["percent"], 0, 100) and state["percent"] == percent
            and number(state["window"], 0, 10**9) and state["window"] == window, "Invalid pointer")


def view(state):
    return {"approval": state["approval"], "task": state["task"], **state["events"][-1]}


def notifications(state, dep):
    # Each recipient has a stable cursor and ID. Persist the canonical event
    # once, with its routing decision, so rollback and notification are atomic.
    rows = []
    for entry in state["events"]:
        key = exp.sha(exp.canonical([state["policySha256"], dep, entry["seq"]]))
        rows.append({"id": key, "dependency": dep, "task": state["task"],
                     "approval": state["approval"], **entry})
    return {"notifications": rows}


def operate(args, root):
    path = root / STATE
    p, digest = policy(args.policy, root)
    if args.action in ("activate", "advance", "rollback"):
        require(args.approve_policy == digest, "Independent policy approval required")
    if args.action == "activate":
        require(not path.exists() and not path.is_symlink(), "A decision already exists")
        require(number(args.percent, 1, min(p["maxPercent"], 25)), "Start within the approved canary")
        state = {"schema": "openlark.rollout.state.v1", "approval": p["approval"], "policySha256": digest,
                 "task": p["task"], "percent": 0, "window": 0, "events": []}
    else:
        owned(path)
        state = exp.parse(exp.read(path, 2 * 1024 * 1024))
        validate(state, p, digest)
        if args.action == "notifications":
            require(args.dependency in p["dependents"], "Unregistered dependency")
            return notifications(state, args.dependency)
    if args.action == "read":
        require(args.file == p["file"] and number(args.bucket, 0, 99), "Unapproved file or bucket")

    def save():
        validate(state, p, digest)
        exp.write_json(path, state)
        return view(state)

    if args.action == "rollback":
        if state["percent"]:
            event(state, "manual", 0)
            return save()
        return view(state)
    if args.action == "observe":
        owned(args.metrics)
        metrics = exp.parse(exp.read(args.metrics, 8192))
        comparison = outcome(metrics, p)
        for row in state["events"]:
            if row["comparison"] == comparison:
                return view(state)
        require(metrics["window"] == state["window"] + 1 and metrics["percent"] == state["percent"],
                "Expected a fresh window for the active split")

    s, plan = verify(root, p)
    before = exp.read_bundle(root / "baseline", plan["files"], s["baselineDigest"])
    if args.action != "activate" and not state["percent"]:
        require(args.action == "read", "Rollout is closed")
        return before[p["file"]]
    reason = None
    if s["rollout"]["decision"] == "reverted":
        reason = "withdrawn"
    elif len(state["events"]) >= 511 and args.action != "read":
        reason = "capacity"
    else:
        try:
            after = exp.read_bundle(root / "candidate", plan["files"], s["candidateDigest"])
            n, ms, cost = exp.measure(after, plan["monitor"])
            require(n == len(plan["monitor"]) and exp.budget_ok(plan, ms, cost), "Monitor failed")
        except (OSError, exp.Refused):
            reason = "integrity"
    if reason:
        require(args.action != "activate", "Candidate unavailable")
        event(state, reason, 0)
        result = save()
        return before[p["file"]] if args.action == "read" else result

    if args.action == "read":
        selected = args.bucket in p["buckets"][:state["percent"]]
        return (after if selected else before)[p["file"]]
    if args.action == "activate":
        event(state, "activated", args.percent)
    elif args.action == "observe":
        event(state, "regression" if comparison["failed"] else "healthy",
              0 if comparison["failed"] else state["percent"], comparison)
    elif args.action == "advance":
        require(state["events"][-1]["reason"] == "healthy"
                and state["percent"] < args.percent <= p["maxPercent"], "Promotion refused")
        event(state, "advanced", args.percent)
    return save()


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    subs = parser.add_subparsers(dest="action", required=True)
    for action in ("activate", "advance", "rollback", "read", "observe", "notifications"):
        op = subs.add_parser(action, allow_abbrev=False)
        op.add_argument("--out", type=Path, required=True)
        op.add_argument("--policy", type=Path, required=True)
        if action in ("activate", "advance", "rollback"):
            op.add_argument("--approve-policy", required=True)
        if action in ("activate", "advance"):
            op.add_argument("--percent", type=int, required=True)
        if action == "read":
            op.add_argument("--file", required=True)
            op.add_argument("--bucket", type=int, required=True)
        if action == "observe":
            op.add_argument("--metrics", type=Path, required=True)
        if action == "notifications":
            op.add_argument("--dependency", required=True)
    args = parser.parse_args()
    with exp.locked(args.out) as root:
        result = operate(args, root)
    sys.stdout.buffer.write(result if isinstance(result, bytes) else exp.canonical(result) + b"\n")


if __name__ == "__main__":
    try:
        main()
    except exp.Refused as error:
        sys.exit("Refused: " + str(error))
    except (OSError, ValueError, TypeError, KeyError, OverflowError, RecursionError):
        sys.exit("Refused: invalid or unavailable rollout input")
