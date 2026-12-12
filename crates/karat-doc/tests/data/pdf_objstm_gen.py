# K-G3-1, review G3 B-4: golden pdf_objstm.oracle.json. Jalankan di container backend oracle (fungsi murni, tanpa DB):
#   docker exec -i karat-oracle-backend-1 /home/frappe/frappe-bench/env/bin/python -I - < pdf_objstm_gen.py > out.json
# lalu ubah ke bentuk {nama: {hex, pypdf | exc, msg}}. Membangkitkan PDF uji object stream dan menjalankan salinan
# persis frappe/utils/pdf.py:pdf_contains_js dengan pypdf terpasang.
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
