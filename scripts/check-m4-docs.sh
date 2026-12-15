#!/usr/bin/env bash
# Pemeriksa dokumen penutupan M4 (docs/m4/plan.md M4-D23 b, bagian 11 butir 7; docs/m4/decisions.md K-G4-5,
# K-G4-7). Dipanggil tahap `rust` scripts/ci.sh bila KARAT_MILESTONE >= M4 (sesudah `--self-test`).
#
#   scripts/check-m4-docs.sh [--mode auto|draf|pra-stempel|final] [--final] [--root DIR] [--stamp-rev REV]
#                                               (--stamp-rev hanya untuk kasus --self-test, yang mengisi
#                                               CHECK_M4_DOCS_SELF_TEST=1; di luar itu ditolak kode 2, review G1
#                                               B11; bawaan commit stempel M4)
#   scripts/check-m4-docs.sh --self-test        uji negatif: dokumen palsu harus ditolak, dokumen sah diterima
#                                               (CHECK_M4_DOCS_VERBOSE=1 mencetak keluaran setiap kasus)
#
# Mode (bawaan `auto` = nilai baris `Status dokumen: <mode>` di docs/m4/report.md):
#   draf         isian `{{diisi S18b:<kategori>: ...}}` boleh tersisa (dihitung per kategori). Selisih angka
#                registri/DEV antara laporan dan registri hanya PERINGATAN (agen paralel masih menulis registri).
#   pra-stempel  dipakai S18b untuk tiga run CI penutupan: hanya isian kategori `stempel` (stempel tiga run, commit
#                stempel, biaya sampai titik potong) yang boleh tersisa; angka bench resmi wajib terisi.
#   final        tanpa isian sama sekali; dipakai sesudah commit stempel (`scripts/ci.sh rust` untuk HEAD akhir,
#                M4-D23 c). `--final` = `--mode final`.
# Kategori isian: `bench` (angka bench resmi S18b), `gelombang5` (gabungan handoff gelombang 5 sebelum tiga run),
# `stempel` (diisi di commit stempel).
#
# Yang diperiksa (galat di semua mode kecuali disebut lain):
#  1. docs/m4/report.md: baris status dokumen, bagian wajib (bench.md 7.6 dan plan bagian 11: ringkasan dan
#     rekomendasi, acceptance, kecepatan, biaya, performa, deviasi, mutu, waktu CI, beda dari SPEC, risiko, keputusan
#     user yang menunggu, tindakan manual, stempel), subbagian "Rekomendasi" dan "Status acceptance 3".
#  2. Pernyataan status acceptance 3 (plan bagian 11 butir 7): tabel keputusan E-15, E-21, U4a, U4b. "lulus" hanya bila
#     keempatnya berstatus "diputuskan user ...", selain itu "lulus bersyarat ..." yang menyebut setiap keputusan yang
#     menunggu, dan sel "Baris yang bergantung" keputusan yang menunggu wajib sama dengan hitungan mesin: E-15 = jumlah
#     baris registri, E-21 = baris ber-`Permanen (SPEC.md:<n>)` di kolom "Dihapus di", U4a = baris tabel ADR 0003
#     "Registri yang bertahan melewati M4" yang menyebut U4a, U4b = baris tabel ADR 0003 "Pengecualian biaya bernama"
#     yang menyebut U4b. Status di laporan wajib selaras dengan docs/spec-errata.md (E-15, E-21) dan ADR 0003 (U4b).
#  3. Baris `Angka registri: ...` laporan = hitungan docs/stubs.md (baris, kolom Kelas), ADR 0003 (pengecualian biaya
#     bernama, asal M3/U4b), dan docs/deviations.md (jumlah baris DEV, nomor tertinggi). CLAUDE.md bagian Status
#     menyebut jumlah baris registri dan `DEV-1..<tertinggi>` yang sama. Peringatan di mode draf. Sesudah laporan punya
#     bagian "## 14. Keputusan Gate 2" (K-M5-5, docs/m5/decisions.md), ketiga registri dan cek bagian Status CLAUDE.md
#     di butir ini dan butir 7 dibaca pada commit stempel M4 `9f123c9` (`git show`), bukan working tree, karena baris
#     DEV/stub M5 menambah registri sesudah stempel. Stempel tak terbaca = galat. Cek Gate 2 butir 9 tetap atas working
#     tree.
#  4. Setiap path skenario ber-backtick di laporan (`desk/...`, `read/...`, `write/...`, `auth/...`, `www/...`) ada
#     sebagai scenarios/<path>.yaml atau direktori (review G4 D-4). Teks "7 dari 17" tidak ada di laporan dan errata
#     (review G4 D-5).
#  5. docs/spec-errata.md memuat E-16..E-21; E-20 berstatus usulan menunggu Gate 2 (K-G4-3) selama laporan belum punya
#     bagian "## 14. Keputusan Gate 2", dan berstatus "diterima user" sesudahnya.
#  6. docs/bench.md memuat baris putusan throughput, p99 getdoc, dan memori idle (M4-D23 b). Di mode pra-stempel dan
#     final setiap baris menyebut stempel data mentah `target/bench/<stempel>/` yang ringkasannya ada di
#     docs/bench/*<stempel>*.tsv.
#  7. CLAUDE.md bagian Status (review G4 D-9): status M4, port 8023, tanpa `M3-D18`.
#  8. Isian `{{diisi S18b:...}}` di laporan, bench.md, CHANGELOG.md, CLAUDE.md, spec-errata.md, upstream-map.md,
#     ADR 0003, dan handoff-keputusan.md menurut mode.
#  9. Keputusan Gate 2 (sesudah user memutuskan, 13 Des 2026): keputusan acceptance 3 berstatus "diputuskan user ..."
#     hanya sah bila laporan punya bagian "## 14. Keputusan Gate 2" berisi baris "Diputuskan user <tanggal>." dan tabel
#     yang menyebut E-15, E-20, E-21, U4a, dan U4b. Bila bagian itu ada: keempat keputusan acceptance 3 diputuskan user;
#     setiap sel status tabel bagian 11 berawalan "diputuskan user"; baris E-14..E-21 docs/spec-errata.md berstatus
#     "diterima user" tanpa "menunggu Gate 2/keputusan/user"; tabel "Pengecualian biaya bernama" ADR 0003 tanpa
#     "menunggu Gate 2"; CLAUDE.md bagian Status tanpa "menunggu keputusan Gate 2".
# Baris terakhir keluaran: ringkasan satu baris (dicatat scripts/ci.sh di target/ci/history.tsv).
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/.." && pwd)"

