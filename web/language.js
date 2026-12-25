import { icon } from "./icons.js";

export const languages = {
  "zh-CN": "简体中文", "zh-TW": "繁體中文", "en-US": "English",
  ja: "日本語", ko: "한국어", fr: "Français", es: "Español", de: "Deutsch",
  pt: "Português", it: "Italiano", nl: "Nederlands", pl: "Polski",
  ru: "Русский", hi: "हिन्दी", tr: "Türkçe", th: "ไทย", vi: "Tiếng Việt", id: "Bahasa Indonesia",
};
let strings = {};
let changeId = 0;
export const t = (label) => Object.hasOwn(strings, label) ? strings[label] : label;
export const currentLanguage = () => document.documentElement.lang;
const valid = (code) => Object.hasOwn(languages, code);

function preferred() {
  try {
    const saved = localStorage.getItem("openlark.language");
    if (valid(saved)) return saved;
  } catch {}
  if (location.hostname !== "ol.zseven.tech") return "zh-CN";
  const detected = navigator.language || "en-US";
  if (/^zh-(TW|HK|MO|Hant)/i.test(detected)) return "zh-TW";
  if (detected.startsWith("zh")) return "zh-CN";
  const base = detected.split("-")[0];
  return valid(base) ? base : "en-US";
}

export async function changeLanguage(code, persist = true) {
  if (!valid(code)) return false;
  const id = ++changeId;
  let next = {};
  if (code !== "zh-CN") {
    const res = await fetch(new URL("./ui-" + code + ".json", import.meta.url), {
      credentials: "omit", redirect: "error", signal: AbortSignal.timeout(10000),
    });
    if (!res.ok) throw new Error("Language pack unavailable");
    next = await res.json();
  }
  if (id !== changeId) return false;
  strings = next;
  document.documentElement.lang = code;
  if (persist) {
    try { localStorage.setItem("openlark.language", code); } catch {}
  }
  window.dispatchEvent(new Event("openlark-language"));
  return true;
}

// Capture only the static template, before the caller inserts user data.
export function localize(root, watch = false) {
  const set = [];
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  while (walker.nextNode()) {
    const node = walker.currentNode;
    const original = node.data;
    const key = original.trim();
    if (/[\u3400-\u9fff]/.test(key))
      set.push(() => { node.data = original.replace(key, () => t(key)); });
  }
  for (const node of root.querySelectorAll("[title],[aria-label],[placeholder]")) {
    for (const attr of ["title", "aria-label", "placeholder"]) {
      const key = node.getAttribute(attr);
      if (key && /[\u3400-\u9fff]/.test(key)) set.push(() => node.setAttribute(attr, t(key)));
    }
  }
  const render = () => set.forEach((update) => update());
  render();
  if (watch) window.addEventListener("openlark-language", render);
}

export async function initLanguage() {
  try { await changeLanguage(preferred(), false); } catch { await changeLanguage("zh-CN", false); }
  localize(document.getElementById("openlark-stage"), true);
  localize(document.getElementById("profile-dialog"), true);
}

export function languagePicker(host, waitForChanges) {
  const dlg = document.getElementById("language-dialog");
  if (dlg.open) return;
  dlg.classList.toggle("dark-profile", Boolean(host?.dark_mode()));
  dlg.querySelector("h2").textContent = t("界面语言");
  const close = dlg.querySelector(".dismiss");
  close.innerHTML = icon("close", 18);
  close.setAttribute("aria-label", t("关闭"));
  const choices = dlg.querySelector(".language-grid");
  choices.replaceChildren();
  const status = dlg.querySelector('[role="status"]');
  status.textContent = "";
  const initial = currentLanguage();
  for (const [code, name] of Object.entries(languages)) {
    const option = document.createElement("button");
    option.type = "button";
    option.lang = code;
    option.textContent = name;
    option.dataset.language = code;
    option.setAttribute("aria-pressed", String(initial === code));
    if (initial === code) option.insertAdjacentHTML("beforeend", icon("check", 16));
    option.onclick = async () => {
      if (initial === code) return dlg.close();
      if (choices.inert) return;
      choices.inert = true;
      try {
        if (!host) await waitForChanges();
        if (!dlg.open || !await changeLanguage(code)) return;
        if (host) {
          host.set_language(code);
          window.dispatchEvent(new Event("openlark-redraw"));
        } else {
          window.dispatchEvent(new Event("openlark-home-language"));
        }
        dlg.close();
      } catch {
        status.textContent = t("无法切换语言，请稍后重试");
      } finally {
        choices.inert = false;
      }
    };
    choices.append(option);
  }
  dlg.onclick = (e) => { if (e.target === dlg && !choices.inert) dlg.close(); };
  dlg.showModal();
  choices.querySelector('[aria-pressed="true"]')?.focus({ preventScroll: true });
}
