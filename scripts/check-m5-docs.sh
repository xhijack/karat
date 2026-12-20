#!/usr/bin/env bash
# Pemeriksa dokumen penutupan M5 (docs/m5/plan.md M5-D23 a, M5-D3, bagian 11; docs/m5/decisions.md K-M5-60). Dipanggil
# tahap `rust` scripts/ci.sh bila KARAT_MILESTONE >= M5 (sesudah `--self-test`); `check-m4-docs.sh` tetap jalan.
#
#   scripts/check-m5-docs.sh [--mode auto|kerangka|draf|pra-stempel|final] [--final] [--root DIR]
#                            [--history FILE]   (--history hanya untuk --self-test, yang mengisi
#                                               CHECK_M5_DOCS_SELF_TEST=1; di luar itu ditolak kode 2, pola review G1
#                                               B11; bawaan <root>/target/ci/history.tsv)
#   scripts/check-m5-docs.sh --self-test        uji negatif: dokumen palsu harus ditolak, dokumen sah diterima
#                                               (CHECK_M5_DOCS_VERBOSE=1 mencetak keluaran setiap kasus)
#
# Mode (bawaan `auto`):
#   kerangka     docs/m5/report.md belum ada. Dulu (gladi G4, M5-D3) mode ini menjalankan pemeriksaan yang sudah bisa
#                jalan dengan sisanya PERINGATAN; sejak S26b (M5-D23 a: mode final terpasang, laporan sudah melewati
#                status pra-stempel/final) mode ini SELALU GAGAL, juga lewat `--mode kerangka`: laporan wajib ada.
#                Pemeriksaan lain tetap dijalankan supaya keluarannya lengkap (soft = peringatan seperti draf).
#   draf         nilai baris `Status dokumen: draf` di laporan: isian `{{diisi S26b:<kategori>: ...}}` boleh tersisa;
#                selisih angka registri/DEV, CHANGELOG, deps, notice, CLAUDE.md, dan putusan bench hanya PERINGATAN.
#   pra-stempel  untuk tiga run penutupan S26b: hanya isian kategori `stempel` yang boleh tersisa; semua tegas.
#   final        tanpa isian; `--final` = `--mode final`. Tambahan: bagian 13 laporan dicocokkan dengan
#                target/ci/history.tsv (tiga run full M5 berturut-turut untuk rev yang sama, masing-masing `total ok`
#                <= 3.300 detik (55 menit, K-M5-60), tanpa `rust:uji-db dilewati`, semua baris `acceptance:*` `ok`;
#                untuk setiap acceptance di scripts/ci-acceptance-map.tsv: jenis `spec` wajib punya baris `ok oracle`
#                DAN `ok karat` bergerbang, jenis `log` wajib punya baris log (G4A-5, K-M5-78); baris
#                `penjaga:tengah-malam` ada dan semuanya `ok` (override ditolak, K-M5-74; permintaan G4-fix-h); baris
#                `rust:check-m5-docs` bukan kerangka dan LULUS; S26b (K-M5-82 c, permintaan G4-fix-h): baris
#                `penjaga:tengah-malam override`, `pembersih:oracle-cache override` (DIFFTEST_ORACLE_CACHE_CLEAR=0), dan
#                `GAGAL batas-waktu` ditolak dengan pesan sendiri; run ber-`total harus diulang` (penjaga tengah malam
#                menolak mulai) atau `total tidak-sah` (override) bukan run penutupan: ditolak bila distempel dan tidak
#                dihitung saat memeriksa "berturut-turut" (run GAGAL tetap memutus urutan)), dan M5-D23 c dijalankan
#                sungguhan (G4A-4, K-M5-78):
#                `git diff --name-only <rev_ci> HEAD` di <root> (rev_ci leluhur HEAD) hanya menyentuh `docs/`,
#                `CHANGELOG.md`, `CLAUDE.md`, dan sama persis dengan daftar path ber-backtick di butir
#                `- \`git diff --name-only ...\`` bagian 13.
# Mode eksplisit hanya bisa memperketat status dokumen, tidak melonggarkannya; status tidak sah = final.
# Kategori isian: `bench` (bench resmi S26b), `gelombang5` (gabungan handoff gelombang 5), `stempel` (commit stempel).
#
# Yang diperiksa (galat di semua mode kecuali disebut lain):
#  1. docs/m5/report.md (bukan kerangka): baris `Status dokumen`, bagian wajib (pola docs/m4/report.md: ringkasan dan
#     rekomendasi, acceptance, kecepatan, biaya, performa, deviasi, mutu, waktu CI, beda dari SPEC, risiko, keputusan
#     user yang menunggu, tindakan manual, stempel), subbagian "Rekomendasi" dan "Status acceptance M5".
#  2. Tabel "Status acceptance M5": baris 1-5, status `lulus ...` atau `gagal ...`. Selama sel status U8
#     docs/m5/decisions.md masih "ditunggu"/"menunggu" (M5-D23 a), status acceptance 2, 3, dan 5 yang lulus wajib
#     berawalan "lulus menurut tafsir U8 b–d, menunggu user"; sesudah U8 diputuskan, frasa "menunggu user" ditolak.
#     Acceptance 4 yang lulus menyebut E-22 (tag di sidebar, U8 a).
#  3. Baris `Angka registri: N baris stub (D-4 a, diam b, D-4+diam c); k pengecualian biaya bernama; n baris DEV
#     (DEV-1..DEV-m` = hitungan docs/stubs.md, ADR 0003 (k = baris AKTIF tabel "Pengecualian biaya bernama", tanpa
#     baris bertanda "baris dihapus", sama dengan stub_registry.rs `bertanda_dihapus`; G4A-3, K-M5-78),
#     docs/deviations.md; baris `Gerbang registri M5: X baris
#     bertoken <= M5, Y baris aturan 7b` = hitungan mesin (token `\bM\d\b(?!-D)` <= 5 di kolom "Dihapus di"; aturan 7b
#     dengan tabel `MILESTONE_BUTIR` dan `SPEC_SAH` yang diurai dari crates/karat-cli/tests/stub_registry.rs, satu
#     sumber dengan uji gerbang). Di pra-stempel/final X dan Y wajib 0 (DoD: tanpa baris ber-"Dihapus di" <= M5).
#     Laporan bagian 8 menyebut anggaran "55 menit" (K-M5-60).
#  4. Path skenario ber-backtick di laporan ada di scenarios/.
#  5. docs/spec-errata.md memuat E-22 (U8 a, ditulis S26).
#  6. docs/bench.md: baris `- **Putusan M5 throughput**`, `- **Putusan M5 p99 getdoc**`, `- **Putusan M5 memori**`
#     (prefiks beda dari bagian 10 M4, handoff-s25); di pra-stempel/final masing-masing menyebut stempel
#     `target/bench/<stempel>/` yang ringkasannya ada di docs/bench/*<stempel>*.tsv.
#  7. CLAUDE.md bagian Status: butir `- **M5**` (galat semua mode); jumlah baris registri dan `DEV-1..<tertinggi>`
#     (peringatan di kerangka/draf).
#  8. ADR 0003: bagian aturan umum K-M5-52; baris S-DOC-21 di tabel "Pengecualian biaya bernama" berstatus
#     "Disetujui user" (U4 a, K-M5-42); tabel itu tanpa "menunggu Gate 2".
#  9. DoD dokumen gaps G8: docs/upstream-map.md memuat path upstream daftar G8 (galat semua mode); CHANGELOG.md
#     bagian M5 memuat setiap ID FR M5 (FR-DESK-7..9, FR-DB-8, FR-JOB-1..3, FR-AUTH-6/7, FR-CLI-1, FR-CLI-5/9/10);
#     docs/deps.md memuat rpassword, fancy-regex, zxcvbn, pytz, mariadb-dump, `mariadb`, `tar`, gpg;
#     THIRD_PARTY_NOTICES.md punya bagian zxcvbn, croniter, markdown2, pytz, python-dateutil, sqlparse dan tanpa
#     kalimat "masih menunggu S23" (notice ADR 0006).
# 10. Isian `{{diisi S26b:...}}` di laporan dan dokumen penutupan menurut mode (format salah = galat).
# Baris terakhir keluaran: ringkasan satu baris `check-m5-docs: mode <mode>, ...` (scripts/ci.sh mencatat sisanya
# sesudah "mode " di target/ci/history.tsv sebagai `rust:check-m5-docs <mode>, ...`).
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/.." && pwd)"

if [ "${1:-}" = --self-test ]; then
  exec python3 -I - --self-test "$here/check-m5-docs.sh" <<<"$(sed -n '/^# ===== PYTHON =====$/,$p' "$0" | tail -n +2)"
