#!/usr/bin/env python3
"""The section "Desk bundle" of THIRD_PARTY_NOTICES.md (M6 S17, FR-CLI-15, U4 b).

    scripts/gen-notices.py --cache DIR     # rewrite the bundle section; npm tarballs missing in DIR are downloaded
    scripts/gen-notices.py --check         # the bundle section is intact and equals the recomputed one (no network)
    scripts/gen-notices.py --list          # print the inventory: package, version, origin
    scripts/gen-notices.py --provenance BUNDLE   # write BUNDLE/PROVENANCE.tsv (E-26) for a KARAT_DESK_BUNDLE artifact
    scripts/gen-notices.py --self-test

Three inventory sources:

1. esbuild output (`dist/js`, `dist/css`): `sources` in the source maps that esbuild writes next to its files (the
   metafile is not kept by `bench build`), plus the packages whose CSS `public/scss` imports. Packages used only during
   the build (sass, autoprefixer, caniuse-lite) do not appear there, so they are not included.
2. `assets/frappe/node_modules/`, which is served directly (DEV-39), with its runtime dependencies.
3. Vite output (`studio/`, `dist/flow`, `dist/island`, `dist/page-island`) has no source maps. All runtime dependencies
   in each yarn.lock are recorded, minus the roots that are build tools only (BUILD_ONLY). This list can be larger than
   the content of the files, not smaller.

The marker table contains every file whose own content names a license other than MIT (MARKER), whatever the license of
its package: sources in the esbuild source maps, and text files that are served as they are. The table records the
content of the files, not an interpretation of it (K-M6-44). A source whose content is neither in the source map nor on
disk cannot be checked; its package must be in NO_CONTENT.

`--check` recomputes what can be computed without a network (packages, versions, origins, PUBLIC assets, marker table).
The license column and the license texts come from the tarballs, so they are guarded by the sha256 of the section
content in its end marker line.

Versions and sha512 come from the yarn.lock files in `reference/frappe` (tag in UPSTREAM.md). Tarballs are matched
against that sha512, read in memory, and never extracted or run.
"""

import argparse
import base64
import collections
import difflib
import hashlib
import io
import itertools
import json
import pathlib
import re
import sys
import tarfile
import urllib.request

ROOT = pathlib.Path(__file__).resolve().parent.parent
SRC = ROOT / "reference/frappe"
ASSETS = ROOT / "var/assets"
DOC = ROOT / "THIRD_PARTY_NOTICES.md"
BEGIN = "<!-- gen-notices: begin (scripts/gen-notices.py, do not edit) -->"
END = re.compile(r"^<!-- gen-notices: end(?: sha256=([0-9a-f]{64}))? -->\n", re.M)

