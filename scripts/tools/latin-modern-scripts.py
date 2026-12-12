# Usage: python scripts/tools/latin-modern-scripts.py lmroman10-regular.otf out.otf  (needs fonttools)
"""Adds superscript/subscript digits and signs to the LM Roman cuts, drawn from
each cut's own glyphs with the scale and raise of its native one.superior."""
import sys
from fontTools.ttLib import TTFont
from fontTools.pens.boundsPen import BoundsPen
from fontTools.pens.transformPen import TransformPen
from fontTools.pens.t2CharStringPen import T2CharStringPen

DIGITS = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine"]
SUP = {0x2070: "zero", 0x2074: "four", 0x2075: "five", 0x2076: "six", 0x2077: "seven", 0x2078: "eight", 0x2079: "nine",
       0x207A: "plus", 0x207B: "minus", 0x207C: "equal", 0x207D: "parenleft", 0x207E: "parenright", 0x207F: "n", 0x2071: "i"}
SUB = {0x2080 + i: d for i, d in enumerate(DIGITS)}
SUB.update({0x208A: "plus", 0x208B: "minus", 0x208C: "equal", 0x208D: "parenleft", 0x208E: "parenright"})

src, out = sys.argv[1], sys.argv[2]
f = TTFont(src)
cff = f["CFF "].cff
top = cff.topDictIndex[0]
cs = top.CharStrings
gs = f.getGlyphSet()
cmap = f.getBestCmap()
name_of = lambda u: cmap[u]

def bounds(g):
    p = BoundsPen(gs); gs[g].draw(p); return p.bounds

(ox0, oy0, ox1, oy1), (sx0, sy0, sx1, sy1) = bounds("one"), bounds("one.superior")
scale = (sy1 - sy0) / (oy1 - oy0)
raise_ = sy0 - scale * oy0
adv_ratio = f["hmtx"][ "one.superior"][0] / f["hmtx"]["one"][0]
drop = -0.16 * f["head"].unitsPerEm

order = f.getGlyphOrder()
def add(uni, base, dy):
    base = name_of(ord({"zero":"0","one":"1","two":"2","three":"3","four":"4","five":"5","six":"6","seven":"7","eight":"8","nine":"9",
        "plus":"+","minus":"−","equal":"=","parenleft":"(","parenright":")","n":"n","i":"i"}[base]))
    name = f"uni{uni:04X}"
    width = round(f["hmtx"][base][0] * adv_ratio)
    pen = T2CharStringPen(width, gs)
    gs[base].draw(TransformPen(pen, (scale, 0, 0, scale, (width - f["hmtx"][base][0] * scale) / 2, dy)))
    c = pen.getCharString(private=top.Private, globalSubrs=cff.GlobalSubrs)
    cs.charStrings[name] = len(cs.charStringsIndex) if hasattr(cs, "charStringsIndex") and cs.charStringsIndex is not None else name
    if getattr(cs, "charStringsIndex", None) is not None:
        cs.charStringsIndex.append(c)
    else:
        cs.charStrings[name] = c
    order.append(name)
    f["hmtx"][name] = (width, round((width - f["hmtx"][base][0] * scale) / 2 + scale * bounds(base)[0]))
    for t in f["cmap"].tables:
        if t.isUnicode():
            t.cmap[uni] = name

for u, b in SUP.items():
    add(u, b, raise_)
for u, b in SUB.items():
    add(u, b, drop)
top.charset = order
f.setGlyphOrder(order)
f["maxp"].numGlyphs = len(order)
f.save(out)
print(out, f"scale={scale:.3f} raise={raise_:.0f}")
