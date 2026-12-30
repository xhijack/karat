#!/usr/bin/env python3
"""Turn the recorded Desk HAR of the oracle into docs/desk-contract.md.

Content of the document:
1. An index of ALL HAR entries (assets, socket.io, and repeated calls included), as M0 acceptance requires
   (it contains every recorded request).
2. Details per unique backend endpoint (method + path): query, request body, important headers, response body. Static
   assets from nginx (/assets/) and files (/files/, /private/files/) appear only in the index.
3. The socket.io part: engine.io handshake, namespace CONNECT, websocket upgrade.

Secret values (sid, csrf_token, pwd, password, api_secret) are masked. The text of the document is Indonesian, like
the rest of docs/.

    python3 -I scripts/har-to-contract.py e2e/har/desk-flow.har [docs/desk-contract.md]
"""

import json
import re
import sys
from collections import Counter
from urllib.parse import parse_qsl, urlsplit

INDEX_ONLY = re.compile(r"^/(assets|files|private/files)/")
SOCKET = re.compile(r"^/socket\.io/?$")
SECRET = re.compile(
    r'("?(?:sid|csrf_token|pwd|password|api_secret|X-Frappe-CSRF-Token)"?\s*[:=]\s*)"?[^",&;\s]+',
    re.I,
)
VOLATILE_QUERY = {"t", "sid", "_"}  # cache buster and engine.io session id
SECRET_HEADERS = {"x-frappe-csrf-token", "authorization", "cookie"}


def mask(s: str) -> str:
    return SECRET.sub(r"\1<REDACTED>", s or "")


def short(s: str, n: int = 1500) -> str:
    s = mask(s)
    return s if len(s) <= n else s[:n] + f"\n… ({len(s) - n} karakter dipotong)"


def header_line(h: dict) -> str:
    value = "<REDACTED>" if h["name"].lower() in SECRET_HEADERS else mask(h["value"])
    return f"- `{h['name']}: {value}`"


def header(headers: list[dict], name: str) -> str:
    return next((h["value"] for h in headers if h["name"].lower() == name), "")


def socket_key(query: dict) -> str:
    return "&".join(f"{k}={v}" for k, v in sorted(query.items()) if k not in VOLATILE_QUERY)


def detail(lines: list[str], title: str, e: dict) -> None:
    req, res = e["request"], e["response"]
    query = dict(parse_qsl(urlsplit(req["url"]).query, keep_blank_values=True))
    lines += ["", f"### {title}", ""]
    if query:
        lines += ["Query:", "", "```json", short(json.dumps(query, indent=1, ensure_ascii=False)), "```", ""]
    req_hdr = [h for h in req["headers"] if h["name"].lower() in ("content-type", "x-frappe-csrf-token", "accept")]
    if req_hdr:
        lines += ["Header request:", ""] + [header_line(h) for h in req_hdr] + [""]
    body = (req.get("postData") or {}).get("text")
    if body:
        lines += ["Body request:", "", "```", short(body), "```", ""]
    lines += [f"Response {res['status']}:", ""]
    for h in res["headers"]:
        if h["name"].lower() in ("content-type", "set-cookie", "cache-control", "location"):
            lines.append(header_line(h))
    text = (res.get("content") or {}).get("text") or ""
    if text:
        lines += ["", "```", short(text, 3000), "```"]


def main(path: str, out: str = "docs/desk-contract.md") -> None:
    entries = json.load(open(path))["log"]["entries"]
    rows, details, sockets = [], {}, {}
    counts = Counter()
    for n, e in enumerate(entries, 1):
        req, res = e["request"], e["response"]
        u = urlsplit(req["url"])
        query = dict(parse_qsl(u.query, keep_blank_values=True))
        key = (req["method"], u.path)
        counts[key] += 1
        rows.append((n, req["method"], u.path, u.query, res["status"], header(res["headers"], "content-type")))
        if SOCKET.match(u.path):
            sockets.setdefault((req["method"], socket_key(query), res["status"]), e)
        elif not INDEX_ONLY.match(u.path):
            details.setdefault(key, e)

    lines = [
        "# Kontrak Desk",
        "",
        f"Dihasilkan oleh `scripts/har-to-contract.py` dari `{path}`: {len(entries)} request, "
        f"{len(details)} endpoint backend unik, {len(sockets)} varian socket.io.",
        "Alur: login, /desk, list KT Simple, form baru, save, reload. Nilai rahasia disamarkan.",
        "",
        "## Indeks semua request",
        "",
        "| # | Method | Path | Query | Status | Content-Type | Kali per method+path |",
        "| --- | --- | --- | --- | --- | --- | --- |",
    ]
    for n, method, p, q, status, ctype in rows:
        q = mask(q)
        q = q if len(q) <= 80 else q[:77] + "…"
        lines.append(f"| {n} | {method} | `{p}` | `{q}` | {status} | {ctype} | {counts[(method, p)]} |")

    lines += ["", "## Endpoint backend"]
    for i, ((method, p), e) in enumerate(details.items(), 1):
        detail(lines, f"{i}. {method} `{p}`", e)

    lines += ["", "## socket.io", "", "Urutan: open engine.io (polling), CONNECT namespace `/<site>`, upgrade websocket (101)."]
    for i, ((method, key, status), e) in enumerate(sockets.items(), 1):
        detail(lines, f"{i}. {method} `/socket.io/?{key}` -> {status}", e)
        msgs = e.get("_webSocketMessages") or []
        if msgs:
            lines += ["", "Frame websocket (maks. 20):", "", "```"]
            lines += [f"{m.get('type')}: {short(str(m.get('data')), 300)}" for m in msgs[:20]]
            lines.append("```")

    open(out, "w").write("\n".join(lines) + "\n")
    print(f"{out}: {len(entries)} requests, {len(details)} endpoints, {len(sockets)} socket.io")


if __name__ == "__main__":
    main(*sys.argv[1:])
