#!/usr/bin/env python3
"""Local CLI integration with the actual isolated Git verifier, never a live service."""
import json
import os
from pathlib import Path
import runpy
import subprocess
import sys
import unittest
from unittest.mock import patch

HERE = Path(__file__).resolve().parent
TOOL = HERE / "hub-rollout.py"
trial = runpy.run_path(str(HERE / "test-hub-experiment.py"))
write, digest = trial["write"], trial["digest"]


@unittest.skipUnless(os.name == "posix" and trial["GIT"], "Requires a POSIX machine with Git")
class Rollout(unittest.TestCase):
    def setUp(self):
        self.t = trial["Experiment"]()
        self.t.setUp()
        self.addCleanup(self.t.doCleanups)
        self.receipt = self.t.evaluate()
        self.active = self.t.out / "service-rollout.json"
        self.policy = self.t.root / "operator.json.priv"
        self.sample = self.t.root / "metrics.json"
        self.config = {
            "schema": "openlark.rollout.v1", "task": self.t.task,
            "approval": self.receipt["approval"], "file": "handoff.json",
            "maxPercent": 3, "buckets": [42, 15, 9], "minSamples": 50,
            "dependents": ["project:release", "report:daily"],
            "thresholds": {"errorIncreaseBps": 100, "latencyIncreaseMs": 20,
                           "passDropBps": 200, "negativeIncreaseBps": 100}}
        self.policy_file()
        self.stats = {"requests": 100, "errors": 0, "passed": 95, "negative": 1, "latencyTotalMs": 5000}

    def policy_file(self):
        if self.policy.exists():
            self.policy.chmod(0o600)
        write(self.policy, self.config)
        self.policy.chmod(0o400)
        self.approval = digest(self.policy)

    def call(self, action, *args, ok=True, approval=None, policy=None):
        argv = [sys.executable, "-I", "-B", str(TOOL), action, "--out", self.t.out,
                "--policy", policy or self.policy, *map(str, args)]
        if action in ("activate", "advance", "rollback"):
            argv += ["--approve-policy", approval or self.approval]
        result = subprocess.run(argv, capture_output=True, cwd=self.t.root, timeout=15)
        if ok:
            self.assertEqual(result.returncode, 0, result.stderr.decode())
            return result.stdout if action == "read" else json.loads(result.stdout)
        self.assertNotEqual(result.returncode, 0)
        self.assertFalse(result.stdout)
        self.assertNotIn(b"handoff.json", result.stderr)

    def read(self, bucket, ok=True, name="handoff.json"):
        return self.call("read", "--bucket", bucket, "--file", name, ok=ok)

    def observe(self, changes, window=1, percent=1, ok=True):
        data = {"schema": "openlark.metrics.v1", "approval": self.receipt["approval"],
                "window": window, "percent": percent,
                "baseline": self.stats, "candidate": dict(self.stats, **changes)}
        write(self.sample, data)
        self.sample.chmod(0o600)
        return self.call("observe", "--metrics", self.sample, ok=ok)

    def inbox(self, dep="report:daily", ok=True):
        value = self.call("notifications", "--dependency", dep, ok=ok)
        return value["notifications"] if ok else None

    def test_real_bytes_promotion_and_rollback_outbox(self):
        self.read(42, ok=False)
        self.call("activate", "--percent", 1)
        original = (self.t.out / "baseline/handoff.json").read_bytes()
        candidate = (self.t.out / "candidate/handoff.json").read_bytes()
        self.assertNotEqual(candidate, original)
        self.assertEqual(self.read(42), candidate)
        self.assertEqual(self.read(15), original)
        self.read(100, ok=False)
        self.read(-1, ok=False)
        self.read(42, ok=False, name="../state.json")
        self.call("advance", "--percent", 3, ok=False)
        healthy = self.observe({"errors": 1, "passed": 93, "negative": 2, "latencyTotalMs": 7000})
        self.assertEqual(healthy["reason"], "healthy")
        self.observe({}, window=1, ok=False)
        self.observe({}, window=3, ok=False)
        self.call("advance", "--percent", 4, ok=False)
        self.call("advance", "--percent", 3, approval="0" * 64, ok=False)
        self.call("advance", "--percent", 3)
        self.assertEqual(self.read(15), candidate)
        self.assertEqual(self.read(9), candidate)
        self.assertEqual(self.read(8), original)
        changes = {"errors": 2, "passed": 92, "negative": 4, "latencyTotalMs": 7001}
        result = self.observe(changes, 2, 3)
        self.assertEqual(result["percent"], 0)
        self.assertEqual(set(result["comparison"]["failed"]), set(self.config["thresholds"]))
        self.assertEqual(self.read(42), original)
        self.assertEqual(self.observe(changes, 2, 3), result)
        self.assertEqual(self.call("rollback"), result)
        self.call("activate", "--percent", 1, ok=False)
        rows = self.inbox()
        self.assertEqual([r["reason"] for r in rows], ["activated", "healthy", "advanced", "regression"])
        self.assertTrue(rows[-1]["suspendExperience"])
        self.assertEqual(len({r["id"] for r in rows}), len(rows))
        self.assertEqual(self.inbox(), rows)
        self.assertNotEqual(rows[-1]["id"], self.inbox("project:release")[-1]["id"])
        self.inbox("report:private", ok=False)
        self.assertFalse(any("handoff.json" in str(item) for item in rows))

    def test_permissions_and_policy_integrity(self):
        self.call("activate", "--percent", 1, approval="1" * 64, ok=False)
        self.call("activate", "--percent", 4, ok=False)
        self.policy.chmod(0o600)
        self.call("activate", "--percent", 1, ok=False)
        self.policy.chmod(0o400)
        link = self.t.root / "alias"
        link.symlink_to(self.policy)
        self.call("activate", "--percent", 1, policy=link, ok=False)
        inner = self.t.out / "policy"
        inner.write_bytes(self.policy.read_bytes())
        inner.chmod(0o400)
        self.call("activate", "--percent", 1, policy=inner, ok=False)
        api = runpy.run_path(str(TOOL))
        with patch("os.geteuid", return_value=os.geteuid() + 1):
            with self.assertRaises(api["exp"].Refused):
                api["owned"](self.policy, True)
        self.assertFalse(self.active.exists())
        self.call("activate", "--percent", 1)
        self.t.out.chmod(0o755)
        self.read(42, ok=False)
        self.t.out.chmod(0o700)
        self.config["buckets"].reverse()
        self.policy_file()
        self.read(42, ok=False)

    def test_invalid_policy_scope_and_corrupt_state_fail_closed(self):
        for field, bad in [("task", "other"), ("approval", "f" * 64), ("buckets", [42, 42, 9]),
                           ("file", "ticket.md"), ("dependents", ["../../escape"]), ("minSamples", False)]:
            saved = self.config[field]
            self.config[field] = bad
            self.policy_file()
            self.call("activate", "--percent", 1, ok=False)
            self.config[field] = saved
        self.policy_file()
        self.call("activate", "--percent", 1)
        state = json.loads(self.active.read_bytes())
        state["percent"] = 99
        write(self.active, state)
        self.read(42, ok=False)

    def test_manual_stop(self):
        self.call("activate", "--percent", 1)
        self.call("rollback", approval="b" * 64, ok=False)
        self.assertEqual(self.call("rollback")["reason"], "manual")
        self.assertEqual(json.loads(self.read(42))["normal"], "old")
        self.assertEqual(len(self.inbox()), 2)

    def test_withdrawn_artifact_is_not_served(self):
        approval = self.receipt["approval"]
        self.t.cli("canary", "--percent", 1, "--approve", approval)
        self.call("activate", "--percent", 1)
        self.t.cli("revert", "--approve", approval)
        self.assertEqual(json.loads(self.read(42))["normal"], "old")
        self.assertEqual(self.inbox()[-1]["reason"], "withdrawn")

    def test_insufficient_samples(self):
        self.call("activate", "--percent", 1)
        self.observe({"requests": 1}, ok=False)
        value = self.observe({"requests": 20, "passed": 19, "negative": 0, "latencyTotalMs": 1000})
        self.assertEqual(value["comparison"]["failed"], ["insufficientSamples"])
        self.assertEqual(json.loads(self.read(42))["normal"], "old")

    def test_feedback_regression_alone_stops_candidate_with_unequal_group_sizes(self):
        self.call("activate", "--percent", 1)
        # 5/200 negative vs 1/100 is 150 basis points worse. All other
        # rates are identical. Retrying a prior window cannot undo rollback.
        self.observe({})
        result = self.observe({"requests": 200, "passed": 190, "latencyTotalMs": 10000,
                               "negative": 5}, window=2)
        self.assertEqual(result["comparison"]["failed"], ["negativeIncreaseBps"])
        self.assertEqual(result["comparison"]["deltas"]["negativeIncreaseBps"], 150)
        self.assertEqual(self.observe({}), result)
        self.assertEqual(self.read(42), (self.t.out / "baseline/handoff.json").read_bytes())

    def test_fractional_latency_and_unauthorized_metric_file(self):
        self.call("activate", "--percent", 1)
        self.observe({})
        self.sample.chmod(0o644)
        self.call("observe", "--metrics", self.sample, ok=False)
        self.assertEqual(len(self.inbox()), 2)
        # Compare the exact rational before rounding for display.
        result = self.observe({"latencyTotalMs": 7001}, window=2)
        self.assertEqual(result["comparison"]["failed"], ["latencyIncreaseMs"])
        self.assertEqual(result["comparison"]["deltas"]["latencyIncreaseMs"], 20.01)

    def test_changed_artifact_is_never_served(self):
        self.call("activate", "--percent", 1)
        (self.t.out / "candidate/handoff.json").unlink()
        self.assertEqual(json.loads(self.read(42))["normal"], "old")
        self.assertEqual(self.inbox()[-1]["reason"], "integrity")
        (self.t.out / "baseline/handoff.json").unlink()
        self.read(42, ok=False)


if __name__ == "__main__":
    unittest.main(verbosity=2)
