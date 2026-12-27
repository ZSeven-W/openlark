// Loaded with the editor, separate from the home entry's mutable headers.
export async function handle(op, data, cloud) {
  if (!cloud?.account || location.protocol !== "https:") throw Error("请先登录云空间");
  if (op === "copy") {
    if (!/^[a-f0-9]{64}$/.test(data.token)) throw Error("交付链接无效");
    const url = location.origin + "/#share=delivery." + data.token;
    try {
      await navigator.clipboard.writeText(url);
    } catch {
      // Safari may require a fresh click after the WASM event loop.
      const dlg = document.createElement("dialog");
      const title = document.createElement("h3"), link = document.createElement("input");
      const close = document.createElement("button");
      title.textContent = "复制客户链接";
      link.value = url;
      link.readOnly = true;
      link.size = 42;
      close.textContent = "完成";
      close.onclick = () => dlg.close();
      dlg.onclose = () => dlg.remove();
      dlg.append(title,link,close);
      document.body.append(dlg);
      dlg.showModal();
      link.select();
      return {manual:true};
    }
    return {copied:true};
  }
  if (!["list","inspect","files","publish","revoke","clear","resolve"].includes(op))
    throw Error("未知的交付操作");
  const response = await fetch("/api/cloud/snapshot", {
    method: "POST", redirect: "error", cache: "no-store", credentials: "same-origin",
    referrerPolicy: "no-referrer", signal: AbortSignal.timeout(45000),
    headers: {
      "X-OpenLark-Client": "web", "X-OpenLark-Account": cloud.account,
      "Content-Type": "application/json",
    },
    body: JSON.stringify({action:"delivery",request:{...data,op}}),
  });
  if (!response.ok) throw Error(({
    400:"请检查标题、更新说明和所选内容",401:"请重新登录云空间",
    404:"内容或附件不可用，请刷新",409:"版本有变动，或早期版本仍有待办。请刷新并重新审阅",
    413:"交付内容过大，请精简材料或先处理反馈",429:"操作频繁，请稍后重试",507:"云空间不足",
  })[response.status] ?? "交付服务暂时不可用");
  return response.json();
}