if [ "${1:-}" = --self-test ]; then
  exec python3 -I - --self-test "$here/check-m4-docs.sh" <<<"$(sed -n '/^# ===== PYTHON =====$/,$p' "$0" | tail -n +2)"
fi
args=()
while [ $# -gt 0 ]; do
  case "$1" in
    --root) root="$2"; shift 2 ;;
    --mode) args+=(--mode "$2"); shift 2 ;;
    --final) args+=(--mode final); shift ;;
    --stamp-rev)
      # Review G1 B11: commit stempel M4 hanya boleh diganti uji negatif --self-test (repo sementara), supaya
      # pemeriksaan K-M5-5 di ci.sh tidak bisa diarahkan ke commit lain.
      if [ "${CHECK_M4_DOCS_SELF_TEST:-}" != 1 ]; then
        echo "check-m4-docs: --stamp-rev hanya untuk --self-test" >&2
        exit 2
      fi
      args+=(--stamp-rev "$2"); shift 2 ;;
    *) echo "check-m4-docs: argumen tidak dikenal: $1" >&2; exit 2 ;;
  esac
done
exec python3 -I - --root "$root" "${args[@]}" <<<"$(sed -n '/^# ===== PYTHON =====$/,$p' "$0" | tail -n +2)"
exit 2
# ===== PYTHON =====
import os
import re
import subprocess
import sys
import tempfile

PLACEHOLDER = re.compile(r"\{\{diisi S18b:([a-z0-9]+):[^}]*\}\}")
CATEGORIES = ("bench", "gelombang5", "stempel")
MODES = ("draf", "pra-stempel", "final")
ALLOWED = {"draf": set(CATEGORIES), "pra-stempel": {"stempel"}, "final": set()}
SECTIONS = [
    "## 1. Ringkasan dan rekomendasi",
    "## 2. Acceptance M4 dan DoD",
    "## 3. Kecepatan aktual",
    "## 4. Biaya",
    "## 5. Performa (NFR-2)",
    "## 6. Deviasi, errata, dan stub",
    "## 7. Mutu",
    "## 8. Waktu CI",
    "## 9. Beda dari SPEC",
    "## 10. Risiko dan batas yang diketahui",
    "## 11. Keputusan user yang menunggu",
    "## 12. Tindakan manual user",
    "## 13. Stempel penutupan",
]
SUBSECTIONS = ["### Rekomendasi", "### Status acceptance 3"]
DECISIONS = ("E-15", "E-21", "U4a", "U4b")
GATE2 = "## 14. Keputusan Gate 2"
GATE2_IDS = ("E-15", "E-20", "E-21", "U4a", "U4b")
GATE2_ERRATA = ("E-14", "E-15", "E-16", "E-17", "E-18", "E-19", "E-20", "E-21")
PENDING = re.compile(r"menunggu (Gate 2|keputusan|user)", re.I)
SCANNED = [
    "docs/m4/report.md",
    "docs/bench.md",
    "CHANGELOG.md",
    "CLAUDE.md",
    "docs/spec-errata.md",
    "docs/upstream-map.md",
    "docs/adr/0003-stub-m1-melewati-m4.md",
    "docs/m4/handoff-keputusan.md",
]
STUB_ID = re.compile(r"\bS-[A-Z]+-\d+\b")
SCEN = re.compile(r"`((?:desk|read|write|auth|www)/[A-Za-z0-9_./-]+?)(#\d+)?`")
STAMP = re.compile(r"\b\d{8}T\d{6}Z\b")
# Commit stempel M4 (docs/m4/report.md bagian 13; K-M5-5): sumber angka registri dan status CLAUDE.md sesudah Gate 2.
M4_STAMP_REV = "9f123c9"
STAMPED = ("docs/stubs.md", "docs/adr/0003-stub-m1-melewati-m4.md", "docs/deviations.md", "CLAUDE.md")


def cells(line):
    return [c.strip() for c in line.strip().strip("|").split(" | ")]


def read(root, rel):
    try:
        with open(os.path.join(root, rel), encoding="utf-8") as f:
            return f.read()
    except FileNotFoundError:
        return None


def read_at(root, rev, rel):
    """Isi rel pada commit rev lewat `git show`; (None, pesan) bila tidak terbaca."""
    try:
        p = subprocess.run(["git", "-C", root, "show", f"{rev}:{rel}"], capture_output=True, text=True)
    except OSError as e:
        return None, str(e)
    if p.returncode != 0:
        return None, (p.stderr.strip().splitlines() or ["git show gagal"])[-1]
    return p.stdout, None


def section(text, heading_prefix, level="## "):
    """Isi bagian berjudul awalan heading_prefix sampai judul setingkat berikutnya."""
    out, inside = [], False
    for line in text.splitlines():
        if line.startswith(level) or (level == "### " and line.startswith("## ")):
            if inside:
                break
            inside = line.startswith(heading_prefix)
            continue
        if inside:
            out.append(line)
    return "\n".join(out)


def registry(stubs):
    rows, header = {}, None
    for line in stubs.splitlines():
        if line.startswith("| ID |"):
            header = cells(line)
        elif line.startswith("| S-") and header:
            c = cells(line)
            rows[c[0]] = dict(zip(header, c))
            rows[c[0]]["_last"] = c[-1]
    return rows


def adr_table(adr, title):
    out = {}
    for line in section(adr, "## " + title).splitlines():
        if line.startswith("| S-"):
            out[cells(line)[0]] = line
    return out


