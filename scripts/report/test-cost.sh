#!/usr/bin/env bash
# Uji scripts/report/cost.py dengan transkrip JSONL sintetis dan loc.py dengan repo git sintetis (docs/m5/plan.md
# bagian 3.2 "Pra-gelombang: bootstrap ORCH", bagian 11 butir 2-3). Tidak membaca transkrip nyata; semua data
# dibangkitkan di direktori sementara.
#
#   scripts/report/test-cost.sh        (TEST_COST_VERBOSE=1 mencetak setiap kasus; direktori kerja dihapus bila lulus)
#
# Yang diuji:
#  - dedupe `message.id` (satu respons di dua baris dihitung sekali; tool_use unik per id);
#  - kompaksi per `requestId` (dua baris `came` sama dihitung sekali; model dari `sent` terakhir);
#  - titik potong (baris sesudahnya diabaikan: usage, timestamp terakhir agen, workflow baru tanpa peta);
#  - gabungan interval (jam aktif gabungan vs agen-jam, Σ per workflow);
#  - pesan `<synthetic>` dilewati tetapi timestamp-nya tetap aktivitas; baris JSON rusak dilewati;
#  - cache write tanpa rincian = 5 menit; harga fast; harga dari berkas, label override peta workflow;
#  - periode sesi orchestrator dan pembagian biaya orchestrator per workflow milestone fokus;
#  - kegagalan bertipe (kode 2): model tanpa harga, workflow aktif tanpa peta, tanpa --prices;
#  - loc.py atas repo git sintetis (snapshot cara M1-M4 dan tanpa artefak, stages tanpa deteksi rename);
#  - skrip scripts/report/*.py tanpa nilai lokal tertanam (path home, ID sesi, alamat email).
set -u
here="$(cd "$(dirname "$0")" && pwd)"
cost="$here/cost.py"
work="$(mktemp -d "${TMPDIR:-/tmp}/test-cost.XXXXXX")" || exit 1

python3 -I - "$work" <<'PY' || { echo "pembangkit data sintetis gagal"; exit 1; }
import json, os, sys
w = sys.argv[1]
S = os.path.join(w, "proj", "sesi-uji")
os.makedirs(os.path.join(S, "subagents", "workflows"), exist_ok=True)
os.makedirs(os.path.join(S, "subagents", "model-calls"), exist_ok=True)

def T(hm):
    return f"2026-01-01T{hm}.000Z"

def asst(t, mid, model, usage, tools=()):
    content = [{"type": "text", "text": "x"}] + [{"type": "tool_use", "id": i, "name": "Bash", "input": {}}
                                                 for i in tools]
    return {"type": "assistant", "timestamp": T(t), "message": {"id": mid, "model": model, "usage": usage,
                                                                 "content": content}}

def user(t):
    return {"type": "user", "timestamp": T(t), "message": {"role": "user", "content": "x"}}

def write(path, rows, raw_extra=()):
    with open(path, "w") as f:
        for r in rows:
            f.write(json.dumps(r) + "\n")
        for line in raw_extra:
            f.write(line + "\n")

def wf(name, agents):
    d = os.path.join(S, "subagents", "workflows", name)
    os.makedirs(d, exist_ok=True)
    with open(os.path.join(d, "journal.jsonl"), "w") as f:
        f.write(json.dumps({"type": "launched"}) + "\n")
        for aid, label, phase, rows in agents:
            f.write(json.dumps({"type": "started", "agentId": aid, "label": label, "phase": phase,
                                "key": "k"}) + "\n")
    for aid, label, phase, rows in agents:
        if rows is not None:
            write(os.path.join(d, f"agent-{aid}.jsonl"), rows, ["{rusak"] if aid == "a1" else ())

A, B = "model-uji-a", "model-uji-b"
u1 = {"input_tokens": 100, "cache_creation_input_tokens": 1000, "cache_read_input_tokens": 5000,
      "output_tokens": 200, "cache_creation": {"ephemeral_5m_input_tokens": 1000, "ephemeral_1h_input_tokens": 0}}
