"""Build a small first-frame font from the characters used by the editor UI."""
import sys
from pathlib import Path
from fontTools import subset
from fontTools.ttLib import TTFont

base = Path(__file__).resolve().parents[1]
font = TTFont(base / "web/fonts/SourceHanSansCN-Regular.otf", recalcTimestamp=False)
chars = set(range(0x20, 0x250)) | set(range(0x2000, 0x2070))
for source in (base / "crates/openlark-ui/src").rglob("*.rs"):
    chars.update(map(ord, source.read_text(encoding="utf-8")))
options = subset.Options()
options.hinting = False
options.layout_features = ["kern", "liga", "locl"]
selection = subset.Subsetter(options=options)
selection.populate(unicodes=chars)
selection.subset(font)
font.save(sys.argv[1])
