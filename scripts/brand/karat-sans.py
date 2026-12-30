#!/usr/bin/env python3
"""Build crates/karat-http/brand/fonts/karat-sans.woff2 from Plus Jakarta Sans 2.071 (OFL-1.1, Tokotype).

Source: https://github.com/google/fonts/tree/main/ofl/plusjakartasans, file PlusJakartaSans[wght].ttf
(sha256 in SOURCE_SHA256). Its license has no Reserved Font Name; the modified version uses another name and stays
OFL-1.1.

Changes to the original:
- I and l use the ss01 shapes (I with serifs, l with a tail), including their accented letters, so that I, l, and 1
  can be told apart;
- the word space of 0.170 em becomes 0.240 em;
- ascender/descender 1003/-257, so that capital letters are in the middle of the line;
- the wght axis is cut to 400-700, the glyphs to Latin, Latin Extended-A, Vietnamese, and the signs that Desk uses;
- the features ss01-ss03 are dropped.

Usage (only to build it again; the file in the repo was made with fonttools 4.65.0, brotli 1.2.1, and uharfbuzz
0.56.4. Without uharfbuzz the GSUB/GPOS tables are packed in another way, so the bytes differ):
    python3 -I scripts/brand/karat-sans.py 'PlusJakartaSans[wght].ttf' crates/karat-http/brand/fonts/karat-sans.woff2
"""

import hashlib
import io
import sys

from fontTools import subset
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont

SOURCE_SHA256 = "89b3fb38aa0d275d7a731d0d817a4f1622b316b4d7fbdedcf02ee9099ff68bc8"
UNICODES = (
    "0020-007E,00A0-017F,018F,0192,01A0-01A1,01AF-01B0,0218-021B,02C6-02DD,0300-0304,0306-030C,0323,0329,1E9E,"
    "1EA0-1EF9,2010-2015,2018-2026,2030,2032-2033,2039-203A,2044,2070,2074-2079,2080-2089,20A0-20C0,2116,2122,"
    "2190-2193,2212,2215,2248,2260,2264-2265,2713"
)
WORD_SPACE = 240
ASCENT, DESCENT = 1003, -257
MTIME = 3881174400  # 27 December 2026 UTC, seconds since 1904: every build gives the same output.


def reload(font):
    buf = io.BytesIO()
    font.save(buf)
    buf.seek(0)
    return TTFont(buf, recalcTimestamp=False)


def swap_letter(font, letter, shift):
    """Swap the shapes of `letter` and `letter.ss01`, then adjust the accented letters that use it as a component."""
    glyf, hmtx, gvar = font["glyf"], font["hmtx"], font["gvar"].variations
    alt = f"{letter}.ss01"
    for table in (glyf.glyphs, hmtx.metrics, gvar):
        table[letter], table[alt] = table[alt], table[letter]
    advance = hmtx.metrics[letter][0]
    base = {tuple(sorted(v.axes.items())): v.coordinates[-3] for v in gvar[letter]}
    for name in font.getGlyphOrder():
        glyph = glyf[name]
        if not glyph.isComposite() or glyph.components[0].glyphName != letter or len(glyph.components) != 2:
            continue
        if glyph.components[1].glyphName == "J":
            continue
        glyph.components[1].x += shift
        hmtx.metrics[name] = (advance, hmtx.metrics[letter][1])
        for var in gvar[name]:
            delta = base.get(tuple(sorted(var.axes.items())))
            if delta is not None:
                var.coordinates[-3] = delta


def main(source, target):
    data = open(source, "rb").read()
    if hashlib.sha256(data).hexdigest() != SOURCE_SHA256:
        sys.exit("the source is not PlusJakartaSans[wght].ttf 2.071")
    font = TTFont(io.BytesIO(data), recalcTimestamp=False)
    for name in font.getGlyphOrder():
        font["gvar"].variations.setdefault(name, [])
    swap_letter(font, "I", 54)
    swap_letter(font, "l", 0)
    del font["HVAR"]  # the variation widths are read from gvar, which was already adjusted
    font = reload(instantiateVariableFont(font, {"wght": (400, 700)}))
    cmap = font.getBestCmap()
    for code in (0x20, 0xA0):
        font["hmtx"][cmap[code]] = (WORD_SPACE, 0)
    for table, up, down in (("hhea", "ascent", "descent"), ("OS/2", "sTypoAscender", "sTypoDescender")):
        setattr(font[table], up, ASCENT)
        setattr(font[table], down, DESCENT)
    font["OS/2"].sTypoLineGap = 0
    for rec in font["name"].names:
        text = rec.toUnicode()
        if rec.nameID in (1, 3, 4, 6, 16, 25):
            rec.string = text.replace("Plus Jakarta Sans", "Karat Sans").replace("PlusJakartaSans", "KaratSans")
        elif rec.nameID == 5:
            rec.string = "Version 1.000; from Plus Jakarta Sans 2.071"
    note = "Modified version of Plus Jakarta Sans for the Karat project: letters I and l, word space, vertical metrics."
    font["name"].setName(note, 10, 3, 1, 0x409)
    font["head"].modified = MTIME
    for name in font.getGlyphOrder():
        font["gvar"].variations.setdefault(name, [])
    tags = {r.FeatureTag for t in ("GSUB", "GPOS") for r in font[t].table.FeatureList.FeatureRecord}
    opts = subset.Options()
    opts.layout_features = sorted(tags - {"ss01", "ss02", "ss03", "aalt"})
    opts.name_IDs = ["*"]
    opts.notdef_outline = True
    opts.flavor = "woff2"
    tool = subset.Subsetter(opts)
    tool.populate(unicodes=subset.parse_unicodes(UNICODES))
    tool.subset(font)
    font.flavor = "woff2"
    font.save(target)


if __name__ == "__main__":
    main(*sys.argv[1:3])