wf("wf_aaaaaaaa-001", [
    ("a1", "S1 uji", "Gelombang", [
        user("10:00:00"),
        asst("10:00:05", "msg_1", A, u1, tools=["tu1"]),
        asst("10:00:05", "msg_1", A, u1, tools=["tu1", "tu2"]),
        asst("10:30:00", "msg_2", A, {"input_tokens": 0, "cache_read_input_tokens": 10000, "output_tokens": 1000,
                                      "cache_creation_input_tokens": 2000, "speed": "fast",
                                      "cache_creation": {"ephemeral_5m_input_tokens": 0,
                                                         "ephemeral_1h_input_tokens": 2000}}),
        asst("11:00:00", "msg_3", "<synthetic>", {"input_tokens": 999, "output_tokens": 999}),
        asst("13:00:00", "msg_4", A, {"input_tokens": 10 ** 9, "output_tokens": 10 ** 9}),
    ]),
    ("a2", "S2 uji", "Gelombang", [
        user("10:15:00"),
        asst("11:15:00", "msg_5", B, {"input_tokens": 10, "cache_creation_input_tokens": 500,
                                      "cache_read_input_tokens": 0, "output_tokens": 50}),
    ]),
    ("a9", "tanpa transkrip", "Gelombang", None),
])
wf("wf_bbbbbbbb-002", [
    ("b1", "catat uji", "Catat", [user("10:00:00"), asst("10:30:00", "msg_6", B, {"input_tokens": 1000,
                                                                                  "output_tokens": 100})]),
    ("b2", "S3 uji", "Gelombang", [user("11:30:00"), asst("11:45:00", "msg_7", A, {"cache_read_input_tokens": 1000,
                                                                                    "output_tokens": 10})]),
])
wf("wf_cccccccc-003", [("c1", "sesudah potong", "X", [user("12:30:00"), asst("12:40:00", "msg_c", A,
                                                                              {"output_tokens": 5})])])
wf("wf_dddddddd-004", [("d1", "S4 uji", "Gelombang", [user("11:40:00"), asst("11:50:00", "msg_8", A,
                                                                                {"output_tokens": 1})])])
write(os.path.join(S + ".jsonl"), [
    asst("09:00:00", "msg_o1", A, {"input_tokens": 10, "output_tokens": 10}),
    user("10:19:00"),
    asst("10:20:00", "msg_o2", B, {"cache_read_input_tokens": 100000, "output_tokens": 100}),
    asst("10:20:00", "msg_o2", B, {"cache_read_input_tokens": 100000, "output_tokens": 100}),
    asst("11:50:00", "msg_o3", A, {"cache_creation": {"ephemeral_5m_input_tokens": 0,
                                                      "ephemeral_1h_input_tokens": 1000},
                                   "cache_creation_input_tokens": 1000}),
    asst("12:30:00", "msg_o4", A, {"input_tokens": 10 ** 9}),
])

def mc(t, at):
    return {"type": "attachment", "timestamp": T(t), "uuid": "u-" + t, "attachment": at}

write(os.path.join(S, "subagents", "model-calls", "calls.jsonl.record"), [
    mc("09:30:00", {"type": "x", "sent": {"model": B}}),
    mc("09:31:00", {"type": "x", "came": {"requestId": "req_1", "usage": {"input_tokens": 2000,
                                                                          "output_tokens": 500}}}),
    mc("09:31:00", {"type": "x", "came": {"requestId": "req_1", "usage": {"input_tokens": 2000,
                                                                          "output_tokens": 500}}}),
    mc("10:40:00", {"type": "x", "sent": {"model": A}}),
    mc("10:41:00", {"type": "x", "came": {"requestId": "req_2", "usage": {"input_tokens": 100,
                                                                          "output_tokens": 100}}}),
    mc("12:10:00", {"type": "x", "came": {"requestId": "req_3", "usage": {"input_tokens": 10 ** 9}}}),
])
write(os.path.join(S, "subagents", "agent-loose1.jsonl"), [
    user("09:10:00"), asst("09:20:00", "msg_l1", A, {"input_tokens": 50, "output_tokens": 5})])

with open(os.path.join(w, "prices.json"), "w") as f:
    json.dump({"tanggal": "2026-01-01", "sumber": "sintetis", "satuan": "USD per juta token",
               "cache_write_5m_x_input": 1.25, "cache_write_1h_x_input": 2.0,
               "models": {A: {"input": 1.0, "output": 10.0, "cache_read": 0.1,
                              "fast": {"input": 2.0, "output": 20.0, "cache_read": 0.2}},
                          B: {"input": 3.0, "output": 15.0, "cache_read": 0.3}}}, f)