# Names in a source map that are not npm package names: the package's own source map was already composed.
ALIAS = {
    "src": ["quill"],
    "@sentry/src": ["@sentry/browser", "@sentry/core", "@sentry/utils", "@sentry/types"],
    "@babel/babel-helper-string-parser": ["@babel/helper-string-parser"],
    "@babel/babel-helper-validator-identifier": ["@babel/helper-validator-identifier"],
}
# Packages already embedded in the `dist` file of another package and absent from yarn.lock: their version is unknown,
# the license text is taken from this version.
EMBEDDED = {
    "@soda/get-current-script": "1.0.2",
    "@vue/cli-service": "4.5.19",
    "style-inject": "0.3.0",
    "core-js": "3.6.5",
}
# Roots of Vite's yarn.lock that are build tools only; their code does not end up in the output.
BUILD_ONLY = {
    "@vitejs/plugin-vue",
    "autoprefixer",
    "patch-package",
    "postcss",
    "tailwindcss",
    "typescript",
    "vite",
}
VITE = {"studio": "studio/frontend", "flow": "flow", "island": "island-toolchain", "ui": "ui"}
# Third-party assets copied to `frappe/public` without npm: name, license, path, and copyright. `@<path>` = its license
# file; HEADER = the LICENSE and AUTHOR parts in the leading comment of the file itself.
HEADER = "//"
PUBLIC = [
    ("Bootstrap 3.3.1", "MIT", "css/bootstrap.css", "Copyright 2011-2015 Twitter, Inc."),
    ("FingerprintJS 3.4.2", "MIT", "js/lib/fingerprintjs.js", "Copyright (c) FingerprintJS, Inc, 2023"),
    ("flag-icons 7.6.0", "MIT", "images/flags/", "@images/flags/LICENSE"),
    ("Font Awesome 4 (font)", "OFL-1.1", "css/fonts/fontawesome/", "Copyright Dave Gandy, http://fontawesome.io"),
    ("Font Awesome 4 (CSS)", "MIT", "css/fonts/fontawesome/", "Copyright Dave Gandy, http://fontawesome.io"),
    ("fuzzy_match.js", "public domain or the license in its header", "js/frappe/ui/toolbar/fuzzy_match.js", HEADER),
    ("FullCalendar 3", "MIT", "js/lib/fullcalendar/", "@js/lib/fullcalendar/LICENCE.txt"),
    ("Inter", "OFL-1.1", "css/fonts/inter/",
     "Copyright (c) 2016 The Inter Project Authors (https://github.com/rsms/inter)"),
    ("jQuery 2.2.4", "MIT", "js/lib/jquery/", "@js/lib/jquery/LICENCE.txt"),
    ("jSignature 2", "MIT", "js/lib/jSignature.min.js",
     "Copyright (c) 2012 Willow Systems Corp http://willow-systems.com\n"
     "Copyright (c) 2010 Brinley Ang http://www.unbolt.net"),
    ("Leaflet 1.2.0", "BSD-2-Clause", "js/lib/leaflet/", "@js/lib/leaflet/LICENSE"),
    ("Leaflet.draw 0.4.12", "MIT", "js/lib/leaflet_draw/", "@js/lib/leaflet_draw/MIT-LICENSE.md"),
    ("Leaflet.EasyButton", "MIT", "js/lib/leaflet_easy_button/", "@js/lib/leaflet_easy_button/LICENSE"),
    ("Leaflet.Locate", "MIT", "js/lib/leaflet_control_locate/", "@js/lib/leaflet_control_locate/LICENSE"),
    ("microtemplate and class.js (John Resig)", "MIT", "js/frappe/{microtemplate,class}.js",
     "Copyright John Resig, http://ejohn.org/"),
    ("Night Owl for highlight.js", "MIT", "css/hljs-night-owl.css",
     "Copyright (c) 2018 Sarah Drasner\n(c) Carl Baxter"),
    # Inside the Bootstrap file; author according to the npm package.json of that version, which contains no license
    # file.
    ("normalize.css 3.0.2", "MIT", "css/bootstrap.css", "Nicolas Gallagher"),
]
# The content of `public/js/lib` written by Frappe itself; the rest must be in PUBLIC.
FRAPPE_LIB = {"frappe-mobile-nav.js", "moment.js"}
# Packages whose source map does not carry the source content (the packages themselves are still in the inventory).
NO_CONTENT = {"entities", "quill-delta"}
# Full text for licenses whose file is not shipped by the packages that use them: npm (name, version), or a system path.
FULL_TEXT = {
    "OFL-1.1": {"name": "inter-ui", "version": "3.19.3"},
    "LGPL-2.1": pathlib.Path("/usr/share/common-licenses/LGPL-2.1"),
}
# The lucide SVG files are copied to `icons/lucide/` from the root devDependency.
PUBLIC_NPM = ["lucide-static"]
# Header of the package table.
PACKAGES = "| npm package | Version | License | Origin |"
LICENSE_FILE = re.compile(r"^(un)?licen[cs]e|^copying|^notice|^ofl|^mit-license", re.I)
# Copyright lines, not terms that happen to start with that word ("copyright notice", item "(c) You must").
COPYRIGHT = re.compile(
    r"^\W*((portions )?copyright(?! (licen[cs]e|notice|holder|owner|statement|and related|[\[{]))\b|©|\(c\)[^a-z]*\d{4}|all rights reserved\W*$)",
    re.I,
)
# Markers of licenses other than MIT inside a file.
MARKER = re.compile(
    r"GNU (?:\w+ )?General Public License(?: v\d)?|\b[AL]?GPL[- ]?v?\d(?:\.\d)?\b|Mozilla Public License|\bMPL[- ]\d"
    r"|Apache[- ]License(?:,? (?:Version )?\d\.\d)?|\bApache-2\.0|AFL or new BSD|\bBSD-\d-Clause|(?:New )?BSD licen[cs]e"
    r"|\bISC(?= licen[cs]e| -->)|\bCC[- ]BY(?:-[A-Z]{2})*(?: \d\.\d)?|\bCC0\b|SIL OFL [\d.]+|SIL Open Font|Unlicense|WTFPL"
    r"|public domain|dual[- ]licensed",
    re.I,
)
TEXT = {".js", ".mjs", ".ts", ".vue", ".css", ".scss", ".html", ".svg", ".md", ".txt", ""}
TITLE = re.compile(r"^\W*((the )?(mit|isc|bsd)( \w+)?( license)?( \((mit|isc|expat)\))?|license)\W*$", re.I)


