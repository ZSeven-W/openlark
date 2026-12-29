#!/usr/bin/env python3
"""Evaluate an operator-approved local diff against a bounded declarative plan.

Only inert files listed by the maintainer are materialized. No shell, repository
hooks, code from the candidate, commands from JSON, or network clients run here.
Use "route" to resolve a local canary bucket. Never points a production service
at a new tree. See docs/hub-experiment.md.
"""
import argparse
from contextlib import contextmanager
import hashlib
import json
import math
import os
from pathlib import Path
import re
import shutil
import stat
import subprocess
import sys
import tempfile
import time

SCHEMA = "openlark.experiment.v1"
RECEIPT = "openlark.experiment.receipt.v1"
MAX_FILE = 2 * 1024 * 1024
MAX_PATCH = 1024 * 1024
MAX_BUNDLE = 16 * 1024 * 1024
MAX_PLAN = 256 * 1024
MAX_CASES = 128
GIT = shutil.which("git", path=os.defpath)


class Refused(Exception):
    """Report only fixed diagnostics. Do not echo private inputs."""


def require(ok, msg):
    if not ok:
        raise Refused(msg)


def canonical(obj):
    return json.dumps(obj, sort_keys=True, ensure_ascii=False, allow_nan=False,
                      separators=(",", ":")).encode()


def sha(data):
    return hashlib.sha256(data).hexdigest()


def exact(obj, keys):
    require(type(obj) is dict and obj.keys() == set(keys.split()), "Unexpected object fields")


def unique(pairs):
    out = {}
    for key, value in pairs:
        require(key not in out, "Duplicate JSON field")
        out[key] = value
    return out


def parse(data):
    def invalid(_value):
        raise Refused("Non-finite numbers are not supported")
    return json.loads(data.decode("utf-8"), object_pairs_hook=unique, parse_constant=invalid)


def read(path, limit=MAX_PLAN):
    fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    with os.fdopen(fd, "rb") as f:
        info = os.fstat(fd)
        require(stat.S_ISREG(info.st_mode) and info.st_size <= limit, "Expected a bounded regular file")
        data = f.read(limit + 1)
    require(len(data) == info.st_size, "File changed during verification")
    return data


def write_json(path, data):
    # The containing directory is owned by this operator and private.
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as f:
        f.write(canonical(data) + b"\n")
        f.flush()
        os.fsync(f.fileno())
    os.replace(f.name, path)


def valid_hash(value, lengths=(64,)):
    return (isinstance(value, str) and len(value) in lengths
            and re.fullmatch("[a-f0-9]+", value))


def safe_path(name):
    require(isinstance(name, str) and 1 <= len(name) <= 220, "Invalid bundle path")
    parts = name.split("/")
    require(len(parts) <= 12 and all(re.fullmatch(r"[a-zA-Z0-9_][a-zA-Z0-9_.-]*", p)
            and not p.endswith(".") for p in parts), "Invalid bundle path")
    require(not name.lower().endswith((".key", ".p12", ".pem", ".p8", ".env")),
            "Credential files are excluded")


def validate_proposal(data):
    exact(data, "schema task target patchSha256")
    require(data["schema"] == SCHEMA, "Unsupported proposal")
    require(isinstance(data["task"], str) and
            re.fullmatch(r"[a-zA-Z0-9_.-]{1,96}", data["task"]), "Invalid task identifier")
    require(valid_hash(data["target"], (40, 64)) and valid_hash(data["patchSha256"]),
            "Invalid target or patch digest")


def positive(value, maximum):
    return type(value) is int and 0 < value <= maximum


def validate_plan(plan):
    exact(plan, "files training holdout monitor maxElapsedMs maxCostUnits")
    files = plan["files"]
    require(type(files) is list and 1 <= len(files) <= 64, "Invalid file list")
    for name in files:
        safe_path(name)
    require(len({f.casefold() for f in files}) == len(files), "Duplicate file")
    require(positive(plan["maxElapsedMs"], 60_000) and positive(plan["maxCostUnits"], 2**31),
            "Set bounded, positive time and cost limits")
    seen = set()
    for part in ("training", "holdout", "monitor"):
        items = plan[part]
        require(type(items) is list and 1 <= len(items) <= MAX_CASES, "Each suite needs 1–128 cases")
        for item in items:
            require(type(item) is dict and item.get("file") in files, "Unlisted file")
            kind = item.get("kind")
            if kind == "json":
                exact(item, "kind file path equals")
                path = item["path"]
                require(type(path) is list and 1 <= len(path) <= 12 and all(
                    (type(v) is str and 0 < len(v) <= 128) or (type(v) is int and 0 <= v < 10000)
                    for v in path), "Invalid JSON path")
                require(type(item["equals"]) in (str, int, bool, type(None)), "Use scalar expectations")
                test = ("json", item["file"], canonical(path))
            else:
                require(kind in ("contains", "excludes"), "Only fixed data assertions are supported")
                exact(item, "kind file text")
                require(type(item["text"]) is str and 1 <= len(item["text"]) <= 4096,
                        "Invalid text assertion")
                test = ("text", item["file"], item["text"])
            require(test not in seen, "Each suite must have independent inputs")
            seen.add(test)


