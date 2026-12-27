"""Subset the bundled OFL color font. Keep its GSUB sequences and bitmap tables."""
from pathlib import Path
import sys
from fontTools import subset
from fontTools.ttLib import TTFont

font = TTFont(Path(__file__).resolve().parents[1] / 'web/fonts/noto-color-emoji.ttf', recalcTimestamp=False)
chars = '👍🎉🚀❤️👀🔥😀😊😂🥳👏🙏✅✨💡⭐📌🎯💬😄🤔😍🤝📎📊'
options = subset.Options()
options.name_IDs = [0, 1, 2, 3, 4, 5, 6, 13, 14]
s = subset.Subsetter(options=options)
s.populate(text=chars)
s.subset(font)
font.save(sys.argv[1])
result = TTFont(sys.argv[1])
assert {'CBDT','CBLC','GSUB'}.issubset(result.keys())
assert all(ord(c) in result.getBestCmap() for c in '👍🎉🚀❤👀🔥')
