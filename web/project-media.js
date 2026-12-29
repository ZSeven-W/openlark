// The desktop host exports with native speech instead. In the browser only
// explicitly local voices may play without a separate service confirmation.
const label = (zh, en) => document.documentElement.lang.startsWith("zh") ? zh : en;
const limit = 600;
const sampleRate = 24000;
const encoders = {
  srt: ["srt", "application/x-subrip;charset=UTF-8"],
  pptx: ["pptx", "application/vnd.openxmlformats-officedocument.presentationml.presentation"],
  markdown: ["md", "text/markdown;charset=UTF-8"],
};

function download(bytes, type, ext) {
  const link = document.createElement("a");
  const url = URL.createObjectURL(new Blob([bytes], {type}));
  link.download = "OpenLark-lesson." + ext;
  link.href = url;
  document.body.append(link);
  try { link.click(); }
  finally { link.remove(); setTimeout(() => URL.revokeObjectURL(url), 60000); }
}

async function speak(line) {
  if (!globalThis.speechSynthesis) throw Error(label("浏览器不支持本机朗读", "No local speech synthesis"));
  const engine = window.speechSynthesis;
  if (!engine.getVoices().length) {
    await new Promise(resolve => {
      const done = () => { engine.removeEventListener("voiceschanged", done); resolve(); };
      engine.addEventListener("voiceschanged", done);
      setTimeout(done, 1200);
    });
  }
  const voices = engine.getVoices().filter(item => item.localService && item.lang.startsWith(line.zh ? "zh" : "en"));
  if (!voices.length) throw Error(label("没有匹配的离线语音，请安装系统语音。","Install an offline voice for this language."));
  const utterance = new SpeechSynthesisUtterance(line.text);
  utterance.voice = voices[line.voice % voices.length];
  utterance.lang = utterance.voice.lang;
  utterance.pitch = line.voice ? .9 : 1.08;
  utterance.rate = line.voice ? .95 : 1.03;
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => { engine.cancel(); reject(Error(label("朗读超时","Speech timed out"))); },60000);
    utterance.onend = () => {clearTimeout(timer);resolve(true);};
    utterance.onerror = () => {clearTimeout(timer);reject(Error(label("朗读中断","Speech interrupted")));};
    engine.speak(utterance);
  });
}

// Service options exist only inside this dialog and its in-flight operation.
// Do not use a workspace URL, endpoint supplied by source material, or cookies.
function consent(cues, video) {
  return new Promise(resolve => {
    const box = document.createElement("dialog");
    box.style.cssText="max-width:min(480px,94vw);padding:22px;border:1px solid #d8e1f0;border-radius:18px;color:#172441;background:white;line-height:1.6";
    const title = document.createElement("h3");
    title.textContent = label("授权语音服务","Approve speech service");
    const detail = document.createElement("p");
    detail.textContent = label("将逐句发送已审核的讲稿，共 ","Send the reviewed script only, ") +
      cues.length + label(" 句。标题、密钥和来源不会存入笔记本。请仅使用可信的兼容服务。"," lines. Settings and key are not saved. Choose a trusted compatible service.");
    const review = document.createElement("details");
    const summary = document.createElement("summary");
    summary.textContent = label("查看将发送的全部文字","Review exact request text");
    const content = document.createElement("p");
    content.style.cssText="white-space:pre-wrap;max-height:160px;overflow:auto;overflow-wrap:anywhere";
    content.textContent=cues.map(cue=>cue.text).join("\n");
    review.append(summary,content);
    box.append(title,detail,review);
    function field(name,value,secret=false) {
      const row = document.createElement("label");
      row.style.cssText="display:block;font-size:13px;margin:9px 0";
      row.textContent = name;
      const input = document.createElement("input");
      input.type = secret ? "password" : "text";
      input.autocomplete = "off";
      input.value = value;
      input.style.cssText="box-sizing:border-box;display:block;width:100%;padding:8px 10px;margin-top:3px;border:1px solid #c4cfe2;border-radius:7px;color:#172441;background:white";
      row.append(input);box.append(row);return input;
    }
    const endpoint = field(label("语音接口（完整 HTTPS 地址）","Speech endpoint (full HTTPS URL)"),"");
    endpoint.placeholder = "https://…/v1/audio/speech";
    const model=field(label("模型","Model"),"tts-1");
    const first=field(label("语音 A","Voice A"),"alloy");
    const second=field(label("语音 B","Voice B"),"echo");
    const key=field(label("本次请求的 API 密钥","API key for this export"),"",true);
    const warning=document.createElement("div");
    warning.setAttribute("role","alert");
    warning.style.cssText="color:#9d3024;font-size:13px";
    const ok=document.createElement("button"),cancel=document.createElement("button");
    ok.textContent=label("确认发送并合成","Send and synthesize");
    cancel.textContent=label("取消","Cancel");
    ok.style.cssText="padding:9px 16px;background:#2156df;color:white;border:0;border-radius:8px;margin:12px 8px 0 0";
    cancel.style.cssText="padding:9px 16px;border-radius:8px";
    box.append(warning,ok,cancel);
    const finish = value => {key.value="";box.close();box.remove();resolve(value);};
    cancel.onclick=()=>finish(null);
    box.oncancel=e=>{e.preventDefault();finish(null);};
    ok.onclick=()=>{
      let url;
      try{url=new URL(endpoint.value.trim());}catch{ /* handled below */ }
      if(!url || url.protocol!=="https:" || url.username || url.password || url.search || url.hash ||
          !url.pathname.endsWith("/audio/speech") || !model.value.trim() || !first.value.trim() || !second.value.trim()){
        warning.textContent=label("请检查接口地址、模型和语音（地址须以 /audio/speech 结尾）","Check model and voices, and use a URL ending in /audio/speech.");
        return;
      }
      const audio = video ? new AudioContext({sampleRate}) : null;
      if(audio)void audio.resume();
      finish({url:url.href,model:model.value.trim(),voices:[first.value.trim(),second.value.trim()],key:key.value.trim(),audio});
    };
    document.body.append(box);
    box.showModal();
    endpoint.focus();
  });
}