MIT = """\
Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE."""


class Lock:
    """yarn.lock v1: `name@range` -> entry."""

    def __init__(self, path):
        self.entries, self.versions = {}, collections.defaultdict(dict)
        for block in re.split(r"\n\n+", path.read_text()):
            lines = [x for x in block.split("\n") if x and not x.startswith("#")]
            if not lines or lines[0].startswith(" "):
                continue
            keys = [k.strip().strip('"') for k in lines[0].rstrip(":").split(",")]
            e = {"deps": []}
            part = None
            for line in lines[1:]:
                body = line.strip()
                if line.startswith("    "):
                    if part in ("dependencies", "optionalDependencies"):
                        k, v = body.split(" ", 1)
                        e["deps"].append(f'{k.strip(chr(34))}@{v.strip(chr(34))}')
                    continue
                part = body.rstrip(":")
                if " " in body:
                    k, v = body.split(" ", 1)
                    e[k] = v.strip('"')
            e["name"] = keys[0][: keys[0].rindex("@")] if keys[0].rfind("@") > 0 else keys[0]
            # `alias@npm:name@range`
            if "@npm:" in keys[0]:
                real = keys[0].split("@npm:")[1]
                e["name"] = real[: real.rindex("@")]
            for k in keys:
                self.entries[k] = e
            self.versions[e["name"]][e["version"]] = e

    def closure(self, keys):
        seen, todo = {}, list(keys)
        while todo:
            e = self.entries.get(todo.pop())
            if e is None or (e["name"], e["version"]) in seen:
                continue
            seen[(e["name"], e["version"])] = e
            todo += e["deps"]
        return seen


def package_of(source):
    i = source.rfind("node_modules/")
    if i < 0:
        return None
    parts = source[i + 13 :].split("/")
    return "/".join(parts[:2]) if parts[0].startswith("@") else parts[0]


def bundled(assets):
    """Packages in the source maps of the esbuild output."""
    names = set()
    maps = [p for p in sorted(assets.rglob("*.map")) if "node_modules" not in p.relative_to(assets).parts]
    if not maps:
        sys.exit(f"gen-notices: no source map in {assets}")
    for p in maps:
        for s in json.loads(p.read_text()).get("sources", []):
            name = package_of(s)
            if name:
                names.update(ALIAS.get(name, [name]))
    for p in sorted((SRC / "frappe").rglob("*.scss")):
        for m in re.finditer(r"""@(?:import|use)\s+["'](?:~|[./]*node_modules/)([^"']+)""", p.read_text()):
            names.add(package_of("node_modules/" + m[1]))
    return names


def inventory(assets):
    """{(name, version): (entry or None, {origin})}"""
    out = {}

    def add(entry, origin):
        out.setdefault((entry["name"], entry["version"]), (entry, set()))[1].add(origin)

    lock = Lock(SRC / "yarn.lock")
    missing = []
    for name in sorted(bundled(assets)):
        if name in lock.versions:
            for e in lock.versions[name].values():
                add(e, "esbuild")
        elif name in EMBEDDED:
            add({"name": name, "version": EMBEDDED[name], "embedded": True}, "esbuild")
        else:
            missing.append(name)
    if missing:
        sys.exit(f"gen-notices: packages in the source maps without a yarn.lock entry: {missing}")
    root = json.loads((SRC / "package.json").read_text())
    every = {**root.get("devDependencies", {}), **root["dependencies"]}
    served = sorted(p.name for p in (assets / "frappe/node_modules").iterdir() if not p.name.startswith("."))
    for name in served:
        for e in lock.closure([f"{name}@{every[name]}"]).values():
            add(e, "node_modules")
    for name in PUBLIC_NPM:
        add(lock.entries[f"{name}@{every[name]}"], "public")
    ui = json.loads((SRC / "ui/package.json").read_text())
    for label, rel in VITE.items():
        lock = Lock(SRC / rel / "yarn.lock")
        pkg = json.loads((SRC / rel / "package.json").read_text())
        wanted = {**ui["dependencies"], **pkg.get("dependencies", {})}
        if label == "island":
            wanted.update(pkg.get("devDependencies", {}))
        roots = [f"{k}@{v}" for k, v in wanted.items() if k not in BUILD_ONLY and not v.startswith("link:")]
        for e in lock.closure(roots).values():
            add(e, f"vite:{label}")
    return out