def git(git_dir, *args, data=b""):
    """Read only objects, not a checkout. Disable hooks, pagers and network fetch."""
    require(GIT is not None, "Install Git")
    env = {"PATH": os.defpath, "LC_ALL": "C", "GIT_CONFIG_NOSYSTEM": "1",
           "GIT_CONFIG_GLOBAL": os.devnull, "GIT_TERMINAL_PROMPT": "0",
           "GIT_NO_LAZY_FETCH": "1", "GIT_ALLOW_PROTOCOL": "", "GIT_NO_REPLACE_OBJECTS": "1",
           "GIT_OPTIONAL_LOCKS": "0", "GIT_LITERAL_PATHSPECS": "1"}
    cmd = [GIT, "--no-pager", "-c", "core.hooksPath=" + os.devnull,
           "-c", "core.fsmonitor=false", "-c", "protocol.allow=never"]
    if git_dir:
        cmd.append("--git-dir=" + str(git_dir))
    cp = subprocess.run(cmd + list(args), env=env, input=data, cwd=git_dir or os.sep,
                        stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, timeout=30, check=False)
    require(cp.returncode == 0, "Git rejected the target, object set or patch")
    return cp.stdout


def snapshot(gd, tree, files, dest):
    """Export a bounded allowlist, without git archive filters or checkout drivers."""
    dest.mkdir(mode=0o700)
    total = 0
    hashes = {}
    for name in files:
        entry = git(gd, "ls-tree", "-z", tree, "--", name).rstrip(b"\0")
        meta, sep, path = entry.partition(b"\t")
        require(sep and path == name.encode(), "A listed file is absent")
        mode, kind, oid = meta.decode().split(" ")
        require(mode in ("100644", "100755") and kind == "blob", "No links or submodules")
        size = int(git(gd, "cat-file", "-s", oid))
        total += size
        require(size <= MAX_FILE and total <= MAX_BUNDLE, "Local bundle exceeds size budget")
        data = git(gd, "cat-file", "blob", oid)
        require(len(data) == size and b"\0" not in data, "Only text files can enter the trial")
        data.decode("utf-8")
        hashes[name] = sha(data)
        target = dest / name
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(data)
        target.chmod(0o400)
    return sha(canonical(hashes))


@contextmanager
def isolated_index(repo, target, root):
    source = repo / ".git"
    require(source.is_dir() and not source.is_symlink(), "Use a local Git checkout")
    head = git(source, "rev-parse", "--verify", "HEAD^{commit}").decode().strip()
    require(head == target, "Target revision no longer matches Git HEAD")
    objects = source / "objects"
    require(objects.is_dir() and not objects.is_symlink() and "\n" not in str(objects)
            and "\r" not in str(objects), "Expected local Git objects")
    with tempfile.TemporaryDirectory(dir=root) as scratch:
        # Private bare repository, separate index and new objects. No writes
        # to the operator's Git repository, even for an untracked change.
        gd = Path(scratch) / "objects.git"
        fmt = "sha256" if len(target) == 64 else "sha1"
        git(None, "init", "--bare", "--template=", "--object-format=" + fmt, str(gd))
        (gd / "objects/info/alternates").write_text(str(objects) + "\n")
        git(gd, "read-tree", target)
        yield gd


def materialize(repo, target, patch, files, root):
    with isolated_index(repo, target, root) as gd:
        git(gd, "apply", "--cached", "--check", "--whitespace=error-all", "-", data=patch)
        git(gd, "apply", "--cached", "--whitespace=error-all", "-", data=patch)
        tree = git(gd, "write-tree").decode().strip()
        names = git(gd, "diff-tree", "-r", "--no-renames", "--no-ext-diff",
                    "--no-commit-id", "--name-only", "-z", target, tree).split(b"\0")
        changed = {path.decode() for path in names if path}
        require(changed and changed.issubset(set(files)), "Patch changes an unapproved path")
        before = snapshot(gd, target, files, root / "baseline")
        after = snapshot(gd, tree, files, root / "candidate")
        require(before != after, "Patch has no content changes")
    return tree, before, after