with open(os.path.join(w, "prices-tanpa-b.json"), "w") as f:
    json.dump({"cache_write_5m_x_input": 1.25, "cache_write_1h_x_input": 2.0,
               "models": {A: {"input": 1.0, "output": 10.0, "cache_read": 0.1,
                              "fast": {"input": 2.0, "output": 20.0, "cache_read": 0.2}}}}, f)
with open(os.path.join(w, "workflows.tsv"), "w") as f:
    f.write("# peta uji\nworkflow\tmilestone\tagen\tisi\tscript\n"
            "wf_aaaaaaaa-001\tMX\t*\tgelombang uji\tuji.js\n"
            "wf_bbbbbbbb-002\tMY\t*\tgelombang uji 2\tuji2.js\n"
            "wf_bbbbbbbb-002\tMZ\tcatat uji\tpencatatan\tuji2.js\n"
            "wf_dddddddd-004\tMX\t*\tgelombang uji 4\tuji4.js\n")
with open(os.path.join(w, "workflows-kurang.tsv"), "w") as f:
    f.write("workflow\tmilestone\tagen\tisi\tscript\nwf_aaaaaaaa-001\tMX\t*\tx\tx\n")
PY

pass=0 fail=0
check() { # KODE DESKRIPSI [DETAIL]
  if [ "$1" -eq 0 ]; then
    pass=$((pass + 1))
    [ -z "${TEST_COST_VERBOSE:-}" ] || echo "ok   - $2"
  else
    fail=$((fail + 1))
    echo "GAGAL - $2"
    [ -z "${3:-}" ] || printf '       %s\n' "$3"
  fi
}

run_cost() {
  python3 -I "$cost" --session-jsonl "$work/proj/sesi-uji.jsonl" --cutoff 2026-01-01T12:00:00Z \
    --orch-period 2026-01-01T10:00:00Z=MX --orch-first AWAL "$@"
}

out="$(run_cost --prices "$work/prices.json" --workflows "$work/workflows.tsv" --focus MX --out "$work/out" \
  --json "$work/hasil.json" 2>&1)"
rc=$?
check "$rc" "cost.py lulus atas data sintetis" "$out"

# Pemeriksaan angka: (jalur JSON, nilai harapan, deskripsi). Biaya dihitung tangan dari prices.json sintetis.
python3 -I - "$work/hasil.json" >"$work/periksa.txt" 2>&1 <<'PY'
import json, sys
try:
    d = json.load(open(sys.argv[1]))
except (OSError, ValueError) as e:
    print(f"GAGAL\thasil.json tidak terbaca: {e}")
    sys.exit(0)

def get(path):
    cur = d
    for k in path.split("/"):
        if isinstance(cur, list):
            cur = cur[int(k)]
        else:
            cur = cur[k]
    return cur