def marks(text):
    """Markers in the text, each kind once. Translation tables and hexadecimal colors do not match."""
    out = {}
    for m in MARKER.finditer(text):
        out.setdefault(m[0].lower(), re.sub(r"\s+", " ", m[0]))
    return "; ".join(out.values())


def markers(assets):
    """([(file or package, number of files, marker, outputs)], {package: number of sources without content})"""
    found = collections.defaultdict(set)
    empty = collections.Counter()
    skip = lambda p: "node_modules" in p.relative_to(assets).parts
    mapped = set()
    for p in sorted(assets.rglob("*.map")):
        if skip(p):
            continue
        out = p.with_suffix("")
        mapped.add(out)
        label = "dist/" + re.sub(r"\.[A-Z0-9]{8}\.", ".", f"{out.parent.name}/{out.name}")
        data = json.loads(p.read_text())
        bodies = data.get("sourcesContent") or []
        for i, source in enumerate(data["sources"]):
            text = bodies[i] if i < len(bodies) else None
            if text is None:
                file = (p.parent / source).resolve()
                if not file.is_file():
                    empty[package_of(source) or source] += 1
                    continue
                text = file.read_text("utf-8", "replace")
            mark = marks(text)
            if mark:
                found[(re.sub(r"^(?:\.\./)*(?:apps/frappe/)?", "", source), mark)].add(label)
    for p in sorted((assets / "frappe").rglob("*")):
        if p in mapped or p.suffix not in TEXT or not p.is_file():
            continue
        mark = marks(p.read_text("utf-8", "replace"))
        if mark:
            rel = p.relative_to(assets / "frappe").as_posix()
            found[(rel if skip(p) else f"frappe/public/{rel}", mark)].add("served directly")
    groups = collections.defaultdict(list)
    for (source, mark), outputs in found.items():
        groups[(package_of(source) or source, mark, tuple(sorted(outputs)))].append(source)
    return sorted((k[0], len(v), k[1], ", ".join(k[2])) for k, v in groups.items()), empty


def table(header, rows):
    """Lines of a Markdown table; `header` = its header line."""
    return [header, re.sub(r"[^|]+", " --- ", header), *(f"| {' | '.join(row)} |" for row in rows)]


def marker_table(assets):
    """(marker table, note on sources without content)"""
    rows, empty = markers(assets)
    if unknown := sorted(set(empty) - NO_CONTENT):
        sys.exit(f"gen-notices: sources without content outside NO_CONTENT, their markers cannot be checked: {unknown}")
    note = ", ".join(f"{k} {v}" for k, v in sorted(empty.items()))
    header = "| File or package | Files | Marker in the file | Goes into |"
    return table(header, [(f"`{name}`", str(n), mark, where) for name, n, mark, where in rows]), note


def header_section(text, name):
    """Lines of the part `name` in the leading comment of a file (`// NAME`, then the indented lines)."""
    out = []
    for line in text[text.index(f"// {name}\n") :].split("\n")[1:]:
        if not line.startswith("//") or re.match(r"// \S", line):
            break
        if body := line[2:].strip():
            out.append(body)
    return out


def notice(path, source):
    """(copyright lines, terms) of a PUBLIC asset; terms None = the standard text of its license."""
    public = SRC / "frappe/public"
    if source.startswith("@"):
        return split((public / source[1:]).read_text())
    if source == HEADER:
        text = (public / path).read_text("utf-8")
        return header_section(text, "AUTHOR"), "\n".join(header_section(text, "LICENSE"))
    return source.split("\n"), None