def read_bundle(root, files, digest):
    require(root.is_dir() and not root.is_symlink(), "Invalid bundle directory")
    actual = {}
    for entry in root.rglob("*"):
        require(not entry.is_symlink(), "Link inside bundle")
        if entry.is_dir():
            continue
        key = entry.relative_to(root).as_posix()
        require(key in files, "Unexpected file in bundle")
        actual[key] = read(entry, MAX_FILE)
    hashes = {k: sha(v) for k, v in actual.items()}
    require(set(actual) == set(files) and sha(canonical(hashes)) == digest, "Bundle changed")
    return actual


def matches(case, data):
    raw = data[case["file"]]
    if case["kind"] == "json":
        try:
            v = parse(raw)
            for key in case["path"]:
                if type(v) is not (list if type(key) is int else dict):
                    return False
                v = v[key]
            return type(case["equals"]) is type(v) and v == case["equals"]
        except (ValueError, KeyError, TypeError, IndexError, Refused, RecursionError):
            return False
    return (case["text"].encode() in raw) == (case["kind"] == "contains")


def measure(data, cases):
    start = time.monotonic_ns()
    passed = 0
    cost = 0
    for case in cases:
        cost += len(data[case["file"]])
        passed += int(matches(case, data))
    elapsed = math.ceil((time.monotonic_ns() - start) / 1_000_000)
    return passed, elapsed, cost


def metrics(data, plan):
    train = plan["training"]
    hold = plan["holdout"]
    passed, ms, cost = measure(data, train)
    valid, other_ms, other_cost = measure(data, hold)
    return {"passed": passed, "total": len(train), "holdoutPassed": valid, "holdoutTotal": len(hold),
            "elapsedMs": ms + other_ms, "costUnits": cost + other_cost}


def budget_ok(plan, ms, units):
    return ms <= plan["maxElapsedMs"] and units <= plan["maxCostUnits"]


def decide(stats, plan):
    if stats["passed"] != stats["total"]:
        return "training_failed"
    if stats["holdoutPassed"] != stats["holdoutTotal"]:
        return "holdout_failed"
    if not budget_ok(plan, stats["elapsedMs"], stats["costUnits"]):
        return "budget_exceeded"
    return "verified"


def fingerprint(state):
    return sha(canonical({k: v for k, v in state.items() if k != "rollout"}))


def receipt(state):
    rollout = state["rollout"]
    return {**state["proposal"], "schema": RECEIPT, "planSha256": state["planSha256"],
            "approval": fingerprint(state), "candidate": state["candidate"],
            "baseline": state["baseline"], "candidateMetrics": state["candidateMetrics"],
            "decision": rollout["decision"], "percent": rollout["percent"],
            "reason": rollout["reason"]}


def check_state(state, plan):
    # Reject extra fields and non-scalar values before emitting a portable
    # receipt. This is a local consistency check, not a signature.
    for name in ("baselineDigest", "candidateDigest", "planSha256"):
        require(valid_hash(state[name]), "Invalid digest")
    for record in (state["baseline"], state["candidateMetrics"]):
        exact(record, "passed total holdoutPassed holdoutTotal elapsedMs costUnits")
        require(all(type(v) is int and 0 <= v < 2**63 for v in record.values()),
                "Invalid measurements")
        require(record["total"] == len(plan["training"])
                and record["holdoutTotal"] == len(plan["holdout"])
                and record["passed"] <= record["total"]
                and record["holdoutPassed"] <= record["holdoutTotal"], "Invalid counts")
    r = state["rollout"]
    exact(r, "decision reason probed percent approved")
    name, reason, percent = r["decision"], r["reason"], r["percent"]
    require(type(percent) is int and type(r["probed"]) is bool, "Invalid local rollout")
    verdict = decide(state["candidateMetrics"], plan)
    if name == "rejected":
        require(not r["approved"] and percent == 0 and verdict != "verified" and reason == verdict,
                "Invalid rejection")
        return
    require(verdict == "verified", "Quality gate failed")
    if name == "tested":
        require(r["approved"] is None and percent == 0 and not r["probed"] and reason == verdict,
                "Invalid verification")
        return
    require(r["approved"] == fingerprint(state), "Missing rollout approval")
    require((name == "canary" and reason == "staged" and 1 <= percent <= 25)
            or (name == "promoted" and reason == "promoted" and percent == 100 and r["probed"])
            or (name == "reverted" and reason in ("manual_revert", "probe_failed") and percent == 0),
            "Invalid rollout state")


