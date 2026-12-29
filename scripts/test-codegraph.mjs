import test from "node:test";
import assert from "node:assert/strict";
import { collect, eligible, handle } from "../web/project-codegraph.js";

function file(path, body, size) {
  const bytes = new TextEncoder().encode(body);
  return {
    webkitRelativePath: "Folder/" + path,
    name: path.split("/").at(-1),
    size: size ?? bytes.byteLength,
    arrayBuffer: async () => bytes.buffer,
  };
}

test("code graph picker accepts local sources without claiming verified Git state", async () => {
  const requests = [];
  const files = [file("src/pay.ts", "export function pay() {}"),file("tests/verify.rs", "#[test] fn ok() {}")];
  const input = {
    files,
    showPicker() { this.onchange(); },
    remove() { requests.push("removed"); },
  };
  const previous = globalThis.document;
  try {
    globalThis.document = {
      createElement(tag){ assert.equal(tag,"input");return input; },
      body:{ append(element){assert.equal(element,input);} },
    };
    const tree = await handle("folder",{branch:"trial",revision:"local-42"});
    assert.equal(tree.repo, "Folder");
    assert.equal(tree.working,true);
    assert.equal(tree.branch,"trial");
    assert.equal(tree.commit,"local-42");
    assert.deepEqual(tree.files.map(f => f.path), ["src/pay.ts","tests/verify.rs"]);
    assert.equal(input.webkitdirectory,true);
    assert.deepEqual(requests,["removed"]);
    input.showPicker=()=>input.oncancel();
    assert.equal(await handle("folder",{}),null);
    await assert.rejects(handle("git",{}));
  } finally {
    if (previous) globalThis.document=previous;
    else delete globalThis.document;
  }
});

test("code graph never reads skipped folders, links, secrets, oversized or binary content",async()=>{
  const hidden=[".git/config",".env","../bad.rs","src/.private/name.md","build/mod.rs","vendor/private.ts","C:/evil.go","src/secrets/key.rs","a.min.js"];
  const files=hidden.map(p=>{
    assert.equal(eligible(p),false);
    return {...file(p,"must not read"),arrayBuffer:()=>assert.fail("private entry read")};
  });
  const bytes=await collect([...files,file("src/app.ts","ok"),file("src/large.rs","x",999999),file("b.cpp","\u0000")]);
  assert.deepEqual(bytes.files,[{path:"src/app.ts",body:"ok"}]);
  assert.equal(bytes.skipped,2);
  const many=Array.from({length:1025},(_,i)=>file("src/"+i+".ts",""));
  await assert.rejects(collect(many));
});

test("manual events use only an explicit local JSON picker and blob download",async()=>{
  const original = globalThis.document;
  const fixture = '{"format":"openlark-events-v1","binding":"test","events":[]}';
  const picker = {
    files:[file("events.json",fixture)],
    showPicker(){ this.onchange(); },
    remove(){},
  };
  let download;
  try {
    globalThis.document = {
      createElement(tag){
        if(tag==="input") return picker;
        assert.equal(tag,"a");
        return {click(){download=this;}};
      },
      body:{append(){}},
    };
    assert.equal(await handle("events-open"),fixture);
    assert.equal(picker.accept,".json");
    assert.ok(!picker.webkitdirectory);
    const lcov="SF:src/app.rs\nDA:1,2\nend_of_record\n";
    picker.files=[file("lcov.info",lcov)];
    assert.equal(await handle("lcov-open"),lcov);
    assert.equal(picker.accept,".info,.lcov");
    picker.files=[{size:512*1024+1,arrayBuffer:()=>assert.fail("oversized file was read")}];
    await assert.rejects(handle("events-open"),/512/);
    picker.showPicker=()=>picker.oncancel();
    assert.equal(await handle("events-open"),null);
    assert.equal(await handle("events-save",fixture),true);
    assert.equal(download.download,"openlark-events.json");
    assert.match(download.href,/^blob:/);
    await assert.rejects(handle("events-save","x".repeat(512*1024+1)),/512/);
    await assert.rejects(handle("events-save",{files:["private"]}));
  } finally {
    if(original) globalThis.document=original;
    else delete globalThis.document;
  }
});