def public_table():
    """Table of the PUBLIC assets; fails if a path does not exist or `js/lib` contains a library that is not listed."""
    public, paths = SRC / "frappe/public", set()
    for _, _, path, _ in PUBLIC:
        stem, _, rest = path.partition("{")
        names, _, tail = rest.partition("}")
        paths |= {(stem + n + tail).rstrip("/") for n in names.split(",")}
    missing = sorted(p for p in paths if not (public / p).exists())
    libs = {f"js/lib/{p.name}" for p in (public / "js/lib").iterdir() if p.name not in FRAPPE_LIB}
    if missing or libs - paths:
        sys.exit(f"gen-notices: PUBLIC is out of date; missing {missing}, not listed {sorted(libs - paths)}")
    header = "| Asset in `frappe/public` | License | Path | Copyright |"
    rows = [(name, spdx, f"`{path}`", "; ".join(notice(path, source)[0]) or "-") for name, spdx, path, source in PUBLIC]
    return table(header, rows)


def tarball(entry, cache):
    name, version = entry["name"], entry["version"]
    path = cache / f"{name.replace('/', '__')}-{version}.tgz"
    if not path.exists():
        url = entry.get("resolved", "").split("#")[0]
        if not url.startswith("https://registry.") and not url.startswith("https://codeload."):
            url = f"https://registry.npmjs.org/{name}/-/{name.split('/')[-1]}-{version}.tgz"
        with urllib.request.urlopen(urllib.request.Request(url), timeout=60) as r:
            path.write_bytes(r.read(64 << 20))
    data = path.read_bytes()
    want = [w[7:] for w in entry.get("integrity", "").split() if w.startswith("sha512-")]
    if want and base64.b64encode(hashlib.sha512(data).digest()).decode() not in want:
        sys.exit(f"gen-notices: sha512 of {path} differs from yarn.lock")
    return data


def license_of(entry, cache):
    """(SPDX from package.json, [license file texts], copyright holder according to package.json)"""
    texts, pkg = [], {}
    with tarfile.open(fileobj=io.BytesIO(tarball(entry, cache)), mode="r:gz") as t:
        for m in t:
            parts = m.name.split("/")
            if not m.isfile() or len(parts) != 2 or m.size > 1 << 20:
                continue
            if parts[1] == "package.json":
                pkg = json.loads(t.extractfile(m).read())
            elif LICENSE_FILE.match(parts[1]) and not parts[1].endswith((".js", ".json")):
                texts.append((parts[1], t.extractfile(m).read().decode("utf-8", "replace")))
    spdx = pkg.get("license") or "/".join(x.get("type", "?") for x in pkg.get("licenses", []) if isinstance(x, dict))
    if isinstance(spdx, dict):
        spdx = spdx.get("type")
    author = pkg.get("author") or ""
    if isinstance(author, dict):
        author = author.get("name", "")
    # A copyright notice does not need the author's email address.
    author = re.sub(r"\s*<[^>]*>", "", author)
    return spdx or "?", [x[1] for x in sorted(texts)], author


def split(text):
    """(copyright lines, terms without those lines and without the title)"""
    holders, rest = [], []
    for line in text.replace("\r\n", "\n").replace("\ufeff", "").split("\n"):
        s = line.strip()
        if COPYRIGHT.match(s):
            holders.append(re.sub(r"\s*<[^<>@\s]+@[^<>\s]+>", "", s))
        elif s and TITLE.match(s) and not any(rest):
            continue
        else:
            rest.append(line.rstrip())
    return holders, "\n".join(rest).strip("\n")


def key(terms):
    return re.sub(r"[\W_]+", " ", terms).lower().strip()


def full_text(spdx, cache):
    source = FULL_TEXT[spdx]
    if isinstance(source, pathlib.Path):
        return source.read_text().rstrip()
    return split(license_of(source, cache)[1][0])[1]