async function renderAudio(cues,settings,check) {
  const chunks=[],durations=[];
  let length=0;
  for(const cue of cues) {
    check();
    const response=await fetch(settings.url,{
      method:"POST",credentials:"omit",redirect:"error",cache:"no-store",referrerPolicy:"no-referrer",
      headers:{"Content-Type":"application/json",...(settings.key?{Authorization:"Bearer "+settings.key}:{})},
      body:JSON.stringify({input:cue.text,model:settings.model,voice:settings.voices[cue.voice],response_format:"pcm"}),
      signal:AbortSignal.timeout(45000),
    });
    if(!response.ok||!response.body||!/^(audio\/|application\/octet-stream)/i.test(response.headers.get("Content-Type")||""))
      throw Error(label("需要兼容的 24 kHz 单声道 PCM 语音服务。","Expected 24 kHz mono PCM from the speech provider."));
    const reader=response.body.getReader();
    const start=length;
    for(;;){
      const {done,value}=await reader.read();
      if(done)break;
      if(length+value.length>limit*sampleRate*2||length+value.length-start>120*sampleRate*2){
        await reader.cancel();throw Error(label("讲稿过长，请分批导出","Split this lesson into shorter parts"));
      }
      chunks.push(value);length+=value.length;
    }
    if(length===start||(length-start)%2)throw Error(label("无效的语音数据","Invalid speech response"));
    const silence=new Uint8Array(sampleRate*2/5);
    length+=silence.length;chunks.push(silence);
    cue.startMs=Math.round(start*500/sampleRate);
    cue.endMs=Math.round(length*500/sampleRate);
    durations.push(cue.endMs-cue.startMs);
  }
  const payload=new Uint8Array(length);
  let pos=0;
  for(const chunk of chunks){payload.set(chunk,pos);pos+=chunk.length;}
  return {payload,durations};
}

function makeWav(pcm) {
  const result=new Uint8Array(44+pcm.length);
  const v=new DataView(result.buffer);
  const part=(offset,text)=>result.set(new TextEncoder().encode(text),offset);
  part(0,"RIFF");v.setUint32(4,pcm.length+36,true);part(8,"WAVEfmt ");
  v.setUint32(16,16,true);v.setUint16(20,1,true);v.setUint16(22,1,true);
  v.setUint32(24,sampleRate,true);v.setUint32(28,sampleRate*2,true);
  v.setUint16(32,2,true);v.setUint16(34,16,true);part(36,"data");v.setUint32(40,pcm.length,true);result.set(pcm,44);
  return result;
}

function frame(ctx, cue, now, total, zh) {
  const w=1280,h=720;
  const g=ctx.createLinearGradient(0,0,w,h);
  g.addColorStop(0,"#112040");g.addColorStop(1,"#193462");
  ctx.fillStyle=g;ctx.fillRect(0,0,w,h);
  const wrap=(s,size,y,maxLines,color,bold=550)=>{
    ctx.font=bold+" "+size+"px system-ui, sans-serif";
    ctx.fillStyle=color;
    let line="",n=1;
    for (const char of s) {
      if(ctx.measureText(line+char).width>1095){
        ctx.fillText(line+(n===maxLines?"…":""),80,y);
        if(n===maxLines)return;
        n++;y+=size*1.4;line="";
      }
      line+=char;
    }
    ctx.fillText(line,80,y);
  };
  const blue=cue.voice?"#c3adff":"#96ceff";
  wrap("OpenLark    /    "+(zh?"章节 ":"CHAPTER ")+String(cue.chapter+1).padStart(2,"0")+"    ·    "+(cue.voice?"B":"A"),24,76,1,blue,650);
  wrap(cue.title,45,173,2,"white",720);
  ctx.fillStyle=blue;ctx.fillRect(80,273,62,5);
  wrap(cue.text,37,346,4,"#f1f5ff");
  wrap((zh?"来源  ":"SOURCE  ")+cue.citation,22,583,2,"#bfcde4",450);
  ctx.fillStyle="#294974";ctx.fillRect(80,662,1120,6);
  ctx.fillStyle=blue;ctx.fillRect(80,662,1120*now/total,6);
}