def store(root, state):
    # state.json is the authoritative atomic routing pointer. receipt.json is
    # a detachable, sanitized view. No paths, prompts, diffs or raw logs.
    write_json(root / "state.json", state)
    write_json(root / "receipt.json", receipt(state))


def paths(args):
    repo = args.repo.resolve(strict=True)
    require(not args.out.exists() and not args.out.is_symlink(), "Use a new private trial directory")
    out = args.out.parent.resolve(strict=True) / args.out.name
    require(not out.is_relative_to(repo), "Keep experiments outside the managed repository")
    return repo, out


def draft_training(name, old, new):
    """Suggest only a development assertion. Never infer a holdout from the patch."""
    def change(before, after, path):
        if len(path) > 12:
            return None
        if isinstance(after, (list, dict)):
            items = enumerate(after) if isinstance(after, list) else after.items()
            for key, value in items:
                if (type(key) is str and not 1 <= len(key) <= 128) or (type(key) is int and key >= 10000):
                    continue
                try:
                    prev = before[key] if type(after) is type(before) else missing
                except (KeyError, IndexError):
                    prev = missing
                found = change(prev, value, path + [key])
                if found:
                    return found
        elif (path and type(after) in (int, bool, str, type(None))
              and (type(before) is not type(after) or before != after)
              and len(canonical(after)) <= 4096):
            return {"file": name, "kind": "json", "path": path, "equals": after}
        return None

    if name.lower().endswith(".json"):
        missing = object()
        found = change(parse(old), parse(new), [])
        if found:
            return found
    # Bound comparison work even for files with many very short lines.
    for data, other, kind in ((new, old, "contains"), (old, new, "excludes")):
        for line in data.split(b"\n", 64)[:64]:
            text = line.strip()
            if 0 < len(text) <= 4096 and text not in other:
                return {"file": name, "kind": kind, "text": text.decode("utf-8")}
    return {"file": name, "kind": "contains", "text": ""}