def render(assets, cache):
    """Content of the bundle section, without the begin and end marker lines."""
    inv = inventory(assets)
    rows, groups, bare, standard = [], {}, [], {}
    for (name, version), (entry, origins) in sorted(inv.items()):
        spdx, texts, author = license_of(entry, cache)
        rows.append((name, version, spdx, origins, entry.get("embedded")))
        if not texts:
            bare.append((name, version, spdx, author))
        for text in texts:
            holders, terms = split(text)
            standard.setdefault(spdx, terms)
            groups.setdefault(key(terms), [spdx, terms, []])[2].append((f"{name} {version}", holders))
    for name, spdx, path, source in PUBLIC:
        holders, terms = notice(path, source)
        if spdx in FULL_TEXT:
            terms = full_text(spdx, cache)
        elif terms is None:
            terms = MIT
        groups.setdefault(key(terms), [spdx, terms, []])[2].append((f"{name} (`public/{path}`)", holders))
    for name, version, spdx, author in bare:
        terms = MIT if spdx == "MIT" else full_text(spdx, cache) if spdx in FULL_TEXT else standard[spdx]
        groups.setdefault(key(terms), [spdx, terms, []])[2].append((f"{name} {version}", [author] if author else []))
    out = ["", "## Desk bundle (feature `desk-bundle`)", ""]
    out += [
        "A binary built with the feature `desk-bundle` contains the output of Frappe's `bench build`",
        "(`sites/assets`). The Frappe code in it comes from the Frappe repository, whose `LICENSE` file is MIT (text",
        "above); files that contain another marker are in the marker table. The bundle also contains the npm packages",
        "and third-party assets below. This section is generated from the esbuild source maps, the upstream yarn.lock",
        "files, and the license files in the npm tarball of each package (method and limits:",
        "`scripts/gen-notices.py`).",
        "Column Origin: `esbuild` = goes into a file in `dist/`; `node_modules` = served directly; `vite:<app>` =",
        "runtime dependency of that Vite app; `public` = its files are copied to `frappe/public`.",
        "",
    ]
    out += table(PACKAGES, [
        (name, f"embedded (text from {version})" if embedded else version, spdx, ", ".join(sorted(origins)))
        for name, version, spdx, origins, embedded in rows
    ])
    out += [
        "",
        *public_table(),
        "",
        "Files whose own content names a license other than MIT, from the Frappe source as well as from npm packages.",
        "The `LICENSE` of the Frappe repository is MIT; `frappe/public/js/frappe/ui/slides.js` has the header",
        "\"GNU General Public License v3\".",
        "",
        *marker_table(assets)[0],
        "",
        *FRAPPE_FILES,
    ]
    if bare:
        out += ["", "Packages without a license file in their tarball; the license and the copyright holder below are",
                "according to `package.json`:",
                "", "- " + ", ".join(f"{n} {v}" for n, v, _, _ in bare)]
    out += ["", "qz-tray (LGPL-2.1) is served as a whole JavaScript source file, separate from other code, at",
            "`/assets/frappe/node_modules/qz-tray/qz-tray.js`. Its complete source: https://github.com/qzind/tray."]
    order = sorted(groups.values(), key=lambda g: (str(g[0]), g[2][0][0]))
    for i, (spdx, terms, users) in enumerate(order, 1):
        out += ["", f"### Bundle license text {i} ({spdx})", ""]
        for who, holders in users:
            out.append(f"- {who}" + (": " + "; ".join(dict.fromkeys(holders)) if holders else ""))
        fence = "~~~" if "```" in terms else "```"
        out += ["", f"{fence}text", *terms.split("\n"), fence]
    return "\n".join(out) + "\n\n"


FRAPPE_FILES = [
    "Two Frappe files in that table (K-M6-114):",
    "",
    "- `slides.js`: its copyright belongs to Frappe Technologies Pvt. Ltd. Its header refers to `license.txt`, the",
    "  license file of the Frappe repository at that time, which contains The MIT License. According to",
    "  https://docs.frappe.io/legal/others/license-and-trademark (28 June 2026), the Frappe Framework is licensed",
    "  under MIT, and the license file in each repository is the one that applies to that repository. This file is",
    "  therefore passed on under Frappe's MIT license.",
    "- `utils.js`, function `frappe.utils.debug.watch_property`: adapted by Frappe from the answer by jakub.g on",
    "  Stack Overflow (https://stackoverflow.com/a/11658693), license CC BY-SA 4.0",
    "  (https://creativecommons.org/licenses/by-sa/4.0/). Changes by Frappe: variable names. Karat does not change it.",
]


