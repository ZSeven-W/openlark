// Owner actions use the existing Web session. Only an explicit copy may
// transfer a fresh, independent agent credential to the clipboard.
export async function handle(op, data, cloud) {
  if (op === "copy") {
    if (!/^ola_[a-f0-9]{64}$/.test(data.token)) throw Error("无效凭据");
    try {
      await navigator.clipboard.writeText(data.token);
    } catch {
      const dialog = document.createElement("dialog");
      const field = document.createElement("input"), done = document.createElement("button");
      field.readOnly = true;
      field.type = "password";
      field.autocomplete = "off";
      field.size = 32;
      field.value = data.token;
      const copy = document.createElement("button");
      copy.textContent = "复制 Agent 凭据 · Copy";
      copy.onclick = async () => {
        try {
          await navigator.clipboard.writeText(field.value);
          dialog.close();
        } catch {
          field.type = "text";
          field.select();
        }
      };
      done.textContent = "关闭 · Close";
      done.onclick = () => dialog.close();
      dialog.onclose = () => { field.value = "";dialog.remove(); };
      dialog.append(field, copy, done);
      document.body.append(dialog);
      dialog.showModal();
      return { manual: true };
    }
    return { copied: true };
  }
  if (!["list","grant","inspect","approve","deny","revoke","dismiss"].includes(op))
    throw Error("未知的授权操作");
  const account = cloud?.account;
  if (!account || location.protocol !== "https:") throw Error("请先登录云空间");
  const response = await fetch("/api/cloud/snapshot", {
    method:"POST", cache:"no-store", credentials:"same-origin", referrerPolicy:"no-referrer",
    redirect:"error", signal:AbortSignal.timeout(30000),
    headers:{"Content-Type":"application/json","X-OpenLark-Client":"web","X-OpenLark-Account":account},
    body:JSON.stringify({action:"agent",request:{...data,op}}),
  });
  if (cloud.account !== account) throw Error("登录账号已发生变化");
  if (!response.ok) throw Error(({
    400:"请检查授权名称、模型和有效期",401:"请重新登录或检查知识库权限",
    403:"无权访问该笔记本",404:"请先保存工作区或刷新授权",
    409:"资料版本或授权发生变化，请重新预览",429:"请稍后再试或移除已不用的授权",
  })[response.status] || "授权服务暂时不可用");
  return { ...await response.json(), endpoint: location.origin + "/api/agents" };
}
