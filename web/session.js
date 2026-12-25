// Only the SSO site reads its own cookie. This frame can report that the
// account changed, but it cannot issue an OpenLark login or a storage ticket.
export const issuer = location.origin.replace("://ol.", "://sso.");
let frame;

export function sso(action, account) {
  if (issuer === location.origin) return Promise.reject(new Error("No SSO origin"));
  return new Promise((resolve, reject) => {
    const id = crypto.randomUUID();
    const send = () => frame?.contentWindow.postMessage({ type: "openlark-sso", id, account, action }, issuer);
    const finish = (state) => {
      clearTimeout(timeout);
      window.removeEventListener("message", receive);
      if (state === "unavailable") {
        frame?.remove();
        frame = null;
        reject(new Error("SSO unavailable"));
      } else resolve(state);
    };
    const receive = (event) => {
      if (event.origin !== issuer || event.source !== frame?.contentWindow) return;
      if (event.data?.id === id && event.data.type === "openlark-sso") finish(event.data.status);
    };
    const timeout = setTimeout(() => finish("unavailable"), 15000);
    window.addEventListener("message", receive);
    if (!frame) {
      frame = document.createElement("iframe");
      frame.hidden = true;
      frame.src = issuer + "/openlark/session.html";
      frame.addEventListener("load", send, { once: true });
      document.body.append(frame);
    } else send();
  });
}
