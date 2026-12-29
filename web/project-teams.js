// Teams use authenticated account endpoints. A member directory entry or a
// document-provided identifier never supplies the identity of the caller.
export async function handle(action, data, cloud) {
  if (action !== "command" || !data?.op || data.selfHosted) throw Error("无效的共享操作");
  if (data.op === "copy") {
    if (!cloud?.account || data.account !== cloud.account) throw Error("请刷新团队信息");
    await navigator.clipboard.writeText(cloud.account);
    return { copied: true };
  }
  const hosted = Boolean(cloud?.account);
  if (hosted && location.protocol !== "https:") throw Error("请通过 HTTPS 登录");
  const headers = { "Content-Type": "application/json" };
  if (hosted) {
    headers["X-OpenLark-Client"] = "web";
    headers["X-OpenLark-Account"] = cloud.account;
  }
  const response = await fetch(hosted ? "/api/cloud/snapshot" : "/api/teams", {
    method: "POST",
    credentials: "same-origin", redirect: "error", cache: "no-store",
    signal: AbortSignal.timeout(30000), referrerPolicy: "no-referrer",
    headers, body: JSON.stringify(hosted ? {action:"teams", request:data} : data),
  });
  if (!response.ok) throw Error(({
    400: "请核对账号 ID、文件夹和有效期", 401: "登录失效或共享已到期，请刷新",
    403: "没有此操作的权限", 404: "找不到账号或来源，请对方先打开团队页",
    409: "授权或文档已更改，请刷新后再试", 413: "内容过长，请缩小范围",
    507: "所有者的存储空间不足",
  })[response.status] || "团队服务暂时不可用");
  return response.json();
}