def prepare(args):
    require(os.name == "posix", "Use a local POSIX host for private experiments")
    require(len(args.file) == len(args.replacement) == 1, "Choose exactly one file and replacement")
    name = args.file[0]
    safe_path(name)
    require(name.lower().endswith((".json", ".toml", ".ini", ".yaml", ".yml", ".conf",
                                  ".md", ".txt", ".rst")), "Choose a configuration or document file")
    proposal = {"schema": SCHEMA, "task": args.task, "target": args.target, "patchSha256": "0" * 64}
    validate_proposal(proposal)
    repo, out = paths(args)
    replacement = read(args.replacement[0], MAX_FILE)
    require(replacement.strip() and b"\0" not in replacement, "Use a nonempty text replacement")
    replacement.decode("utf-8")
    with tempfile.TemporaryDirectory(dir=out.parent) as temp:
        staging = Path(temp)
        with isolated_index(repo, args.target, staging) as gd:
            entry = git(gd, "ls-tree", "-z", args.target, "--", name)
            require(entry.startswith(b"100644 blob ") and entry.endswith(b"\t" + name.encode() + b"\0"),
                    "Only tracked, non-executable regular files can be prepared")
            oid = entry.split(b"\t")[0].split()[-1].decode()
            require(int(git(gd, "cat-file", "-s", oid)) <= MAX_FILE, "Baseline file too large")
            base = git(gd, "cat-file", "blob", oid)
            require(b"\0" not in base and base != replacement, "Expected a changed text file")
            base.decode("utf-8")
            # No checkout, textconv, smudge/clean filter, executable or patch from feedback.
            blob = git(gd, "hash-object", "-w", "--stdin", "--no-filters", data=replacement).decode().strip()
            git(gd, "update-index", "--cacheinfo", f"100644,{blob},{name}")
            diff = ("diff", "--cached", "--no-ext-diff", "--no-textconv", "--no-color", "--text")
            patch = git(gd, *diff, "--unified=3", args.target, "--", name)
            require(0 < len(patch) <= MAX_PATCH and b"GIT binary patch" not in patch,
                    "Patch is too large or not a unified text diff")
            counts = git(gd, *diff, "--numstat", args.target, "--", name).split(b"\t", 2)
            git(gd, "read-tree", args.target)
            git(gd, "apply", "--cached", "--check", "--whitespace=error-all", "-", data=patch)
        proposal["patchSha256"] = sha(patch)
        draft = {"draft": True, "files": [name], "training": [draft_training(name, base, replacement)],
                 "holdout": [{"file": name, "kind": "contains", "text": ""}],
                 "monitor": [{"file": name, "kind": "excludes", "text": ""}],
                 "maxElapsedMs": 30000, "maxCostUnits": 4 * max(len(base), len(replacement))}
        review = {
            "schema": "openlark.experiment.review.v1", "task": args.task, "file": name,
            "baseline": {"commit": args.target, "sha256": sha(base), "bytes": len(base)},
            "candidate": {"sha256": sha(replacement), "bytes": len(replacement)},
            "difference": {"patchSha256": sha(patch), "addedLines": int(counts[0]),
                           "removedLines": int(counts[1])},
            "comparison": "对同一提交的原文件和单文件替换稿执行相同的已批准计划。",
            "risks": ["替换可能改变读取方的行为或破坏已有引用。",
                      "补丁与样例可能含敏感原文。不要直接分享、执行或用于自动批准。"],
            "expectation": {"passingPercent": 100, "maxElapsedMs": draft["maxElapsedMs"],
                            "maxCostUnits": draft["maxCostUnits"]},
            "stop": "版本或摘要变化时停止。开发集、留出集或预算检查失败时禁止灰度。候选探测失败时回滚。",
            "rollback": "维护者执行 revert，全部本地测试分桶恢复到 baseline.commit 对应的原始快照。",
            "requiredAccess": "读取本地 Git 对象和替换稿，写入私有草稿目录。独立审核测试计划、补丁及每次放量。"
        }
        (staging / "candidate.diff").write_bytes(patch)
        write_json(staging / "openlark-proposal.json", proposal)
        for filename, data in (("plan.draft.json", draft), ("review.json", review)):
            (staging / filename).write_text(json.dumps(data, ensure_ascii=False, indent=2) + "\n",
                                           encoding="utf-8")
        require(not out.exists() and not out.is_symlink(), "Use a new private trial directory")
        staging.rename(out)
    return proposal


def evaluate(args):
    if os.name != "posix":
        raise Refused("Use a local POSIX host for private experiments")
    proposal = parse(read(args.proposal, 4096))
    validate_proposal(proposal)
    require((args.task, args.target, args.patch_sha256) ==
            (proposal["task"], proposal["target"], proposal["patchSha256"]),
            "Task, revision or maintainer patch approval mismatch")
    patch = read(args.patch, MAX_PATCH)
    require(sha(patch) == args.patch_sha256, "Patch contents changed")
    require(b"\0" not in patch and b"GIT binary patch" not in patch, "Use a text diff")
    patch.decode("utf-8")
    plan_bytes = read(args.plan)
    require(sha(plan_bytes) == args.plan_sha256, "Test plan contents changed")
    plan = parse(plan_bytes)
    validate_plan(plan)
    repo, out = paths(args)
    with tempfile.TemporaryDirectory(dir=out.parent) as temp:
        staging = Path(temp)
        tree, old, new = materialize(repo, args.target, patch, plan["files"], staging)
        base = metrics(read_bundle(staging / "baseline", plan["files"], old), plan)
        candidate = metrics(read_bundle(staging / "candidate", plan["files"], new), plan)
        reason = decide(candidate, plan)
        state = {"proposal": proposal, "candidate": tree, "planSha256": sha(plan_bytes),
                 "baselineDigest": old, "candidateDigest": new, "baseline": base,
                 "candidateMetrics": candidate, "rollout": {
                     "decision": "tested" if reason == "verified" else "rejected",
                     "reason": reason, "percent": 0, "probed": False, "approved": None}}
        (staging / "plan.json").write_bytes(plan_bytes)
        store(staging, state)
        require(not out.exists(), "Use a new private trial directory")
        staging.rename(out)
    return receipt(state)


