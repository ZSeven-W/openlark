"""Build an optional, public-only Pages archive and a local integrity manifest."""
import gzip
import hashlib
import json
import os
from pathlib import Path
import re
import sys
from zipfile import ZipFile

MODULES = "base board browse core library manage projects sheet slides studio writer".split()
FONTS = [
    "SourceHanSansCN-Regular.otf", "SourceHanSansCN-UI.otf",
    "noto-color-emoji.ttf", "noto-color-emoji-ui.ttf",
]
LICENSES = ["SourceHanSansCN-LICENSE.txt", "noto-color-emoji-license.txt"]
HEADERS = """/assets/*
  Access-Control-Allow-Origin: *
  Timing-Allow-Origin: *
  Cross-Origin-Resource-Policy: cross-origin
  Cache-Control: public, max-age=31536000, immutable, no-transform
  Content-Type: application/octet-stream
  X-Content-Type-Options: nosniff
  Referrer-Policy: no-referrer
/home/*
  Access-Control-Allow-Origin: *
  Timing-Allow-Origin: *
  Cross-Origin-Resource-Policy: cross-origin
  Cache-Control: public, max-age=31536000, immutable
  X-Content-Type-Options: nosniff
  Referrer-Policy: no-referrer
"""


def package(root, project, archive):
    if not project and not archive:
        return None
    if not archive or not re.fullmatch(r"[a-z0-9]+(?:-[a-z0-9]+)*", project) or len(project) > 63:
        sys.exit("Specify both OPENLARK_PAGES_PROJECT and OPENLARK_PAGES_ZIP")
    files = {}
    # Only explicitly listed, public build outputs belong in this archive.
    names = [f"pkg/{name}.wasm" for name in MODULES] + [f"fonts/{name}" for name in FONTS]
    with ZipFile(archive, "x") as output:
        for name in names:
            data = (root / (name + ".gz")).read_bytes()
            if gzip.decompress(data) != (root / name).read_bytes():
                sys.exit(f"Stale gzip asset: {name}")
            digest = hashlib.sha256(data).hexdigest()
            files[name] = [digest, len(data)]
            output.writestr(f"assets/{digest}.bin", data)
        for name in LICENSES:
            output.writestr(name, (root / "fonts" / name).read_bytes())
        output.writestr("_headers", HEADERS)
        output.writestr("404.html", "<!doctype html><title>404</title>Not found\n")
        links = "".join(f'<p><a href="/{name}">{name}</a></p>' for name in LICENSES)
        output.writestr("index.html", '<!doctype html><meta name="robots" content="noindex">'
                        '<title>OpenLark assets</title><h1>OpenLark</h1>' + links)
    return {"origin": f"https://{project}.pages.dev", "files": files}


if __name__ == "__main__":
    manifest = package(Path(sys.argv[1]), os.getenv("OPENLARK_PAGES_PROJECT", ""),
                       os.getenv("OPENLARK_PAGES_ZIP", ""))
    Path(sys.argv[2]).write_text("export default " + json.dumps(manifest) + ";\n")
