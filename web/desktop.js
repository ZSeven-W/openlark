import { t } from "./language.js";
import { icon } from "./icons.js";

// Browsers don't expose an application inventory. Only suggest the installer
// after a deliberate launch attempt, and never navigate away automatically.
export function desktopLink(link, prompt) {
  const global = location.hostname === "ol.zseven.tech";
  link.href = `openlark://open/${global ? "global" : "cn"}`;
  const label = () => {
    link.innerHTML = icon("desktop", 15);
    link.append(document.createTextNode(t("打开桌面版")));
  };
  label();
  window.addEventListener("openlark-language", label);
  prompt.querySelector("a").href =
    `https://www.zseven.${global ? "tech" : "cn"}/openlark#download`;
  let timer;
  let pending = false;
  function reset() {
    clearTimeout(timer);
    pending = false;
    prompt.hidden = true;
  }
  function schedule() {
    clearTimeout(timer);
    if (!pending || document.hidden) return;
    timer = setTimeout(() => {
      if (!pending || document.hidden || !document.hasFocus() || !link.getClientRects().length) return;
      prompt.hidden = false;
      pending = false;
    }, 2400);
  }
  link.addEventListener("click", () => {
    reset();
    pending = true;
    schedule();
  });
  window.addEventListener("blur", () => clearTimeout(timer));
  window.addEventListener("focus", schedule);
  document.addEventListener("visibilitychange", () => { if (document.hidden) reset(); });
  prompt.querySelector("button").onclick = reset;
  return reset;
}
