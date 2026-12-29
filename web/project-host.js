// File and network capabilities are deliberately kept out of the Rust snapshot.
// The same project view is used by the browser and desktop hosts.
import { installDrop, handle as formats } from "./project-formats.js";
import { handle as delivery } from "./project-delivery.js";
import { handle as continuity } from "./project-continuity.js";

import { handle as notebooks } from "./project-notebooks.js";
import { handle as codegraph } from "./project-codegraph.js";
import { handle as agents } from "./project-agents.js";
import { handle as teams } from "./project-teams.js";
import { handle as studio } from "./project-studio.js";
import { handle as media } from "./project-media.js";

import { handle as experiment } from "./project-experiment.js";

async function vault(op) {
  if (op === "clipboard") return navigator.clipboard.readText();
  if (op !== "open") throw Error("Unsupported vault action");
  const files = await new Promise((resolve, reject) => {
    const input = document.createElement("input");
    input.type = "file";
    input.multiple = input.webkitdirectory = input.hidden = true;
    document.body.append(input);
    input.onchange = () => { resolve([...input.files]); input.remove(); };
    input.oncancel = () => { resolve([]); input.remove(); };
    try { input.showPicker ? input.showPicker() : input.click(); }
    catch (e) { input.remove(); reject(e); }
  });
  if (!files.length) return null;
  const notes = [];
  let total = 0;
  for (const file of files) {
    const path = file.webkitRelativePath.split("/").slice(1).join("/") || file.name;
    if (!/\.md$/i.test(path) || path.split("/").some(p => p.startsWith(".") || p === "__MACOSX")) continue;
    if (file.size > 2 * 1024 ** 2 || (total += file.size) > 32 * 1024 ** 2 || notes.length >= 4096)
      throw Error("Select a smaller Markdown folder");
    notes.push({ path, body: new TextDecoder("utf-8", { fatal: true }).decode(await file.arrayBuffer()) });
  }
  return notes;
}

export function connectProjects(host, ui, redraw) {
  const actions = { experiment, vault, formats, delivery, continuity, notebooks, codegraph, agents, teams, studio, media };
  const stopDrop = installDrop(files => {
    if (ui.active()) {
      host.project_drop(JSON.stringify(files));
      redraw();
    }
  });
  window.addEventListener("pagehide", e => { if (!e.persisted) stopDrop(); }, { once: true });
  const run = async ({ id, area, op, data }) => {
    let value;
    try {
      if (!Object.hasOwn(actions, area)) throw Error("Unsupported project operation");
      if (!ui.active()) return;
      const result = await actions[area](op, data, ui.projectCloud, () => JSON.parse(host.workspace_json()));
      value = JSON.stringify({ ok: result ?? null });
    } catch (error) {
      value = JSON.stringify({ error: String(error?.message || "Operation interrupted").slice(0, 240) });
    }
    if (ui.active()) {
      host.finish_project(id, value);
      redraw();
    }
  };
  return () => {
    const next = host.take_project();
    if (next) void run(JSON.parse(next));
  };
}
