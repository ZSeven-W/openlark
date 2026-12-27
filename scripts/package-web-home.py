"""Generate the opt-in Pages home module and its origin-pinned entry point."""
from base64 import b64encode
from hashlib import sha256
import json
import os
from pathlib import Path
import sys
from zipfile import ZipFile


def sri(data):
    return "sha256-" + b64encode(sha256(data).digest()).decode("ascii")


def add(archive, file):
    # Only the public JS entry and individual interface translations are eligible.
    data = file.read_bytes()
    path = "home/" + sha256(data).hexdigest() + file.suffix
    archive.writestr(path, data)
    return {"url": f"https://{project}.pages.dev/{path}", "integrity": sri(data)}


def prepare(root, target):
    shell = None
    if project:
        html = Path("web/index.html").read_text()
        body = html.split("<body>")[1].split('<script type="module"')[0]
        # Avoid a race between the parser and the embedded logo in the entry.
        body = body.replace('src="./openlark-mark.svg"', "")
        with ZipFile(archive_path, "a") as archive:
            languages = {f.stem[3:]: add(archive, f) for f in sorted(root.glob("ui-*.json"))}
        shell = {"body": body, "css": (root / "app.css").read_text(), "languages": languages}
    target.write_text("export default " + json.dumps(shell, ensure_ascii=False) + ";\n")


def finish(out, launcher):
    if not project:
        return
    version = (out / "bundle-id").read_text().strip()
    with ZipFile(archive_path, "a") as archive:
        app = add(archive, out / "assets" / version / "app.js")
    mark = b64encode((out / "openlark-mark.svg").read_bytes()).decode("ascii")
    boot = launcher.read_text().strip()
    if "</script" in boot.lower():
        sys.exit("Unexpected HTML in launcher")
    html = (Path("web/edge-entry.html").read_text()
            .replace("MARK_URL", "data:image/svg+xml;base64," + mark)
            .replace("assets/VERSION/", f"assets/{version}/")
            .replace("EDGE_URL", app["url"])
            .replace("APP_INTEGRITY", app["integrity"])
            .replace("BOOT_SCRIPT", boot))
    (out / "index.html").write_text(html)
    # Only the reviewed bytes may execute. Do not allow a whole external
    # script origin or inline JS. Keep this metadata outside the public root.
    csp = f"'{sri(boot.encode())}' '{app['integrity']}'"
    Path(archive_path + ".csp").write_text(csp + "\n")


if __name__ == "__main__":
    project = os.getenv("OPENLARK_PAGES_PROJECT")
    archive_path = os.getenv("OPENLARK_PAGES_ZIP")
    {"prepare": prepare, "finish": finish}[sys.argv[1]](Path(sys.argv[2]), Path(sys.argv[3]))