fi
args=()
while [ $# -gt 0 ]; do
  case "$1" in
    --root) root="$2"; shift 2 ;;
    --mode) args+=(--mode "$2"); shift 2 ;;
    --final) args+=(--mode final); shift ;;
    --history)
      # Pola review G1 B11 (check-m4-docs.sh --stamp-rev): sumber stempel CI hanya boleh diganti uji --self-test,
      # supaya pemeriksaan --final di ci.sh tidak bisa diarahkan ke riwayat lain.
      if [ "${CHECK_M5_DOCS_SELF_TEST:-}" != 1 ]; then
        echo "check-m5-docs: --history hanya untuk --self-test" >&2
        exit 2
      fi
      args+=(--history "$2"); shift 2 ;;
    *) echo "check-m5-docs: argumen tidak dikenal: $1" >&2; exit 2 ;;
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

PLACEHOLDER = re.compile(r"\{\{diisi S26b:([a-z0-9]+):[^}]*\}\}")
CATEGORIES = ("bench", "gelombang5", "stempel")
MODES = ("kerangka", "draf", "pra-stempel", "final")
REPORT_MODES = ("draf", "pra-stempel", "final")
ALLOWED = {"kerangka": set(CATEGORIES), "draf": set(CATEGORIES), "pra-stempel": {"stempel"}, "final": set()}
REPORT = "docs/m5/report.md"
SECTIONS = [
    "## 1. Ringkasan dan rekomendasi",
    "## 2. Acceptance M5 dan DoD",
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
SUBSECTIONS = ["### Rekomendasi", "### Status acceptance M5"]
U8_STMT = "lulus menurut tafsir U8 b–d, menunggu user"
U8_ACC = ("2", "3", "5")
FR_M5 = ("FR-DESK-7", "FR-DESK-8", "FR-DESK-9", "FR-DB-8", "FR-JOB-1", "FR-JOB-2", "FR-JOB-3", "FR-AUTH-6",
         "FR-AUTH-7", "FR-CLI-1", "FR-CLI-5", "FR-CLI-9", "FR-CLI-10")
# gaps G8 (docs/m5/gaps.md): path upstream yang wajib punya baris di docs/upstream-map.md.
G8_UPSTREAM = ("frappe/desk/form/assign_to.py", "frappe/desk/doctype/tag", "frappe/share.py", "frappe/custom/doctype/",
               "frappe/database/schema.py", "frappe/utils/background_jobs.py", "frappe/utils/scheduler.py",
               "frappe/commands/site.py", "frappe/utils/backups.py", "LoginAttemptTracker")
G8_DEPS = ("rpassword", "fancy-regex", "zxcvbn", "pytz", "mariadb-dump", "`mariadb`", "`tar`", "gpg")
NOTICES = ("zxcvbn", "croniter", "markdown2", "pytz", "python-dateutil", "sqlparse")
BENCH = ("Putusan M5 throughput", "Putusan M5 p99 getdoc", "Putusan M5 memori")
SCANNED = [
    REPORT,
    "docs/bench.md",
    "CHANGELOG.md",
    "CLAUDE.md",
    "docs/spec-errata.md",
    "docs/upstream-map.md",
    "docs/deps.md",
    "docs/adr/0003-stub-m1-melewati-m4.md",
    "THIRD_PARTY_NOTICES.md",
]
SCEN = re.compile(r"`((?:desk|read|write|auth|www)/[A-Za-z0-9_./-]+?)(#\d+)?`")
STAMP = re.compile(r"\b\d{8}T\d{6}Z\b")
TOKEN = re.compile(r"(?<![\w])M(\d)(?![\w])(?!-D)")
BUDGET_S = 3300  # K-M5-60: 55 menit per run gerbang M5
GATE = 5
STUB_REGISTRY = "crates/karat-cli/tests/stub_registry.rs"
D12 = "docs/m1/decisions.md:"


def cells(line):
    return [c.strip() for c in line.strip().strip("|").split(" | ")]


def read(root, rel):
    try:
        with open(os.path.join(root, rel), encoding="utf-8") as f:
            return f.read()
    except FileNotFoundError:
        return None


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


def removed_row(line):
    """Baris tabel ADR bertanda "baris dihapus" (padanan stub_registry.rs `bertanda_dihapus`; G4A-3, K-M5-78)."""
    return "baris dihapus" in line.lower()


# ---------------------------------------------------------------------------------------------------------------------
# Aturan 6 dan 7b (padanan crates/karat-cli/tests/stub_registry.rs: milestone_tokens, rujukan, rujukan_sah,
# butir_rujukan, langgar_7b). Tabel diurai dari berkas uji itu supaya tidak ada salinan kedua.
def parse_rule_tables(src):
    """(MILESTONE_BUTIR [(a, b, m|'P'|'K')], SPEC_SAH [(a, b)]) dari source stub_registry.rs; None bila tak terbaca."""
    mb = re.search(r"const MILESTONE_BUTIR: &\[\(u32, u32, Butir\)\] = &\[(.*?)\n\];", src, re.S)
    ss = re.search(r"const SPEC_SAH: &\[Rentang\] = &\[(.*?)\n\];", src, re.S)
    if not mb or not ss:
        return None
    butir = []
    for a, b, kind, m in re.findall(r"\((\d+), (\d+), Butir::(Milestone\((\d+)\)|Permanen|Kepala)\)", mb.group(1)):
        butir.append((int(a), int(b), int(m) if m else ("P" if kind == "Permanen" else "K")))
    sah = [(int(a), int(b)) for a, b in re.findall(r"dari: (\d+),\s*sampai: (\d+),", ss.group(1))]
    if not butir or not sah:
        return None
    return butir, sah


def refs(cell):
    """Rujukan SPEC (a, b) di sel "Dihapus di": `SPEC.md:a`, `a-b`, `a/b`, dan lanjutan `` `:a` ``."""
    out = []

    def take(rest):
        while True:
            m = re.match(r"(\d+)(?:-(\d+))?", rest)
            if not m:
                return
            a = int(m.group(1))
            b = int(m.group(2)) if m.group(2) else a
            out.append((a, b))
            rest = rest[m.end():]
            if not rest.startswith("/"):
                return
            rest = rest[1:]

    for m in re.finditer(r"SPEC\.md:", cell):
        take(cell[m.end():])
    if out:
        for m in re.finditer(r"`:", cell):
            take(cell[m.end():])
    return out


def butir_of(tables, n):
    for a, b, m in tables[0]:
        if a <= n <= b:
            return m
    return "K"


def ref_milestone(tables, r):
    out = "K"
    for n in range(r[0], r[1] + 1):
        m = butir_of(tables, n)
        if isinstance(m, int):
            out = min(out, m) if isinstance(out, int) else m
        elif m == "P" and out == "K":
            out = "P"
    return out


def ref_valid(tables, r):
    def inside(n):
        return any(a <= n <= b for a, b in tables[1])
    return r[0] <= r[1] and inside(r[0]) and inside(r[1])


def violates_7b(tables, r, gate=GATE):
    m = ref_milestone(tables, r)
    if m == "P":
        return False
    return not (isinstance(m, int) and m > gate)


def gate_counts(rows, exc, tables, gate=GATE):
    """(baris bertoken <= gate, baris dengan rujukan aturan 7b), daftar ID masing-masing."""
    tok = sorted(i for i, r in rows.items() if any(int(t) <= gate for t in TOKEN.findall(r["_last"])))
    r7b = []
    for i, r in rows.items():
        if i in exc:
            continue
        if any(ref_valid(tables, x) and violates_7b(tables, x, gate) for x in refs(r["_last"])):
            r7b.append(i)
    return tok, sorted(r7b)


# ---------------------------------------------------------------------------------------------------------------------
def u8_pending(decisions):
    row = next((l for l in (decisions or "").splitlines() if l.startswith("| U8 |")), None)
    if row is None:
        return True, "docs/m5/decisions.md: baris U8 tidak ada"
    return bool(re.search(r"ditunggu|menunggu", cells(row)[-1], re.I)), None


def parse_history(text):
    runs, order = {}, []
    for line in (text or "").splitlines():
        p = line.split("\t")
        if len(p) < 4:
            continue
        st, rev, key, val = p[0], p[1], p[2], p[3]
        extra = p[4] if len(p) > 4 else "-"
        if st not in runs:
            runs[st] = {"rev": rev, "rows": []}
            order.append(st)
        runs[st]["rows"].append((key, val, extra))
    return runs, order


def acceptance_map(text):
    """scripts/ci-acceptance-map.tsv: {n: set(jenis)} (jenis `spec` atau `log`); None bila tak terbaca."""
    out = {}
    for line in (text or "").splitlines():
        if not line.strip() or line.startswith("#"):
            continue
        p = line.split("\t")
        if len(p) >= 2 and p[0].isdigit() and p[1] in ("spec", "log"):
            out.setdefault(int(p[0]), set()).add(p[1])
    return out or None


def acceptance_rows_ok(run_rows, amap, s, errors):
    """G4A-5 (review G4, K-M5-78): semua baris `acceptance:*` ok; spec = `ok oracle` DAN `ok karat` bergerbang (baris
    berakhiran "(laporan)" bukan bukti), log = baris uji (`ok` tanpa kata target)."""
    for k, v, _ in run_rows:
        if k.startswith("acceptance:") and not v.startswith("ok"):
            errors.append(f"history.tsv {s}: {k} bukan ok ({v})")
    for n in sorted(amap):
        vals = [v for k, v, _ in run_rows if k == f"acceptance:{n}" and v.startswith("ok")
                and not v.rstrip().endswith("(laporan)")]
        if not any(k == f"acceptance:{n}" for k, _, _ in run_rows):
            errors.append(f"history.tsv {s}: tanpa baris acceptance:{n}")
            continue
        words = [v.split()[1] if len(v.split()) > 1 else "" for v in vals]
        if "spec" in amap[n]:
            for target in ("oracle", "karat"):
                if target not in words:
                    errors.append(f"history.tsv {s}: acceptance:{n} tanpa baris `ok {target}` bergerbang (G4A-5)")
        if "log" in amap[n] and not any(w not in ("oracle", "karat") for w in words):
            errors.append(f"history.tsv {s}: acceptance:{n} tanpa baris log uji (G4A-5)")


def git_lines(root, *args):
    p = subprocess.run(["git", "-C", root, *args], capture_output=True, text=True)
    return p.returncode, [l for l in p.stdout.splitlines() if l.strip()], p.stderr.strip()


DIFF_OK = re.compile(r"^(docs/.+|CHANGELOG\.md|CLAUDE\.md)$")


def check_stamp_diff(root, sec13, rev_ci, errors):
    """G4A-4 (review G4, K-M5-78; M5-D23 c): commit sesudah rev_ci hanya menyentuh docs/, CHANGELOG.md, CLAUDE.md,
    diperiksa dengan `git diff --name-only` sungguhan dan dicocokkan dengan daftar di bagian 13."""
    rc, top, err = git_lines(root, "rev-parse", "--show-toplevel")
    if rc != 0 or not top or os.path.realpath(top[0]) != os.path.realpath(root):
        errors.append(f"git: {root} bukan akar repo git ({err or (top[0] if top else '-')}); M5-D23 c tidak bisa "
                      f"diperiksa")
        return
    rc, full, err = git_lines(root, "rev-parse", "--verify", "--quiet", rev_ci + "^{commit}")
    if rc != 0 or not full:
        errors.append(f"git: `rev_ci` {rev_ci} bukan commit di repo ini")
        return
    if subprocess.run(["git", "-C", root, "merge-base", "--is-ancestor", full[0], "HEAD"],
                      capture_output=True).returncode != 0:
        errors.append(f"git: `rev_ci` {rev_ci} bukan leluhur HEAD")
        return
    rc, changed, err = git_lines(root, "diff", "--name-only", full[0], "HEAD")
    if rc != 0:
        errors.append(f"git diff --name-only {rev_ci} HEAD gagal: {err}")
        return
    bad = [p for p in changed if not DIFF_OK.match(p)]
    if bad:
        errors.append(f"M5-D23 c: commit sesudah `rev_ci` {rev_ci} menyentuh path di luar docs/, CHANGELOG.md, "
                      f"CLAUDE.md: {', '.join(bad)}")
    listed, inside = [], False
    for line in sec13.splitlines():
        if line.startswith("- "):
            inside = "git diff --name-only" in line
        if inside:
            listed += [t for t in re.findall(r"`([^`]+)`", line) if "git diff" not in t]
    if not listed:
        errors.append("report.md bagian 13: butir '- `git diff --name-only <rev_ci>..HEAD`: `<path>`, ...' tanpa "
                      "daftar path")
    elif set(listed) != set(changed):
        errors.append(f"report.md bagian 13: daftar `git diff --name-only` ({', '.join(sorted(set(listed)))}) beda "
                      f"dengan git ({', '.join(changed) or '-'})")


# S26b (K-M5-82, permintaan G4-fix-h): nilai baris `total` yang bukan run penutupan (scripts/ci.sh: penjaga tengah malam
# menolak mulai atau bagian tahap tanpa kegagalan = `harus diulang`; override penjaga atau pembersih cache = `tidak-sah`).
NOT_RUN = {"harus diulang": "penjaga tengah malam menolak mulai, K-M5-74",
           "tidak-sah": "override KARAT_CI_MIDNIGHT_GUARD=off atau DIFFTEST_ORACLE_CACHE_CLEAR=0, K-M5-74/K-M5-82 c"}


def run_total(run):
    tot = [v for k, v, _ in run["rows"] if k == "total"]
    return tot[-1] if tot else None


def full_stages(ci_sh):
    m = re.search(r'\[ "\$\{stages\[\*\]\}" = full \] && stages=\(([^)]*)\)', ci_sh or "")
    return m.group(1).split() if m else None


def check_history(root, report, hist_path, errors):
    sec13 = section(report, "## 13. Stempel penutupan")
    if "git diff --name-only" not in sec13:
        errors.append("report.md bagian 13: tanpa `git diff --name-only <rev_ci>..HEAD` (M5-D23 c)")
    rm = re.search(r"`rev_ci`\)?:\s*`([0-9a-f]{7,40})`", sec13)
    if not rm:
        errors.append("report.md bagian 13: baris HEAD kode akhir (`rev_ci`): `<hash>` tidak ada")
    else:
        check_stamp_diff(root, sec13, rm.group(1), errors)
    bullet, inside = [], False
    for line in sec13.splitlines():
        if line.startswith("- "):
            inside = line.startswith("- Tiga run")
        if inside:
            bullet.append(line)
    stamps = []
    for s in STAMP.findall("\n".join(bullet)):
        if s not in stamps:
            stamps.append(s)
    if len(stamps) != 3:
        errors.append(f"report.md bagian 13: butir '- Tiga run ...' harus menyebut tepat tiga stempel CI, ada "
                      f"{len(stamps)}")
        return
    stages = full_stages(read(root, "scripts/ci.sh"))
    if not stages:
        errors.append("scripts/ci.sh: daftar tahap `full` tidak terbaca")
        return
    amap = acceptance_map(read(root, "scripts/ci-acceptance-map.tsv"))
    if amap is None:
        errors.append("scripts/ci-acceptance-map.tsv tidak terbaca (bukti acceptance per target, G4A-5)")
        return
    try:
        with open(hist_path, encoding="utf-8") as f:
            runs, order = parse_history(f.read())
    except FileNotFoundError:
        errors.append(f"{hist_path} tidak ada (stempel tiga run tidak bisa dicocokkan)")
        return
    full_m5 = []
    for st in order:
        g = next((v for k, v, _ in runs[st]["rows"] if k == "gerbang"), None)
        # S26b (K-M5-82): run ber-`total harus diulang`/`tidak-sah` bukan run penutupan dan tidak memutus urutan.
        if g and g.split()[0] == "M5" and set(stages) <= set(g.split()[1:]) and run_total(runs[st]) not in NOT_RUN:
            full_m5.append(st)
    revs = set()
    for s in stamps:
        if s not in runs:
            errors.append(f"history.tsv: stempel {s} tidak ada")
            continue
        run = runs[s]
        revs.add(run["rev"])
        if s not in full_m5:
            errors.append(f"history.tsv {s}: bukan run full KARAT_MILESTONE=M5 (baris gerbang harus `M5 "
                          f"{' '.join(stages)}`)")
        tot = [(v, x) for k, v, x in run["rows"] if k == "total"]
        if tot and tot[-1][0] in NOT_RUN:
            errors.append(f"history.tsv {s}: total {tot[-1][0]} bukan run penutupan ({NOT_RUN[tot[-1][0]]})")
        if not tot or tot[-1][0] != "ok":
            errors.append(f"history.tsv {s}: tanpa baris `total ok`")
        else:
            sec = re.fullmatch(r"(\d+)s", tot[-1][1])
            if not sec or int(sec.group(1)) > BUDGET_S:
                errors.append(f"history.tsv {s}: total {tot[-1][1]} melebihi {BUDGET_S} detik (55 menit, K-M5-60)")
        for k, v, _ in run["rows"]:
            if k == "rust:uji-db" and v.startswith("dilewati"):
                errors.append(f"history.tsv {s}: uji DB dilewati ({v})")
        acceptance_rows_ok(run["rows"], {**{n: set() for n in range(1, 6)}, **amap}, s, errors)
        guard = [v for k, v, _ in run["rows"] if k == "penjaga:tengah-malam"]
        if not guard:
            errors.append(f"history.tsv {s}: tanpa baris penjaga:tengah-malam (K-M5-74)")
        for v in guard:
            if v.startswith("override"):
                errors.append(f"history.tsv {s}: penjaga:tengah-malam override ({v}): run tidak sah untuk gerbang "
                              f"(KARAT_CI_MIDNIGHT_GUARD=off, K-M5-74)")
            elif not v.startswith("ok"):
                errors.append(f"history.tsv {s}: penjaga:tengah-malam bukan ok ({v}; harus diulang tidak sah untuk "
                              f"gerbang, K-M5-74)")
        for k, v, _ in run["rows"]:
            if k == "pembersih:oracle-cache":
                errors.append(f"history.tsv {s}: {k} {v}: run tidak sah untuk gerbang (DIFFTEST_ORACLE_CACHE_CLEAR=0, "
                              f"pembersih cache worker oracle K-M5-74 dilewati; K-M5-82 c)")
            elif "batas-waktu" in v and v.startswith("GAGAL"):
                errors.append(f"history.tsv {s}: {k} {v} (tahap latar macet, K-M5-82 c)")
        docs = [v for k, v, _ in run["rows"] if k == "rust:check-m5-docs"]
        if not docs or any(v.startswith("kerangka") or not v.endswith("LULUS") for v in docs):
            errors.append(f"history.tsv {s}: baris rust:check-m5-docs harus ada, bukan kerangka, dan LULUS "
                          f"({'; '.join(docs) or '-'})")
    if len(revs) > 1:
        errors.append(f"history.tsv: tiga run untuk rev berbeda ({', '.join(sorted(revs))})")
    elif revs and rm and not next(iter(revs)).startswith(rm.group(1)[:7]):
        errors.append(f"history.tsv: rev tiga run {next(iter(revs))} bukan `rev_ci` laporan {rm.group(1)}")
    idx = [full_m5.index(s) for s in stamps if s in full_m5]
    if len(idx) == 3 and sorted(idx) != list(range(min(idx), min(idx) + 3)):
        errors.append("history.tsv: tiga run tidak berturut-turut (ada run full M5 lain di antaranya)")


def check(root, mode_arg, hist_path):
    errors, warnings = [], []
    report = read(root, REPORT)
    declared = None
    if report is None:
        # S26b (M5-D23 a): mode kerangka hanya untuk gladi G4 sebelum laporan ada; sesudah laporan melewati status
        # pra-stempel/final (penutupan M5) laporan yang hilang adalah galat di semua mode.
        mode = "kerangka"
        errors.append(f"{REPORT} tidak ada: mode kerangka ditolak sejak S26b (M5-D23 a; --mode {mode_arg})")
    else:
        m = re.search(r"^Status dokumen: (\S+)\s*$", report, re.M)
        declared = m.group(1) if m else None
        if declared not in REPORT_MODES:
            errors.append(f"report.md: baris 'Status dokumen: <{'|'.join(REPORT_MODES)}>' tidak ada atau tidak sah "
                          f"({declared!r})")
        mode = declared if declared in REPORT_MODES else "final"
        if mode_arg == "kerangka":
            errors.append(f"--mode kerangka ditolak: {REPORT} sudah ada")
        elif mode_arg != "auto" and MODES.index(mode_arg) > MODES.index(mode):
            mode = mode_arg
    soft = warnings if mode in ("kerangka", "draf") else errors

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
    if not exc:
        errors.append("ADR 0003: tabel 'Pengecualian biaya bernama' kosong")
    # G4A-3 (review G4, K-M5-78): hanya baris aktif yang dihitung dan membebaskan aturan 7b; baris "baris dihapus"
    # (mis. empat baris yang di-port S23) tetap di tabel sebagai riwayat.
    exc_active = {i: l for i, l in exc.items() if not removed_row(l)}
    kelas = {}
    for r in rows.values():
        kelas[r.get("Kelas", "?")] = kelas.get(r.get("Kelas", "?"), 0) + 1
    dev_ids = sorted(int(x) for x in re.findall(r"^\| DEV-(\d+) \|", devs, re.M))
    tables = parse_rule_tables(read(root, STUB_REGISTRY) or "")
    if tables is None:
        errors.append(f"{STUB_REGISTRY}: tabel MILESTONE_BUTIR/SPEC_SAH tidak terbaca (aturan 7b)")
        tok, r7b = [], []
    else:
        tok, r7b = gate_counts(rows, exc_active, tables)
    computed = {
        "baris": len(rows), "d4": kelas.get("D-4", 0), "diam": kelas.get("diam", 0),
        "d4diam": kelas.get("D-4+diam", 0), "exc": len(exc_active), "dev": len(dev_ids),
        "devmax": dev_ids[-1] if dev_ids else 0, "tok": len(tok), "r7b": len(r7b),
    }
    if tok or r7b:
        (warnings if mode in ("kerangka", "draf") else errors).append(
            f"gerbang registri M5: {len(tok)} baris bertoken <= M5 ({', '.join(tok) or '-'}), {len(r7b)} baris aturan "
            f"7b ({', '.join(r7b) or '-'}) (KARAT_STUB_GATE=M5, M5-D19 a)")

    # 1-4. laporan
    if report is not None:
        heads = [l for l in report.splitlines() if l.startswith("## ") or l.startswith("### ")]
        for s in SECTIONS + SUBSECTIONS:
            if not any(h.startswith(s) for h in heads):
                errors.append(f"report.md: bagian wajib tidak ada: {s!r}")
        pending, u8err = u8_pending(read(root, "docs/m5/decisions.md"))
        if u8err:
            errors.append(u8err)
        acc = section(report, "### Status acceptance M5", "### ")
        status = {}
        for line in acc.splitlines():
            if line.startswith("| ") and not line.startswith("| ---"):
                c = cells(line)
                if c[0] in ("1", "2", "3", "4", "5"):
                    status[c[0]] = c[1] if len(c) > 1 else ""
        for n in ("1", "2", "3", "4", "5"):
            st = status.get(n)
            if st is None:
                errors.append(f"report.md: tabel 'Status acceptance M5' tanpa baris {n}")
                continue
            low = st.lower()
            if not (low.startswith("lulus") or low.startswith("gagal")):
                errors.append(f"report.md: status acceptance {n} harus berawalan 'lulus' atau 'gagal', bukan {st!r}")
                continue
            if n in U8_ACC and low.startswith("lulus"):
                if pending and not st.startswith(U8_STMT):
                    errors.append(f"report.md: U8 b–d belum diputuskan user, status acceptance {n} harus "
                                  f"'{U8_STMT}', bukan {st!r} (M5-D23 a)")
                if not pending and "menunggu user" in low:
                    errors.append(f"report.md: U8 sudah diputuskan, status acceptance {n} masih 'menunggu user'")
            if n == "4" and low.startswith("lulus") and "E-22" not in st:
                errors.append("report.md: status acceptance 4 yang lulus wajib menyebut E-22 (tag di sidebar, U8 a)")
        am = re.search(r"^Angka registri: (\d+) baris stub \(D-4 (\d+), diam (\d+), D-4\+diam (\d+)\); (\d+) "
                       r"pengecualian biaya bernama\b.*?; (\d+) baris DEV \(DEV-1\.\.DEV-(\d+)\b", report, re.M)
        if not am:
            errors.append("report.md: baris 'Angka registri: N baris stub (D-4 a, diam b, D-4+diam c); k pengecualian "
                          "biaya bernama; n baris DEV (DEV-1..DEV-m ...' tidak ada")
        else:
            for k, v in zip(["baris", "d4", "diam", "d4diam", "exc", "dev", "devmax"], am.groups()):
                if int(v) != computed[k]:
                    soft.append(f"report.md 'Angka registri': {k} = {v}, hitungan mesin {computed[k]}")
        gm = re.search(r"^Gerbang registri M5: (\d+) baris bertoken <= M5, (\d+) baris aturan 7b\b", report, re.M)
        if not gm:
            errors.append("report.md: baris 'Gerbang registri M5: X baris bertoken <= M5, Y baris aturan 7b' tidak ada")
        else:
            for k, v in zip(["tok", "r7b"], gm.groups()):
                if int(v) != computed[k]:
                    soft.append(f"report.md 'Gerbang registri M5': {k} = {v}, hitungan mesin {computed[k]}")
        if "55 menit" not in section(report, "## 8. Waktu CI"):
            soft.append("report.md bagian 8: anggaran run gerbang M5 '55 menit' (K-M5-60) tidak disebut")
        for mm in SCEN.finditer(report):
            p = mm.group(1).rstrip("/")
            if "." in p:
                continue
            if not (os.path.isfile(os.path.join(root, "scenarios", p + ".yaml"))
                    or os.path.isdir(os.path.join(root, "scenarios", p))):
                errors.append(f"report.md: skenario `{p}` tidak ada (scenarios/{p}.yaml)")
        if mode == "final":
            check_history(root, report, hist_path or os.path.join(root, "target/ci/history.tsv"), errors)

    # 5. errata E-22
    if not any(l.startswith("| E-22 |") for l in errata.splitlines()):
        soft.append("docs/spec-errata.md: baris E-22 (acceptance 4, U8 a; ditulis S26) tidak ada")

    # 6. putusan bench
    bdir = os.path.join(root, "docs/bench")
    tsvs = [f for f in os.listdir(bdir) if f.endswith(".tsv")] if os.path.isdir(bdir) else []
    for label in BENCH:
        line = next((l for l in bench.splitlines() if l.startswith(f"- **{label}**")), None)
        if line is None:
            soft.append(f"docs/bench.md: baris '- **{label}**' tidak ada")
            continue
        if mode in ("pra-stempel", "final"):
            ok = any((c := STAMP.search(raw)) and any(c.group(0) in f for f in tsvs)
                     for raw in re.findall(r"target/bench/([^/` ]+)/", line))
            if not ok:
                errors.append(f"docs/bench.md: '{label}' tanpa stempel target/bench/<stempel>/ yang ringkasannya ada "
                              f"di docs/bench/")

    # 7. CLAUDE.md
    st = section(claude, "## Status")
    if not st:
        errors.append("CLAUDE.md: bagian '## Status' tidak ada")
    else:
        if not re.search(r"^- \*\*M5\*\*", st, re.M):
            errors.append("CLAUDE.md Status: tanpa butir '- **M5**'")
        if not re.search(rf"\b{computed['baris']} baris\b", st):
            soft.append(f"CLAUDE.md Status: tidak menyebut registri {computed['baris']} baris")
        if f"DEV-1..{computed['devmax']}" not in st:
            soft.append(f"CLAUDE.md Status: tidak menyebut DEV-1..{computed['devmax']}")

    # 8. ADR 0003
    if not re.search(r"^## .*K-M5-52", adr, re.M):
        errors.append("ADR 0003: bagian aturan umum D-4 sebelum commit tengah (K-M5-52) tidak ada")
    d21 = exc_active.get("S-DOC-21")
    if d21 is None:
        errors.append("ADR 0003 'Pengecualian biaya bernama': baris S-DOC-21 (U4 a, K-M5-42) tidak ada")
    elif "Disetujui user" not in cells(d21)[-1]:
        errors.append("ADR 0003 'Pengecualian biaya bernama': status S-DOC-21 harus 'Disetujui user ...' (K-M5-42)")
    for i, line in exc.items():
        if "menunggu Gate 2" in line:
            errors.append(f"ADR 0003 'Pengecualian biaya bernama': {i} masih 'menunggu Gate 2'")

    # 9. DoD dokumen G8
    umap = read(root, "docs/upstream-map.md") or ""
    for p in G8_UPSTREAM:
        if p not in umap:
            errors.append(f"docs/upstream-map.md: path upstream G8 {p!r} tidak ada")
    changelog = read(root, "CHANGELOG.md") or ""
    cm = re.search(r"^(#{2,3}) M5\b", changelog, re.M)
    if not cm:
        soft.append("CHANGELOG.md: bagian M5 ('### M5 ...') tidak ada")
    else:
        body = changelog[cm.end():]
        nxt = re.search(rf"^#{{1,{len(cm.group(1))}}} ", body, re.M)
        body = body[:nxt.start()] if nxt else body
        miss = [fr for fr in FR_M5 if not re.search(rf"(?<![\w-]){re.escape(fr)}(?!\d)", body)]
        if miss:
            soft.append(f"CHANGELOG.md bagian M5: ID FR tidak disebut: {', '.join(miss)}")
    deps = read(root, "docs/deps.md") or ""
    miss = [d for d in G8_DEPS if d not in deps]
    if miss:
        soft.append(f"docs/deps.md: entri G8 tidak ada: {', '.join(miss)}")
    notices = read(root, "THIRD_PARTY_NOTICES.md") or ""
    nheads = [l for l in notices.splitlines() if l.startswith("## ")]
    miss = [n for n in NOTICES if not any(n in h for h in nheads)]
    if miss:
        soft.append(f"THIRD_PARTY_NOTICES.md: bagian notice ADR 0006 tidak ada: {', '.join(miss)}")
    if "masih menunggu S23" in notices:
        soft.append("THIRD_PARTY_NOTICES.md: kalimat 'masih menunggu S23' (notice python-dateutil/sqlparse dari "
                    "handoff-s23 belum diterapkan)")

    # 10. isian
    counts = {}
    for rel in SCANNED:
        text = read(root, rel)
        if text is None:
            if rel != REPORT:
                errors.append(f"{rel} tidak ada")
            continue
        for pm in PLACEHOLDER.finditer(text):
            cat = pm.group(1)
            counts[cat] = counts.get(cat, 0) + 1
            if cat not in CATEGORIES:
                errors.append(f"{rel}: kategori isian tidak dikenal {cat!r}: {pm.group(0)}")
            elif cat not in ALLOWED[mode]:
                errors.append(f"{rel}: isian belum terisi di mode {mode}: {pm.group(0)}")
        if re.search(r"\{\{diisi S26b(?!:[a-z0-9]+:)", text):
            errors.append(f"{rel}: isian S26b tanpa format '{{{{diisi S26b:<kategori>: ...}}}}'")
    return errors, warnings, mode, counts, computed


def run(root, mode_arg, hist_path):
    errors, warnings, mode, counts, c = check(root, mode_arg, hist_path)
    for w in warnings:
        print(f"PERINGATAN: {w}", file=sys.stderr)
    for e in errors:
        print(f"GAGAL: {e}", file=sys.stderr)
    n = sum(counts.values())
    rinci = ", ".join(f"{k} {v}" for k, v in sorted(counts.items())) or "-"
    verdict = "LULUS" if not errors else f"GAGAL ({len(errors)} galat)"
    print(f"check-m5-docs: mode {mode}, registri {c['baris']} baris (D-4 {c['d4']}, diam {c['diam']}, D-4+diam "
          f"{c['d4diam']}), {c['exc']} pengecualian aktif, DEV-1..{c['devmax']} ({c['dev']} baris), gerbang M5 {c['tok']} "
          f"bertoken <= M5 dan {c['r7b']} aturan 7b, {n} isian S26b ({rinci}), {len(warnings)} peringatan, {verdict}")
    return 0 if not errors else 1


# ---------------------------------------------------------------------------------------------------------------------
# Uji negatif (--self-test): dokumen palsu minimal di direktori sementara.
RULE_SRC = """
const SPEC_SAH: &[Rentang] = &[
    Rentang {
        dari: 355,
        sampai: 361,
        alasan: "x",
        penanda: &[],
    },
    Rentang {
        dari: 411,
        sampai: 412,
        alasan: "x",
        penanda: &[],
    },
];
const MILESTONE_BUTIR: &[(u32, u32, Butir)] = &[
    (355, 357, Butir::Milestone(5)),
    (358, 361, Butir::Milestone(6)),
    (411, 411, Butir::Milestone(5)),
    (412, 412, Butir::Milestone(6)),
];
"""
FAKE = {
    "docs/stubs.md": """# Stub

| ID | Lokasi kode | Perilaku | Guard | Kelas | Dihapus di |
| --- | --- | --- | --- | --- | --- |
| S-WWW-02 | a | b | c | D-4 | Permanen (SPEC.md:74) |
| S-DOC-21 | a | b | c | D-4 | pengecualian biaya bernama |
| S-META-02 | a | b | c | diam | M6 (`SPEC.md:412`) |
""",
    "docs/adr/0003-stub-m1-melewati-m4.md": """# ADR 0003

## Aturan umum M5: D-4 sebelum commit tengah (K-M5-52)

Isi.

## Registri yang bertahan melewati M4

| ID | Jangkar SPEC | Kelas guard | Bukti dan status |
| --- | --- | --- | --- |
| S-WWW-02 | - | D-4 | x |

## Pengecualian biaya bernama

| ID | Isi | Alasan biaya | Status |
| --- | --- | --- | --- |
| S-DOC-21 | Hapus User | x | Disetujui user 16 Des 2026 (U4 a, K-M5-42, M5 S17) |

## Akibat
""",
    "docs/deviations.md": "| ID | Deviasi | Alasan | Sejak |\n| --- | --- | --- | --- |\n| DEV-1 | a | b | M1 |\n"
                          "| DEV-3 | a | b | M5 |\n",
    "docs/spec-errata.md": "| E-21 | x | y | z | w | diterima user |\n| E-22 | acceptance 4 | x | y | z | usulan |\n",
    "docs/m5/decisions.md": "| U8 | Errata | x | Putusan final user sebelum penutupan masih ditunggu |\n",
    "CLAUDE.md": "# C\n\n## Status\n\n- **M5** berjalan; registri 3 baris; DEV-1..3.\n\n## Perintah\n",
    "CHANGELOG.md": "# Changelog\n\n## Unreleased\n\n### M5 (selesai)\n\n" + "".join(
        f"- {fr}: x\n" for fr in FR_M5) + "\n### M4\n\n- FR-DESK-1\n",
    "docs/upstream-map.md": "# Peta\n\n" + "".join(f"| `{p}` | x |\n" for p in G8_UPSTREAM),
    "docs/deps.md": "# Dependency\n\n" + "".join(f"| {d} | x |\n" for d in G8_DEPS),
    "THIRD_PARTY_NOTICES.md": "# Notice\n\n" + "".join(f"## {n} 1.0\n\nteks\n\n" for n in NOTICES),
    "docs/bench.md": "# Bench\n\n## 11. M5\n\n"
                     "- **Putusan M5 throughput**: {{diisi S26b:bench: T1}} (`target/bench/s26-20261220T000000Z/`)\n"
                     "- **Putusan M5 p99 getdoc**: lulus (`target/bench/s26-20261220T000000Z/`)\n"
                     "- **Putusan M5 memori**: lulus (`target/bench/s26-20261220T000000Z/`)\n",
    "docs/bench/s26-20261220T000000Z.tsv": "titik\tc\n",
    "scenarios/desk/customize_form.yaml": "name: x\n",
    "scripts/ci.sh": '[ "${stages[*]}" = full ] && stages=(oracle rust e2e-oracle audit difftest e2e-karat backup-rt '
                     'rust-db)\n',
    STUB_REGISTRY: RULE_SRC,
    "scripts/ci-acceptance-map.tsv": "# peta\n1\tspec\ta.spec.ts\tx\n2\tspec\tb.spec.ts\tx\n3\tlog\tuji\tx\n"
                                     "3\tspec\tc.spec.ts\tx\n4\tspec\td.spec.ts\tx\n5\tlog\tacceptance5\tx\n",
}
REPORT_T = """# M5

Status dokumen: {mode}

## 1. Ringkasan dan rekomendasi

### Rekomendasi

Lanjut.

## 2. Acceptance M5 dan DoD

Skenario `desk/customize_form`.

### Status acceptance M5

| # | Status | Bukti |
| --- | --- | --- |
| 1 | {a1} | x |
| 2 | {a2} | x |
| 3 | {a3} | x |
| 4 | {a4} | x |
| 5 | {a5} | x |

## 3. Kecepatan aktual

{{{{diisi S26b:stempel: jam aktif}}}}

## 4. Biaya
## 5. Performa (NFR-2)
## 6. Deviasi, errata, dan stub

Angka registri: {angka}.
Gerbang registri M5: {gerbang}.

## 7. Mutu
## 8. Waktu CI

Anggaran {budget} per run (K-M5-60).

## 9. Beda dari SPEC
## 10. Risiko dan batas yang diketahui
## 11. Keputusan user yang menunggu
## 12. Tindakan manual user
## 13. Stempel penutupan

{sec13}
{extra}
"""
U8L = "lulus menurut tafsir U8 b–d, menunggu user (3 run)"
GOOD = dict(mode="draf", a1="lulus (3 run)", a2=U8L, a3=U8L, a4="lulus dengan E-22 (tag di sidebar)", a5=U8L,
            angka="3 baris stub (D-4 2, diam 1, D-4+diam 0); 1 pengecualian biaya bernama (S-DOC-21); 2 baris DEV "
                  "(DEV-1..DEV-3; DEV-2 tidak dipakai)",
            gerbang="0 baris bertoken <= M5, 0 baris aturan 7b", budget="55 menit", extra="",
            sec13="- HEAD kode akhir (`rev_ci`): `abc1234`\n- Tiga run: {{diisi S26b:stempel: tiga stempel}}\n"
                  "- `git diff --name-only <rev_ci>..HEAD`: `docs/m5/report.md`")
ST = ("20261220T010000Z", "20261220T020000Z", "20261220T030000Z")
SEC13_FINAL = ("- HEAD kode akhir (`rev_ci`): `abc1234`\n- Tiga run `KARAT_MILESTONE=M5 scripts/ci.sh full` "
               "berturut-turut:\n  `%s` LULUS, `%s` LULUS,\n  `%s` LULUS\n- Bench `s26-20261220T000000Z`\n"
               "- `git diff --name-only <rev_ci>..HEAD`: `docs/m5/report.md`" % ST)
STAGES = "oracle rust e2e-oracle audit difftest e2e-karat backup-rt rust-db"


ACC_ROWS = {1: ["ok oracle 3 test", "ok karat 3 test"], 2: ["ok oracle 3 test", "ok karat 3 test"],
            3: ["ok oracle 3 test, 2 dilewati", "ok I0 pengalihan 9,5 dtk", "ok karat 3 test"],
            4: ["ok oracle 3 test", "ok karat 3 test"], 5: ["ok 274 dtk, dua arah"]}
REV = "abc1234def"  # diganti hash commit kode repo git sementara di kasus final (G4A-4)


def hist_run(st, rev=REV, gerbang="M5 " + STAGES, total="ok\t3100s", acc=None, extra_rows=(),
             guard=("ok full: selesai 23:10",)):
    rows = [("gerbang", gerbang + "\t-")]
    rows += [("penjaga:tengah-malam", g + "\t-") for g in guard]
    rows += [("rust:check-m5-docs", "pra-stempel, registri 3 baris, LULUS\t-")]
    for n in range(1, 6):
        for v in (acc or {}).get(n, ACC_ROWS[n]):
            rows.append((f"acceptance:{n}", v + "\t-"))
    rows += list(extra_rows)
    rows.append(("total", total))
    return "".join(f"{st}\t{rev}\t{k}\t{v}\n" for k, v in rows)


GOOD_HIST = "".join(hist_run(s) for s in ST)


def self_test(script):
    cases = []

    def case(name, want_rc, cli="auto", files=None, hist=GOOD_HIST, report=True, **kw):
        cases.append((name, want_rc, cli, files or {}, hist, report, kw))

    final_bench = FAKE["docs/bench.md"].replace("{{diisi S26b:bench: T1}}", "lulus")
    final_files = {"docs/bench.md": final_bench}
    fin = dict(mode="final", sec13=SEC13_FINAL)
    tok_stubs = FAKE["docs/stubs.md"] + "| S-DOC-10 | a | b | c | D-4 | M5 (FR-DESK-7, `SPEC.md:355`) |\n"
    r7b_stubs = FAKE["docs/stubs.md"] + "| S-DOC-12 | a | b | c | D-4 | M6 (controller `SPEC.md:411-412`) |\n"
    # kerangka: sejak S26b (M5-D23 a) laporan yang tidak ada selalu GAGAL, apa pun modenya.
    case("kerangka (tanpa laporan) ditolak sejak S26b", 1, report=False)
    case("kerangka ditolak --mode kerangka", 1, cli="kerangka", report=False)
    case("kerangka ditolak --final", 1, cli="final", report=False)
    case("kerangka ditolak --mode draf", 1, cli="draf", report=False)
    # Pemeriksaan yang dulu diuji di mode kerangka kini diuji di mode draf (laporan ada).
    case("draf: token M5 dan aturan 7b hanya peringatan", 0,
         files={"docs/stubs.md": tok_stubs + "| S-DOC-12 | a | b | c | D-4 | M6 (`SPEC.md:411-412`) |\n"})
    case("draf: CHANGELOG/E-22/deps/notice hilang hanya peringatan", 0, files={
        "CHANGELOG.md": "# Changelog\n", "docs/spec-errata.md": "| E-21 | x |\n", "docs/deps.md": "# D\n",
        "THIRD_PARTY_NOTICES.md": "# N\n\npython-dateutil dan sqlparse masih menunggu S23.\n"})
    case("draf: upstream-map tanpa path G8", 1, files={"docs/upstream-map.md": "# Peta\n\n| `frappe/share.py` | x |\n"})
    case("draf: ADR tanpa bagian K-M5-52", 1, files={
        "docs/adr/0003-stub-m1-melewati-m4.md": FAKE["docs/adr/0003-stub-m1-melewati-m4.md"].replace(
            "commit tengah (K-M5-52)", "commit tengah")})
    case("draf: S-DOC-21 belum disetujui", 1, files={
        "docs/adr/0003-stub-m1-melewati-m4.md": FAKE["docs/adr/0003-stub-m1-melewati-m4.md"].replace(
            "Disetujui user 16 Des 2026", "Usulan U4 a, menunggu Gate 2")})
    case("draf: CLAUDE.md tanpa butir M5", 1, files={"CLAUDE.md": FAKE["CLAUDE.md"].replace("- **M5**", "- M5")})
    case("draf: tabel 7b tidak terbaca", 1, files={STUB_REGISTRY: "// kosong\n"})
    case("draf: isian tanpa kategori", 1, files={"CHANGELOG.md": FAKE["CHANGELOG.md"] + "{{diisi S26b nanti}}\n"})
    # draf
    case("draf sah", 0)
    case("draf dengan --mode kerangka ditolak", 1, cli="kerangka")
    case("draf dengan --mode final ditolak (isian)", 1, cli="final")
    case("status dokumen tidak sah", 1, mode="selesai")
    case("bagian wajib hilang", 1, drop="## 4. Biaya")
    case("acceptance 2 lulus tanpa tafsir U8 selagi U8 menunggu", 1, a2="lulus (3 run)")
    case("acceptance 5 gagal boleh", 0, a5="gagal: backup-rt GAGAL di run 2")
    case("acceptance 3 status lain", 1, a3="belum")
    case("acceptance 4 lulus tanpa E-22", 1, a4="lulus (3 run)")
    case("acceptance 5 status bukan lulus/gagal", 1, a5="x")
    case("U8 diputuskan: frasa menunggu user ditolak", 1,
         files={"docs/m5/decisions.md": "| U8 | Errata | x | Diputuskan user 22 Des 2026 |\n"})
    case("U8 diputuskan: lulus biasa sah", 0, a2="lulus (3 run)", a3="lulus (3 run)", a5="lulus (3 run)",
         files={"docs/m5/decisions.md": "| U8 | Errata | x | Diputuskan user 22 Des 2026 |\n"})
    case("angka registri salah di draf hanya peringatan", 0, angka=GOOD["angka"].replace("3 baris", "4 baris"))
    case("gerbang registri salah di draf hanya peringatan", 0, gerbang="1 baris bertoken <= M5, 0 baris aturan 7b")
    case("tanpa baris Gerbang registri M5", 1, gerbang="x")
    case("skenario fiktif", 1, extra="Lihat `desk/tidak_ada`.")
    case("kategori isian tidak dikenal", 1, extra="{{diisi S26b:lain: x}}")
    # pra-stempel
    case("pra-stempel sah", 0, files=final_files, mode="pra-stempel")
    case("pra-stempel: isian bench tersisa", 1, mode="pra-stempel")
    case("pra-stempel: token M5 tersisa", 1, files=dict(final_files, **{"docs/stubs.md": tok_stubs}),
         mode="pra-stempel", angka=GOOD["angka"].replace("3 baris stub (D-4 2", "4 baris stub (D-4 3"),
         gerbang="1 baris bertoken <= M5, 0 baris aturan 7b")
    case("pra-stempel: rujukan 7b SPEC.md:411-412 (M5) tersisa", 1,
         files=dict(final_files, **{"docs/stubs.md": r7b_stubs}), mode="pra-stempel",
         angka=GOOD["angka"].replace("3 baris stub (D-4 2", "4 baris stub (D-4 3"),
         gerbang="0 baris bertoken <= M5, 1 baris aturan 7b")
    case("pra-stempel: angka registri salah", 1, files=final_files, mode="pra-stempel",
         angka=GOOD["angka"].replace("3 baris", "4 baris"))
    case("pra-stempel: CHANGELOG tanpa FR-CLI-1", 1, mode="pra-stempel", files=dict(final_files, **{
        "CHANGELOG.md": FAKE["CHANGELOG.md"].replace("- FR-CLI-1: x\n", "")}))
    case("pra-stempel: FR-CLI-1 hanya di bagian M4", 1, mode="pra-stempel", files=dict(final_files, **{
        "CHANGELOG.md": FAKE["CHANGELOG.md"].replace("- FR-CLI-1: x\n", "") + "- FR-CLI-1 lama\n"}))
    case("pra-stempel: E-22 tidak ada", 1, mode="pra-stempel",
         files=dict(final_files, **{"docs/spec-errata.md": "| E-21 | x |\n"}))
    case("pra-stempel: deps tanpa pytz", 1, mode="pra-stempel", files=dict(final_files, **{
        "docs/deps.md": FAKE["docs/deps.md"].replace("| pytz | x |\n", "")}))
    case("pra-stempel: notice masih menunggu S23", 1, mode="pra-stempel", files=dict(final_files, **{
        "THIRD_PARTY_NOTICES.md": FAKE["THIRD_PARTY_NOTICES.md"] + "dateutil masih menunggu S23.\n"}))
    case("pra-stempel: CLAUDE.md tanpa DEV-1..3", 1, mode="pra-stempel", files=dict(final_files, **{
        "CLAUDE.md": FAKE["CLAUDE.md"].replace("DEV-1..3", "DEV-1..2")}))
    case("pra-stempel: bagian 8 masih 45 menit", 1, files=final_files, mode="pra-stempel", budget="45 menit")
    case("pra-stempel: bench tanpa ringkasan stempel", 1, mode="pra-stempel",
         files=dict(final_files, **{"docs/bench/s26-20261220T000000Z.tsv": None}))
    # final
    case("final sah", 0, files=final_files, **fin)
    case("final sah dengan --mode draf tetap final", 0, cli="draf", files=final_files, **fin)
    case("final: isian stempel tersisa", 1, files=final_files, **dict(fin, sec13=GOOD["sec13"]))
    case("final: dua stempel saja", 1, files=final_files, **dict(fin, sec13=SEC13_FINAL.replace(
        "`%s` LULUS,\n" % ST[1], "")))
    case("final: tanpa git diff --name-only", 1, files=final_files, **dict(fin, sec13=SEC13_FINAL.replace(
        "git diff --name-only", "git diff")))
    case("final: stempel tidak ada di history", 1, files=final_files, hist=hist_run(ST[0]) + hist_run(ST[1]), **fin)
    case("final: run M4", 1, files=final_files, hist=hist_run(ST[0], gerbang="M4 " + STAGES) + hist_run(ST[1])
         + hist_run(ST[2]), **fin)
    case("final: run tanpa backup-rt bukan full", 1, files=final_files,
         hist=hist_run(ST[0], gerbang="M5 oracle rust e2e-oracle audit difftest e2e-karat rust-db")
         + hist_run(ST[1]) + hist_run(ST[2]), **fin)
    case("final: run melebihi 3300 detik", 1, files=final_files,
         hist=hist_run(ST[0]) + hist_run(ST[1], total="ok\t3301s") + hist_run(ST[2]), **fin)
    case("final: 3300 detik tepat lulus", 0, files=final_files,
         hist=hist_run(ST[0]) + hist_run(ST[1], total="ok\t3300s") + hist_run(ST[2]), **fin)
    case("final: run GAGAL", 1, files=final_files,
         hist=hist_run(ST[0]) + hist_run(ST[1], total="GAGAL\t2000s") + hist_run(ST[2]), **fin)
    case("final: uji DB dilewati", 1, files=final_files, hist=hist_run(ST[0]) + hist_run(
        ST[1], extra_rows=[("rust:uji-db", "dilewati (Redis Karat tidak jalan)\t-")]) + hist_run(ST[2]), **fin)
    case("final: acceptance 3 GAGAL", 1, files=final_files,
         hist=hist_run(ST[0]) + hist_run(ST[1], acc={3: ACC_ROWS[3][:2] + ["GAGAL I1"]}) + hist_run(ST[2]), **fin)
    case("final: acceptance 5 tidak ada", 1, files=final_files, hist=hist_run(ST[0]) + "".join(
        l + "\n" for l in hist_run(ST[1]).splitlines() if "acceptance:5" not in l) + hist_run(ST[2]), **fin)
    case("final: check-m5-docs kerangka di run", 1, files=final_files, hist=hist_run(ST[0]) + hist_run(ST[1]).replace(
        "pra-stempel, registri", "kerangka, registri") + hist_run(ST[2]), **fin)
    case("final: rev berbeda", 1, files=final_files,
         hist=hist_run(ST[0]) + hist_run(ST[1], rev="fff0000aaa") + hist_run(ST[2]), **fin)
    case("final: rev bukan rev_ci", 1, files=final_files, **dict(fin, sec13=SEC13_FINAL.replace("abc1234", "1234abc")))
    case("final: run full M5 lain di antaranya", 1, files=final_files, hist=hist_run(ST[0]) + hist_run(
        "20261220T013000Z", total="GAGAL\t900s") + hist_run(ST[1]) + hist_run(ST[2]), **fin)
    case("final: run rust saja di antaranya tidak memutus", 0, files=final_files, hist=hist_run(ST[0]) + hist_run(
        "20261220T013000Z", gerbang="M5 rust audit") + hist_run(ST[1]) + hist_run(ST[2]), **fin)
    # G4A-5 (K-M5-78): bukti acceptance per target dan baris log uji
    for n, rows, why in ((2, ["ok oracle x"], "tanpa baris karat"), (4, ["ok karat x"], "tanpa baris oracle"),
                         (1, ["ok oracle x", "ok karat x (laporan)"], "karat hanya baris mode laporan"),
                         (3, ["ok oracle x", "ok karat x"], "tanpa baris log uji"),
                         (5, ["ok karat x"], "hanya baris spec")):
        case(f"final: acceptance {n} {why} (G4A-5)", 1, files=final_files,
             hist=hist_run(ST[0]) + hist_run(ST[1], acc={n: rows}) + hist_run(ST[2]), **fin)
    case("final: acceptance:karat GAGAL laporan JSON tidak ada (G4A-5)", 1, files=final_files, hist=hist_run(ST[0])
         + hist_run(ST[1], extra_rows=[("acceptance:karat", "GAGAL laporan JSON Playwright tidak ada atau kosong\t-")])
         + hist_run(ST[2]), **fin)
    case("final: peta acceptance tidak ada", 1, files=dict(final_files, **{"scripts/ci-acceptance-map.tsv": None}),
         **fin)
    # K-M5-74 (permintaan G4-fix-h): penjaga tengah malam
    case("final: penjaga tengah malam override", 1, files=final_files, hist=hist_run(ST[0]) + hist_run(
        ST[1], guard=("ok full: x", "override oracle-vs-karat (KARAT_CI_MIDNIGHT_GUARD=off; run tidak sah)"))
         + hist_run(ST[2]), **fin)
    case("final: tanpa baris penjaga tengah malam", 1, files=final_files,
         hist=hist_run(ST[0]) + hist_run(ST[1], guard=()) + hist_run(ST[2]), **fin)
    # S26b (K-M5-82 c, permintaan G4-fix-h): run tidak sah, harus diulang, dan batas waktu tahap latar
    over_guard = ("override full (KARAT_CI_MIDNIGHT_GUARD=off; run tidak sah untuk gerbang)",)
    case("final: penjaga override walau total ok", 1, files=final_files,
         hist=hist_run(ST[0]) + hist_run(ST[1], guard=over_guard) + hist_run(ST[2]), **fin)
    cache_row = [("pembersih:oracle-cache", "override DIFFTEST_ORACLE_CACHE_CLEAR=0 (pembersih cache worker oracle "
                  "K-M5-74 dilewati; run tidak sah untuk gerbang)\t-")]
    case("final: pembersih:oracle-cache override walau total ok", 1, files=final_files,
         hist=hist_run(ST[0]) + hist_run(ST[1], extra_rows=cache_row) + hist_run(ST[2]), **fin)
    case("final: total tidak-sah distempel", 1, files=final_files, hist=hist_run(ST[0]) + hist_run(
        ST[1], extra_rows=cache_row, total="tidak-sah\t2900s") + hist_run(ST[2]), **fin)
    case("final: total harus diulang distempel", 1, files=final_files, hist=hist_run(ST[0]) + hist_run(
        ST[1], guard=("harus diulang full: x",), total="harus diulang\t0s") + hist_run(ST[2]), **fin)
    case("final: GAGAL batas-waktu tahap latar walau total ok", 1, files=final_files, hist=hist_run(ST[0]) + hist_run(
        ST[1], extra_rows=[("latar:backup-rt", "GAGAL batas-waktu 712s (p95 x2)\t712s")]) + hist_run(ST[2]), **fin)
    case("final: run harus diulang di antaranya tidak memutus", 0, files=final_files, hist=hist_run(ST[0]) + hist_run(
        "20261220T013000Z", guard=("harus diulang full: 23.30",), total="harus diulang\t0s", acc={n: [] for n in
                                                                                                  range(1, 6)})
         + hist_run(ST[1]) + hist_run(ST[2]), **fin)
    case("final: run tidak-sah di antaranya tidak memutus", 0, files=final_files, hist=hist_run(ST[0]) + hist_run(
        "20261220T013000Z", guard=over_guard, total="tidak-sah\t2800s") + hist_run(ST[1]) + hist_run(ST[2]), **fin)
    case("final: run tanpa baris total di antaranya memutus", 1, files=final_files, hist=hist_run(ST[0]) + "".join(
        l + "\n" for l in hist_run("20261220T013000Z").splitlines() if "\ttotal\t" not in l) + hist_run(ST[1])
         + hist_run(ST[2]), **fin)
    # G4A-4 (K-M5-78, M5-D23 c): git diff --name-only sungguhan antara rev_ci dan HEAD
    lst = "`git diff --name-only <rev_ci>..HEAD`: `docs/m5/report.md`"
    case("final: commit kode sesudah rev_ci (G4A-4)", 1, files=final_files,
         after={"scripts/ci.sh": FAKE["scripts/ci.sh"] + "# ubah\n"},
         **dict(fin, sec13=SEC13_FINAL.replace(lst, lst + ", `scripts/ci.sh`")))
    case("final: daftar bagian 13 beda dengan git (G4A-4)", 1, files=final_files,
         after={"CHANGELOG.md": FAKE["CHANGELOG.md"] + "\n"}, **fin)
    case("final: CLAUDE.md, CHANGELOG.md, dan docs/ sesudah rev_ci sah (G4A-4)", 0, files=final_files,
         after={"CLAUDE.md": FAKE["CLAUDE.md"] + "\n", "CHANGELOG.md": FAKE["CHANGELOG.md"] + "\n",
                "docs/m5/catatan.md": "x\n"},
         **dict(fin, sec13=SEC13_FINAL.replace(lst, lst + ", `CLAUDE.md`, `CHANGELOG.md`, `docs/m5/catatan.md`")))
    case("final: bagian 13 tanpa daftar path (G4A-4)", 1, files=final_files,
         **dict(fin, sec13=SEC13_FINAL.replace(lst, "`git diff --name-only <rev_ci>..HEAD`: lihat di bawah")))
    case("final: rev_ci bukan leluhur HEAD (G4A-4)", 1, files=final_files, side=True, **fin)
    # G4A-3 (K-M5-78): baris ADR "baris dihapus" tidak dihitung
    adr_removed = FAKE["docs/adr/0003-stub-m1-melewati-m4.md"].replace(
        "(U4 a, K-M5-42, M5 S17) |\n", "(U4 a, K-M5-42, M5 S17) |\n| S-WWW-09 | Regex | x | Disetujui Gate 2. *Status "
        "M5 gel. 4: baris dihapus S23* |\n")
    case("pra-stempel: baris ADR 'baris dihapus' tidak dihitung (G4A-3)", 0, mode="pra-stempel",
         files=dict(final_files, **{"docs/adr/0003-stub-m1-melewati-m4.md": adr_removed}))
    case("pra-stempel: laporan menghitung baris ADR yang dihapus (G4A-3)", 1, mode="pra-stempel",
         files=dict(final_files, **{"docs/adr/0003-stub-m1-melewati-m4.md": adr_removed}),
         angka=GOOD["angka"].replace("1 pengecualian", "2 pengecualian"))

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

    fails = 0
    genv = dict(os.environ, GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull, GIT_AUTHOR_NAME="karat",
                GIT_AUTHOR_EMAIL="karat@example.invalid", GIT_COMMITTER_NAME="karat",
                GIT_COMMITTER_EMAIL="karat@example.invalid")

    def git(tmp, *args):
        out = subprocess.run(["git", "-C", tmp, "-c", "commit.gpgsign=false", "-c", "core.hooksPath=" + os.devnull,
                              *args], capture_output=True, text=True, env=genv, check=True)
        return out.stdout.strip()

    def commit_all(tmp, msg):
        git(tmp, "add", "-A")
        git(tmp, "commit", "-q", "--allow-empty", "-m", msg)
        return git(tmp, "rev-parse", "HEAD")

    for name, want_rc, cli, files, hist, with_report, kw in cases:
        with tempfile.TemporaryDirectory() as tmp:
            merged = dict(FAKE)
            merged.update(files)
            write_tree(tmp, merged)
            if with_report:
                params = dict(GOOD)
                params.update({k: v for k, v in kw.items() if k in GOOD})
                rep = REPORT_T.format(**params)
                if params["mode"] == "final":
                    rep = rep.replace("{{diisi S26b:stempel: jam aktif}}", "30 jam")
                    # G4A-4: repo git sementara; commit kode = rev_ci, laporan (dan `after`) = commit stempel.
                    git(tmp, "init", "-q")
                    rev = commit_all(tmp, "kode")
                    if kw.get("side"):
                        git(tmp, "checkout", "-q", "-b", "sisi")
                        write_tree(tmp, {"docs/sisi.md": "x\n"})
                        rev = commit_all(tmp, "sisi")
                        git(tmp, "checkout", "-q", "-")
                    rep = rep.replace("`abc1234`", f"`{rev[:10]}`")
                    hist = hist.replace(REV, rev)
                if "drop" in kw:
                    rep = rep.replace(kw["drop"] + "\n", "")
                write_tree(tmp, {REPORT: rep})
                if params["mode"] == "final":
                    write_tree(tmp, kw.get("after", {}))
                    commit_all(tmp, "stempel")
            hp = os.path.join(tmp, "history.tsv")
            write_tree(tmp, {"history.tsv": hist})
            argv = ["bash", script, "--root", tmp, "--history", hp]
            argv += ["--mode", cli] if cli != "auto" else []
            p = subprocess.run(argv, capture_output=True, text=True, env=dict(os.environ, CHECK_M5_DOCS_SELF_TEST="1"))
            if os.environ.get("CHECK_M5_DOCS_VERBOSE") == "1":
                print(f"--- {name}: rc {p.returncode}\n{p.stderr}{p.stdout}", file=sys.stderr)
            if p.returncode != want_rc:
                fails += 1
                print(f"GAGAL: {name}: rc {p.returncode}, harap {want_rc}\n{p.stderr}{p.stdout}", file=sys.stderr)
    env = {k: v for k, v in os.environ.items() if k != "CHECK_M5_DOCS_SELF_TEST"}
    with tempfile.TemporaryDirectory() as tmp:
        p = subprocess.run(["bash", script, "--root", tmp, "--history", os.path.join(tmp, "h.tsv")],
                           capture_output=True, text=True, env=env)
    total = len(cases) + 1
    if p.returncode != 2 or "hanya untuk --self-test" not in p.stderr:
        fails += 1
        print(f"GAGAL: --history di luar --self-test: rc {p.returncode}, harap 2\n{p.stderr}{p.stdout}",
              file=sys.stderr)
    print(f"check-m5-docs --self-test: {total - fails} lulus, {fails} gagal")
    return 1 if fails else 0


def main(argv):
    if argv and argv[0] == "--self-test":
        return self_test(argv[1])
    root, mode, hist = None, "auto", None
    i = 0
    while i < len(argv):
        if argv[i] == "--root":
            root = argv[i + 1]
            i += 2
        elif argv[i] == "--history":
            hist = argv[i + 1]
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
    return run(root, mode, hist)


sys.exit(main(sys.argv[1:]))