def seal(body):
    """The complete bundle section: begin marker, content, and end marker with the sha256 of the content."""
    return f"{BEGIN}\n{body}<!-- gen-notices: end sha256={hashlib.sha256(body.encode()).hexdigest()} -->\n"


def section(doc):
    """(text before, content, recorded sha256, text after) of the bundle section; None if there is none yet."""
    before, begin, rest = doc.partition(BEGIN + "\n")
    end = END.search(rest)
    return (before, rest[: end.start()], end[1], rest[end.end() :]) if begin and end else None


def find_table(body, header):
    """Table lines in `body` from the header line `header` to the empty line."""
    return list(itertools.takewhile(bool, itertools.dropwhile(lambda line: line != header, body.split("\n"))))


def recorded(body):
    """{(name, version, origin)} in the package table."""
    rows = [re.fullmatch(r"\| (\S+) \| (?:embedded \(text from )?([^ |)]+)\)? \| .+ \| ([^|]+) \|", line)
            for line in find_table(body, PACKAGES)[2:]]
    return {m.groups() if m else ("?", "?", "?") for m in rows}


def problems(doc, packages, tables):
    """How the bundle section in `doc` differs from the recomputed packages `{(name, version, origin)}` and `tables`."""
    part = section(doc)
    if part is None:
        return ["THIRD_PARTY_NOTICES.md has no bundle section yet"]
    _, body, sha, _ = part
    out = []
    if (got := recorded(body)) != packages:
        out.append(f"package table is out of date; missing {sorted(packages - got)}, extra {sorted(got - packages)}")
    for want in tables:
        got = find_table(body, want[0])
        if got != want:
            diff = [x for x in difflib.ndiff(got, want) if x[0] in "+-"] or ["order"]
            out.append(f"table \"{want[0]}\" is out of date: {diff}")
    if hashlib.sha256(body.encode()).hexdigest() != sha:
        out.append("the content of the bundle section changed since it was generated (sha256)")
    return out


def packages_of(inv):
    return {(name, version, ", ".join(sorted(origins))) for (name, version), (_, origins) in inv.items()}


def provenance(bundle, assets):
    """Upstream tag and commit, manifest sha256, and npm packages (version, license, origin) of a bundle artifact."""
    pin = re.search(r"^\| frappe \| `([^`]*)` \| `([0-9a-f]*)` \|$", (ROOT / "UPSTREAM.md").read_text(), re.M)
    if not pin:
        sys.exit("gen-notices: UPSTREAM.md has no frappe line")
    manifest = (bundle / "MANIFEST.sha256").read_bytes()
    for line in manifest.decode().splitlines():
        sha, rel = line.split("  ", 1)
        if hashlib.sha256((assets / rel).read_bytes()).hexdigest() != sha:
            sys.exit(f"gen-notices: {rel} in {bundle} is not from {assets}")
    doc = DOC.read_text()
    if found := problems(doc, packages_of(inventory(assets)), []):
        sys.exit(f"gen-notices: {'; '.join(found)}; run --cache first")
    rows = [line.strip("| ").split(" | ") for line in find_table(section(doc)[1], PACKAGES)[2:]]
    head = [("tag", pin[1]), ("commit", pin[2]), ("manifest_sha256", hashlib.sha256(manifest).hexdigest())]
    text = "".join(f"#{k}\t{v}\n" for k, v in head) + "".join("\t".join(r) + "\n" for r in rows)
    (bundle / "PROVENANCE.tsv").write_text(text)
    print(f"gen-notices: {bundle / 'PROVENANCE.tsv'} ({len(rows)} packages, {len(manifest.splitlines())} files)")


