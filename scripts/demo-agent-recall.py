#!/usr/bin/env python3
"""Exercise two scoped clients against a throwaway OpenLark instance.

Run from the repo with python3 scripts/demo-agent-recall.py after building
openlark-server. Does not connect to a configured service or log credentials.
"""
import argparse
import http.client
import json
import os
from pathlib import Path
import socket
import subprocess
import tempfile
import time


def exercise(port, pause):
    def request(method, path, body, bearer=None, expected=200):
        conn = http.client.HTTPConnection("127.0.0.1", port, timeout=15)
        headers = {"Content-Type": "application/json"}
        if bearer:
            headers["Authorization"] = "Bearer " + bearer
        try:
            conn.request(method, path, json.dumps(body).encode(), headers)
            reply = conn.getresponse()
            raw = reply.read()
            if reply.status != expected:
                raise RuntimeError(f"{path}: expected {expected}, received {reply.status}")
            return json.loads(raw) if raw else {}
        finally:
            conn.close()

    def show(message):
        print(message, flush=True)
        if pause:
            time.sleep(pause)

    # These are the seed account details of the newly created test database.
    session = request("POST", "/api/auth/login", {
        "email": "kay@openlark.dev", "password": "openlark123"
    })["token"]
    doc = request("POST", "/api/docs", {
        "title": "迁移验收说明", "kind": "doc"
    }, session, 201)
    sentence = "项目星河的交付门槛是 3 项测试通过，且需保留旧版本。"
    request("PUT", f"/api/docs/{doc['id']}/content", {"markdown": sentence}, session)
    show("01   项目笔记本    已保存《迁移验收说明》")

    def manage(op, **payload):
        return request("POST", "/api/agents/manage", {
            "workspace": 1, "op": op, **payload
        }, session)

    query = {"task": "项目星河", "model": "project-local", "docs": [doc["id"]]}
    grant_a = manage("grant", name="开发助手", model=query["model"], mode="review")
    grant_b = manage("grant", name="研究助手", model=query["model"], mode="auto")
    assert grant_a["token"] != grant_b["token"]
    a, b = grant_a["grant"]["id"], grant_b["grant"]["id"]
    show("02   独立授权      开发助手 · HTTP · 逐次审批   /   研究助手 · MCP · 自动召回")

    def mcp():
        answer = request("POST", "/api/mcp", {
            "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": "knowledge_recall", "arguments": query}
        }, grant_b["token"])
        return answer["result"]["structuredContent"]

    pending = request("POST", "/api/agents", {"op": "recall", "query": query}, grant_a["token"])
    assert pending["status"] == "pending" and "evidence" not in pending
    preview = pending["preview"]
    inspect = manage("inspect", id=a)
    assert inspect["pending"][0]["id"] == preview
    assert sentence in inspect["pending"][0]["evidence"][0]["snippet"]
    show("03   发送前复核    开发助手等待授权，未收到原文")
    manage("approve", id=a, preview=preview)
    released = request("POST", "/api/agents", {"op": "read", "preview": preview}, grant_a["token"])
    research = mcp()
    assert released["status"] == research["status"] == "ready"
    assert released["receipt"]["evidence"] == research["receipt"]["evidence"]
    assert released["receipt"]["id"] != research["receipt"]["id"]
    proof = released["evidence"][0]
    assert sentence in proof["snippet"]
    show("04   证据一致      " + proof["snippet"])
    show(f"     原文定位      {proof['title']}  ·  {proof['locator']}  ·  {proof['revision'][:12]}")
    manage("revoke", id=a)
    request("POST", "/api/agents", {"op": "recall", "query": query}, grant_a["token"], 403)
    assert mcp()["receipt"]["evidence"] == released["receipt"]["evidence"]
    show("05   单独撤权      开发助手已拒绝  ·  研究助手仍可引用  ·  独立回执")
    manage("revoke", id=b)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    package = Path(__file__).resolve().parents[1]
    parser.add_argument("--bin", type=Path, default=package / "target/release/openlark-server")
    parser.add_argument("--pause", type=float, default=0.0, help="Seconds between steps")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="openlark-recall-") as home:
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        host = f"127.0.0.1:{port}"
        env = {"HOME": home, "TMPDIR": home}
        if os.name == "nt":
            env["SystemRoot"] = os.environ["SystemRoot"]
        server = subprocess.Popen(
            [str(args.bin.resolve()), "--addr", host, "--data-dir", home],
            env=env, cwd=home, stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL, text=True,
        )
        try:
            if "listening on http://" + host not in server.stdout.readline():
                raise RuntimeError("Demo server failed to start")
            exercise(port, max(0, min(args.pause, 10)))
        finally:
            server.terminate()
            try:
                server.wait(timeout=5)
            except subprocess.TimeoutExpired:
                server.kill()
                server.wait()


if __name__ == "__main__":
    main()
