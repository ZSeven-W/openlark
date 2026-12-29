// USTAR entries use fixed, generated names only. Untrusted file names stay
// inside the JSON manifest and never become archive paths.
const utf8 = new TextEncoder();
const hash = async (data) =>
  Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256", data)))
    .map((b) => b.toString(16).padStart(2, "0"))
    .join("");

function header(name, size) {
  const bytes = new Uint8Array(512);
  const put = (at, value) => bytes.set(utf8.encode(value), at);
  const octal = (n, length) => n.toString(8).padStart(length, "0");
  put(0, name);
  put(100, "0000600");
  put(108, "0000000");
  put(116, "0000000");
  put(124, octal(size, 11));
  put(136, "00000000000");
  put(148, "        ");
  put(156, "0");
  put(257, "ustar");
  put(263, "00");
  put(148, octal(bytes.reduce((sum, b) => sum + b, 0), 6) + "\0 ");
  return bytes;
}

export async function exportArchive(api, workspace, revision, current, download, progress) {
  const suggestedName = "OpenLark-" + new Date().toISOString().slice(0, 10) + ".tar";
  const handle = window.showSaveFilePicker
    ? await window.showSaveFilePicker({ suggestedName })
    : null;
  const stream = handle && (await handle.createWritable());
  const parts = [];
  const write = async (data) => {
    if (!current()) throw new Error("changed");
    if (stream) await stream.write(data);
    else parts.push(new Blob([data]));
  };
  const add = async (name, data) => {
    await write(header(name, data.length));
    await write(data);
    if (data.length % 512) await write(new Uint8Array(512 - (data.length % 512)));
  };
  const list = async () => {
    const files = await (await api("files")).json();
    return files.sort((a, b) => a.id.localeCompare(b.id));
  };
  try {
    const files = await list();
    const content = JSON.parse(workspace);
    content.projects ??= {};
    content.projects.continuity = { fileUrls: files.map(file => "/api/cloud/files/" + file.id) };
    delete content.projects.delivery;
    // Keep this allowlist in sync with hub::teams::portable. Only content
    // crosses accounts and installations. Authorization stays server-side.
    for (const key of Object.keys(content.projects)) {
      if (["teams","agents","teamGrants","agentGrants"].includes(key)) delete content.projects[key];
      if (!key.startsWith("hub:")) continue;
      if (!/^hub:[1-9]\d*:(notebooks|notebookfiles|codegraph|studio|media|quality|experience|evolution)$/.test(key)) {
        delete content.projects[key];
        continue;
      }
      const fields = /^(cache|localcache|cachedresults|accountcache|session|auth|authorizationheader|permits?|approvaltoken|clientkey|idtoken|accesstoken|refreshtoken|apikey|token|password|bearer|credentials?|sessiontoken|secret|clientsecret|privatekey|ticket|grants?|authorization|offlineuntil|offlinelease|agenttoken|receiptsecret|localpath)$/i;
      content.projects[key] = JSON.parse(JSON.stringify(content.projects[key], (name, value) =>
        fields.test(name.replace(/[_-]/g, "")) ? undefined : value));
      const data = content.projects[key], area = key.split(":")[2];
      if (!data || typeof data !== "object") continue;
      const rows = x => Array.isArray(x) ? x.filter(v => v && typeof v === "object") : [];
      if (area === "studio") for (const edition of rows(data)) edition.audience = "Research";
      if (area === "notebooks") for (const book of rows(data.books)) book.scope = "private";
      if (area === "media") for (const k of ["known","mastered","misses"]) delete data[k];
      if (area === "quality") for (const k of ["events","ratings","report"]) delete data[k];
      if (area === "evolution" || area === "experience") {
        for (const lesson of rows(data.lessons)) {
          if (lesson.stage !== "Retired") lesson.stage = "Candidate";
          delete lesson.verifiedBy;
          delete lesson.verified_by;
        }
        for (const patch of rows(data.patches)) {
          patch.state = "Draft";
          for (const k of ["approved_by","approved_at","approvedBy","approvedAt","training","holdout",
            "percent","attempts","misses","training_hash","trainingHash","last_change"]) delete patch[k];
        }
        for (const receipt of rows(data.receipts)) Object.assign(receipt, {
          decision: "historical", percent: 0, approval: "",
        });
      }
    }
    const snapshot = utf8.encode(JSON.stringify(content));
    if (snapshot.length > 64 * 1024 * 1024) throw new Error("Migration pack exceeds snapshot limit");
    await add("workspace.json", snapshot);
    const manifest = { format: "openlark-cloud-1", workspace: await hash(snapshot), files: [] };
    for (const [i, file] of files.entries()) {
      progress(i + 1, files.length);
      if (!/^[\da-f-]{36}$/i.test(file.id)) throw new Error("invalid id");
      const bytes = new Uint8Array(await (await api("files/" + file.id)).arrayBuffer());
      if (bytes.length !== file.size) throw new Error("changed");
      await add("files/" + i, bytes);
      manifest.files.push({ name: file.name, size: file.size, sha256: await hash(bytes) });
    }
    const finalState = await (await api("snapshot?view=home")).json();
    if (revision !== finalState.revision || JSON.stringify(files) !== JSON.stringify(await list()))
      throw new Error("changed");
    await add("manifest.json", utf8.encode(JSON.stringify(manifest)));
    await write(new Uint8Array(1024));
    if (stream) await stream.close();
    else download(new Blob(parts, { type: "application/x-tar" }), suggestedName);
  } catch (err) {
    if (stream) await stream.abort().catch(() => {});
    throw err;
  }
}
