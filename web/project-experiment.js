// Deliberate user-initiated review exchange. Never upload patches or execute files.
export async function handle(op, data) {
  if (op === "proposal") {
    const payload = JSON.stringify(data, null, 2);
    const url = URL.createObjectURL(new Blob([payload], { type: "application/json" }));
    const link = document.createElement("a");
    link.href = url;
    link.download = "openlark-proposal.json";
    link.click();
    setTimeout(() => URL.revokeObjectURL(url), 30000);
    return { saved: true };
  }
  if (!["patch", "receipt"].includes(op)) throw Error("Unknown action");
  const [file] = await new Promise((resolve, reject) => {
    const input = document.createElement("input");
    input.type = "file";
    input.accept = op === "patch" ? ".patch,.diff" : ".json";
    input.onchange = () => resolve([...input.files]);
    input.oncancel = () => resolve([]);
    try { input.showPicker ? input.showPicker() : input.click(); } catch (e) { reject(e); }
  });
  if (!file) return null;
  const max = op === "receipt" ? 16384 : 1048576;
  if (!file.size || file.size > max) throw Error("Invalid size");
  if (op === "receipt") return { text: await file.text() };
  const hash = await crypto.subtle.digest("SHA-256", await file.arrayBuffer());
  return { hash: Array.from(new Uint8Array(hash), b => b.toString(16).padStart(2, "0")).join("") };
}