def self_test():
    assert package_of("../node_modules/quill/node_modules/@a/b/x.js") == "@a/b"
    assert package_of("../public/js/x.js") is None
    h, t = split("The MIT License (MIT)\n\nCopyright (c) 2020 A B <a@b.co>\n\nPermission is\nhereby granted\n")
    assert h == ["Copyright (c) 2020 A B"], h
    assert t == "Permission is\nhereby granted", repr(t)
    assert key("Permission  is\nhereby, granted.") == key("permission is hereby granted")
    for terms in ("copyright holders be liable", "(c) You must retain", "copyright license to reproduce",
                  "Copyright [yyyy] [name of copyright owner]"):
        assert not split(terms)[0], f"terms, not a copyright line: {terms}"
    for line in ("(c) 2010-2017 A", "Copyright A Contributors", "© 2020 B", "All rights reserved."):
        assert split(line)[0] == [line], line
    packages = table(PACKAGES, [("a", "1.0", "MIT", "esbuild, public"),
                                ("@b/c", "embedded (text from 2.0)", "(MIT OR X)", "esbuild")])
    marked = table("| File | Marker |", [("`x`", "ISC"), ("`y`", "MPL-2.0")])
    body = "\n".join(["", *packages, "", *marked, "", "```text", "Permission is", "```", "", ""])
    want = {("a", "1.0", "esbuild, public"), ("@b/c", "2.0", "esbuild")}
    assert recorded(body) == want, recorded(body)
    doc = "# Title\n\n" + seal(body) + "tail\n"
    assert section(doc)[::3] == ("# Title\n\n", "tail\n") and section(doc)[1] == body
    assert problems(doc, want, [marked]) == []
    for old, new, hits in [
        ("| `y` | MPL-2.0 |\n", "", 2),  # last row of the table
        ("| `x` | ISC |\n", "", 2),
        ("| `y` | MPL-2.0 |\n", "| `y` | MPL-2.0 |\n| `z` | ISC |\n", 2),
        ("| MIT |", "| GPL |", 1),
        ("Permission is", "Permission", 1),
        ("esbuild, public", "esbuild", 2),
        ("| a | 1.0 | MIT | esbuild, public |\n", "", 2),
        (" sha256=", " sha256=0", 1),
        (BEGIN, "", 1),
    ]:
        assert doc.count(old) >= 1 and len(problems(doc.replace(old, new, 1), want, [marked])) == hits, (old, new)
    head = "// LICENSE\n//\n//\t Free\n//\t to use.\n//\n// AUTHOR\n//\t A B\n\nconst X = 1; // LICENSE\n"
    assert (header_section(head, "LICENSE"), header_section(head, "AUTHOR")) == (["Free", "to use."], ["A B"])
    assert marks("// License: GNU General Public License v3. See license.txt") == "GNU General Public License v3"
    assert marks("@license Apache-2.0 */ x /* BSD-3-Clause") == "Apache-2.0; BSD-3-Clause"
    assert marks("<!-- @license lucide-static v1.47.0 - ISC -->") == "ISC"
    assert marks("// Reused under CC-BY-SA 4.0\n") == "CC-BY-SA 4.0"
    assert marks("dual-licensed to the public domain and") == "dual-licensed; public domain"
    for text in ("--yellow: #ecc02e; isd: BSD, currency", "Get-GPO|gplot", "Released under the MIT license"):
        assert not marks(text), text
    print("gen-notices: self-test ok")


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--assets", type=pathlib.Path, default=ASSETS)
    ap.add_argument("--cache", type=pathlib.Path)
    ap.add_argument("--provenance", type=pathlib.Path)
    for flag in ("--check", "--list", "--self-test"):
        ap.add_argument(flag, action="store_true")
    a = ap.parse_args()
    if a.self_test:
        return self_test()
    if a.list:
        for (name, version), (_, origins) in sorted(inventory(a.assets).items()):
            print(f"{name}\t{version}\t{','.join(sorted(origins))}")
        return None
    if a.provenance:
        return provenance(a.provenance, a.assets)
    doc = DOC.read_text()
    if a.check:
        packages, (marked, empty) = packages_of(inventory(a.assets)), marker_table(a.assets)
        if found := problems(doc, packages, [public_table(), marked]):
            sys.exit("\n".join(f"gen-notices: {x}" for x in found) + "\ngen-notices: run --cache")
        print(f"gen-notices: ok ({len(packages)} packages, {len(PUBLIC)} public assets, {len(marked) - 2} marker rows; "
              f"sources without content: {empty or '-'})")
        return None
    if a.cache is None:
        ap.error("--cache DIR is needed to write")
    a.cache.mkdir(parents=True, exist_ok=True)
    body = render(a.assets, a.cache)
    before, _, _, after = section(doc) or (doc.rstrip("\n") + "\n\n", "", "", "")
    DOC.write_text(before + seal(body) + after)
    print(f"gen-notices: {len(recorded(body))} packages, {body.count(chr(10))} lines")
    return None


if __name__ == "__main__":
    main()
