// Local browser directory selection. A ZIP, URL, .git folder or an account
// token must never be sent to a third party to infer repository metadata.
const formats = /\.(?:rs|[mc]?[jt]s|[jt]sx|ets|py|go|java|kts?|swift|c|h|cc|cpp|hpp|sql|sh|mdx?)$/i;
const skip = /^(?:node_modules|target|build|dist|out|vendor|coverage|__pycache__|__macosx|secrets|credentials|generated|fixtures-private)$/i;
export function eligible(path) {
  return path.length <= 768 && formats.test(path) && !/\.min\.js$/i.test(path)
    && path.split("/").every(s => s && !s.startsWith(".") && !skip.test(s) && !/[\\:\x00-\x1f]|[. ]$/.test(s));
}
async function folder(accept = "") {
  return new Promise((resolve,reject) => {
    const input=document.createElement("input");
    input.type="file";
    input.hidden=true;
    if(accept) input.accept=accept;
    else input.multiple=input.webkitdirectory=true;
    document.body.append(input);
    input.onchange=()=>{ resolve(Array.from(input.files));input.remove(); };
    input.oncancel=()=>{ resolve([]);input.remove(); };
    try {input.showPicker ? input.showPicker() : input.click();}
    catch(e){input.remove();reject(e);}
  });
}
export async function collect(selected, data = {}) {
  if (!selected.length) return null;
  const files=[];
  const decoder = new TextDecoder("utf-8",{fatal:true});
  let skipped=0,total=0;
  for(const file of selected){
    const path = file.webkitRelativePath?.split("/").slice(1).join("/") || file.name;
    if(!eligible(path)) continue;
    if(file.size>512*1024){skipped++;continue;}
    if(total+file.size>8*1024*1024 || files.length>=1024) throw Error("Select a smaller folder (8 MiB / 1,024 files)");
    const bytes=await file.arrayBuffer();
    let body;
    try {body=decoder.decode(bytes);}catch{skipped++;continue;}
    if(body.includes("\u0000")){skipped++;continue;}
    total+=file.size;
    files.push({path,body});
  }
  const root=selected[0].webkitRelativePath?.split("/")[0] || "local";
  return {
    repo: String(data.repo || root),branch: String(data.branch || "local"),commit: String(data.revision || "folder"),
    // The browser cannot verify that a folder is a clean checkout.
    working:true, files, skipped,
  };
}
export async function handle(op,data) {
  if(op==="events-open" || op==="lcov-open"){
    const [file]=await folder(op==="lcov-open" ? ".info,.lcov" : ".json");
    if(!file) return null;
    if(file.size>512*1024) throw Error("File exceeds 512 KiB");
    return new TextDecoder("utf-8",{fatal:true}).decode(await file.arrayBuffer());
  }
  if(op==="events-save"){
    if(typeof data!=="string") throw Error("Invalid event file");
    const blob = new Blob([data],{type:"application/json"});
    if(blob.size>512*1024) throw Error("File exceeds 512 KiB");
    const a=document.createElement("a");
    a.download="openlark-events.json";
    a.href=URL.createObjectURL(blob);
    try { a.click(); } finally {setTimeout(()=>URL.revokeObjectURL(a.href),1000);}
    return true;
  }
  if(op!=="folder") throw Error("Use a local source folder");
  return collect(await folder(),data);
}
