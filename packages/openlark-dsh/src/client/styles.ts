// Scope styles to this plugin, including when mounted in multiple resource tabs.
export const styles = `
.ol-office {
  --text:var(--dsw-alias-label-primary, inherit);
  --mute:var(--dsw-alias-label-secondary,#76818c);
  --line:var(--dsw-alias-border-l2,rgba(120,132,147,.27));
  --wash:var(--dsw-alias-bg-layer-1,rgba(128,137,151,.06));
  --accent:var(--dsw-alias-interactive-primary,#147161);
  --tint:color-mix(in srgb,var(--accent) 10%,transparent);
  box-sizing:border-box; min-width:0; color:var(--text);
  font:13px/1.55 system-ui,"PingFang SC",sans-serif; overflow-wrap:anywhere;
}
.ol-office *, .ol-office *:before,.ol-office *:after {box-sizing:border-box}
.ol-office.ol-panel {height:100%;overflow:auto;padding:14px;display:flex;flex-direction:column;gap:12px}
.ol-office.ol-panel>* {flex-shrink:0}
.ol-office .ol-bar {display:flex;flex-wrap:wrap;align-items:center;gap:7px}
.ol-office .ol-name {flex:1;min-width:65px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;font-weight:650;font-size:14px}
.ol-office .ol-grow {flex:1;min-width:0}
.ol-office .ol-muted {font-size:12px;color:var(--mute)}
.ol-office :is(button,input,textarea) {font:inherit;color:inherit;background:transparent;border:1px solid var(--line);border-radius:7px;padding:6px 9px}
.ol-office button {cursor:pointer;white-space:nowrap;font-size:12px;font-weight:550}
.ol-office button:hover:enabled {background:var(--wash);border-color:var(--accent)}
.ol-office .ol-primary, .ol-office button.ol-primary:hover:enabled {background:#116b5d;color:white;border-color:#116b5d}
.ol-office button.ol-primary:hover:enabled {filter:brightness(1.15)}
.ol-office :disabled {cursor:default;opacity:.48}
.ol-office :focus-visible {outline:2px solid var(--accent);outline-offset:1px}
.ol-office .ol-chip {display:inline-flex;align-items:center;justify-content:center;padding:5px;color:var(--accent);background:var(--tint);border-radius:7px}
.ol-office .ol-doc {color:var(--dsw-alias-label-link,#3974bb);background:color-mix(in srgb,currentColor 10%,transparent)}
.ol-office .ol-import {display:flex;align-items:center;flex-direction:column;gap:5px;text-align:center;padding:16px 8px 12px;border:1px dashed color-mix(in srgb,var(--accent) 55%,transparent);border-radius:12px;background:color-mix(in srgb,var(--accent) 4%,transparent);font-size:12px}
.ol-office .ol-import>b {font-size:15px;margin-top:3px}
.ol-office .ol-import .ol-primary {padding:7px 23px;margin:5px 0;font-size:13px}
.ol-office .ol-drop-hint {position:sticky;top:0;z-index:3;pointer-events:none;background:#116b5d;color:white;padding:9px 12px;text-align:center;border-radius:8px;box-shadow:0 3px 12px #0002}
.ol-office .ol-create {display:flex;flex-direction:column;gap:8px;margin:3px 0}
.ol-office .ol-create .ol-row {justify-content:space-between;flex-wrap:wrap}
.ol-office .ol-create input {min-width:0;width:100%}
.ol-office button.ol-refresh {border-color:transparent;color:var(--accent);padding:3px 6px}
.ol-office .ol-group {margin-top:8px}
.ol-office button.ol-file {border-color:transparent;width:100%;padding:5px 3px;text-align:left;font-size:13px}
.ol-office .ol-file .ol-muted {font-weight:400;font-variant-numeric:tabular-nums}
.ol-office .ol-truncate {display:block;white-space:nowrap;text-overflow:ellipsis;overflow:hidden}
.ol-office .ol-source {background:var(--wash);border-radius:8px;padding:6px 9px;font-size:12px}
.ol-office .ol-source button {padding:3px 7px}
.ol-office .ol-source.ol-stale {background:color-mix(in srgb,#e7a43a 12%,transparent);border-inline-start:3px solid #d98b17}
.ol-office .ol-stale b {display:block;margin-top:4px}
.ol-office .ol-path {font-size:12px;color:var(--mute);user-select:text}
.ol-office .ol-section {border-top:1px solid var(--line);padding-top:10px}
.ol-office .ol-card {border:1px solid var(--line);border-radius:10px;padding:11px;display:flex;flex-direction:column;gap:8px}
.ol-office .ol-error {color:var(--dsw-alias-label-danger,#c44534);white-space:pre-wrap}
.ol-office .ol-note {background:var(--tint);border-radius:7px;padding:8px 10px}
.ol-office .ol-scroll {overflow:auto;max-height:45vh;border-radius:8px;border:1px solid var(--line)}
.ol-office table {border-spacing:0;text-align:left;width:100%;table-layout:fixed;font-variant-numeric:tabular-nums}
.ol-office :is(td,th) {border-right:1px solid var(--line);border-bottom:1px solid var(--line);padding:0}
.ol-office th {padding:4px 0;background:var(--wash);color:var(--mute);font-weight:500;font-size:11px;text-align:center}
.ol-office td button {width:100%;display:block;border:0;border-radius:0;overflow:hidden;text-overflow:ellipsis;height:32px;text-align:inherit;font-weight:400;padding:5px 7px}
.ol-office td button[aria-pressed=true] {background:var(--tint);box-shadow:inset 0 0 0 1.5px var(--accent)}
.ol-office td button:focus-visible {outline-offset:-2px}
.ol-office td.ol-dirty {background:var(--tint)}
.ol-office .ol-edit {min-height:180px;resize:vertical;line-height:1.8;width:100%;tab-size:2;padding:12px;flex:1 0 230px}
.ol-office .ol-changes {overflow:auto;max-height:32vh;white-space:pre-wrap}
.ol-office .ol-changes>div {padding:6px 0;border-bottom:1px solid var(--line)}
.ol-office .ol-changes del {color:var(--mute)}
.ol-office .ol-changes ins {font-weight:600;text-decoration:none}
.ol-office .ol-checks {overflow:auto;max-height:24vh;font-variant-numeric:tabular-nums}
.ol-office .ol-check {padding:7px 10px;background:var(--tint);border-radius:7px}
.ol-office .ol-check+.ol-check {margin-top:5px}
.ol-office .ol-check.ol-failed {background:color-mix(in srgb,var(--dsw-alias-label-danger,#c44534) 9%,transparent)}
.ol-office .ol-check .ol-bar {column-gap:16px;row-gap:0;margin-top:2px}
.ol-office .ol-pass {color:var(--accent)}
.ol-office .ol-changes.ol-doc-changes {max-height:46vh;tab-size:2}
.ol-office .ol-doc-changes>.ol-diff {padding:0;border:0}
.ol-office .ol-diff+.ol-diff {margin-top:10px}
.ol-office .ol-diff>div {border-radius:6px;padding:6px 9px;background:var(--wash)}
.ol-office .ol-diff>.ol-new {background:var(--tint)}
.ol-office .ol-diff>div+div {margin-top:4px}
.ol-office .ol-row {display:flex;align-items:center;gap:8px;min-width:0}
.ol-office .ol-mono {font:12px/1.6 ui-monospace,monospace}
.ol-office label {display:flex;align-items:center;gap:7px}
.ol-office input[type=checkbox] {margin:0;accent-color:var(--accent)}
`
