#!/usr/bin/env python3
"""Offline end-to-end trials with a disposable Git repository and inert data."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import stat
import subprocess
import sys
import tempfile
import unittest

TOOL = Path(__file__).with_name("hub-experiment.py").resolve()
GIT = shutil.which("git", path=os.defpath)


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def write(path, data):
    path.write_text(json.dumps(data, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


@unittest.skipUnless(os.name == "posix" and GIT, "POSIX Git is required for local canaries")
class Experiment(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.repo = self.root / "source"
        self.repo.mkdir()
        self.patch = self.root / "candidate.diff"
        self.plan = self.root / "operator.json"
        self.proposal = self.root / "proposal.json"
        self.out = self.root / "trial"
        self.file = self.repo / "handoff.json"
        self.git("init", "--template=")
        write(self.file, {"normal": "old", "unseen": "old", "smoke": "ok"})
        (self.repo / "ticket.md").write_text("Private synthetic note", encoding="utf-8")
        self.git("add", "handoff.json", "ticket.md")
        self.git("commit", "-m", "baseline")
        self.head = self.git("rev-parse", "HEAD").decode().strip()
        self.task = "test-run-42"
        self.create_patch()
        self.suite = {
            "files": ["handoff.json"],
            "training": [{"file": "handoff.json", "kind": "json", "path": ["normal"], "equals": "new"}],
            "holdout": [{"file": "handoff.json", "kind": "json", "path": ["unseen"], "equals": "new"}],
            "monitor": [{"file": "handoff.json", "kind": "json", "path": ["smoke"], "equals": "ok"}],
            "maxElapsedMs": 30000,
            "maxCostUnits": 4096,
        }
        write(self.plan, self.suite)

    def git(self, *args):
        env = {"PATH": os.defpath, "LC_ALL": "C", "GIT_CONFIG_NOSYSTEM": "1",
               "GIT_CONFIG_GLOBAL": os.devnull, "GIT_ALLOW_PROTOCOL": ""}
        return subprocess.check_output(
            [GIT, "-c", "user.name=Local Trial", "-c", "user.email=trial@example.invalid",
             "-c", "commit.gpgSign=false", "-c", "core.hooksPath=" + os.devnull, *args],
            env=env, cwd=self.repo, stderr=subprocess.PIPE, timeout=15)

    def create_patch(self, normal="new", unseen="new", smoke="ok"):
        write(self.file, {"normal": normal, "unseen": unseen, "smoke": smoke})
        self.patch.write_bytes(self.git("diff", "--no-ext-diff"))
        self.git("restore", "handoff.json")
        self.proposed = {"schema": "openlark.experiment.v1", "task": self.task,
                         "target": self.head, "patchSha256": digest(self.patch)}
        write(self.proposal, self.proposed)

    def cli(self, action, *options, succeeds=True):
        proc = subprocess.run(
            [sys.executable, "-I", "-B", str(TOOL), action, "--out", str(self.out),
             *map(str, options)], cwd=self.root, capture_output=True, timeout=20)
        if not succeeds:
            self.assertNotEqual(proc.returncode, 0)
            self.assertFalse(proc.stdout)
            self.assertNotIn(b"Private synthetic", proc.stderr)
            return
        self.assertEqual(proc.returncode, 0, proc.stderr.decode())
        result = json.loads(proc.stdout)
        if action not in ("route", "prepare"):
            self.assertEqual(result, json.loads((self.out / "receipt.json").read_bytes()))
            self.assertEqual(result["schema"], "openlark.experiment.receipt.v1")
            self.assertEqual(result["patchSha256"], digest(self.patch))
            self.assertEqual(result["planSha256"], digest(self.plan))
            self.assertEqual(result["target"], self.head)
            self.assertNotIn("handoff.json", str(result))
            self.assertNotIn("Private synthetic", str(result))
            self.assertNotIn(str(self.root), str(result))
        return result

    def evaluate(self, *, succeeds=True, task=None, plan_hash=None, patch_hash=None):
        return self.cli("evaluate", "--repo", self.repo, "--patch", self.patch,
                        "--plan", self.plan, "--proposal", self.proposal,
                        "--task", task or self.task, "--target", self.head,
                        "--patch-sha256", patch_hash or digest(self.patch),
                        "--plan-sha256", plan_hash or digest(self.plan), succeeds=succeeds)

    def prepare(self, replacement, name="handoff.json", succeeds=True, target=None):
        return self.cli("prepare", "--repo", self.repo, "--replacement", replacement,
                        "--file", name, "--target", target or self.head, "--task", self.task,
                        succeeds=succeeds)

    def test_prepare_bindings_review_and_independent_evaluation(self):
        replacement = self.root / "replacement.json"
        write(replacement, {"normal": "new", "unseen": "new", "smoke": "ok"})
        original = digest(self.file)
        # Neither staged nor uncommitted edits may leak into the review.
        self.file.write_text("Private synthetic note")
        self.git("add", "handoff.json")
        index = self.git("write-tree")
        proposal = self.prepare(replacement)
        draft = self.out
        self.assertEqual(self.git("write-tree"), index)
        self.assertEqual(self.file.read_text(), "Private synthetic note")
        self.assertEqual({p.name for p in draft.iterdir()},
                         {"candidate.diff", "openlark-proposal.json", "plan.draft.json", "review.json"})
        self.assertEqual(draft.stat().st_mode & 0o077, 0)
        self.patch = draft / "candidate.diff"
        self.proposal = draft / "openlark-proposal.json"
        self.plan = draft / "plan.draft.json"
        self.assertEqual(proposal, json.loads(self.proposal.read_bytes()))
        self.assertEqual(proposal["patchSha256"], digest(self.patch))
        self.assertNotIn("approval", proposal)
        self.assertNotIn("Private synthetic", self.patch.read_text())
        self.assertIn("--- a/handoff.json", self.patch.read_text())
        review = json.loads((draft / "review.json").read_bytes())
        self.assertEqual(review["baseline"]["sha256"], original)
        self.assertEqual(review["candidate"]["sha256"], digest(replacement))
        self.assertEqual(review["difference"]["addedLines"], 2)
        self.assertEqual(review["difference"]["removedLines"], 2)
        for field in ("risks", "comparison", "expectation", "stop", "rollback", "requiredAccess"):
            self.assertTrue(review[field])
        self.out = self.root / "verification"
        self.evaluate(succeeds=False)
        plan = json.loads(self.plan.read_bytes())
        self.assertEqual(plan["training"], self.suite["training"])
        self.assertTrue(plan.pop("draft"))
        self.plan = self.root / "audited.json"
        write(self.plan, plan)
        self.evaluate(succeeds=False)
        plan.update(holdout=self.suite["holdout"], monitor=self.suite["monitor"])
        write(self.plan, plan)
        result = self.evaluate()
        self.assertEqual(result["decision"], "tested")
        self.assertEqual(digest(self.out / "candidate/handoff.json"), digest(replacement))
        self.assertEqual(digest(self.out / "baseline/handoff.json"), original)
        self.assertEqual(self.cli("route", "--bucket", 0)["directory"], "baseline")

    def test_prepare_document_is_inert_and_does_not_run_external_diff(self):
        marker = self.root / "not-run"
        driver = self.root / "fake-driver"
        driver.write_text("#!/bin/sh\ntouch '" + str(marker) + "'\n")
        driver.chmod(0o700)
        self.git("config", "diff.external", str(driver))
        replacement = self.root / "replacement.md"
        replacement.write_text("touch '" + str(marker) + "'\nAdditional docs")
        self.prepare(replacement, "ticket.md")
        self.assertFalse(marker.exists())
        draft = json.loads((self.out / "plan.draft.json").read_bytes())
        self.assertEqual(draft["training"][0]["kind"], "contains")
        self.assertFalse(draft["holdout"][0]["text"])
        self.assertNotIn("touch", (self.out / "review.json").read_text())
        self.prepare(replacement, "ticket.md", succeeds=False)

    def test_prepare_refuses_unapproved_targets_symlinks_and_unsafe_input(self):
        replacement = self.root / "replacement"
        write(replacement, {"updated": True})
        for name in ("../source/handoff.json", ".git/config", "run.py", "missing.txt"):
            self.prepare(replacement, name, succeeds=False)
        self.prepare(replacement, target="0" * 40, succeeds=False)
        self.prepare(self.file, succeeds=False)
        link = self.root / "link"
        link.symlink_to(replacement)
        self.prepare(link, succeeds=False)
        for data in (b"", b"\x00", b"\xff", b'{"x":"old","x":"new"}'):
            replacement.write_bytes(data)
            self.prepare(replacement, succeeds=False)
        self.assertFalse(self.out.exists())

    def test_prepare_requires_one_nonexecutable_target(self):
        candidate = self.root / "candidate"
        candidate.write_text("approved heading\n")
        args = ["--repo", self.repo, "--replacement", candidate, "--file", "ticket.md",
                "--task", self.task, "--target", self.head]
        self.cli("prepare", *args, "--file", "ticket.md", succeeds=False)
        self.cli("prepare", *args, "--replacement", candidate, succeeds=False)
        (self.repo / "alias.md").symlink_to("ticket.md")
        self.git("add", "alias.md")
        self.git("update-index", "--chmod=+x", "ticket.md")
        self.git("commit", "-m", "executable and symlink fixtures")
        self.head = self.git("rev-parse", "HEAD").decode().strip()
        for name in ("ticket.md", "alias.md"):
            self.prepare(candidate, name, succeeds=False)
        self.assertFalse(self.out.exists())

    def test_prepare_nested_json_suggests_a_scalar_never_a_holdout_answer(self):
        candidate = self.root / "review.json"
        write(candidate, {"normal": [{"seats": 13}], "unseen": "unapproved", "smoke": "ok"})
        self.prepare(candidate)
        plan = json.loads((self.out / "plan.draft.json").read_bytes())
        self.assertEqual(plan["training"][0]["path"], ["normal", 0, "seats"])
        self.assertEqual(plan["training"][0]["equals"], 13)
        self.assertNotIn("unapproved", str(plan))
        self.assertFalse(plan["holdout"][0]["text"])
        self.assertFalse(plan["monitor"][0]["text"])

    def test_trial_promotion_and_manual_rollback(self):
        original = self.git("status", "--porcelain")
        result = self.evaluate()
        self.assertEqual((result["decision"], result["reason"]), ("tested", "verified"))
        self.assertEqual(result["baseline"]["passed"], 0)
        self.assertEqual(result["candidateMetrics"]["passed"], 1)
        self.assertEqual(result["candidateMetrics"]["holdoutPassed"], 1)
        self.assertGreater(result["candidateMetrics"]["costUnits"], 0)
        approval = result["approval"]
        self.assertEqual(len(approval), 64)
        self.assertFalse((self.out / "candidate/ticket.md").exists())
        self.assertFalse((self.out / "candidate/handoff.json").stat().st_mode & 0o111)
        self.assertEqual(self.cli("route", "--bucket", 0)["directory"], "baseline")
        self.cli("canary", "--approve", "bad", "--percent", 5, succeeds=False)
        self.cli("canary", "--approve", approval, "--percent", 100, succeeds=False)
        self.cli("promote", "--approve", approval, succeeds=False)
        staged = self.cli("canary", "--approve", approval, "--percent", 5)
        self.assertEqual(staged["percent"], 5)
        self.assertEqual(staged["decision"], "canary")
        for bucket, expected in ((4, "new"), (5, "old")):
            route = self.cli("route", "--bucket", bucket)
            actual = json.loads((self.out / route["directory"] / "handoff.json").read_bytes())
            self.assertEqual(actual["normal"], expected)
        self.cli("probe", "--bucket", 70)
        self.cli("promote", "--approve", approval, succeeds=False)
        self.cli("probe", "--bucket", 4)
        self.cli("promote", "--approve", "bad", succeeds=False)
        ok = self.cli("promote", "--approve", approval)
        self.assertEqual((ok["decision"], ok["percent"]), ("promoted", 100))
        self.assertEqual(self.cli("route", "--bucket", 99)["directory"], "candidate")
        self.assertEqual(self.cli("revert", "--approve", approval)["reason"], "manual_revert")
        self.assertEqual(self.cli("route", "--bucket", 0)["directory"], "baseline")
        self.cli("promote", "--approve", approval, succeeds=False)
        self.assertEqual(original, self.git("status", "--porcelain"))
        self.assertEqual(self.git("rev-parse", "HEAD").decode().strip(), self.head)

    def test_monitor_failure_rolls_back_real_change(self):
        self.create_patch(smoke="broken")
        tested = self.evaluate()
        self.cli("canary", "--approve", tested["approval"], "--percent", 15)
        result = self.cli("probe", "--bucket", 2)
        self.assertEqual((result["decision"], result["percent"], result["reason"]),
                         ("reverted", 0, "probe_failed"))
        self.assertEqual(self.cli("route", "--bucket", 2)["directory"], "baseline")
        self.cli("promote", "--approve", tested["approval"], succeeds=False)

    def test_holdout_blocks_overfit_candidate(self):
        self.create_patch(unseen="wrong")
        result = self.evaluate()
        self.assertEqual(result["candidateMetrics"]["passed"], 1)
        self.assertEqual((result["decision"], result["reason"]), ("rejected", "holdout_failed"))
        self.cli("canary", "--approve", result["approval"], "--percent", 1, succeeds=False)

    def test_role_regression_and_strict_json_paths(self):
        # A stale session must lose access. A string "false" does not satisfy
        # a boolean assertion, and a string cannot be indexed as a JSON list.
        self.create_patch(normal=[False, True, True], unseen="false")
        self.suite["training"] = [
            {"file": "handoff.json", "kind": "json", "path": ["normal", i], "equals": expected}
            for i, expected in enumerate([False, True, True])]
        self.suite["holdout"][0]["equals"] = False
        write(self.plan, self.suite)
        verdict = self.evaluate()
        self.assertEqual((verdict["candidateMetrics"]["passed"], verdict["reason"]),
                         (3, "holdout_failed"))
        self.out = self.root / "incorrect-type"
        self.suite["training"][0].update(path=["smoke", 0], equals="o")
        write(self.plan, self.suite)
        self.assertEqual(self.evaluate()["reason"], "training_failed")

    def test_probe_rolls_back_on_cost_overrun(self):
        per_case = len(self.git("show", "HEAD:handoff.json"))
        self.suite["maxCostUnits"] = 2 * per_case
        self.suite["monitor"].extend([
            {"kind": "contains", "file": "handoff.json", "text": "smoke"},
            {"kind": "excludes", "file": "handoff.json", "text": "broken"},
        ])
        write(self.plan, self.suite)
        result = self.evaluate()
        self.assertEqual(result["candidateMetrics"]["costUnits"], 2 * per_case)
        self.cli("canary", "--approve", result["approval"], "--percent", 1)
        self.assertEqual(self.cli("probe", "--bucket", 0)["reason"], "probe_failed")
        self.assertEqual(self.cli("route", "--bucket", 0)["directory"], "baseline")

    def test_budget_and_duplicate_controls(self):
        original = self.suite["holdout"]
        self.suite["holdout"] = self.suite["training"]
        write(self.plan, self.suite)
        self.evaluate(succeeds=False)
        self.suite["holdout"] = original
        self.suite["maxCostUnits"] = 1
        write(self.plan, self.suite)
        self.assertEqual(self.evaluate()["reason"], "budget_exceeded")

    def test_approval_is_bound_to_commit_patch_plan_and_task(self):
        self.evaluate(succeeds=False, task="different")
        self.evaluate(succeeds=False, plan_hash="c" * 64)
        self.evaluate(succeeds=False, patch_hash="0" * 64)
        self.patch.write_bytes(self.patch.read_bytes() + b"\n")
        self.evaluate(succeeds=False, patch_hash=self.proposed["patchSha256"])
        self.create_patch()
        self.git("commit", "--allow-empty", "-m", "different release")
        self.evaluate(succeeds=False)
        self.assertFalse(self.out.exists())

    def test_rejects_programs_extra_fields_and_unlisted_files(self):
        for location, data in [(self.proposal, self.proposed), (self.plan, self.suite)]:
            write(location, dict(data, command="touch should-never-exist"))
            self.evaluate(succeeds=False)
            write(location, data)
        self.assertFalse((self.root / "should-never-exist").exists())
        hook = self.repo / ".git/hooks/post-checkout"
        hook.parent.mkdir(exist_ok=True)
        hook.write_text("#!/bin/sh\nexit 1\n", encoding="utf-8")
        hook.chmod(0o700)
        (self.repo / "ticket.md").write_text("Modified synthetic note", encoding="utf-8")
        self.create_patch()
        self.evaluate(succeeds=False)
        self.assertFalse(self.out.exists())

    def test_canary_missing_file_automatically_reverts(self):
        tested = self.evaluate()
        self.cli("canary", "--approve", tested["approval"], "--percent", 15)
        (self.out / "candidate/handoff.json").unlink()
        result = self.cli("probe", "--bucket", 2)
        self.assertEqual((result["decision"], result["reason"]), ("reverted", "probe_failed"))
        self.assertEqual(self.cli("route", "--bucket", 2)["directory"], "baseline")

    def test_state_corruption_cannot_open_an_unapproved_rollout(self):
        self.evaluate()
        state_file = self.out / "state.json"
        state = json.loads(state_file.read_bytes())
        state["rollout"].update(decision="canary", reason="staged", percent=5)
        write(state_file, state)
        self.cli("route", "--bucket", 1, succeeds=False)
        state["baseline"]["elapsedMs"] = "Private synthetic text"
        write(state_file, state)
        self.cli("probe", "--bucket", 1, succeeds=False)

    def test_private_output_only_and_no_symlink_or_extra_paths(self):
        self.out.mkdir()
        (self.out / "keep").write_text("do not replace")
        self.evaluate(succeeds=False)
        self.assertTrue((self.out / "keep").is_file())
        self.out = self.repo / "local-output"
        self.evaluate(succeeds=False)
        self.out = self.root / "private-results"
        self.suite["files"].append("../unexpected")
        write(self.plan, self.suite)
        self.evaluate(succeeds=False)
        self.suite["files"].pop()
        write(self.plan, self.suite)
        tested = self.evaluate()
        member = self.out / "candidate/handoff.json"
        member.unlink()
        member.symlink_to(self.file)
        self.cli("canary", "--percent", 1, "--approve", tested["approval"], succeeds=False)

    def test_data_looks_like_code_but_is_never_run(self):
        script = self.repo / "fixture.py"
        script.write_text("raise RuntimeError('old')", encoding="utf-8")
        self.git("add", "fixture.py")
        self.git("commit", "-m", "inert fixture")
        self.head = self.git("rev-parse", "HEAD").decode().strip()
        trigger = self.root / "must-not-run"
        script.write_text("open(" + repr(str(trigger)) + ", 'w').close()", encoding="utf-8")
        self.create_patch()
        self.suite["files"].append("fixture.py")
        self.suite["training"].append({"kind":"contains","file":"fixture.py","text":"close()"})
        self.suite["holdout"].append({"kind":"excludes","file":"fixture.py","text":"RuntimeError"})
        write(self.plan, self.suite)
        self.assertEqual(self.evaluate()["decision"], "tested")
        self.assertFalse(trigger.exists())

    def test_tampering_prevents_activation(self):
        result = self.evaluate()
        changed = self.out / "candidate/handoff.json"
        changed.chmod(stat.S_IRUSR | stat.S_IWUSR)
        changed.write_text("invalid", encoding="utf-8")
        self.cli("canary", "--approve", result["approval"], "--percent", 5, succeeds=False)
        self.assertEqual(self.cli("route", "--bucket", 1)["directory"], "baseline")


if __name__ == "__main__":
    unittest.main(verbosity=2)
