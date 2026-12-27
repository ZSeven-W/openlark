// Public, read-only material. The only interactive writes are reviews tied to
// the displayed edition and field. Never evaluate supplied HTML/Markdown or
// use a supplied URL. Even file downloads use the original opaque grant.
import { deliveryStyle } from "./delivery-style.js";
const label = (cn, en) => document.documentElement.lang.startsWith("zh") ? cn : en;
function element(tag, name, value) {
  const node = document.createElement(tag);
  if (name) node.className = name;
  if (value != null) node.textContent = String(value);
  return node;
}
function button(name, run, cls = "") {
  const node = element("button", cls, name);
  node.type = "button";
  node.onclick = run;
  return node;
}
function description(item) {
  const names = {
    doc: ["文档", "Document"], wiki: ["笔记", "Note"], sheet: ["表格", "Sheet"],
    base: ["多维表", "Base"], slides: ["演示", "Slides"], board: ["白板", "Board"],
    whiteboard: ["白板", "Board"], design: ["设计稿", "Design"],
  };
  return label(...(names[item.kind] ?? ["材料", "Material"]));
}
function formatDate(seconds) {
  return new Date(seconds * 1000).toLocaleDateString(document.documentElement.lang);
}
function formatLocation(field) {
  return field.bounds ? field.label + " · (" + field.bounds.slice(0, 2).join(", ") + ")" : field.label;
}
// Draw only the geometry and strings the author explicitly approved.
// The diagram uses inert CSS boxes, never SVG or document-provided styles.
function layouts(section, item, rows) {
  const groups=new Map();
  item.fields.forEach((f,index)=>{
    if(!f.bounds)return;
    const [x,y,w,h]=f.bounds;
    const key=/^(OP \d+\.\d+|P\d+) · /.exec(f.label)?.[1] ?? description(item);
    if(!groups.has(key))groups.set(key,[]);
    groups.get(key).push({index,x,y,w:Math.max(w,24),h:Math.max(h,18)});
  });
  for(const [name,fields] of groups){
    const preview=element("details","deliver-layout");
    preview.append(element("summary","",name+" · "+label("区域预览","Region preview")));
    const paper=element("div","deliver-paper");
    const left=Math.min(...fields.map(r=>r.x)), top=Math.min(...fields.map(r=>r.y));
    const width=Math.max(...fields.map(r=>r.x+r.w))-left;
    const height=Math.max(...fields.map(r=>r.y+r.h))-top;
    paper.style.aspectRatio=String(Math.max(.8,Math.min(2.2,width/height)));
    for(const {index,x,y,w,h} of fields){
      const field=item.fields[index];
      const chip=button(field.text,()=>rows[index].click(),"deliver-region");
      chip.title=field.label+" · "+field.text;
      chip.setAttribute("aria-label",chip.title);
      chip.style.left=(x-left)/width*100+"%";
      chip.style.top=(y-top)/height*100+"%";
      chip.style.width=w/width*100+"%";
      chip.style.height=h/height*100+"%";
      const shape=/^(rectangle|ellipse|line|frame) (#[0-9a-fA-F]{6})$/.exec(field.text);
      if(shape&&field.label.startsWith("OP ")){
        chip.style.backgroundColor=shape[2];
        if(shape[1]==="ellipse")chip.style.borderRadius="50%";
        chip.textContent="";
      }
      paper.append(chip);
    }
    preview.append(paper);
    section.querySelector(".deliver-hint").after(preview);
  }
}
function changes(before, after) {
  const records = release => {
    const fields = new Map([["•",release.title],["↳",release.note]]);
    release.materials.forEach((material, i) => {
      material.fields.forEach(field => {
        const key = (i+1) + ". " + material.title + " · " + formatLocation(field);
        fields.set(key,field.text);
      });
    });
    release.files.forEach((f,i)=>fields.set("↧ " + (i+1),f.name + " · " + f.size + " B"));
    return fields;
  };
  const old = records(before), next = records(after);
  const changed = element("section", "deliver-diff");
  changed.append(element("h2", "", "V" + before.version + " → V" + after.version));
  for (const key of new Set([...old.keys(), ...next.keys()])) {
    if (old.get(key) === next.get(key)) continue;
    const item = element("div", "deliver-pair");
    item.append(element("small","",key));
    if (old.has(key)) item.append(element("del","",old.get(key)));
    if (next.has(key)) item.append(element("ins","",next.get(key)));
    changed.append(item);
  }
  if (changed.childElementCount === 1) changed.append(element("p","",label("内容相同","No changes")));
  return changed;
}

export async function openDelivery(token, markURL) {
  const page = element("main","deliver-view");
  const style = element("style","",deliveryStyle);
  const header = element("header"), brand=element("a","", "OpenLark");
  const logo = element("img");logo.src=markURL;logo.alt="";brand.prepend(logo);
  brand.href="/";brand.rel="noreferrer";
  header.append(brand,element("span","",label("客户交付空间","Client delivery")));
  const status = element("p","deliver-status",label("正在读取…","Opening…"));
  status.setAttribute("role","status");
  const root=element("div","deliver-root");
  page.append(style,header,status,root);
  document.body.replaceChildren(page);
  document.title=label("客户交付空间","Client delivery")+" · OpenLark";
  let sequence=0, active=null, closed=false, checking=false;
  window.addEventListener("hashchange",()=>location.reload(),{once:true});
  const request=async(operation,binary=false)=>{
    const res=await fetch("/api/public/share",{
      method:"POST",credentials:"omit",redirect:"error",cache:"no-store",
      referrerPolicy:"no-referrer",signal:AbortSignal.timeout(binary?90000:30000),
      headers:{"Content-Type":"application/json"},
      body:JSON.stringify({delivery:{token,operation}}),
    });
    if(!res.ok)throw res.status;
    return binary?res.blob():res.json();
  };
  function notify(code) {
    if (closed) return;
    if(code===404||code===401||code===403){
      sequence++;closed=true;active=null;root.replaceChildren();
      document.title=label("链接失效","Unavailable")+" · OpenLark";
      status.textContent=label("链接已撤销、过期或不再提供此版本。","This link or edition is no longer available.");
      clearInterval(heartbeat);
      return;
    }
    status.textContent=({
      400:label("请检查批注内容。","Check your comment."),
      409:label("版本已更新，请刷新。","The release changed. Please reload."),
      413:label("反馈已满，请联系发布者。","Please contact the publisher. The review limit was reached."),
      429:label("操作频繁，请稍后重试。","Too many attempts. Try again later."),
      507:label("发布者的存储空间已满。","The publisher has no storage available."),
    })[code] ?? label("暂时无法连接，请重试。","Could not connect. Try again.");
  }
  // A background permission check doesn't replace the visible revision or
  // typed feedback. Hiding a tab conceals content until reauthorization.
  async function check() {
    if (!active || closed || checking || document.hidden) return;
    checking=true;
    const ticket=sequence, previous=active;
    try {
      const data=await request({op:"view",version:previous.version});
      if(ticket!==sequence||closed)return;
      if(data.downloads!==previous.downloads || data.versions[0]?.version!==previous.versions[0]?.version) {
        render(data);
      }
      root.hidden=document.hidden;
    } catch(e){
      if(ticket===sequence){
        root.hidden=true;notify(e);
      }
    } finally {checking=false;}
  }
  const heartbeat=setInterval(check,60000);
  document.addEventListener("visibilitychange",()=>{if(document.hidden)root.hidden=true;else check();});
  window.addEventListener("pageshow",e=>{if(e.persisted){root.hidden=true;check()}});
  window.addEventListener("pagehide",()=>{root.hidden=true});
  async function load(version) {
    const ticket=++sequence;
    status.textContent=label("正在读取…","Opening…");
    try{
      const current=await request({op:"view",version});
      if(ticket===sequence&&!closed)render(current);
    }catch(e){if(ticket===sequence)notify(e)}
  }
  function render(data){
    active=data;root.replaceChildren();root.hidden=document.hidden;page.scrollTop=0;status.textContent="";
    document.title=data.title+" · OpenLark";
    const cover=element("section","deliver-cover"), switcher=element("select");
    switcher.setAttribute("aria-label",label("已发布版本","Published editions"));
    for(const item of [...data.versions].reverse()){
      const option=element("option","","V"+item.version+" · "+formatDate(item.published));
      option.value=item.version;option.selected=item.version===data.version;switcher.append(option);
    }
    switcher.onchange=()=>load(+switcher.value);
    const controls=element("div","deliver-controls");
    controls.append(switcher);
    const previous=data.versions.findLast(item=>item.version<data.version);
    const diff=element("div");
    if(previous) {
      const compare=button(label("对比上一版","Compare previous"), async()=>{
        if(diff.childElementCount){diff.replaceChildren();compare.textContent=label("对比上一版","Compare previous");return}
        compare.disabled=true;
        try{
          const old=await request({op:"view",version:previous.version});
          if(active!==data||closed)return;
          diff.replaceChildren(changes(old,data));
          compare.textContent=label("收起对比","Hide comparison");
        }catch(e){notify(e)}finally{compare.disabled=false}
      });
      controls.append(compare);
    }
    cover.append(controls,element("h1","",data.title));
    if(data.note)cover.append(element("p","",data.note));
    const list=element("div","deliver-contents"), nav=element("nav"),main=element("div","deliver-body");
    list.append(nav,main); root.append(cover,diff,list);
    nav.append(element("h2","",label("交付目录","Contents")));
    const review=element("section","deliver-review"), selection=element("p"),message=element("input");
    message.maxLength=1000;message.placeholder=label("在这里写下批注或退回原因","Feedback or reason for return");
    message.setAttribute("aria-label",message.placeholder);
    const buttons=element("div","deliver-controls");
    const hint=element("div","deliver-hint");
    hint.setAttribute("role","status");
    review.append(element("h2","",label("批注与审批","Review")),selection,message,buttons,hint);
    let target=null,currentRow=null;
    function select(p,i,field,row,event){
      if(message.disabled)return;
      if(currentRow!==null&&currentRow!==row&&message.value.trim()){
        hint.textContent=label("请先提交或清空当前批注。","Submit or clear the current comment before moving.");
        review.scrollIntoView({block:"nearest"});
        return;
      }
      currentRow?.classList.remove("is-current");currentRow=row;row.classList.add("is-current");
      target={page:p,field:i};
      const item=data.materials[p];
      if(event.detail && (field.bounds||["slides","board","whiteboard"].includes(item.kind))){
        const bounds=row.getBoundingClientRect();
        const ratio=f=>Math.max(0,Math.min(100,Math.round(f*100)));
        target.point=[ratio((event.clientX-bounds.x)/bounds.width),ratio((event.clientY-bounds.y)/bounds.height)];
      }
      selection.textContent="V"+data.version+" · "+item.title+" · "+field.label+
        (target.point?" · "+target.point.join("% × ")+"%":"");
      hint.textContent="";
      review.hidden=false;row.after(review);
      message.focus({preventScroll:true});review.scrollIntoView({block:"nearest"});
    }
    for(const [decision,name] of [
      ["comment",label("提交批注","Comment")],["approve",label("确认此项","Approve")],["return",label("退回修改","Request changes")],
    ]){
      buttons.append(button(name,async()=>{
        if(!target||closed)return;
        const text=message.value.trim(),anchor=target;
        if(!text&&decision!=="approve"){message.focus();hint.textContent=message.placeholder;return}
        for(const b of buttons.children)b.disabled=true;
        message.disabled=true;
        try {
          const res=await request({op:"review",version:data.version,anchor,decision,text});
          if(!res.accepted||closed||data!==active)return;
          if(anchor===target)message.value="";
          hint.textContent=label("已提交，回执 ","Submitted · ")+res.receipt.slice(0,8);
        }catch(e){notify(e);hint.textContent=status.textContent}
        finally{message.disabled=false; for(const b of buttons.children)b.disabled=false;}
      },decision==="comment"?"primary":""));
    }
    data.materials.forEach((item,p)=>{
      const section=element("section","deliver-doc");
      section.append(element("small","",description(item)+"　/　"+(p+1)),element("h2","",item.title),
        element("p","deliver-hint",label("选择一处内容，添加批注或确认。","Select a field to comment or approve.")));
      nav.append(button((p+1)+"　"+item.title,()=>section.scrollIntoView({block:"start"})));
      const max=Math.max(1,...item.fields.map(f=>f.bar??0));
      const bars=item.fields.filter(f=>f.bar!=null).length>=2;
      const rows=[];
      item.fields.forEach((field,i)=>{
        const row=button("",event=>select(p,i,field,row,event),"deliver-field");
        row.append(element("small","",formatLocation(field)),element("span","",field.text));
        if(bars&&field.bar!=null){
          const track=element("span","deliver-bar"),bar=element("i");
          bar.style.width=(field.bar/max*100)+"%";track.append(bar);row.append(track);
        }
        section.append(row);rows.push(row);
      });
      layouts(section,item,rows);
      main.append(section);
    });
    if(data.downloads&&data.files.length){
      const files=element("section","deliver-doc");
      files.append(element("h2","",label("随附文件","Attachments")));
      data.files.forEach((file,index)=>{
        const get=button(file.name+"　↓ "+Math.ceil(file.size/1024)+" KB",async()=>{
          get.disabled=true;
          try{
            const blob=await request({op:"file",index,version:data.version},true);
            if(closed||active!==data||blob.size!==file.size)return;
            const url=URL.createObjectURL(blob);
            const a=element("a");a.href=url;a.download=file.name;a.click();
            setTimeout(()=>URL.revokeObjectURL(url),30000);
          }catch(e){notify(e)}finally{get.disabled=false}
        },"deliver-download");files.append(get);
      });
      main.append(files);
    }
  }
  if(!/^[a-f0-9]{64}$/.test(token)){notify(404);return}
  await load();
}
