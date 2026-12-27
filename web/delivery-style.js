// Scope visitor styles to the delivery page; the editor shell is shared.
export const deliveryStyle = `
.deliver-view{--blue:#2458dc;--text:#182139;--muted:#64738d;--hair:#dde5f2;--card:#fff;--bg:#f5f7fc;--soft:#edf3ff;--positive:#117e60;--negative:#ae3e44;display:block;color:var(--text);height:100dvh;overflow:auto;background:var(--bg);font:15px/1.65 system-ui,sans-serif;overflow-wrap:anywhere}
.deliver-view *{box-sizing:border-box}
.deliver-view [hidden],.deliver-status:empty{display:none}
.deliver-view>header{background:var(--card);border-bottom:1px solid var(--hair);height:64px;display:flex;align-items:center;justify-content:space-between;padding:0 max(5vw,calc((100vw - 1080px)/2))}
.deliver-view>header a{display:flex;align-items:center;gap:9px;font-size:21px;letter-spacing:-.6px;color:var(--text);font-weight:720;text-decoration:none}
.deliver-view>header img{width:31px;height:31px}
.deliver-view>header span,.deliver-view small,.deliver-hint{color:var(--muted);font-size:13px}
.deliver-view small{display:block;letter-spacing:.02em}
.deliver-view h1,.deliver-view h2,.deliver-view p{margin:0}
.deliver-view h1{font-size:clamp(25px,3.4vw,37px);font-weight:695;line-height:1.3;letter-spacing:-.55px}
.deliver-view h2{font-size:20px;font-weight:640;line-height:1.45}
.deliver-status,.deliver-root{width:min(90vw,1080px);margin:0 auto}
.deliver-view .deliver-status{position:sticky;top:0;z-index:2;padding:14px;margin:24px auto;background:var(--soft);border-radius:9px;text-align:center;color:var(--blue)}
.deliver-view .deliver-cover{padding:clamp(22px,4vw,42px) 0 26px}
.deliver-cover p{max-width:750px;margin-top:10px;color:var(--muted)}
.deliver-controls{display:flex;align-items:center;gap:8px;flex-wrap:wrap;margin-bottom:14px}
.deliver-view button,.deliver-view select,.deliver-view input{font:inherit;font-size:14px;color:var(--text);border-radius:9px;min-height:36px;padding:6px 12px;background:var(--card);border:1px solid var(--hair)}
.deliver-view button,.deliver-view select{cursor:pointer}
.deliver-view button.primary{background:var(--blue);border-color:transparent;color:#fff}
.deliver-view button:hover:not(.primary),.deliver-view button.is-current{border-color:var(--blue);color:var(--blue);background:var(--soft)}
.deliver-view :focus-visible{outline:2px solid var(--blue);outline-offset:3px}
.deliver-view button:disabled{opacity:.6;cursor:wait}
.deliver-contents{display:grid;gap:20px;grid-template-columns:minmax(180px,25%) minmax(0,1fr);padding-bottom:60px;align-items:start}
.deliver-contents nav{position:sticky;top:20px;max-height:76vh;overflow:auto}
.deliver-contents nav h2{font-size:13px;color:var(--muted);padding:0 0 10px 10px}
.deliver-contents nav button{width:100%;text-align:left;background:none;border-color:transparent;white-space:normal}
.deliver-doc,.deliver-diff{background:var(--card);border:1px solid var(--hair);border-radius:16px;padding:clamp(16px,3vw,30px);margin:0 0 16px;scroll-margin-top:16px}
.deliver-doc>small{color:var(--blue);font-weight:570}
.deliver-doc>h2{margin:5px 0}
.deliver-doc>p{margin-bottom:15px}
.deliver-view button.deliver-field{width:100%;display:grid;grid-template-columns:minmax(80px,20%) minmax(0,1fr);gap:4px 10px;text-align:start;align-items:baseline;border-color:transparent;padding:10px 9px;font-size:15px;margin:4px 0}
.deliver-field span{white-space:pre-wrap}
.deliver-bar{display:block;background:var(--hair);height:7px;border-radius:4px;overflow:hidden;grid-column:2}
.deliver-bar i{height:100%;display:block;background:var(--blue);border-radius:inherit}
.deliver-download{display:block;width:100%;text-align:left;margin-top:10px}
.deliver-review{margin:8px 0 16px;padding:16px;border-radius:12px;background:var(--soft)}
.deliver-review>h2{font-size:16px}
.deliver-review p{font-size:12px;color:var(--muted);margin:4px 0 9px}
.deliver-review input{width:100%;margin-bottom:12px}
.deliver-review .deliver-controls{margin:0}
.deliver-review .deliver-hint:not(:empty){margin-top:8px;color:var(--blue)}
.deliver-pair{border-top:1px solid var(--hair);margin-top:12px;padding-top:12px}
.deliver-pair del,.deliver-pair ins{display:block;white-space:pre-wrap}
.deliver-pair del{color:var(--negative)}.deliver-pair ins{color:var(--positive);text-decoration:none}
.deliver-layout{margin:10px 0;padding:8px;border:1px solid var(--hair);border-radius:9px}
.deliver-layout summary{cursor:pointer;color:var(--blue);font-size:13px}
.deliver-paper{position:relative;overflow:hidden;margin-top:10px;border-radius:6px;background:var(--bg)}
.deliver-view button.deliver-region{position:absolute;overflow:hidden;border-radius:5px;white-space:pre-line;color:var(--text);background:var(--soft);font-size:12px;min-height:0;padding:0 3px}
.deliver-view button.deliver-region:hover{outline:2px solid var(--blue);outline-offset:-2px}
@media(max-width:680px){
.deliver-contents{grid-template-columns:minmax(0,1fr);gap:12px}
.deliver-contents nav{position:static;display:flex;overflow:auto;max-height:none}
.deliver-contents nav h2{display:none}
.deliver-contents nav button{flex:none;width:auto;max-width:82vw;background:var(--card);border-color:var(--hair);white-space:nowrap;overflow:hidden;text-overflow:ellipsis;margin-right:5px}
.deliver-view button.deliver-field{grid-template-columns:minmax(0,1fr);padding:9px}
.deliver-bar{grid-column:1}
.deliver-review input{font-size:16px}
}
@media(prefers-color-scheme:dark){
.deliver-view{--blue:#83a8ff;--text:#ecf2fc;--muted:#a4b1c7;--hair:#2a3954;--card:#172238;--bg:#101827;--soft:#202f4b;--positive:#74dbbf;--negative:#ff9b95;color-scheme:dark}
.deliver-view button.primary{color:#102048}
}
`;