cases = [
    # MX: msg_1 a (3.850 mikro$), msg_2 a fast (30.000), msg_5 b (2.655), msg_8 a (10).
    ("milestones/MX/calls", 4, "dedupe message.id: msg_1 di dua baris dihitung sekali; <synthetic> dan sesudah "
     "potong tidak"),
    ("milestones/MX/tools", 2, "tool_use unik per id (tu1 ganda)"),
    ("milestones/MX/fast_calls", 1, "satu panggilan fast"),
    ("milestones/MX/tokens/input", 110, "token input MX"),
    ("milestones/MX/tokens/cw5", 1500, "cache write 5m termasuk cache_creation_input_tokens tanpa rincian"),
    ("milestones/MX/tokens/cw1h", 2000, "cache write 1j dari rincian ephemeral_1h"),
    ("milestones/MX/tokens/cr", 15000, "cache read MX"),
    ("milestones/MX/tokens/output", 1251, "output MX"),
    ("milestones/MX/cost", 0.036515, "biaya agen MX (harga berkas, fast 2x, cw5 1,25x, cw1h 2x)"),
    ("milestones/MX/agents", 3, "agen MX: a1, a2, d1 (a9 tanpa transkrip tidak dihitung)"),
    ("milestones/MX/workflows", 2, "workflow MX"),
    ("milestones/MX/active_hours", 1.25 + 1 / 6, "jam aktif gabungan: 10.00-11.15 dan 11.40-11.50 (a1 berakhir "
     "11.00 karena timestamp <synthetic>, bukan 13.00)"),
    ("milestones/MX/agent_hours", 2 + 1 / 6, "agen-jam = jumlah durasi"),
    ("milestones/MX/active_hours_sum_workflow", 1.25 + 1 / 6, "Σ jam aktif per workflow"),
    ("milestones/MZ/agents", 1, "label override: catat uji -> MZ"),
    ("milestones/MZ/cost", 0.0045, "biaya MZ"),
    ("milestones/MY/agents", 1, "agen MY"),
    ("milestones/MY/cost", 0.0002, "biaya MY"),
    ("milestones/MY/active_hours", 0.25, "jam aktif MY"),
    ("orchestrator/AWAL/cost", 0.00011, "orchestrator sebelum periode pertama"),
    ("orchestrator/MX/calls", 2, "orchestrator: msg_o2 ganda sekali, msg_o4 sesudah potong diabaikan"),
    ("orchestrator/MX/cost", 0.0335, "biaya orchestrator MX"),
    ("compaction/AWAL/calls", 1, "kompaksi dedupe requestId req_1"),
    ("compaction/AWAL/cost", 0.0135, "kompaksi req_1 dengan model dari sent (model-uji-b)"),
    ("compaction/MX/cost", 0.0011, "kompaksi req_2 berganti model-uji-a; req_3 sesudah potong diabaikan"),
    ("loose/AWAL/agents", 1, "subagen lepas"),
    ("loose/AWAL/cost", 0.0001, "biaya subagen lepas"),
    ("totals/MX/total", 0.071115, "total MX = agen + orchestrator + kompaksi"),
    ("totals/AWAL/total", 0.01371, "total periode awal"),
    ("grand_total", 0.071115 + 0.01371 + 0.0045 + 0.0002, "total semua"),
    ("focus_workflows/0/workflow", "wf_aaaaaaaa-001", "urutan workflow fokus menurut jam mulai"),
    ("focus_workflows/0/cost_orchestrator", 0.0315, "orchestrator 10.20 masuk workflow 001"),
    ("focus_workflows/1/cost_orchestrator", 0.002, "orchestrator 11.50 masuk workflow 004 (mulai 11.40)"),
    ("focus_workflows/0/last_ctx_tokens", 12000 + 510, "konteks panggilan terakhir a1 (msg_2) + a2 (msg_5)"),
    ("stages/S1/agents", 1, "ringkasan tahap per kata pertama label"),
    ("focus_composition/cost", 0.071115, "komposisi biaya fokus = total MX"),
    ("skipped/synthetic", 1, "pesan <synthetic> dicatat sebagai dilewati"),
    ("skipped/bad_json_lines", 1, "baris JSON rusak dilewati"),
    ("cutoff", "2026-01-01T12:00:00Z", "titik potong"),
    ("prices/file", "prices.json", "nama berkas harga dicatat tanpa path"),
]
for path, want, desc in cases:
    try:
        got = get(path)
    except (KeyError, IndexError, TypeError) as e:
        print(f"GAGAL\t{desc}: {path} tidak ada ({e})")
        continue
    ok = abs(got - want) < 1e-9 if isinstance(want, float) else got == want
    print(f"{'ok' if ok else 'GAGAL'}\t{desc}" + ("" if ok else f": {path} = {got!r}, harap {want!r}"))
if "MZ" in d.get("orchestrator", {}) or "wf_cccccccc-003" in json.dumps(d):
    print("GAGAL\tworkflow sesudah titik potong tidak boleh muncul")
else:
    print("ok\tworkflow sesudah titik potong tidak muncul dan tidak butuh peta")
PY
while IFS=$'\t' read -r st desc; do
  [ "$st" = ok ]
  check $? "$desc" "$desc"
done <"$work/periksa.txt"

