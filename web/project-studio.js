// Only explicitly reviewed research projections reach this handoff. Keep
// names and media types constant; never copy a source path or model text here.
const kinds = new Map([
  ["md", "text/markdown;charset=utf-8"],
  ["pdf", "application/pdf"],
  ["pptx", "application/vnd.openxmlformats-officedocument.presentationml.presentation"],
]);

export async function handle(op, data) {
  const type = kinds.get(data?.format);
  if (op !== "save" || !type || typeof data?.bytes !== "string" ||
      !data.bytes.length || data.bytes.length > 28 * 1024 * 1024)
    throw new Error("Unsupported research export");
  const bytes = Uint8Array.from(atob(data.bytes), ch => ch.charCodeAt(0));
  if (!bytes.length || bytes.length > 20 * 1024 * 1024)
    throw new Error("Research export exceeds 20 MiB");
  const url = URL.createObjectURL(new Blob([bytes],{type}));
  try {
    const link = document.createElement("a");
    link.href = url;
    link.download = "OpenLark-Studio." + data.format;
    link.rel = "noopener";
    link.click();
  } finally {
    setTimeout(() => URL.revokeObjectURL(url), 60000);
  }
  return {saved:true,format:data.format};
}