def check(root, mode_arg, stamp_rev=M4_STAMP_REV):
    errors, warnings = [], []
    report = read(root, "docs/m4/report.md")
    if report is None:
        return ["docs/m4/report.md tidak ada"], [], "?", {}
    m = re.search(r"^Status dokumen: (\S+)\s*$", report, re.M)
    declared = m.group(1) if m else None
    if declared not in MODES:
        errors.append(f"report.md: baris 'Status dokumen: <{'|'.join(MODES)}>' tidak ada atau tidak sah ({declared!r})")
    # Mode eksplisit hanya bisa memperketat status dokumen, tidak melonggarkannya; status tidak sah = final.
    mode = declared if declared in MODES else "final"
    if mode_arg != "auto" and MODES.index(mode_arg) > MODES.index(mode):
        mode = mode_arg
    soft = warnings if mode == "draf" else errors

    # 1. bagian wajib
    heads = [l for l in report.splitlines() if l.startswith("## ") or l.startswith("### ")]
    for s in SECTIONS + SUBSECTIONS:
        if not any(h.startswith(s) for h in heads):
            errors.append(f"report.md: bagian wajib tidak ada: {s!r}")

    stubs = read(root, "docs/stubs.md") or ""
    adr = read(root, "docs/adr/0003-stub-m1-melewati-m4.md") or ""
    devs = read(root, "docs/deviations.md") or ""
    errata = read(root, "docs/spec-errata.md") or ""
    claude = read(root, "CLAUDE.md") or ""
    bench = read(root, "docs/bench.md") or ""
    rows = registry(stubs)
    if not rows:
        errors.append("docs/stubs.md: registri kosong atau tanpa header '| ID |'")
    exc = adr_table(adr, "Pengecualian biaya bernama")
    bertahan = adr_table(adr, "Registri yang bertahan melewati M4")
    if not exc:
        errors.append("ADR 0003: tabel 'Pengecualian biaya bernama' kosong")
    expected = {
        "E-15": None,
        "E-21": {i for i, r in rows.items() if "Permanen (SPEC.md:" in r["_last"]},
        "U4a": {i for i, l in bertahan.items() if "U4a" in l},
        "U4b": {i for i, l in exc.items() if "U4b" in l},
    }

    # 2. status acceptance 3
    acc = section(report, "### Status acceptance 3", "### ")
    status = {}
    dep = {}
    for line in acc.splitlines():
        if line.startswith("| ") and cells(line)[0] in DECISIONS:
            c = cells(line)
            if len(c) < 3:
                errors.append(f"report.md: baris keputusan {c[0]} kurang dari tiga kolom")
                continue
            status[c[0]] = c[1]
            dep[c[0]] = c[2]
    for d in DECISIONS:
        if d not in status:
            errors.append(f"report.md: tabel 'Status acceptance 3' tanpa baris {d}")
    decided = {d for d, s in status.items() if s.lower().startswith("diputuskan user")}
    pending = [d for d in DECISIONS if d in status and d not in decided]
    gate2 = any(h.startswith(GATE2) for h in heads)
    if decided and not gate2:
        errors.append(f"report.md: {', '.join(sorted(decided))} berstatus 'diputuskan user' tanpa bagian {GATE2!r}")
    sm = re.search(r"^Status acceptance 3: \*\*(.+?)\*\*", acc, re.M)
    if not sm:
        errors.append("report.md: pernyataan 'Status acceptance 3: **...**' tidak ada")
    else:
        stmt = sm.group(1).strip()
        if not pending and len(status) == len(DECISIONS):
            if stmt != "lulus":
                errors.append(f"report.md: semua keputusan acceptance 3 sudah diputuskan user, pernyataan harus "
                              f"'lulus', bukan {stmt!r}")
        elif not stmt.startswith("lulus bersyarat"):
            errors.append(f"report.md: keputusan menunggu user ({', '.join(pending)}), pernyataan harus 'lulus "
                          f"bersyarat ...', bukan {stmt!r}")
        else:
            named = set(re.findall(r"E-15|E-21|U4a|U4b", stmt))
            if "U4a/U4b" in stmt:
                named |= {"U4a", "U4b"}
            for d in pending:
                if d not in named:
                    errors.append(f"report.md: pernyataan 'lulus bersyarat' tidak menyebut {d} yang masih menunggu")
            for d in named & decided:
                errors.append(f"report.md: pernyataan 'lulus bersyarat' menyebut {d} yang sudah diputuskan user")
    for d in pending:
        cell = dep.get(d, "")
        if d == "E-15":
            if not re.search(rf"\b{len(rows)} baris\b", cell):
                soft.append(f"report.md: baris yang bergantung pada E-15 harus menyebut '{len(rows)} baris' registri")
        else:
            got = set(STUB_ID.findall(cell))
            if got != expected[d]:
                errors.append(f"report.md: baris yang bergantung pada {d}: laporan {sorted(got)}, hitungan mesin "
                              f"{sorted(expected[d])}")
    # selaras dengan errata dan ADR
    for d in ("E-15", "E-21"):
        row = next((l for l in errata.splitlines() if l.startswith(f"| {d} |")), None)
        if row is None:
            errors.append(f"docs/spec-errata.md: baris {d} tidak ada")
        elif d in decided and re.search(r"menunggu", row, re.I):
            errors.append(f"report.md menyatakan {d} diputuskan user, tetapi docs/spec-errata.md masih 'menunggu'")
    if "U4b" in decided and any("menunggu Gate 2" in l for i, l in exc.items() if "U4b" in l):
        errors.append("report.md menyatakan U4b diputuskan user, tetapi ADR 0003 masih 'menunggu Gate 2'")

    # 3. angka registri. Sesudah Gate 2 (K-M5-5): registri dan status CLAUDE.md pada commit stempel M4.
    r_rows, r_exc, r_devs, r_claude, src = rows, exc, devs, claude, ""
    if gate2:
        src = f" (stempel M4 {stamp_rev})"
        at = {}
        for rel in STAMPED:
            text, err = read_at(root, stamp_rev, rel)
            if text is None:
                errors.append(f"{rel} pada stempel M4 {stamp_rev} tidak terbaca (git show): {err}")
            at[rel] = text or ""
        r_rows = registry(at["docs/stubs.md"])
        r_exc = adr_table(at["docs/adr/0003-stub-m1-melewati-m4.md"], "Pengecualian biaya bernama")
        r_devs = at["docs/deviations.md"]
        r_claude = at["CLAUDE.md"]
    kelas = {}
    for r in r_rows.values():
        kelas[r.get("Kelas", "?")] = kelas.get(r.get("Kelas", "?"), 0) + 1
    dev_ids = sorted(int(x) for x in re.findall(r"^\| DEV-(\d+) \|", r_devs, re.M))
    computed = {
        "baris": len(r_rows), "d4": kelas.get("D-4", 0), "diam": kelas.get("diam", 0),
        "d4diam": kelas.get("D-4+diam", 0), "exc": len(r_exc),
        "exc_m3": sum(1 for l in r_exc.values() if re.search(r"Usulan M3", l)),
        "exc_u4b": sum(1 for l in r_exc.values() if "U4b" in l), "dev": len(dev_ids),
        "devmax": dev_ids[-1] if dev_ids else 0,
    }
    am = re.search(r"^Angka registri: (\d+) baris stub \(D-4 (\d+), diam (\d+), D-4\+diam (\d+)\); (\d+) pengecualian "
                   r"biaya bernama \((\d+) asal M3, (\d+) U4b\); (\d+) baris DEV \(DEV-1\.\.DEV-(\d+)\b", report, re.M)
    if not am:
        errors.append("report.md: baris 'Angka registri: N baris stub (D-4 a, diam b, D-4+diam c); k pengecualian biaya "
                      "bernama (x asal M3, y U4b); n baris DEV (DEV-1..DEV-m; ...' tidak ada")
    else:
        keys = ["baris", "d4", "diam", "d4diam", "exc", "exc_m3", "exc_u4b", "dev", "devmax"]
        for k, v in zip(keys, am.groups()):
            if int(v) != computed[k]:
                soft.append(f"report.md 'Angka registri': {k} = {v}, hitungan mesin{src} {computed[k]}")
    r_st = section(r_claude, "## Status")
    if not r_st:
        errors.append(f"CLAUDE.md{src}: bagian '## Status' tidak ada")
    else:
        if not re.search(r"^- \*\*M4\*\*", r_st, re.M):
            errors.append(f"CLAUDE.md{src} Status: tanpa butir '- **M4**'")
        if "8023" not in r_claude:
            errors.append(f"CLAUDE.md{src}: port 8023 (proses B e2e-karat, KARAT_URL_B) tidak disebut")
        if "M3-D18" in r_st:
            errors.append(f"CLAUDE.md{src} Status: masih menyebut M3-D18 (kerja paralel M4: M4-D5, docs/m4/owners.tsv)")
        if f"DEV-1..{computed['devmax']}" not in r_st:
            soft.append(f"CLAUDE.md{src} Status: tidak menyebut DEV-1..{computed['devmax']}")
        if not re.search(rf"\b{computed['baris']} baris\b", r_st):
            soft.append(f"CLAUDE.md{src} Status: tidak menyebut registri {computed['baris']} baris")
    # Cek Gate 2 butir 9 atas CLAUDE.md working tree.
    st = section(claude, "## Status")

    # 4. path skenario dan angka basi
    for mm in SCEN.finditer(report):
        p = mm.group(1).rstrip("/")
        # Nama skenario tanpa titik; path upstream (`desk/search.py`) ditulis dengan awalan `frappe/` atau berekstensi.
        if "." in p:
            continue
        if not (os.path.isfile(os.path.join(root, "scenarios", p + ".yaml"))
                or os.path.isdir(os.path.join(root, "scenarios", p))):
            errors.append(f"report.md: skenario `{p}` tidak ada (scenarios/{p}.yaml)")
    for rel, text in (("docs/m4/report.md", report), ("docs/spec-errata.md", errata)):
        if "7 dari 17" in text:
            errors.append(f"{rel}: angka basi '7 dari 17' (review G4 D-5; pakai angka akhir handoff-wave4 bagian 6)")

    # 5. errata
    for e in ("E-16", "E-17", "E-18", "E-19", "E-20", "E-21"):
        row = next((l for l in errata.splitlines() if l.startswith(f"| {e} |")), None)
        if row is None:
            errors.append(f"docs/spec-errata.md: baris {e} tidak ada")
        elif e == "E-20" and not gate2 and not re.search(r"usulan, menunggu Gate 2", row):
            errors.append("docs/spec-errata.md: E-20 harus berstatus 'usulan, menunggu Gate 2' (K-G4-3) selama laporan "
                          f"belum punya bagian {GATE2!r}")

    # 6. putusan bench
    for label in ("Putusan throughput", "Putusan p99 getdoc", "Putusan memori idle"):
        line = next((l for l in bench.splitlines() if l.startswith(f"- **{label}**")), None)
        if line is None:
            errors.append(f"docs/bench.md: baris '- **{label}**' tidak ada")
            continue
        if mode == "draf":
            continue
        bdir = os.path.join(root, "docs/bench")
        tsvs = [f for f in os.listdir(bdir) if f.endswith(".tsv")] if os.path.isdir(bdir) else []
        ok = False
        for raw in re.findall(r"target/bench/([^/` ]+)/", line):
            core = STAMP.search(raw)
            if core and any(core.group(0) in f for f in tsvs):
                ok = True
        if not ok:
            errors.append(f"docs/bench.md: '{label}' tanpa stempel data mentah target/bench/<stempel>/ yang "
                          f"ringkasannya ada di docs/bench/")

    # 9. keputusan Gate 2
    if gate2:
        g2 = section(report, GATE2)
        if not re.search(r"^Diputuskan user \d{1,2} \S+ \d{4}\b", g2, re.M):
            errors.append(f"report.md {GATE2!r}: baris 'Diputuskan user <tanggal>.' tidak ada")
        g2rows = [l for l in g2.splitlines() if l.startswith("| ") and not l.startswith("| ---")]
        if len(g2rows) < 2:
            errors.append(f"report.md {GATE2!r}: tabel keputusan kosong")
        g2text = "\n".join(g2rows)
        for d in GATE2_IDS:
            if not re.search(rf"(?<![\w-]){re.escape(d)}\b", g2text):
                errors.append(f"report.md {GATE2!r}: tabel tidak menyebut {d}")
        for d in pending:
            errors.append(f"report.md: bagian {GATE2!r} ada, tetapi keputusan acceptance 3 {d} belum 'diputuskan user'")
        for line in section(report, "## 11. Keputusan user yang menunggu").splitlines():
            if line.startswith("| ") and not line.startswith("| ---") and not line.startswith("| Butir"):
                c = cells(line)
                if not c[-1].lower().startswith("diputuskan user"):
                    errors.append(f"report.md bagian 11: sel status {c[0]!r} tidak berawalan 'diputuskan user' "
                                  f"padahal bagian {GATE2!r} ada")
        for e in GATE2_ERRATA:
            row = next((l for l in errata.splitlines() if l.startswith(f"| {e} |")), None)
            if row is None:
                errors.append(f"docs/spec-errata.md: baris {e} tidak ada")
            elif "diterima user" not in row or PENDING.search(row):
                errors.append(f"docs/spec-errata.md: {e} harus berstatus 'diterima user' (tanpa 'menunggu ...') "
                              f"sesudah Gate 2")
        for i, line in exc.items():
            if "menunggu Gate 2" in line:
                errors.append(f"ADR 0003 'Pengecualian biaya bernama': {i} masih 'menunggu Gate 2' sesudah Gate 2")
        if re.search(r"menunggu keputusan Gate 2", st or "", re.I):
            errors.append("CLAUDE.md Status: masih 'menunggu keputusan Gate 2' padahal laporan memuat keputusan Gate 2")

    # 8. isian
    counts = {}
    for rel in SCANNED:
        text = read(root, rel)
        if text is None:
            if rel != "docs/m4/handoff-keputusan.md":
                errors.append(f"{rel} tidak ada")
            continue
        for pm in PLACEHOLDER.finditer(text):
            cat = pm.group(1)
            counts[cat] = counts.get(cat, 0) + 1
            if cat not in CATEGORIES:
                errors.append(f"{rel}: kategori isian tidak dikenal {cat!r}: {pm.group(0)}")
            elif cat not in ALLOWED[mode]:
                errors.append(f"{rel}: isian belum terisi di mode {mode}: {pm.group(0)}")
        if re.search(r"\{\{diisi S18b(?!:[a-z0-9]+:)", text):
            errors.append(f"{rel}: isian S18b tanpa format '{{{{diisi S18b:<kategori>: ...}}}}'")
    return errors, warnings, mode, counts