md="$work/out/cost-20260101T120000Z.md"
[ -s "$md" ] && grep -q '^| MX | 2 | 3 | 4 | 2 |' "$md" && grep -q '^| \*\*Semua\*\*' "$md"
check $? "laporan Markdown ditulis dengan baris MX dan total" "$(head -c 600 "$md" 2>/dev/null)"
st="$work/out/stage-20260101T120000Z.tsv"
[ "$(cat "$st" 2>/dev/null)" = "$(printf 'S1\t1\t1.00\t0.03\nS2\t1\t1.00\t0.00\nS4\t1\t0.17\t0.00')" ]
check $? "ringkasan tahap TSV" "$(cat "$st" 2>/dev/null)"

# Kegagalan bertipe.
out="$(run_cost --prices "$work/prices-tanpa-b.json" --workflows "$work/workflows.tsv" 2>&1)"
rc=$?
[ "$rc" -eq 2 ] && [[ "$out" == *"model tanpa harga"*"model-uji-b"* ]]
check $? "model tanpa harga: kode 2 dan nama model" "rc=$rc $out"
out="$(run_cost --prices "$work/prices.json" --workflows "$work/workflows-kurang.tsv" 2>&1)"
rc=$?
[ "$rc" -eq 2 ] && [[ "$out" == *"workflow tanpa milestone"*"wf_bbbbbbbb-002"* ]]
check $? "workflow aktif tanpa peta: kode 2" "rc=$rc $out"
out="$(env -u KARAT_COST_PRICES python3 -I "$cost" --session-jsonl "$work/proj/sesi-uji.jsonl" \
  --workflows "$work/workflows.tsv" --cutoff 2026-01-01T12:00:00Z 2>&1)"
rc=$?
[ "$rc" -eq 2 ] && [[ "$out" == *"--prices"* ]]
check $? "tanpa --prices: kode 2 (harga tidak ditanam)" "rc=$rc $out"
out="$(run_cost --prices "$work/prices.json" --workflows "$work/workflows.tsv" --orch-period salah 2>&1)"
rc=$?
[ "$rc" -eq 2 ]
check $? "--orch-period tanpa '=': kode 2" "rc=$rc $out"
out="$(python3 -I "$cost" --session-jsonl "$work/proj/sesi-uji.jsonl" --prices "$work/prices.json" \
  --workflows "$work/workflows.tsv" --cutoff 2026-01-01T12:00:00Z --focus MX 2>&1)"
rc=$?
[ "$rc" -eq 0 ] && [[ "$out" == *"# Biaya dan waktu (titik potong 2026-01-01T12:00:00Z)"* ]] &&
  [[ "$out" == *"| Orchestrator (sesi utama) | awal |"* ]] && [[ "$out" != *"| Orchestrator (sesi utama) | MX |"* ]]
check $? "tanpa --out/--json: laporan ke stdout; tanpa --orch-period semua baris orchestrator berlabel 'awal'" \
  "rc=$rc"

# loc.py atas repo git sintetis: angka utama sama dengan cara skrip M1-M4 (artefak +1 per berkas), *_exact tanpa
# artefak; stages tanpa deteksi rename (berkas dipindah = dihapus + ditambah), commit akar ikut dihitung.
loc="$here/loc.py"
repo="$work/repo"
mkdir -p "$repo/crates/karat-x/src" "$repo/crates/karat-x/tests" "$repo/crates/karat-difftest/src" \
  "$repo/scenarios/read/x" "$repo/e2e/tests"
g() { GIT_AUTHOR_NAME=uji GIT_AUTHOR_EMAIL=uji GIT_COMMITTER_NAME=uji GIT_COMMITTER_EMAIL=uji \
  git -C "$repo" -c commit.gpgsign=false "$@" >/dev/null 2>&1; }
g init -q
printf 'fn a() {}\nfn b() {}\nfn c() {}\n#[cfg(test)]\n#[test]\nfn t() {}\n' >"$repo/crates/karat-x/src/a.rs"
echo 'x: 1' >"$repo/scenarios/read/x/a.yaml"
echo '// spec' >"$repo/e2e/tests/a.spec.ts"
g add -A && g commit -q -m "awal (ORCH)"
printf 'fn d() {}\nfn e() {}\n' >"$repo/crates/karat-x/src/b.rs"
printf 'fn h() {}\n#[cfg(test)]\n#[tokio::test]\n' >"$repo/crates/karat-difftest/src/h.rs"
printf 'use x;\n#[test]\nfn u() {}\n// akhir\n' >"$repo/crates/karat-x/tests/t.rs"
g add -A && g commit -q -m "FR-X (S1): tambah b"
mkdir -p "$repo/crates/karat-x/src/a" && g mv crates/karat-x/src/a.rs crates/karat-x/src/a/mod.rs &&
  g commit -q -m "FR-Y, M5-D1 (S3b): pindah a"
