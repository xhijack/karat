# K-G3-1, review G3 B-4: golden pdf_objstm.oracle.json. Run in the oracle backend container (pure functions, no DB):
#   docker exec -i karat-oracle-backend-1 /home/frappe/frappe-bench/env/bin/python -I - < pdf_objstm_gen.py > out.json
# then convert to the form {name: {hex, pypdf | exc, msg}}. Generates the PDFs for the object stream tests and runs an
# exact copy of frappe/utils/pdf.py:pdf_contains_js with the installed pypdf.
import base64, json, struct, zlib
from io import BytesIO
from pypdf._codecs._codecs import LzwCodec

def pdf_contains_js(file_content):
    from pypdf import PdfReader, errors
    from pypdf.generic import IndirectObject
    reader = PdfReader(BytesIO(file_content))
    def has_javascript(obj, seen=None):
        if seen is None:
            seen = set()
        if isinstance(obj, IndirectObject):
            key = (obj.idnum, obj.generation)
            if key in seen:
                return False
            seen.add(key)
            obj = obj.get_object()
        if isinstance(obj, dict):
            for key, value in obj.items():
                if key == "/Parent":
                    continue
                if key == "/JS":
                    return True
                if has_javascript(value, seen):
                    return True
        elif isinstance(obj, list):
            for item in obj:
                if has_javascript(item, seen):
                    return True
        return False
    root = reader.trailer.get("/Root", {})
    try:
        if has_javascript(root):
            return True
        for page in reader.pages:
            if has_javascript(page):
                return True
    except errors.FileNotDecryptedError:
        pass
    return False

JS = b"<< /S /JavaScript /JS (app.alert\\(1\\)) >>"
CLEAN = b"<< /S /URI /URI (https://example.com/) >>"

def rl(raw):
    out = bytearray()
    for i in range(0, len(raw), 128):
        c = raw[i:i+128]
        out.append(len(c) - 1); out += c
    out.append(128)
    return bytes(out)

def png_up(raw, cols):
    out = bytearray(); prev = bytes(cols)
    raw = raw + bytes((-len(raw)) % cols)
    for i in range(0, len(raw), cols):
        row = raw[i:i+cols]
        out.append(2); out += bytes((row[k] - prev[k]) % 256 for k in range(cols)); prev = row
    return bytes(out)

def enc(kind, raw):
    if kind == "none": return raw, b""
    if kind == "hex": return raw.hex().encode() + b">", b"/Filter /ASCIIHexDecode "
    if kind == "ahx": return raw.hex().upper().encode() + b">", b"/Filter /AHx "
    if kind == "a85": return base64.a85encode(raw, adobe=True), b"/Filter /ASCII85Decode "
    if kind == "flate": return zlib.compress(raw), b"/Filter /FlateDecode "
    if kind == "fl": return zlib.compress(raw), b"/Filter /Fl "
    if kind == "rl": return rl(raw), b"/Filter /RunLengthDecode "
    if kind == "lzw": return LzwCodec().encode(raw), b"/Filter /LZWDecode "
    if kind == "hexflate": return zlib.compress(raw).hex().encode() + b">", b"/Filter [/ASCIIHexDecode /FlateDecode] "
    if kind == "pred": return zlib.compress(png_up(raw, 5)), b"/Filter /FlateDecode /DecodeParms << /Predictor 12 /Columns 5 >> "
    if kind == "escname": return zlib.compress(raw), b"/Filter /Flate#44ecode "
    if kind == "unknown": return raw, b"/Filter /FooDecode "
    if kind == "many": return raw.hex().encode() + b">", b"/Filter [" + b"/AHx " * 17 + b"] "
    if kind == "bomb":
        return zlib.compress(zlib.compress(raw + b"\0" * 75_000_001, 9), 9), b"/Filter [/FlateDecode /FlateDecode] "
    raise ValueError(kind)