def run(root, mode_arg, stamp_rev=M4_STAMP_REV):
    errors, warnings, mode, counts = check(root, mode_arg, stamp_rev)
    for w in warnings:
        print(f"PERINGATAN: {w}", file=sys.stderr)
    for e in errors:
        print(f"GAGAL: {e}", file=sys.stderr)
    n = sum(counts.values())
    rinci = ", ".join(f"{k} {v}" for k, v in sorted(counts.items())) or "-"
    verdict = "LULUS" if not errors else f"GAGAL ({len(errors)} galat)"
    print(f"check-m4-docs: mode {mode}, {n} isian S18b ({rinci}), {len(warnings)} peringatan, {verdict}")
    return 0 if not errors else 1


# ---------------------------------------------------------------------------------------------------------------------
# Uji negatif (--self-test): dokumen palsu minimal di direktori sementara.
FAKE = {
    "docs/stubs.md": """# Stub

| ID | Lokasi kode | Perilaku | Guard | Kelas | Dihapus di |
| --- | --- | --- | --- | --- | --- |
| S-WWW-02 | a | b | c | D-4 | Permanen (SPEC.md:74) |
| S-WWW-12 | a | b | c | D-4 | Permanen (SPEC.md:74) |
| S-QUERY-05 | a | b | c | D-4 | pengecualian biaya bernama |
| S-DOC-13 | a | b | c | D-4 | pengecualian biaya bernama |
| S-META-02 | a | b | c | diam | M5 (`SPEC.md:369`) |
""",
    "docs/adr/0003-stub-m1-melewati-m4.md": """# ADR 0003

## Registri yang bertahan melewati M4

| ID | Jangkar SPEC | Kelas guard | Bukti dan status |
| --- | --- | --- | --- |
| S-WWW-02 | - | D-4 | Status gel. 3: footer di-port (U4a) |
| S-WWW-04 | - | D-4 | Status gel. 3: baris dihapus G3 (U4a) |
| S-META-02 | x | diam | y |

## Pengecualian biaya bernama

| ID | Isi | Alasan biaya | Status |
| --- | --- | --- | --- |
| S-DOC-13 | Phone | x | Usulan M3, menunggu Gate 2 |
| S-QUERY-05 | dateutil | x | Usulan M4 (U4b), menunggu Gate 2 |

## Akibat
""",
    "docs/deviations.md": "| ID | Deviasi | Alasan | Sejak |\n| --- | --- | --- | --- |\n| DEV-1 | a | b | M1 |\n"
                          "| DEV-3 | a | b | M4 |\n",
    "docs/spec-errata.md": "".join(f"| {e} | x | y | z | w | menunggu keputusan user |\n" for e in
                                   ("E-14", "E-15", "E-16", "E-17", "E-18", "E-19", "E-21"))
                           + "| E-20 | NFR-2 | x | y | z | usulan, menunggu Gate 2 |\n",
    "CLAUDE.md": "# C\n\n## Status\n\n- **M4** menunggu keputusan Gate 2; registri 5 baris; DEV-1..3; port 8023.\n\n"
                 "## Perintah\n",
    "CHANGELOG.md": "# Changelog\n\n### M4\n- {{diisi S18b:stempel: tiga run}}\n",
    "docs/upstream-map.md": "# Peta\n",
    "docs/bench.md": "# Bench\n\n## 9. Putusan NFR-2 (Gate 2)\n\n"
                     "- **Putusan throughput**: {{diisi S18b:bench: T1}} (`target/bench/s18-20261213T000000Z/`)\n"
                     "- **Putusan p99 getdoc**: lulus (`target/bench/s18-20261213T000000Z/`)\n"
                     "- **Putusan memori idle**: lulus (`target/bench/s18-20261213T000000Z/`)\n",
    "docs/bench/s18-20261213T000000Z.tsv": "titik\tc\n",
    "scenarios/desk/viewers_info.yaml": "name: x\n",
    "scenarios/desk/limited/realtime_doc.yaml": "name: x\n",
}
REPORT = """# M4

Status dokumen: {mode}

## 1. Ringkasan dan rekomendasi

### Rekomendasi

Lanjut.

## 2. Acceptance M4 dan DoD

2c: `desk/viewers_info`, `desk/limited/realtime_doc#30`, `desk/limited/*`.

### Status acceptance 3

Status acceptance 3: **{stmt}**

| Keputusan | Status | Baris yang bergantung |
| --- | --- | --- |
| E-15 | {s15} | semua 5 baris registri |
| E-21 | {s21} | {e21} |
| U4a | {s4a} | S-WWW-02, S-WWW-04 |
| U4b | {s4b} | {u4b} |

## 3. Kecepatan aktual

{{{{diisi S18b:stempel: jam aktif sampai titik potong}}}}

## 4. Biaya
## 5. Performa (NFR-2)

{bench}

## 6. Deviasi, errata, dan stub

Angka registri: {angka}.

## 7. Mutu
## 8. Waktu CI
## 9. Beda dari SPEC
## 10. Risiko dan batas yang diketahui
## 11. Keputusan user yang menunggu
{s11}
## 12. Tindakan manual user
## 13. Stempel penutupan
{extra}
"""
GOOD = dict(mode="draf", stmt="lulus bersyarat E-15, E-21, dan U4a/U4b", s15="menunggu user",
            s21="menunggu user", s4a="menunggu user (diterapkan ORCH atas delegasi)", s4b="menunggu user",
            e21="S-WWW-02, S-WWW-12", u4b="S-QUERY-05", bench="Angka bench resmi diisi S18b.",
            angka="5 baris stub (D-4 4, diam 1, D-4+diam 0); 2 pengecualian biaya bernama (1 asal M3, 1 U4b); "
                  "2 baris DEV (DEV-1..DEV-3; DEV-2 tidak dipakai)", extra="", s11="")