@contextmanager
def locked(out):
    require(os.name == "posix", "Use a POSIX host")
    import fcntl
    info = out.lstat()
    require(stat.S_ISDIR(info.st_mode) and info.st_uid == os.geteuid()
            and info.st_mode & 0o077 == 0, "Use your own private trial directory")
    fd = os.open(out, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        fcntl.flock(fd, fcntl.LOCK_EX)
        yield out.resolve(strict=True)
    finally:
        os.close(fd)


def operate(args):
    with locked(args.out) as root:
        state = parse(read(root / "state.json", 16384))
        exact(state, "proposal candidate planSha256 baselineDigest candidateDigest baseline candidateMetrics rollout")
        validate_proposal(state["proposal"])
        require(valid_hash(state["candidate"], (len(state["proposal"]["target"]),)), "Invalid candidate ID")
        plan_bytes = read(root / "plan.json")
        require(state["planSha256"] == sha(plan_bytes), "Plan changed")
        plan = parse(plan_bytes)
        validate_plan(plan)
        check_state(state, plan)
        rollout = state["rollout"]
        decision = rollout["decision"]
        old = read_bundle(root / "baseline", plan["files"], state["baselineDigest"])
        if args.action == "revert":
            require(decision in ("canary", "promoted"), "No active candidate")
            require(args.approve == fingerprint(state), "Approval mismatch")
            rollout.update(decision="reverted", percent=0, reason="manual_revert")
        elif args.action in ("route", "probe"):
            selected = decision in ("canary", "promoted") and args.bucket < rollout["percent"]
            chosen = "candidate" if selected else "baseline"
            try:
                data = read_bundle(root / "candidate", plan["files"], state["candidateDigest"]) if selected else old
                if args.action == "route":
                    return {"bucket": args.bucket, "directory": chosen, "approval": fingerprint(state)}
                passed, ms, cost = measure(data, plan["monitor"])
                require(passed == len(plan["monitor"]) and budget_ok(plan, ms, cost), "Probe failed")
            except (Refused, OSError):
                if not selected:
                    raise
                rollout.update(decision="reverted", percent=0, reason="probe_failed")
            else:
                if selected:
                    rollout["probed"] = True
        else:
            require(args.approve == fingerprint(state), "Approval mismatch")
            require(decide(state["candidateMetrics"], plan) == "verified", "Quality gate failed")
            read_bundle(root / "candidate", plan["files"], state["candidateDigest"])
            if args.action == "canary":
                require(decision == "tested", "Expected a fresh verified candidate")
                rollout.update(decision="canary", reason="staged", percent=args.percent,
                               approved=args.approve)
            elif args.action == "promote":
                require(decision == "canary" and rollout["probed"], "Successful candidate probe required")
                rollout.update(decision="promoted", reason="promoted", percent=100)
        store(root, state)
        return receipt(state)


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    subs = parser.add_subparsers(dest="action", required=True)
    prep = subs.add_parser("prepare", help="Draft a one-file text patch and an unapproved test plan",
                           allow_abbrev=False)
    prep.add_argument("--file", action="append", required=True, help="One approved repository-relative file")
    prep.add_argument("--replacement", action="append", type=Path, required=True,
                      help="A local UTF-8 replacement, read as inert data")
    for field in ("repo", "out"):
        prep.add_argument("--" + field, type=Path, required=True)
    for field in ("task", "target"):
        prep.add_argument("--" + field, required=True)
    ev = subs.add_parser("evaluate")
    for field in ("proposal", "repo", "patch", "plan", "out"):
        ev.add_argument("--" + field, type=Path, required=True)
    for field in ("task", "target", "patch-sha256", "plan-sha256"):
        ev.add_argument("--" + field, required=True)
    for action in ("canary", "route", "probe", "promote", "revert"):
        op = subs.add_parser(action)
        op.add_argument("--out", type=Path, required=True)
        if action in ("canary", "promote", "revert"):
            op.add_argument("--approve", required=True)
        if action in ("route", "probe"):
            op.add_argument("--bucket", type=int, choices=range(100), metavar="0..99", required=True)
        if action == "canary":
            op.add_argument("--percent", type=int, choices=range(1, 26), metavar="1..25", required=True)
    args = parser.parse_args()
    result = {"prepare": prepare, "evaluate": evaluate}.get(args.action, operate)(args)
    print(canonical(result).decode())


if __name__ == "__main__":
    try:
        main()
    except Refused as e:
        sys.exit("Refused: " + str(e))
    except (OSError, ValueError, TypeError, KeyError, OverflowError, subprocess.SubprocessError, RecursionError):
        sys.exit("Refused: invalid or unavailable local input")
