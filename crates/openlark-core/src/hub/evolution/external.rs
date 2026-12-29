//! The optional, offline git experiment exchange. Imported files are claims,
//! never approvals, shell commands or instructions to change production.
use super::*;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Proposal {
    pub schema: String,
    pub task: String,
    pub target: String,
    pub patch_sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Metrics {
    pub passed: u64,
    pub total: u64,
    pub holdout_passed: u64,
    pub holdout_total: u64,
    pub elapsed_ms: u64,
    pub cost_units: u64,
}
impl Metrics {
    fn valid(&self) -> bool {
        (1..=128).contains(&self.total)
            && (1..=128).contains(&self.holdout_total)
            && self.passed <= self.total
            && self.holdout_passed <= self.holdout_total
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Receipt {
    pub schema: String,
    pub task: String,
    pub target: String,
    pub patch_sha256: String,
    pub plan_sha256: String,
    pub candidate: String,
    pub decision: String,
    pub percent: u8,
    pub approval: String,
    pub baseline: Metrics,
    pub candidate_metrics: Metrics,
    pub reason: String,
}

fn hex(s: &str) -> bool {
    s.bytes()
        .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}
fn sha(s: &str) -> bool {
    s.len() == 64 && hex(s)
}
fn git_id(s: &str) -> bool {
    matches!(s.len(), 40 | 64) && hex(s)
}
impl Proposal {
    pub fn new(task: &str, target: &str, patch: &str) -> Outcome<Self> {
        if !git_id(target)
            || !sha(patch)
            || task.is_empty()
            || task.len() > 96
            || !task
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        {
            return Err("Check the task, full commit and SHA-256".into());
        }
        Ok(Self {
            schema: "openlark.experiment.v1".into(),
            task: task.into(),
            target: target.into(),
            patch_sha256: patch.into(),
        })
    }
    pub fn validate(&self, raw: &str) -> Outcome<Receipt> {
        if raw.len() > 16 * 1024 {
            return Err("Receipt too large".into());
        }
        let r: Receipt = serde_json::from_str(raw).map_err(|_| "Unexpected receipt format")?;
        if r.schema != "openlark.experiment.receipt.v1"
            || r.task != self.task
            || r.target != self.target
            || r.patch_sha256 != self.patch_sha256
            || !git_id(&r.candidate)
            || r.candidate.len() != r.target.len()
            || r.baseline.total != r.candidate_metrics.total
            || r.baseline.holdout_total != r.candidate_metrics.holdout_total
            || !sha(&r.approval)
            || !sha(&r.plan_sha256)
            || !r.baseline.valid()
            || !r.candidate_metrics.valid()
            || !matches!(
                (r.decision.as_str(), r.percent, r.reason.as_str()),
                ("tested", 0, "verified")
                    | (
                        "rejected",
                        0,
                        "training_failed" | "holdout_failed" | "budget_exceeded"
                    )
                    | ("reverted", 0, "manual_revert" | "probe_failed")
                    | ("canary", 1..=25, "staged")
                    | ("promoted", 100, "promoted")
            )
        {
            return Err("Not a matching receipt for this proposal".into());
        }
        let m = &r.candidate_metrics;
        if matches!(r.decision.as_str(), "tested" | "canary" | "promoted")
            && (m.total == 0
                || m.holdout_total == 0
                || m.passed != m.total
                || m.holdout_passed != m.holdout_total)
        {
            return Err("Missing test or holdout evidence".into());
        }
        Ok(r)
    }
}
pub fn register(s: &mut WorkspaceSnapshot, w: u64, p: Proposal) -> Outcome<()> {
    change(s, w, |l| {
        if let Some(prev) = l.proposals.iter().find(|x| x.task == p.task) {
            if prev.target == p.target && prev.patch_sha256 == p.patch_sha256 {
                return Ok(());
            }
            return Err("Use a new task ID for a different change".into());
        }
        if l.proposals.len() >= 128 {
            return Err("Proposal limit exceeded".into());
        }
        l.proposals.push(p);
        Ok(())
    })
}
pub fn import(s: &mut WorkspaceSnapshot, w: u64, task: &str, raw: &str) -> Outcome<()> {
    change(s, w, |l| {
        let item = l
            .proposals
            .iter()
            .find(|p| p.task == task)
            .ok_or("No local proposal for that receipt")?
            .validate(raw)?;
        let previous = l.receipts.iter().rev().find(|p| p.task == task);
        if previous.is_some_and(|x| {
            x.plan_sha256 != item.plan_sha256
                || x.candidate != item.candidate
                || x.approval != item.approval
                || x.baseline != item.baseline
                || x.candidate_metrics != item.candidate_metrics
                || !matches!(
                    (x.decision.as_str(), item.decision.as_str()),
                    ("tested", "canary" | "promoted" | "reverted")
                        | ("canary", "promoted" | "reverted")
                        | ("promoted", "reverted")
                )
        }) {
            return Err("Mismatched, duplicate or already reverted experiment".into());
        }
        if l.receipts.len() >= MAX {
            return Err("Receipt limit exceeded".into());
        }
        l.receipts.push(item);
        Ok(())
    })
}
/// A receipt is not a command. The owner must explicitly confirm the failure
/// for the matching task before an imported report affects a project lesson.
pub fn confirm_failure(
    s: &mut WorkspaceSnapshot,
    w: u64,
    task: &str,
    approval: &str,
) -> Outcome<()> {
    change(s, w, |ledger| {
        let receipt = ledger
            .receipts
            .iter()
            .rev()
            .find(|r| r.task == task)
            .ok_or("Missing receipt")?;
        if !matches!(receipt.decision.as_str(), "rejected" | "reverted")
            || receipt.approval != approval
        {
            return Err("Confirm the latest failure receipt".into());
        }
        let lesson = ledger
            .lessons
            .iter_mut()
            .find(|l| l.receipt == task && l.stage != Stage::Retired)
            .ok_or("No active lesson with this task ID")?;
        let msg = format!(
            "{} · {} · {} · {}",
            now(),
            task,
            receipt.decision,
            receipt.reason
        );
        lesson.stage = Stage::Retired;
        lesson.history.push(msg.clone());
        ledger.notices.push(msg);
        Ok(())
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn requires_matching_digests_and_independent_holdout() {
        let p = Proposal::new("exp-1", &"a".repeat(40), &digest("change")).unwrap();
        let metrics = serde_json::json!({"passed":1,"total":1,"holdoutTotal":1,"holdoutPassed":1,"elapsedMs":42,"costUnits":1});
        let mut raw = serde_json::json!({"schema":"openlark.experiment.receipt.v1","task":p.task,"target":p.target,
    "patchSha256":p.patch_sha256,"planSha256":digest("plan"),"candidate":"b".repeat(40),"decision":"tested",
    "percent":0,"approval":digest("review"),"baseline":metrics,"candidateMetrics":metrics,"reason":"verified"});
        assert!(p.validate(&raw.to_string()).is_ok());
        raw["candidateMetrics"]["holdoutPassed"] = 0.into();
        assert!(p.validate(&raw.to_string()).is_err());
        raw["candidateMetrics"] = metrics;
        let mut s = crate::hosted::workspace(None, "owner".into(), crate::project::today());
        register(&mut s, 1, p.clone()).unwrap();
        import(&mut s, 1, &p.task, &raw.to_string()).unwrap();
        let first = raw.clone();
        raw["decision"] = "canary".into();
        raw["percent"] = 20.into();
        assert!(p.validate(&raw.to_string()).is_err());
        raw["reason"] = "staged".into();
        raw["approval"] = digest("other").into();
        assert!(import(&mut s, 1, &p.task, &raw.to_string()).is_err());
        raw["approval"] = digest("review").into();
        import(&mut s, 1, &p.task, &raw.to_string()).unwrap();
        assert!(import(&mut s, 1, &p.task, &first.to_string()).is_err());
        raw["decision"] = "reverted".into();
        raw["reason"] = "probe_failed".into();
        raw["percent"] = 0.into();
        import(&mut s, 1, &p.task, &raw.to_string()).unwrap();
        propose(
            &mut s,
            1,
            Lesson {
                receipt: p.task.clone(),
                goal: "Draft".into(),
                result: "Check".into(),
                ..Default::default()
            },
            &[],
        )
        .unwrap();
        assert!(confirm_failure(&mut s, 1, &p.task, "wrong").is_err());
        assert_eq!(read(&s, 1).lessons[0].stage, Stage::Candidate);
        confirm_failure(&mut s, 1, &p.task, &digest("review")).unwrap();
        assert_eq!(read(&s, 1).lessons[0].stage, Stage::Retired);
        assert_eq!(read(&s, 1).notices.len(), 1);
        raw["task"] = "exp-2".into();
        assert!(p.validate(&raw.to_string()).is_err());
    }
}
