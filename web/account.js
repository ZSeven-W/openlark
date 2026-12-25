import { localize } from "./language.js";
import { desktopLink } from "./desktop.js";
import { avatarURL, issuer } from "./session.js";
import { icon } from "./icons.js";

const $ = (id) => document.getElementById(id);
const place = (element, rect) => {
  element.hidden = !rect;
  if (!rect) return;
  const [x, y, w, h] = rect;
  Object.assign(element.style, {
    left: x + "px",
    top: y + "px",
    width: w + "px",
    height: h + "px",
  });
};

export function accountPanel(cloud, openSpaces) {
  const dialog = $("profile-dialog");
  const inline = $("profile-inline");
  const toolbar = $("openlark-toolbar");
  const logout = $("openlark-logout-btn");
  const buttonRow = toolbar.querySelector(".cloud-controls");
  logout.innerHTML = icon("logout", 17);
  const resetLaunch = desktopLink($("openlark-desktop"), $("install-hint"));
  const panel = document.createElement("div");
  panel.className = "account-content";
  panel.innerHTML = `
    <div class="identity">
      <span data-avatar></span>
      <div class="identity-name"><strong></strong><span>ZSeven SSO</span></div>
      <span class="identity-check">${icon("shield", 15)}已登录</span>
    </div>
    <section class="usage-card">
      <div><b>${icon("storage")}云空间</b><span data-usage></span></div>
      <progress aria-label="云空间用量"></progress>
      <div><small>文档与附件共用</small><div class="account-links"><button type="button" data-spaces>切换工作区</button><button type="button" data-files>管理附件${icon("right", 13)}</button></div></div>
    </section>
    <a class="account-row" data-manage target="_blank" rel="noopener noreferrer">
      <span>${icon("shield", 20)}</span><div><b>管理 ZSeven 账号</b><small>修改个人资料、密码和登录方式</small></div>${icon("link", 16)}
    </a>
    <button type="button" class="account-row leave-account">
      <span>${icon("logout", 20)}</span><div><b>退出登录</b><small>同时退出当前浏览器中的 ZSeven 账号</small></div>${icon("right", 16)}
    </button>`;
  localize(panel, true);
  panel.querySelector(".identity-name strong").textContent = cloud.name;
  panel.querySelector("[data-manage]").href = issuer + "/account";
  panel.querySelector("[data-files]").onclick = () => $("openlark-files-btn").click();
  panel.querySelector(".leave-account").onclick = () => {
    if (dialog.open) dialog.close();
    $("openlark-logout-btn").click();
  };
  panel.querySelector("[data-spaces]").onclick = () => {
    dialog.close();
    openSpaces();
  };
  const close = dialog.querySelector(".dismiss");
  close.innerHTML = icon("close", 20);
  close.onclick = () => dialog.close();
  dialog.addEventListener("click", (e) => {
    if (e.target === dialog) {
      const box = dialog.getBoundingClientRect();
      if (
        e.clientX < box.left ||
        e.clientX > box.right ||
        e.clientY < box.top ||
        e.clientY > box.bottom
      )
        dialog.close();
    }
  });
  const anchors = ["sidebar", "header", "settings"].map((name) => {
    const element = document.createElement("span");
    element.dataset.avatar = name;
    element.className = "anchor-avatar";
    element.hidden = true;
    $("openlark-stage").append(element);
    return element;
  });
  let photo;
  const initial = Array.from(cloud.name.trim())[0]?.toUpperCase() || "Z";
  function paint(target) {
    target.textContent = initial;
    if (photo) {
      const img = photo.cloneNode();
      img.onerror = () => img.remove();
      target.append(img);
    }
  }
  function refresh() {
    document.querySelectorAll("[data-avatar]").forEach(paint);
    if (!panel.isConnected) paint(panel.querySelector("[data-avatar]"));
  }
  function load() {
    const source = avatarURL;
    photo = null;
    refresh();
    if (!source) return;
    const image = new Image();
    image.alt = "";
    image.referrerPolicy = "no-referrer";
    image.decoding = "async";
    image.fetchPriority = "low";
    image.onload = () => {
      if (avatarURL !== source) return;
      photo = image;
      refresh();
    };
    image.src = source;
  }
  window.addEventListener("openlark-avatar", load);
  load();
  return {
    refresh,
    open() {
      if (dialog.open || !inline.hidden) return;
      panel.querySelector("[data-spaces]").hidden = false;
      $("profile-dialog-body").append(panel);
      dialog.showModal();
    },
    capacity(used, limit) {
      const meter = panel.querySelector("progress");
      meter.max = limit;
      meter.value = used;
      const value =
        used < 1024
          ? used + " B"
          : used < 1048576
            ? Math.ceil(used / 1024) + " KB"
            : (used / 1048576).toFixed(1) + " MB";
      panel.querySelector("[data-usage]").textContent = value + " / " + limit / 1073741824 + " GB";
    },
    align(host) {
      const rect = host.web_anchor("account");
      if (rect && !inline.contains(panel)) {
        dialog.close();
        inline.append(panel);
      }
      place(inline, rect);
      panel.querySelector("[data-spaces]").hidden = Boolean(rect);
      inline.classList.toggle("dark-profile", host.dark_mode());
      const modal = host.web_anchor("settingsHeader");
      const controls = modal && host.web_anchor("cloudControls");
      const avatar = modal && host.web_anchor("settings");
      const signOutRect = modal && host.web_anchor("signOut");
      // The first offscreen layout may still have the canvas default size.
      // Fail closed until both the frame and the actual dialog are mounted.
      const inside = (a) => a && a[0] >= 0 && a[1] >= 0 && a[2] > 0 && a[3] > 0 &&
        a[0] + a[2] <= innerWidth + 1 && a[1] + a[3] <= innerHeight + 1;
      const sidebar = controls && inside(avatar) && inside(signOutRect) &&
        Math.abs(controls[0] + controls[2] + 1 - modal[0]) <= 2 &&
        controls[1] >= modal[1] + modal[3] && controls[1] + controls[3] <= avatar[1] + 1;
      const compact = controls && !avatar && !signOutRect &&
        controls[0] >= modal[0] && controls[0] + controls[2] <= modal[0] + modal[2] + 1 &&
        controls[1] >= modal[1] + modal[3] - 1;
      const visible = !document.getElementById("openlark-home") && inside(modal) &&
        inside(controls) && (sidebar || compact);
      if (!visible && !toolbar.hidden) resetLaunch();
      place(toolbar, visible ? controls : null);
      const signOut = visible && sidebar && signOutRect;
      if (signOut) {
        if (logout.parentNode !== document.body) document.body.append(logout);
        place(logout, signOut);
      } else if (logout.parentNode !== buttonRow) {
        buttonRow.append(logout);
        logout.removeAttribute("style");
      }
      logout.classList.toggle("beside-avatar", Boolean(signOut));
      logout.classList.toggle("dark-profile", host.dark_mode());
      toolbar.classList.toggle("dark-profile", host.dark_mode());
      for (const node of anchors) {
        const name = node.dataset.avatar;
        place(node, modal && name !== "settings" ? null : host.web_anchor(name));
      }
    },
  };
}
