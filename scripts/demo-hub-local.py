#!/usr/bin/env python3
"""Compare the local CLI and a separate MCP process on disposable, synthetic sources."""
import argparse
import json
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]


def exercise(binary, folder):
    release = folder / "release.md"
    release.write_text("验收门槛：3 项测试全部通过，覆盖登录、数据同步和权限撤销。\n", encoding="utf-8")
    (folder / "minutes.md").write_text("验收门槛：2 项测试全部通过，仅检查登录和数据同步。\n", encoding="utf-8")
    (folder / "release.rs").write_text(
        "fn login() -> bool { true }\nfn sync() -> bool { true }\n"
        "fn revoked() -> bool { true }\n"
        "pub fn can_release() -> bool {\n    login() && sync() && revoked()\n}\n"
        "fn rollout() -> bool { can_release() }\n"
        "#[test]\nfn rollout_test() { assert!(rollout()); }\n", encoding="utf-8")

    def cli(*args):
        proc = subprocess.run([binary, "hub", *args], capture_output=True, encoding="utf-8",
                              check=True, cwd=folder.parent, timeout=20)
        return json.loads(proc.stdout)

    def mcp(name, arguments):
        commands = [
            {"id": 1, "method": "initialize", "params": {"protocolVersion": "2025-03-26",
              "capabilities": {}, "clientInfo": {"name": "local-demo", "version": "1"}}},
            {"method": "notifications/initialized"},
            {"id": 2, "method": "tools/list"},
            {"id": 3, "method": "tools/call", "params": {"name": name, "arguments": arguments}},
        ]
        stdin = "".join(json.dumps({"jsonrpc": "2.0", **c}) + "\n" for c in commands)
        proc = subprocess.run([binary, "mcp", "--hub-root", folder.name], check=True, input=stdin,
                              cwd=folder.parent, capture_output=True, encoding="utf-8", timeout=20)
        results = [json.loads(line) for line in proc.stdout.splitlines()]
        assert [r["id"] for r in results] == [1, 2, 3]
        names = {t["name"] for t in results[1]["result"]["tools"]}
        assert name in names and "knowledge_propose" not in names
        return results[-1]["result"]

    print("$ openlark hub book ask --root review --query 验收门槛")
    answer = cli("book", "ask", "--root", folder.name, "--query", "验收门槛")
    assert len(answer["evidence"]) == 2 and answer["conflicts"]
    shared = mcp("knowledge_book_ask", {"query": "验收门槛"})["structuredContent"]
    assert shared["evidence"] == answer["evidence"]
    for e in sorted(answer["evidence"], key=lambda x: x["title"]):
        print(f'  {e["title"]}   {e["snippet"]}')
    print("  CLI / MCP    两份证据的编号、版本与摘录一致")
    print("$ openlark hub code path review can_release rollout_test")
    graph = cli("code", "path", folder.name, "can_release", "rollout_test")
    assert graph["connected"] and graph["edges"]
    rpc_graph = mcp("knowledge_code_path", {"from": "can_release", "to": "rollout_test"})
    assert rpc_graph["structuredContent"] == graph
    print(f'  {graph["from"]["name"]}  →  {graph["to"]["name"]}    {len(graph["edges"])} 条关联')
    print("$ openlark hub study compare --root review --query 验收门槛")
    comparison = cli("study", "compare", "--root", folder.name, "--query", "验收门槛")
    assert comparison and mcp("knowledge_study_compare", {"query": "验收门槛"})["structuredContent"]
    assert mcp("knowledge_book_sources", {"root": ".."})["isError"]
    hit = next(e for e in answer["evidence"] if "3 项" in e["snippet"])
    check = {"id": hit["id"], "revision": hit["revision"], "snippet": hit["snippet"]}
    print("  knowledge_book_verify")
    before = mcp("knowledge_book_verify", check)["structuredContent"]
    assert before["valid"]
    release.write_text("验收门槛：4 项测试通过，增加导出检查。\n", encoding="utf-8")
    after = mcp("knowledge_book_verify", check)["structuredContent"]
    assert not after["valid"]
    print(f'  修订前   {before["status"]}    →    修订后   {after["status"]}')


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", type=Path, default=ROOT / "target/release/openlark")
    options = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="openlark-demo-") as sandbox:
        sample = Path(sandbox).resolve() / "review"
        sample.mkdir()
        exercise(options.cli.resolve(), sample)