# Keadaan sah sesudah Gate 2 (13 Des 2026): bagian 14, keempat keputusan acceptance 3 diputuskan user, sel bagian 11
# diputuskan user, errata E-14..E-21 diterima user, ADR 0003 tanpa "menunggu Gate 2", CLAUDE.md tanpa "menunggu
# keputusan Gate 2".
SEC14 = """
## 14. Keputusan Gate 2

Diputuskan user 13 Desember 2026.

| # | Keputusan | Oleh | Isi |
| --- | --- | --- | --- |
| 1 | Lanjut ke M5 | User | Ya |
| 2 | E-14, E-15 | User | Diterima |
| 3 | E-16..E-19, E-21 | User | Diterima |
| 4 | E-20 (NFR-2) | User | Diterima |
| 5 | U4a | User | Dikonfirmasi |
| 6 | Pengecualian (U4b) | User | Disetujui |
"""
S11_DONE = """
| Butir | Isi | Usulan / status |
| --- | --- | --- |
| E-20 | NFR-2 | diputuskan user 13 Des 2026 (Gate 2): diterima. Semula: usulan, menunggu Gate 2 |
| Push | Push | diputuskan user 13 Des 2026 (Gate 2): dilakukan. Semula: menunggu user |
"""
D = "diputuskan user 13 Des 2026 (Gate 2)"
G2_ERRATA = "".join(f"| {e} | x | y | z | w | Status: diterima user 13 Des 2026 (Gate 2) |\n" for e in
                    ("E-14", "E-15", "E-16", "E-17", "E-18", "E-19", "E-20", "E-21"))