def build(kind, inner=JS, typ=b"/ObjStm"):
    header = b"4 0 "
    raw = header + inner
    data, fentry = enc(kind, raw)
    objs = {}
    out = bytearray(b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n")
    def add(num, body):
        objs[num] = len(out); out.extend(b"%d 0 obj\n" % num + body + b"\nendobj\n")
    add(1, b"<< /Type /Catalog /Pages 2 0 R /OpenAction 4 0 R >>")
    add(2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>")
    add(3, b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 10 10] >>")
    add(5, b"<< /Type " + typ + b" /N 1 /First %d " % len(header) + fentry + b"/Length %d >>\nstream\n" % len(data) + data + b"\nendstream")
    xref_off = len(out)
    rows = [struct.pack(">BIH", 0, 0, 65535)]
    for n in range(1, 7):
        if n == 4: rows.append(struct.pack(">BIH", 2, 5, 0))
        elif n == 6: rows.append(struct.pack(">BIH", 1, xref_off, 0))
        else: rows.append(struct.pack(">BIH", 1, objs[n], 0))
    xd = b"".join(rows)
    out.extend(b"6 0 obj\n<< /Type /XRef /Size 7 /W [1 4 2] /Root 1 0 R /Length %d >>\nstream\n" % len(xd) + xd + b"\nendstream\nendobj\n")
    out.extend(b"startxref\n%d\n%%%%EOF\n" % xref_off)
    return bytes(out)

cases = {k: build(k) for k in ["none", "hex", "ahx", "a85", "flate", "fl", "rl", "lzw", "hexflate", "pred", "escname", "unknown", "many", "bomb"]}
cases["clean_flate"] = build("flate", CLEAN)
cases["clean_lzw"] = build("lzw", CLEAN)
cases["typ_escaped"] = build("flate", JS, b"/Obj#53tm")

# Review G4 B-1 (G4-fix): made-up PDFs that pypdf reads through the xref but that were hidden from Karat's old linear
# scanner (corpus of the G4 reviewer, genpdf.py c0-c7). Expected from pypdf: c0 False, c1-c7 True (Karat now fails
# closed for c2-c7).
def classic(parts, root=1):
    """parts: list of (object number or None, content). None = junk that is inserted as is; (n, off) = object n is at
    offset `off` inside the content (overlap)."""
    buf = bytearray(b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n")
    offs = {}
    for num, body in parts:
        if num is None:
            buf += body
        elif isinstance(num, tuple):
            n, inner = num
            start = len(buf)
            buf += body
            offs[n] = start + inner
        else:
            offs[num] = len(buf)
            buf += b"%d 0 obj\n" % num + body + b"\nendobj\n"
    size = max(offs) + 1
    xref = len(buf)
    buf += b"xref\n0 %d\n0000000000 65535 f \n" % size
    for i in range(1, size):
        buf += (b"%010d 00000 n \n" % offs[i]) if i in offs else b"0000000000 65535 f \n"
    buf += b"trailer\n<< /Size %d /Root %d 0 R >>\nstartxref\n%d\n%%%%EOF\n" % (size, root, xref)
    return bytes(buf)

PAGES = [(2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>"),
         (3, b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] >>")]
CAT_JS = (1, b"<< /Type /Catalog /Pages 2 0 R /OpenAction 6 0 R >>")
CAT_CLEAN = (1, b"<< /Type /Catalog /Pages 2 0 R >>")

def objstm_g4(entries, typ):
    body = b""
    offs = []
    for n, o in entries:
        offs.append(len(body))
        body += o + b" "
    hdr = b" ".join(b"%d %d" % (n, off) for (n, _), off in zip(entries, offs)) + b" "
    data = zlib.compress(hdr + body)
    return (b"<< /Type %s /N %d /First %d /Length %d /Filter /FlateDecode >>\nstream\n" % (typ, len(entries), len(hdr), len(data))
            + data + b"\nendstream")

def objstm_junk(junk):
    hdr = b"7 %d " % len(junk)
    data = zlib.compress(hdr + junk + JS + b" ")
    return (b"<< /Type /ObjStm /N 1 /First %d /Length %d /Filter /FlateDecode >>\nstream\n" % (len(hdr), len(data))
            + data + b"\nendstream")

def xrefstream_pdf(objs, comp, root=1):
    buf = bytearray(b"%PDF-1.5\n%\xe2\xe3\xcf\xd3\n")
    offs = {}
    for num in sorted(objs):
        offs[num] = len(buf)
        buf += b"%d 0 obj\n" % num + objs[num] + b"\nendobj\n"
    xnum = max(list(objs) + list(comp)) + 1
    offs[xnum] = len(buf)
    size = xnum + 1
    rows = b""
    for i in range(size):
        if i in offs:
            rows += struct.pack(">BIH", 1, offs[i], 0)
        elif i in comp:
            s, idx = comp[i]
            rows += struct.pack(">BIH", 2, s, idx)
        else:
            rows += struct.pack(">BIH", 0, 0, 65535 if i == 0 else 0)
    buf += (b"%d 0 obj\n<< /Type /XRef /Size %d /W [1 4 2] /Root %d 0 R /Length %d >>\nstream\n" % (xnum, size, root, len(rows))
            + rows + b"\nendstream\nendobj\n")
    buf += b"startxref\n%d\n%%%%EOF\n" % offs[xnum]
    return bytes(buf)

CAT7 = b"<< /Type /Catalog /Pages 2 0 R /OpenAction 7 0 R >>"
cases["g4b1_c0_clean"] = classic([CAT_CLEAN] + PAGES)
cases["g4b1_c1_js_direct"] = classic([CAT_JS] + PAGES + [(6, JS)])
cases["g4b1_c2_paren_junk"] = classic([CAT_JS] + PAGES + [(None, b"junk ( unbalanced\n"), (6, JS)])
cases["g4b1_c3_bare_stream"] = classic([CAT_JS] + PAGES + [(None, b"stream\n"), (6, JS), (None, b"endstream\n")])
_inner = b"6 0 obj\n" + JS + b"\nendobj\n"
_pre = b"5 0 obj\n<< /Length %d >>\nstream\n" % len(_inner)
cases["g4b1_c4_overlap_stream"] = classic([CAT_JS] + PAGES + [((6, len(_pre)), _pre + _inner + b"\nendstream\nendobj\n")])
_o5 = {1: CAT7, 2: PAGES[0][1], 3: PAGES[1][1],
       10: objstm_g4([(9, b"/ObjStm")], b"/ObjStm"), 11: objstm_g4([(7, JS)], b"9 0 R")}
cases["g4b1_c5_objstm_indirect_type"] = xrefstream_pdf(_o5, {7: (11, 0), 9: (10, 0)})
_o5b = {1: CAT7, 2: PAGES[0][1], 3: PAGES[1][1], 11: objstm_g4([(7, JS)], b"/ObjStm")}
cases["g4b1_c5b_objstm_direct"] = xrefstream_pdf(_o5b, {7: (11, 0)})
for _name, _junk in (("g4b1_c6_objstm_paren_junk", b"( "), ("g4b1_c7_objstm_bare_stream", b"stream ")):
    cases[_name] = xrefstream_pdf({1: CAT7, 2: PAGES[0][1], 3: PAGES[1][1], 11: objstm_junk(_junk)}, {7: (11, 0)})

res = {}
for k, pdf in cases.items():
    try:
        r = {"result": pdf_contains_js(pdf)}
    except Exception as e:
        r = {"exc": type(e).__module__ + "." + type(e).__name__, "msg": str(e)}
    r["hex"] = pdf.hex()
    r["len"] = len(pdf)
    res[k] = r
print(json.dumps(res))
