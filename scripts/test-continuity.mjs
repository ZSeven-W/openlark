import test from "node:test";
import assert from "node:assert/strict";
import { exportArchive } from "../web/migration.js";
import { inspectArchive, handle } from "../web/project-continuity.js";

const id = "aaaa1111-bbbb-cccc-dddd-eeeeeeeeeeee";
const account = "f".repeat(64);
const bytes = new TextEncoder().encode("document attachment");
const workspace = { user: { id: 1 }, docs: [{ id: 1, title: "Data" }], projects: { delivery: { token: "must-not-migrate" } } };
async function archive(name = "a.txt") {
  let file;
  const api = async (route) => {
    if (route === "files") return Response.json([{ id, name, size: bytes.length }]);
    if (route === "files/" + id) return new Response(bytes);
    if (route === "snapshot?view=home") return Response.json({ revision: 1 });
    assert.fail("Unexpected archive call");
  };
  await exportArchive(api, JSON.stringify(workspace), 1, () => true, (f) => { file = f; }, () => {});
  return file;
}
test("browser migration preserves attachment mapping and strips delivery credentials", async () => {
  globalThis.window = {};
  const file = await archive();
  const parsed = await inspectArchive(file);
  assert.equal(parsed.snapshot.projects.delivery, undefined);
  assert.equal(parsed.snapshot.projects.continuity.fileUrls[0], "/api/cloud/files/" + id);
  assert.equal(parsed.files[0].size, bytes.length);
  assert.deepEqual(new Uint8Array(await parsed.slices[0].arrayBuffer()), bytes);
});

test("rejects damaged headers, altered payloads, unsafe names, truncation and appended entries", async () => {
  globalThis.window = {};
  const file = await archive();
  const raw = new Uint8Array(await file.arrayBuffer());
  for (const index of [0, 512 + 4, 1536 + 3]) {
    const changed = raw.slice(); changed[index] ^= 1;
    await assert.rejects(inspectArchive(new Blob([changed])));
  }
  await assert.rejects(inspectArchive(file.slice(0, file.size - 512)));
  await assert.rejects(inspectArchive(new Blob([file, file])));
  await assert.rejects(inspectArchive(await archive("../escape")));
});

test("restore is scoped to the current login, verifies downloads and resumes uploads by digest", async () => {
  globalThis.window = {};
  globalThis.location = { protocol: "https:" };
  const file = await archive();
  const cloud = { account, revision: 0 };
  let remote = [], uploads = 0;
  globalThis.document = { createElement: () => ({
    files: [file], click() { this.onchange(); },
  }) };
  globalThis.fetch = async (path, opts) => {
    assert.equal(opts.headers["X-OpenLark-Account"], account);
    assert.equal(opts.redirect, "error");
    assert.equal(opts.credentials, "same-origin");
    assert.equal(opts.cache, "no-store");
    if (path === "/api/cloud/snapshot?view=home") return Response.json({ revision: 0, used: 0, limit: 1073741824 });
    if (path === "/api/cloud/files" && opts.method === "POST") {
      uploads++;
      assert.equal(opts.headers["X-OpenLark-Name"], "a.txt");
      remote = [{ id, size: bytes.length, name: "a.txt" }];
      return Response.json(remote[0]);
    }
    if (path === "/api/cloud/files") return Response.json(remote);
    if (path === "/api/cloud/files/" + id) return new Response(bytes);
    assert.fail(path);
  };
  const opened = await handle("open", {}, cloud);
  const data = { index: 0, revision: 0, empty: true, receipts: {}, fingerprint: opened.fingerprint };
  assert.equal(uploads, 0);
  await assert.rejects(handle("transfer", { ...data, revision: 1 }, cloud));
  remote = [{ id, size: 1, name: "another.txt" }];
  await assert.rejects(handle("transfer", data, cloud));
  assert.equal(uploads, 0);
  remote = [];
  assert.equal((await handle("transfer", data, cloud)).id, id);
  assert.equal((await handle("transfer", data, cloud)).id, id);
  assert.equal(uploads, 1);
  const complete = await handle("validate", { ...data, receipts: { 0: id } }, cloud);
  assert.equal(complete.fingerprint, data.fingerprint);
  await assert.rejects(handle("transfer", data, { ...cloud, account: "b".repeat(64) }));
});
