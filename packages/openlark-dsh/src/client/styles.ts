// Scope styles to this plugin, including when mounted in multiple resource tabs.
export const styles = `
.ol-office {
  --text:var(--dsw-alias-label-primary,light-dark(#17181a,#f1f1f2));
  --mute:var(--dsw-alias-label-secondary,light-dark(#606267,#c9cace));
  --line:var(--dsw-alias-border-l2,color-mix(in srgb,var(--text) 13%,transparent));
  --wash:var(--dsw-alias-border-l1,color-mix(in srgb,var(--text) 4%,transparent));
  --hover:var(--dsw-alias-interactive-bg-hover,var(--wash));
  --selected:var(--dsw-alias-interactive-bg-active,var(--hover));
  --primary:var(--dsw-alias-button-primary-fill,var(--text));
  --on-primary:var(--dsw-alias-label-primary-foreground,light-dark(white,#17181a));
  --accent:var(--dsw-alias-link,var(--text));
  --danger:var(--dsw-alias-state-error-primary,light-dark(#c33131,#ff8787));
  --success:color-mix(in srgb,var(--dsw-alias-state-success-primary,var(--text)) 64%,var(--text));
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
.ol-office button:hover:enabled {background:var(--hover)}
.ol-office button.ol-primary {background:var(--primary);color:var(--on-primary);border-color:transparent}
.ol-office button.ol-primary:hover:enabled {background:var(--dsw-alias-button-primary-hover,var(--primary))}
.ol-office :disabled {cursor:default;opacity:.48}
.ol-office :focus-visible {outline:2px solid var(--accent);outline-offset:1px}
.ol-office .ol-chip {display:inline-flex;align-items:center;justify-content:center;padding:5px;color:var(--accent);background:var(--wash);border-radius:7px}
.ol-office .ol-chip .ol-sheet-icon {color:var(--success)}
.ol-office .ol-import {display:flex;align-items:center;flex-direction:column;gap:5px;text-align:center;padding:16px 8px 12px;border:1px dashed var(--dsw-alias-border-l4,var(--line));border-radius:12px;background:var(--wash);font-size:12px}
.ol-office .ol-import>b {font-size:15px;margin-top:3px}
.ol-office .ol-import .ol-primary {padding:7px 23px;margin:5px 0;font-size:13px}
.ol-office .ol-drop-hint {position:sticky;top:0;z-index:3;pointer-events:none;background:var(--primary);color:var(--on-primary);padding:9px 12px;text-align:center;border-radius:8px;box-shadow:0 3px 12px #0002}
.ol-office .ol-create {display:flex;flex-direction:column;gap:8px;margin:3px 0}
.ol-office .ol-create .ol-row {justify-content:space-between;flex-wrap:wrap}
.ol-office .ol-create input {min-width:0;width:100%}
.ol-office button.ol-refresh {border-color:transparent;color:var(--text);padding:3px 6px}
.ol-office .ol-group {margin-top:8px}
.ol-office button.ol-file {border-color:transparent;width:100%;padding:5px 3px;text-align:left;font-size:13px}
.ol-office .ol-file .ol-muted {font-weight:400;font-variant-numeric:tabular-nums}
.ol-office .ol-truncate {display:block;white-space:nowrap;text-overflow:ellipsis;overflow:hidden}
.ol-office .ol-source {background:var(--wash);border-radius:8px;padding:6px 9px;font-size:12px}
.ol-office .ol-source button {padding:3px 7px}
.ol-office .ol-source.ol-stale {background:none;border-block-start:1px solid var(--line);border-radius:0;padding:10px 0 0;color:var(--text);font-size:13px}
.ol-office .ol-stale>b {display:block;margin-top:4px;font-weight:500}
.ol-office .ol-path {font-size:12px;color:var(--mute);user-select:text}
.ol-office .ol-section {border-top:1px solid var(--line);padding-top:10px}
.ol-office .ol-card {border:1px solid var(--line);border-radius:10px;padding:11px;display:flex;flex-direction:column;gap:8px}
.ol-office .ol-error {color:var(--danger);white-space:pre-wrap}
.ol-office .ol-note {background:var(--wash);border-radius:7px;padding:8px 10px}
.ol-office .ol-scroll {overflow:auto;max-height:45vh;border-radius:8px;border:1px solid var(--line)}
.ol-office table {border-spacing:0;text-align:left;width:100%;table-layout:fixed;font-variant-numeric:tabular-nums}
.ol-office :is(td,th) {border-right:1px solid var(--line);border-bottom:1px solid var(--line);padding:0}
.ol-office th {padding:4px 0;background:var(--wash);color:var(--mute);font-weight:500;font-size:11px;text-align:center}
.ol-office td button {width:100%;display:block;border:0;border-radius:0;overflow:hidden;text-overflow:ellipsis;height:32px;text-align:inherit;font-weight:400;padding:5px 7px}
.ol-office td button[aria-pressed=true] {background:var(--selected);box-shadow:inset 0 0 0 1.5px var(--accent)}
.ol-office td button:focus-visible {outline-offset:-2px}
.ol-office td.ol-dirty {background:var(--selected);font-weight:600}
.ol-office .ol-edit {min-height:180px;resize:vertical;line-height:1.8;width:100%;tab-size:2;padding:12px;flex:1 0 230px}
.ol-office .ol-changes {overflow:auto;max-height:32vh;white-space:pre-wrap}
.ol-office .ol-changes>div {padding:6px 0;border-bottom:1px solid var(--line)}
.ol-office .ol-changes del {color:var(--mute)}
.ol-office .ol-changes ins {font-weight:600;text-decoration:none}
.ol-office .ol-checks {overflow:auto;max-height:24vh;font-variant-numeric:tabular-nums}
.ol-office .ol-check {padding:7px 10px;background:var(--wash);border-radius:7px}
.ol-office .ol-check+.ol-check {margin-top:5px}
.ol-office .ol-check.ol-failed {background:color-mix(in srgb,var(--danger) 9%,transparent)}
.ol-office .ol-check .ol-bar {column-gap:16px;row-gap:0;margin-top:2px}
.ol-office .ol-pass {color:var(--mute)}
.ol-office .ol-changes.ol-doc-changes {max-height:46vh;tab-size:2}
.ol-office .ol-doc-changes>.ol-diff {padding:0;border:0}
.ol-office .ol-diff+.ol-diff {margin-top:10px}
.ol-office .ol-diff>div {border-radius:6px;padding:6px 9px;background:var(--wash)}
.ol-office .ol-diff>.ol-new {background:var(--selected)}
.ol-office .ol-diff>div+div {margin-top:4px}
.ol-office .ol-cloud {margin:4px 0;min-width:0}
.ol-office .ol-cloud select {font:inherit;color:inherit;padding:6px 7px;background:var(--wash);border:1px solid var(--line);border-radius:7px}
.ol-office .ol-cloud-list {display:flex;flex-direction:column;gap:5px;overflow:auto;max-height:240px}
.ol-office .ol-cloud-file {gap:4px;border:1px solid var(--line);padding-inline-start:9px;border-radius:8px}
.ol-office .ol-cloud-file[data-checked=true] {background:var(--selected);border-color:var(--dsw-alias-border-l4,var(--line))}
.ol-office .ol-cloud-file input[type=checkbox] {width:15px;height:15px;cursor:pointer;flex-shrink:0;padding:0}
.ol-office .ol-cloud-file button {text-align:left;min-height:36px;border:0}
.ol-office .ol-auth-link {font-weight:600;color:var(--accent);text-decoration:underline}
.ol-office .ol-row {display:flex;align-items:center;gap:8px;min-width:0}
.ol-office .ol-mono {font:12px/1.6 ui-monospace,monospace}
.ol-office label {display:flex;align-items:center;gap:7px}
.ol-office input[type=checkbox] {margin:0;accent-color:var(--accent)}

.ol-office.ol-results {margin:12px 0 4px;border:1px solid var(--line);border-radius:15px;box-shadow:0 2px 7px #12223408;font-size:14px;font-variant-numeric:tabular-nums}
.ol-results .ol-result {container-type:inline-size;display:flex;flex-direction:column;gap:11px;min-width:0;padding:14px 16px}
.ol-results .ol-result+.ol-result,.ol-results .ol-batch+.ol-result,.ol-results .ol-foot {border-top:1px solid var(--line)}
.ol-results .ol-batch {padding:11px 16px}
.ol-results .ol-foot {padding-top:10px;gap:8px}
.ol-results .ol-chip {padding:8px;border-radius:10px}
.ol-results .ol-badge {flex:none;padding:3px 9px;color:var(--mute);background:var(--hover);border-radius:18px;font-size:12px;font-weight:550}
.ol-results .ol-warn {background:color-mix(in srgb,#da961d 14%,transparent);color:light-dark(#91600c,#ffd887)}
.ol-results .ol-end {margin-inline-start:auto}
.ol-results .ol-glance,.ol-results .ol-highlights {border:1px solid var(--line);border-radius:10px;overflow:hidden}
.ol-results .ol-glance {display:grid;gap:4px;padding:10px 12px;background:var(--wash)}
.ol-results .ol-highlight {display:flex;align-items:baseline;justify-content:space-between;gap:4px 12px;flex-wrap:wrap;padding:8px 12px}
.ol-results .ol-highlight+.ol-highlight {border-top:1px solid var(--line)}
.ol-results .ol-highlight>div>span {color:var(--mute)}
.ol-results .ol-derived {background:var(--wash)}
.ol-results .ol-derived b {font-size:16px}
.ol-results .ol-foot .ol-cloud {margin-inline-start:auto;min-width:0}
.ol-results .ol-foot .ol-cloud:has(section) {flex-basis:100%}
.ol-results button {font-size:13px}
.ol-results .ol-highlights,.ol-results .ol-glance {user-select:text}
.ol-results .ol-card .ol-row {flex-wrap:wrap}
.ol-results .ol-link-section {border-top:1px solid var(--line);padding-block:12px 1px}
.ol-results .ol-linked {display:flex;gap:10px;align-items:center;min-width:0}
.ol-results button.ol-linked-file {display:flex;flex:1;min-width:0;align-items:flex-start;gap:9px;text-align:left;font-weight:500;font-size:14px;border:0;padding:0;white-space:normal}
.ol-results .ol-linked-file>svg {color:var(--mute);margin-top:2px;flex:none}
.ol-results .ol-linked-label {display:grid;gap:3px;min-width:0}
.ol-results .ol-linked-name {display:flex;align-items:center;gap:4px;min-width:0}
.ol-results .ol-linked-name svg {flex:none;color:var(--mute)}
.ol-results .ol-link-reason,.ol-results .ol-done {display:flex;gap:7px;align-items:center;font-size:13px;font-weight:400}
.ol-results .ol-link-reason {color:color-mix(in srgb,var(--mute) 75%,currentColor)}
.ol-results .ol-link-reason:before {content:'';width:6px;height:6px;border-radius:50%;background:light-dark(#b98126,#c2a16e);flex:none}
.ol-results .ol-done:before {content:'✓';color:var(--success)}
.ol-results button.ol-preview-action {color:var(--text);background:none;border:0;padding:6px 8px;margin-right:-4px;font-weight:600}
.ol-results button.ol-linked-file:hover:enabled {background:none;text-decoration:underline}
.ol-results .ol-local-receipt {margin-top:-6px}
.ol-results .ol-sync {margin-top:10px;scroll-margin-block:12px 150px}
.ol-results .ol-sync .ol-card {padding:12px;border:none;background:var(--wash)}
.ol-results .ol-sync .ol-diff>.ol-new {padding:0;background:none}
.ol-results .ol-sync .ol-card>.ol-bar {justify-content:flex-end}
.ol-results .ol-sync .ol-card button.ol-primary {flex:none}
.ol-results .ol-sync .ol-card .ol-changes>div {border:0}
@container (max-width: 440px) {
  .ol-results .ol-linked {align-items:stretch;flex-direction:column;gap:1px}
  .ol-results .ol-linked>button:not(.ol-linked-file) {align-self:flex-end}
  .ol-results .ol-foot .ol-cloud {flex-basis:100%;margin:0}
  .ol-results .ol-foot .ol-cloud>.ol-bar {justify-content:flex-end}
}
.ol-results .ol-sync .ol-card {font-size:14px}
.ol-results .ol-sync .ol-new .ol-row>.ol-values {width:auto;flex:none;max-width:100%;overflow-wrap:anywhere;white-space:normal}
.ol-results .ol-sync .ol-new .ol-row {justify-content:space-between}
.ol-results .ol-highlight>div {min-width:0;overflow-wrap:anywhere}
`