python3 -I "$loc" --repo "$repo" snapshot --json >"$work/loc-snap.json" 2>&1
python3 -I "$loc" --repo "$repo" --json stages HEAD >"$work/loc-stages.json" 2>&1
python3 -I - "$work/loc-snap.json" "$work/loc-stages.json" >"$work/periksa-loc.txt" 2>&1 <<'PY'
import json, sys
try:
    snap, st = json.load(open(sys.argv[1])), json.load(open(sys.argv[2]))
except (OSError, ValueError) as e:
    print(f"GAGAL\tkeluaran loc.py tidak terbaca: {e}")
    sys.exit(0)
cases = [
    (snap.get("production_lines"), 7, "loc snapshot: produksi cara M1-M4 (a 3, b 2+1 artefak, h 1)"),
    (snap.get("production_lines_exact"), 6, "loc snapshot: produksi tanpa artefak"),
    (snap.get("test_lines"), 12, "loc snapshot: uji cara M1-M4 (src sesudah cfg(test), tests/ seluruhnya)"),
    (snap.get("test_lines_exact"), 9, "loc snapshot: uji tanpa artefak"),
    (snap.get("production_lines_harness"), 1, "loc snapshot: produksi harness karat-difftest"),
    (snap.get("rust_tests"), 3, "loc snapshot: #[test] dan #[tokio::test]"),
    (snap.get("scenarios_by_dir"), {"read": 1}, "loc snapshot: skenario per direktori"),
    (snap.get("e2e_specs"), 1, "loc snapshot: spec E2E"),
    ((st.get("ORCH") or {}).get("production_added"), 3, "loc stages: commit akar dihitung"),
    ((st.get("S1") or {}).get("production_added"), 2, "loc stages: produksi S1 (tests/ tidak dihitung)"),
    ((st.get("S1") or {}).get("harness_production_added"), 1, "loc stages: harness produksi S1"),
    ((st.get("S1") or {}).get("harness_test_added"), 2, "loc stages: harness uji S1"),
    ((st.get("S3b") or {}).get("production_removed"), 3, "loc stages: berkas dipindah = dihapus (tanpa rename)"),
    ((st.get("S3b") or {}).get("test_src_added"), 3, "loc stages: uji di src berkas pindahan"),
    ((st.get("S3b") or {}).get("commits"), 1, "loc stages: tahap S3b dari judul commit"),
]
for got, want, desc in cases:
    print(f"{'ok' if got == want else 'GAGAL'}\t{desc}" + ("" if got == want else f": {got!r}, harap {want!r}"))
PY
while IFS=$'\t' read -r st desc; do
  [ "$st" = ok ]
  check $? "$desc" "$desc"
done <"$work/periksa-loc.txt"

# Tanpa nilai lokal tertanam (U9, K-M5-2): path home, ID sesi (UUID), alamat email, nama pengguna host. Nilai host
# dibaca saat uji, tidak ditulis di skrip ini.
uuid='[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}'
email='[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[a-z]{2,}'
hits="$(grep -nE "/home/|/Users/|/tmp/claude-|$uuid|$email" "$here"/*.py 2>/dev/null
  grep -nF -e "$HOME" -e "$(id -un)" "$here"/*.py 2>/dev/null)"
[ -z "$hits" ]
check $? "scripts/report/*.py tanpa path home, ID sesi, atau alamat email" "$hits"
hits="$(grep -nE '"claude-[a-z0-9-]+"\s*:\s*\(' "$here"/*.py 2>/dev/null)"
[ -z "$hits" ]
check $? "cost.py tanpa tabel harga model tertanam" "$hits"

echo "test-cost: $pass lulus, $fail gagal"
if [ "$fail" -eq 0 ]; then
  rm -rf "$work"
  exit 0
fi
echo "direktori kerja disimpan: $work"
exit 1