async function record(cues, pcm, audio, zh, check) {
  const canvas=document.createElement("canvas");
  canvas.width=1280;canvas.height=720;
  const ctx=canvas.getContext("2d");
  const stream=canvas.captureStream(15);
  const total=cues.at(-1).endMs;
  let source;
  try {
    if(total>limit*1000)throw Error(label("请缩短到十分钟内","Limit playback to ten minutes"));
    if(audio && pcm) {
      const output=audio.createMediaStreamDestination();
      stream.addTrack(output.stream.getAudioTracks()[0]);
      const samples=new Int16Array(pcm.buffer);
      const buffer=audio.createBuffer(1,samples.length,sampleRate);
      const data=buffer.getChannelData(0);
      for(let i=0;i<samples.length;i++)data[i]=samples[i]/32768;
      source=audio.createBufferSource();
      source.buffer=buffer;source.connect(output);
    }
    const chunks=[];
    const recorder=new MediaRecorder(stream,{mimeType:"video/webm",videoBitsPerSecond:1800000});
    const video=new Promise((resolve,reject)=>{
      recorder.onerror=()=>reject(Error(label("录制失败","Recording failed")));
      recorder.ondataavailable=e=>{if(e.data.size)chunks.push(e.data);};
      recorder.onstop=()=>resolve(new Blob(chunks,{type:"video/webm"}));
    });
    let i=0;
    frame(ctx,cues[0],0,total,zh);
    recorder.start(1000);
    const begin=performance.now();
    source?.start();
    const progress=document.createElement("button");
    progress.style.cssText="position:fixed;bottom:22px;right:24px;z-index:2147483647;padding:10px 16px;color:#fff;background:#164ddd;border:none;border-radius:10px";
    document.body.append(progress);
    let aborted=false;
    progress.onclick=()=>{aborted=true;};
    try {
      while(true){
        const elapsed=performance.now()-begin;
        if(elapsed>=total||aborted||document.hidden)break;
        if(recorder.state!=="recording")throw Error(label("录制已中断","Recorder interrupted"));
        while(i<cues.length-1&&elapsed>=cues[i].endMs){i++;check();}
        frame(ctx,cues[i],elapsed,total,zh);
        progress.textContent=label("录制中 ","Recording ")+Math.floor(100*elapsed/total)+"%  ·  "+label("取消","Cancel");
        await new Promise(resolve=>setTimeout(resolve,65));
      }
    } finally {
      if(recorder.state!=="inactive")recorder.stop();
      progress.remove();
    }
    const blob=await video;
    if(aborted||document.hidden)return false;
    if(!blob.size)throw Error(label("录制未产生视频","No video recorded"));
    check();
    download(blob,blob.type,"webm");
    return true;
  }finally{
    for(const track of stream.getTracks())track.stop();
  }
}

export async function handle(op,data,_cloud,snapshot) {
  if(op==="speak")return speak(data);
  if(Object.hasOwn(encoders,op)){
    const [ext,type]=encoders[op];
    download(Uint8Array.from(atob(data.data),s=>s.charCodeAt(0)),type,ext);
    return {saved:true};
  }
  if(!["wav","video","silent"].includes(op))throw Error("Unsupported media action");
  if(op!=="wav"&&(!globalThis.MediaRecorder?.isTypeSupported("video/webm")||!HTMLCanvasElement.prototype.captureStream))
    throw Error(label("此浏览器不支持录制 WebM，请使用桌面版。","WebM recording is unavailable. Use the desktop app."));
  const cues=data.cues;
  if(!cues?.length||cues.length>256)throw Error(label("请缩短讲稿","Select a shorter script"));
  const initial=JSON.stringify(snapshot());
  const check=()=>{
    if(JSON.stringify(snapshot())!==initial)throw Error(label("工作区已改变，请重新复核","Workspace changed. Review again."));
  };
  let settings;
  try {
    if(op==="silent")return {saved:await record(cues,null,null,data.zh,check)};
    if(!data.canSend)throw Error(label("此来源不可外发","This source must stay local"));
    settings=await consent(cues,op==="video");
    if(!settings)return {saved:false};
    const {payload,durations}=await renderAudio(cues,settings,check);
    check();
    if(op==="wav"){
      download(makeWav(payload),"audio/wav","wav");
      return {saved:true,durations};
    }
    return {saved:await record(cues,payload,settings.audio,data.zh,check),durations};
  }finally{
    if(settings){settings.key="";if(settings.audio)await settings.audio.close();}
  }
}