G2_FILES = {
    "docs/spec-errata.md": G2_ERRATA,
    "docs/adr/0003-stub-m1-melewati-m4.md": FAKE["docs/adr/0003-stub-m1-melewati-m4.md"].replace(
        "menunggu Gate 2", "disetujui Gate 2 (13 Des 2026)"),
    "CLAUDE.md": FAKE["CLAUDE.md"].replace("menunggu keputusan Gate 2", "Gate 2 diputuskan 13 Des 2026"),
}
G2_KW = dict(stmt="lulus", s15=D, s21=D, s4a=D, s4b=D, s11=S11_DONE, extra=SEC14)


def self_test(script):
    cases = []

    def case(name, want_rc, cli="auto", files=None, **kw):
        cases.append((name, want_rc, cli, files or {}, kw))

    final_bench = FAKE["docs/bench.md"].replace("{{diisi S18b:bench: T1}}", "5,9x")
    final_files = {"docs/bench.md": final_bench, "CHANGELOG.md": "# Changelog\n\n### M4\n- tiga run\n"}
    final_kw = dict(mode="final")
    case("draf sah", 0)
    case("draf sah dengan --mode final ditolak (isian)", 1, cli="final")
    case("final sah dengan --mode draf tetap final", 0, cli="draf", files=final_files, mode="final")
    case("final sah", 0, files=final_files, **final_kw)
    case("final: isian stempel tersisa", 1, files={"docs/bench.md": final_bench}, **final_kw)
    case("pra-stempel: hanya isian stempel", 0, files={"docs/bench.md": final_bench}, mode="pra-stempel")
    case("pra-stempel: isian bench tersisa", 1, mode="pra-stempel")
    case("status dokumen tidak sah", 1, mode="selesai")
    case("lulus padahal keputusan menunggu", 1, stmt="lulus")
    case("lulus bersyarat tanpa E-21", 1, stmt="lulus bersyarat E-15 dan U4a/U4b")
    case("Gate 2 sah: semua diputuskan user, bagian 14, dan lulus", 0, files=G2_FILES, **G2_KW)
    case("Gate 2 sah di mode final", 0, files=dict(G2_FILES, **final_files), **dict(G2_KW, mode="final"))
    case("diputuskan user tanpa bagian 14", 1, files=G2_FILES, **dict(G2_KW, extra=""))
    case("Gate 2 tetapi pernyataan lulus bersyarat", 1, files=G2_FILES, **dict(G2_KW, stmt="lulus bersyarat E-15"))
    case("bagian 14 tanpa baris tanggal", 1, files=G2_FILES,
         **dict(G2_KW, extra=SEC14.replace("Diputuskan user 13 Desember 2026.", "Diputuskan nanti.")))
    case("bagian 14 tanpa E-20 di tabel", 1, files=G2_FILES,
         **dict(G2_KW, extra=SEC14.replace("| 4 | E-20 (NFR-2) | User | Diterima |\n", "")))
    case("bagian 14 tetapi U4b masih menunggu", 1, files=G2_FILES,
         **dict(G2_KW, stmt="lulus bersyarat U4b", s4b="menunggu user"))
    case("bagian 14 tetapi E-20 masih usulan", 1, files=dict(G2_FILES, **{"docs/spec-errata.md": G2_ERRATA.replace(
        "| E-20 | x | y | z | w | Status: diterima user 13 Des 2026 (Gate 2) |",
        "| E-20 | x | y | z | w | usulan, menunggu Gate 2 |")}), **G2_KW)
    case("bagian 14 tetapi E-16 masih menunggu", 1, files=dict(G2_FILES, **{"docs/spec-errata.md": G2_ERRATA.replace(
        "| E-16 | x | y | z | w | Status: diterima user 13 Des 2026 (Gate 2) |",
        "| E-16 | x | y | z | w | diterima user; usulan, menunggu Gate 2 |")}), **G2_KW)
    case("bagian 14 tetapi errata tanpa E-14", 1, files=dict(G2_FILES, **{"docs/spec-errata.md": G2_ERRATA.replace(
        "| E-14 | x | y | z | w | Status: diterima user 13 Des 2026 (Gate 2) |\n", "")}), **G2_KW)
    case("bagian 14 tetapi sel bagian 11 masih menunggu", 1, files=G2_FILES,
         **dict(G2_KW, s11=S11_DONE.replace("diputuskan user 13 Des 2026 (Gate 2): dilakukan. Semula: menunggu user",
                                            "Menunggu user")))
    case("bagian 14 tetapi pengecualian M3 ADR masih menunggu Gate 2", 1, files=dict(G2_FILES, **{
        "docs/adr/0003-stub-m1-melewati-m4.md": FAKE["docs/adr/0003-stub-m1-melewati-m4.md"].replace(
            "Usulan M4 (U4b), menunggu Gate 2", "Usulan M4 (U4b), disetujui Gate 2 (13 Des 2026)")}), **G2_KW)
    case("bagian 14 tetapi CLAUDE.md masih menunggu keputusan Gate 2", 1,
         files=dict(G2_FILES, **{"CLAUDE.md": FAKE["CLAUDE.md"]}), **G2_KW)
    case("E-20 diterima tanpa bagian 14", 1, files={"docs/spec-errata.md": FAKE["docs/spec-errata.md"].replace(
        "usulan, menunggu Gate 2", "Status: diterima user 13 Des 2026 (Gate 2)")})
    case("semua diputuskan user tetapi lulus bersyarat", 1, s15="diputuskan user", s21="diputuskan user",
         s4a="diputuskan user", s4b="diputuskan user")
    case("E-15 diputuskan user tetapi errata masih menunggu", 1, stmt="lulus bersyarat E-21 dan U4a/U4b",
         s15="diputuskan user (14 Des 2026)")
    case("baris E-21 kurang", 1, e21="S-WWW-12")
    case("baris U4b kurang", 1, u4b="S-DOC-13")
    case("angka registri salah di final", 1, files=final_files, angka=GOOD["angka"].replace("5 baris", "6 baris"),
         **final_kw)
    case("angka registri salah di draf hanya peringatan", 0, angka=GOOD["angka"].replace("5 baris", "6 baris"))
    case("skenario fiktif", 1, extra="Lihat `desk/realtime/doc_viewers`.")
    case("angka basi 7 dari 17", 1, extra="5xx tiruan (7 dari 17 file desk/).")
    case("bagian wajib hilang", 1, extra="", drop="## 4. Biaya")
    case("bench final tanpa ringkasan stempel", 1, **final_kw,
         files=dict(final_files, **{"docs/bench/s18-20261213T000000Z.tsv": None}))
    case("CLAUDE.md masih M3-D18", 1, files={"CLAUDE.md": FAKE["CLAUDE.md"].replace("port 8023", "port 8023; M3-D18")})
    case("CLAUDE.md tanpa 8023", 1, files={"CLAUDE.md": FAKE["CLAUDE.md"].replace("port 8023", "port 8021")})
    case("E-20 bukan usulan", 1, files={"docs/spec-errata.md": FAKE["docs/spec-errata.md"].replace(
        "usulan, menunggu Gate 2", "diterima")})
    case("isian tanpa kategori", 1, extra="{{diisi S18b nanti}}")
    case("kategori isian tidak dikenal", 1, extra="{{diisi S18b:lain: x}}")
    # K-M5-5: sesudah Gate 2 angka registri dan status CLAUDE.md dibaca pada commit stempel M4 (git show), bukan working
    # tree. Stempel bawaan setiap kasus = isi working tree kasus itu; `stamp` menimpa berkas di commit stempel saja.
    m5_stubs = FAKE["docs/stubs.md"] + "| S-M5-01 | a | b | c | D-4 | M5 (`SPEC.md:369`) |\n"
    m5_devs = FAKE["docs/deviations.md"] + "| DEV-4 | a | b | M5 |\n"
    m5_claude = G2_FILES["CLAUDE.md"].replace("registri 5 baris; DEV-1..3", "registri 6 baris; DEV-1..4")
    m5_head = dict(G2_FILES, **final_files, **{"docs/stubs.md": m5_stubs, "docs/deviations.md": m5_devs,
                                               "CLAUDE.md": m5_claude})
    at_stamp = {rel: FAKE[rel] for rel in ("docs/stubs.md", "docs/deviations.md", "CLAUDE.md",
                                           "docs/adr/0003-stub-m1-melewati-m4.md")}
    g2_final = dict(G2_KW, mode="final")
    case("Gate 2: registri HEAD bertambah baris M5, angka dari stempel cocok", 0, files=m5_head, stamp=at_stamp,
         **g2_final)
    case("Gate 2: registri HEAD bertambah baris M5 dan stempel = HEAD", 1, files=m5_head, **g2_final)
    case("Gate 2: baris stub stempel tidak cocok dengan laporan", 1, files=m5_head,
         stamp=dict(at_stamp, **{"docs/stubs.md": m5_stubs}), **g2_final)
    case("Gate 2: nomor DEV tertinggi stempel tidak cocok", 1, files=m5_head,
         stamp=dict(at_stamp, **{"docs/deviations.md": m5_devs}), **g2_final)
    case("Gate 2: CLAUDE.md stempel tanpa DEV-1..3", 1, files=m5_head,
         stamp=dict(at_stamp, **{"CLAUDE.md": FAKE["CLAUDE.md"].replace("DEV-1..3", "DEV-1..2")}), **g2_final)
    case("Gate 2: CLAUDE.md stempel tanpa butir M4", 1, files=m5_head,
         stamp=dict(at_stamp, **{"CLAUDE.md": FAKE["CLAUDE.md"].replace("- **M4** ", "- M4 ")}), **g2_final)
    case("Gate 2: CLAUDE.md stempel tanpa port 8023", 1, files=m5_head,
         stamp=dict(at_stamp, **{"CLAUDE.md": FAKE["CLAUDE.md"].replace("port 8023", "port 8021")}), **g2_final)
    case("Gate 2: commit stempel tidak terbaca", 1, files=m5_head, stamp=at_stamp, stamp_rev="0123abc", **g2_final)
    case("Gate 2: CLAUDE.md HEAD masih menunggu keputusan Gate 2 walau stempel sah", 1,
         files=dict(m5_head, **{"CLAUDE.md": m5_claude.replace("Gate 2 diputuskan 13 Des 2026",
                                                               "menunggu keputusan Gate 2")}), stamp=at_stamp,
         **g2_final)
    case("tanpa bagian 14: registri working tree tetap dinilai walau stempel cocok", 1,
         files=dict(final_files, **{"docs/stubs.md": m5_stubs}), stamp={"docs/stubs.md": FAKE["docs/stubs.md"]},
         **final_kw)

    def write_tree(tmp, tree):
        for rel, text in tree.items():
            path = os.path.join(tmp, rel)
            if text is None:
                if os.path.exists(path):
                    os.remove(path)
                continue
            os.makedirs(os.path.dirname(path), exist_ok=True)
            with open(path, "w", encoding="utf-8") as f:
                f.write(text)

    git = ["git", "-c", "user.name=uji", "-c", "user.email=uji@example.invalid", "-c", "commit.gpgsign=false",
           "-c", "core.hooksPath=/dev/null"]
    fails = 0
    for name, want_rc, cli, files, kw in cases:
        with tempfile.TemporaryDirectory() as tmp:
            merged = dict(FAKE)
            merged.update(files)
            # Commit stempel: isi working tree kasus, ditimpa `stamp`; lalu working tree ditulis ulang.
            write_tree(tmp, dict(merged, **kw.get("stamp", {})))
            for argv in (["init", "-q"], ["add", "-A"], ["commit", "-q", "-m", "stempel"]):
                subprocess.run(git + ["-C", tmp] + argv, check=True, capture_output=True)
            rev = subprocess.run(git + ["-C", tmp, "rev-parse", "HEAD"], check=True, capture_output=True,
                                 text=True).stdout.strip()
            write_tree(tmp, merged)
            params = dict(GOOD)
            params.update({k: v for k, v in kw.items() if k in GOOD})
            rep = REPORT.format(**params)
            if params["mode"] == "final":
                rep = rep.replace("{{diisi S18b:stempel: jam aktif sampai titik potong}}", "24,5 jam")
            if "drop" in kw:
                rep = rep.replace(kw["drop"] + "\n", "")
            os.makedirs(os.path.join(tmp, "docs/m4"), exist_ok=True)
            with open(os.path.join(tmp, "docs/m4/report.md"), "w", encoding="utf-8") as f:
                f.write(rep)
            argv = ["bash", script, "--root", tmp, "--stamp-rev", kw.get("stamp_rev", rev)]
            argv += ["--mode", cli] if cli != "auto" else []
            p = subprocess.run(argv, capture_output=True, text=True, env=dict(os.environ, CHECK_M4_DOCS_SELF_TEST="1"))
            if os.environ.get("CHECK_M4_DOCS_VERBOSE") == "1":
                print(f"--- {name}: rc {p.returncode}\n{p.stderr}{p.stdout}", file=sys.stderr)
            if p.returncode != want_rc:
                fails += 1
                print(f"GAGAL: {name}: rc {p.returncode}, harap {want_rc}\n{p.stderr}{p.stdout}", file=sys.stderr)
    # Review G1 B11: --stamp-rev di luar --self-test (tanpa CHECK_M4_DOCS_SELF_TEST=1) ditolak kode 2.
    env = {k: v for k, v in os.environ.items() if k != "CHECK_M4_DOCS_SELF_TEST"}
    with tempfile.TemporaryDirectory() as tmp:
        p = subprocess.run(["bash", script, "--root", tmp, "--stamp-rev", "0123abc"], capture_output=True,
                           text=True, env=env)
    total = len(cases) + 1
    if p.returncode != 2 or "hanya untuk --self-test" not in p.stderr:
        fails += 1
        print(f"GAGAL: --stamp-rev di luar --self-test: rc {p.returncode}, harap 2\n{p.stderr}{p.stdout}",
              file=sys.stderr)
    print(f"check-m4-docs --self-test: {total - fails} lulus, {fails} gagal")
    return 1 if fails else 0


def main(argv):
    if argv and argv[0] == "--self-test":
        return self_test(argv[1])
    root, mode, stamp_rev = None, "auto", M4_STAMP_REV
    i = 0
    while i < len(argv):
        if argv[i] == "--root":
            root = argv[i + 1]
            i += 2
        elif argv[i] == "--stamp-rev":
            stamp_rev = argv[i + 1]
            i += 2
        elif argv[i] == "--mode":
            mode = argv[i + 1]
            i += 2
        else:
            print(f"argumen tidak dikenal: {argv[i]}", file=sys.stderr)
            return 2
    if mode not in MODES + ("auto",):
        print(f"mode tidak dikenal: {mode}", file=sys.stderr)
        return 2
    return run(root, mode, stamp_rev)


sys.exit(main(sys.argv[1:]))
