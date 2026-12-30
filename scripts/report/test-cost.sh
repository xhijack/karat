#!/usr/bin/env bash
# Test of scripts/report/cost.py with synthetic JSONL transcripts and of loc.py with a synthetic git repo
# (docs/m5/plan.md section 3.2 "Pra-gelombang: bootstrap ORCH", section 11 items 2-3). Reads no real transcripts; all
# data is generated in a temporary directory.
#
#   scripts/report/test-cost.sh        (TEST_COST_VERBOSE=1 prints every case; the work directory is deleted on success)
#
# What is tested:
#  - dedupe of `message.id` (one response on two lines counts once; tool_use is unique per id);
#  - compaction per `requestId` (two equal `came` lines count once; model from the last `sent`);
#  - cut-off point (lines after it are ignored: usage, last timestamp of an agent, a new workflow without a map);
#  - union of intervals (combined active hours vs agent-hours, Σ per workflow);
#  - active hours from the first and last assistant message: other lines (inherited attachments) do not move the start;
#  - --label-map: the ownership table form and the regex form, labels of loose subagents from meta.json, `other`, a
#    broken map;
#  - `<synthetic>` messages are skipped but their timestamps still count as activity; broken JSON lines are skipped;
#  - cache write without a breakdown = 5 minutes; fast price; prices from a file, label override of the workflow map;
#  - periods of the orchestrator session and the split of the orchestrator cost per workflow of the focus milestone;
#  - typed failures (code 2): model without a price, active workflow without a map, missing --prices;
#  - loc.py on a synthetic git repo (snapshot the M1-M4 way and without the artifact, stages without rename detection);
#  - the scripts scripts/report/*.py have no embedded local values (home path, session ID, email address).
set -u
here="$(cd "$(dirname "$0")" && pwd)"
cost="$here/cost.py"
work="$(mktemp -d "${TMPDIR:-/tmp}/test-cost.XXXXXX")" || exit 1

python3 -I - "$work" <<'PY' || { echo "the generator of the synthetic data failed"; exit 1; }
import json, os, sys
w = sys.argv[1]
S = os.path.join(w, "proj", "test-session")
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

def start(t):  # first assistant message without usage (the first block of one response)
    return {"type": "assistant", "timestamp": T(t), "message": {"content": []}}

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
            write(os.path.join(d, f"agent-{aid}.jsonl"), rows, ["{broken"] if aid == "a1" else ())

A, B = "model-test-a", "model-test-b"
u1 = {"input_tokens": 100, "cache_creation_input_tokens": 1000, "cache_read_input_tokens": 5000,
      "output_tokens": 200, "cache_creation": {"ephemeral_5m_input_tokens": 1000, "ephemeral_1h_input_tokens": 0}}
wf("wf_aaaaaaaa-001", [
    ("a1", "S1 test", "Wave", [
        user("10:00:00"),
        start("10:00:00"),
        asst("10:00:05", "msg_1", A, u1, tools=["tu1"]),
        asst("10:00:05", "msg_1", A, u1, tools=["tu1", "tu2"]),
        asst("10:30:00", "msg_2", A, {"input_tokens": 0, "cache_read_input_tokens": 10000, "output_tokens": 1000,
                                      "cache_creation_input_tokens": 2000, "speed": "fast",
                                      "cache_creation": {"ephemeral_5m_input_tokens": 0,
                                                         "ephemeral_1h_input_tokens": 2000}}),
        asst("11:00:00", "msg_3", "<synthetic>", {"input_tokens": 999, "output_tokens": 999}),
        asst("13:00:00", "msg_4", A, {"input_tokens": 10 ** 9, "output_tokens": 10 ** 9}),
    ]),
    ("a2", "S2 test", "Wave", [
        user("08:15:00"),
        start("10:15:00"),
        asst("11:15:00", "msg_5", B, {"input_tokens": 10, "cache_creation_input_tokens": 500,
                                      "cache_read_input_tokens": 0, "output_tokens": 50}),
    ]),
    ("a9", "no transcript", "Wave", None),
])
wf("wf_bbbbbbbb-002", [
    ("b1", "record test", "Record", [user("10:00:00"), start("10:00:00"), asst("10:30:00", "msg_6", B, {"input_tokens": 1000,
                                                                                  "output_tokens": 100})]),
    ("b2", "S3 test", "Wave", [user("09:30:00"), start("11:30:00"), asst("11:45:00", "msg_7", A, {"cache_read_input_tokens": 1000,
                                                                                    "output_tokens": 10})]),
])
wf("wf_cccccccc-003", [("c1", "after cut-off", "X", [user("12:30:00"), asst("12:40:00", "msg_c", A,
                                                                              {"output_tokens": 5})])])
wf("wf_dddddddd-004", [("d1", "S4 test", "Wave", [user("11:40:00"), start("11:40:00"), asst("11:50:00", "msg_8", A,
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
for aid, desc, a0, a1, mid in (("loose2", "Karat MX review R0 lens a", "10:05:00", "10:35:00", "msg_l2"),
                               ("loose3", "no stage name", "10:05:00", "10:20:00", "msg_l3"),
                               ("loose4", None, "11:00:00", "11:06:00", "msg_l4")):
    write(os.path.join(S, "subagents", f"agent-{aid}.jsonl"), [
        user("08:00:00"), start(a0), asst(a1, mid, A, {})])
    if desc:
        with open(os.path.join(S, "subagents", f"agent-{aid}.meta.json"), "w") as f:
            json.dump({"agentType": "x", "description": desc}, f)
with open(os.path.join(w, "owners.tsv"), "w") as f:
    f.write("# table\n#@lajur 1 A S1\nS1\tcrates/a.rs\tx\nS2\tcrates/b.rs\nG2-fix\tdocs/x\n*\tMakefile\nORCH\tdocs/y\n")
with open(os.path.join(w, "label.tsv"), "w") as f:
    f.write("# regex\n^S[12] test$\tfoundation\nreview\treview\n")

with open(os.path.join(w, "prices.json"), "w") as f:
    json.dump({"date": "2026-01-01", "source": "synthetic", "unit": "USD per million tokens",
               "cache_write_5m_x_input": 1.25, "cache_write_1h_x_input": 2.0,
               "models": {A: {"input": 1.0, "output": 10.0, "cache_read": 0.1,
                              "fast": {"input": 2.0, "output": 20.0, "cache_read": 0.2}},
                          B: {"input": 3.0, "output": 15.0, "cache_read": 0.3}}}, f)
with open(os.path.join(w, "prices-without-b.json"), "w") as f:
    json.dump({"cache_write_5m_x_input": 1.25, "cache_write_1h_x_input": 2.0,
               "models": {A: {"input": 1.0, "output": 10.0, "cache_read": 0.1,
                              "fast": {"input": 2.0, "output": 20.0, "cache_read": 0.2}}}}, f)
with open(os.path.join(w, "workflows.tsv"), "w") as f:
    f.write("# test map\nworkflow\tmilestone\tagen\tisi\tscript\n"
            "wf_aaaaaaaa-001\tMX\t*\ttest wave\ttest.js\n"
            "wf_bbbbbbbb-002\tMY\t*\ttest wave 2\ttest2.js\n"
            "wf_bbbbbbbb-002\tMZ\trecord test\trecording\ttest2.js\n"
            "wf_dddddddd-004\tMX\t*\ttest wave 4\ttest4.js\n")
with open(os.path.join(w, "workflows-incomplete.tsv"), "w") as f:
    f.write("workflow\tmilestone\tagen\tisi\tscript\nwf_aaaaaaaa-001\tMX\t*\tx\tx\n")
PY

pass=0 fail=0
check() { # CODE DESCRIPTION [DETAIL]
  if [ "$1" -eq 0 ]; then
    pass=$((pass + 1))
    [ -z "${TEST_COST_VERBOSE:-}" ] || echo "ok   - $2"
  else
    fail=$((fail + 1))
    echo "FAILED - $2"
    [ -z "${3:-}" ] || printf '       %s\n' "$3"
  fi
}

run_cost() {
  python3 -I "$cost" --session-jsonl "$work/proj/test-session.jsonl" --cutoff 2026-01-01T12:00:00Z \
    --orch-period 2026-01-01T10:00:00Z=MX --orch-first FIRST "$@"
}

out="$(run_cost --prices "$work/prices.json" --workflows "$work/workflows.tsv" --focus MX --out "$work/out" \
  --json "$work/result.json" 2>&1)"
rc=$?
check "$rc" "cost.py succeeds on synthetic data" "$out"

# Number checks: (JSON path, expected value, description). The costs are calculated by hand from the synthetic
# prices.json.
python3 -I - "$work/result.json" >"$work/checks.txt" 2>&1 <<'PY'
import json, sys
try:
    d = json.load(open(sys.argv[1]))
except (OSError, ValueError) as e:
    print(f"FAILED\tcannot read result.json: {e}")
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
    # MX: msg_1 a (3,850 micro$), msg_2 a fast (30,000), msg_5 b (2,655), msg_8 a (10).
    ("milestones/MX/calls", 4, "dedupe message.id: msg_1 on two lines counts once; <synthetic> and lines after "
     "the cut-off do not"),
    ("milestones/MX/tools", 2, "tool_use unique per id (tu1 twice)"),
    ("milestones/MX/fast_calls", 1, "one fast call"),
    ("milestones/MX/tokens/input", 110, "input tokens MX"),
    ("milestones/MX/tokens/cw5", 1500, "cache write 5m includes cache_creation_input_tokens without a breakdown"),
    ("milestones/MX/tokens/cw1h", 2000, "cache write 1h from the ephemeral_1h breakdown"),
    ("milestones/MX/tokens/cr", 15000, "cache read MX"),
    ("milestones/MX/tokens/output", 1251, "output MX"),
    ("milestones/MX/cost", 0.036515, "agent cost MX (prices from the file, fast 2x, cw5 1.25x, cw1h 2x)"),
    ("milestones/MX/agents", 3, "agents MX: a1, a2, d1 (a9 without a transcript does not count)"),
    ("milestones/MX/workflows", 2, "workflows MX"),
    ("milestones/MX/active_hours", 1.25 + 1 / 6, "union of active hours: 10:00-11:15 and 11:40-11:50 (a1 ends at "
     "11:00 because of the <synthetic> timestamp, not at 13:00)"),
    ("milestones/MX/agent_hours", 2 + 1 / 6, "agent-hours = sum of the durations"),
    ("milestones/MX/active_hours_sum_workflow", 1.25 + 1 / 6, "Σ active hours per workflow"),
    ("milestones/MZ/agents", 1, "label override: record test -> MZ"),
    ("milestones/MZ/cost", 0.0045, "cost MZ"),
    ("milestones/MY/agents", 1, "agents MY"),
    ("milestones/MY/cost", 0.0002, "cost MY"),
    ("milestones/MY/active_hours", 0.25, "active hours MY"),
    ("orchestrator/FIRST/cost", 0.00011, "orchestrator before the first period"),
    ("orchestrator/MX/calls", 2, "orchestrator: duplicate msg_o2 counts once, msg_o4 after the cut-off is ignored"),
    ("orchestrator/MX/cost", 0.0335, "orchestrator cost MX"),
    ("compaction/FIRST/calls", 1, "compaction dedupes requestId req_1"),
    ("compaction/FIRST/cost", 0.0135, "compaction req_1 with the model from sent (model-test-b)"),
    ("compaction/MX/cost", 0.0011, "compaction req_2 switches to model-test-a; req_3 after the cut-off is ignored"),
    ("loose/FIRST/agents", 1, "loose subagents"),
    ("loose/FIRST/cost", 0.0001, "cost of loose subagents"),
    ("totals/MX/total", 0.071115, "total MX = agents + orchestrator + compaction"),
    ("totals/FIRST/total", 0.01371, "total of the first period"),
    ("grand_total", 0.071115 + 0.01371 + 0.0045 + 0.0002, "grand total"),
    ("focus_workflows/0/workflow", "wf_aaaaaaaa-001", "focus workflows ordered by start time"),
    ("focus_workflows/0/cost_orchestrator", 0.0315, "orchestrator 10:20 goes to workflow 001"),
    ("focus_workflows/1/cost_orchestrator", 0.002, "orchestrator 11:50 goes to workflow 004 (start 11:40)"),
    ("focus_workflows/0/last_ctx_tokens", 12000 + 510, "context of the last calls a1 (msg_2) + a2 (msg_5)"),
    ("loose/MX/agents", 3, "loose subagents of period MX: the start is the first assistant message (10:05, not 08:00)"),
    ("stages/S1/agents", 1, "stage summary per first word of the label"),
    ("focus_composition/cost", 0.071115, "cost composition of the focus = total MX"),
    ("skipped/synthetic", 1, "<synthetic> message recorded as skipped"),
    ("skipped/bad_json_lines", 1, "broken JSON line skipped"),
    ("cutoff", "2026-01-01T12:00:00Z", "cut-off point"),
    ("prices/file", "prices.json", "name of the price file recorded without its path"),
    ("prices/date", "2026-01-01", "date of the price file"),
]
for path, want, desc in cases:
    try:
        got = get(path)
    except (KeyError, IndexError, TypeError) as e:
        print(f"FAILED\t{desc}: {path} does not exist ({e})")
        continue
    ok = abs(got - want) < 1e-9 if isinstance(want, float) else got == want
    print(f"{'ok' if ok else 'FAILED'}\t{desc}" + ("" if ok else f": {path} = {got!r}, want {want!r}"))
if "MZ" in d.get("orchestrator", {}) or "wf_cccccccc-003" in json.dumps(d):
    print("FAILED\ta workflow after the cut-off point must not appear")
else:
    print("ok\ta workflow after the cut-off point does not appear and needs no map")
PY
while IFS=$'\t' read -r st desc; do
  [ "$st" = ok ]
  check $? "$desc" "$desc"
done <"$work/checks.txt"

md="$work/out/cost-20260101T120000Z.md"
[ -s "$md" ] && grep -q '^| MX | 2 | 3 | 4 | 2 |' "$md" && grep -q '^| \*\*All\*\*' "$md"
check $? "the Markdown report has the MX row and the total" "$(head -c 600 "$md" 2>/dev/null)"
st="$work/out/stage-20260101T120000Z.tsv"
[ "$(cat "$st" 2>/dev/null)" = "$(printf 'S1\t1\t1.00\t0.03\nS2\t1\t1.00\t0.00\nS4\t1\t0.17\t0.00')" ]
check $? "stage summary TSV" "$(cat "$st" 2>/dev/null)"

# --label-map: the ownership table form (S4 is not in the test table = other) and the regex form.
run_cost --prices "$work/prices.json" --workflows "$work/workflows.tsv" --focus MX --label-map "$work/owners.tsv" \
  --out "$work/out2" >/dev/null 2>&1
want="$(printf '%s\n' $'other\t-\t2\t0.35\t0.35\t0.00' $'other\tS4\t1\t0.17\t0.17\t0.00' \
  $'review\tR0\t1\t0.50\t0.50\t0.00' $'stage\tS1\t1\t1.00\t1.00\t0.03' $'stage\tS2\t1\t1.00\t1.00\t0.00')"
got="$(cat "$work/out2/label-20260101T120000Z.tsv" 2>/dev/null)"
[ "$got" = "$want" ]
check $? "--label-map ownership table: stage, review, and other (no stage name, no meta.json, not in the table)" "$got"
out="$(run_cost --prices "$work/prices.json" --workflows "$work/workflows.tsv" --focus MX --label-map "$work/owners.tsv" 2>&1)"
[[ "$out" == *"| stage | S1 | 1 | 1.00 | 1.00 | 2 | "* &&
  "$out" == *"Union of active hours per kind: other 0.52, review 0.50, stage 1.25."* ]]
check $? "--label-map: the table and the union of active hours per kind in the report" "$(grep -A9 'Per kind' <<<"$out")"
run_cost --prices "$work/prices.json" --workflows "$work/workflows.tsv" --focus MX --label-map "$work/label.tsv" \
  --out "$work/out3" >/dev/null 2>&1
got="$(cut -f1-3 "$work/out3/label-20260101T120000Z.tsv" 2>/dev/null)"
[ "$got" = "$(printf 'foundation\tS1 test\t1\nfoundation\tS2 test\t1\nother\t-\t3\nreview\treview\t1')" ]
check $? "--label-map regex form: the first match wins, the rest is other" "$got"
printf 'foundation\n' >"$work/broken.tsv"
printf '(\tfoundation\n' >"$work/broken2.tsv"
for f in broken.tsv broken2.tsv missing.tsv; do
  run_cost --prices "$work/prices.json" --workflows "$work/workflows.tsv" --label-map "$work/$f" >/dev/null 2>&1
  [ $? -eq 2 ]
  check $? "--label-map $f rejected: code 2"
done
python3 -I -B - "$cost" "$here/../../docs/m6/owners.tsv" <<'PY'
import importlib.util, sys
sp = importlib.util.spec_from_file_location("cost", sys.argv[1])
m = importlib.util.module_from_spec(sp)
sp.loader.exec_module(m)
f = m.load_label_map(sys.argv[2])
want = {"Karat M6 stage S4 CI M6": ("stage", "S4"), "M6 S7a newsite": ("stage", "S7a"), "G1 gate": ("gate", "G1"),
        "M6 G2-fix-b": ("fix", "G2-fix-b"), "review G1 lens a": ("review", "G1"), "S22b stamp": ("closing", "S22b"),
        "riset newsite": ("research", "-"), "stage S99": ("other", "S99"), "check M6": ("other", "-")}
bad = {k: f(k) for k, v in want.items() if f(k) != v}
sys.exit(f"{bad}" if bad else 0)
PY
check $? "--label-map docs/m6/owners.tsv: kind by stage name"

# Typed failures.
out="$(run_cost --prices "$work/prices-without-b.json" --workflows "$work/workflows.tsv" 2>&1)"
rc=$?
[ "$rc" -eq 2 ] && [[ "$out" == *"model without a price"*"model-test-b"* ]]
check $? "model without a price: code 2 and the model name" "rc=$rc $out"
out="$(run_cost --prices "$work/prices.json" --workflows "$work/workflows-incomplete.tsv" 2>&1)"
rc=$?
[ "$rc" -eq 2 ] && [[ "$out" == *"workflow without a milestone"*"wf_bbbbbbbb-002"* ]]
check $? "active workflow that is not in the map: code 2" "rc=$rc $out"
out="$(env -u KARAT_COST_PRICES python3 -I "$cost" --session-jsonl "$work/proj/test-session.jsonl" \
  --workflows "$work/workflows.tsv" --cutoff 2026-01-01T12:00:00Z 2>&1)"
rc=$?
[ "$rc" -eq 2 ] && [[ "$out" == *"--prices"* ]]
check $? "without --prices: code 2 (no embedded prices)" "rc=$rc $out"
out="$(run_cost --prices "$work/prices.json" --workflows "$work/workflows.tsv" --orch-period wrong 2>&1)"
rc=$?
[ "$rc" -eq 2 ]
check $? "--orch-period without '=': code 2" "rc=$rc $out"
out="$(python3 -I "$cost" --session-jsonl "$work/proj/test-session.jsonl" --prices "$work/prices.json" \
  --workflows "$work/workflows.tsv" --cutoff 2026-01-01T12:00:00Z --focus MX 2>&1)"
rc=$?
[ "$rc" -eq 0 ] && [[ "$out" == *"# Cost and time (cut-off point 2026-01-01T12:00:00Z)"* ]] &&
  [[ "$out" == *"| Orchestrator (main session) | initial |"* ]] &&
  [[ "$out" != *"| Orchestrator (main session) | MX |"* ]]
check $? "without --out/--json: report to stdout; without --orch-period all orchestrator lines get the label 'initial'" \
  "rc=$rc"

# loc.py on a synthetic git repo: the main numbers are the same as the way of the M1-M4 scripts (artifact +1 per file),
# *_exact without the artifact; stages without rename detection (a moved file = deleted + added), the root commit counts
# too.
loc="$here/loc.py"
repo="$work/repo"
mkdir -p "$repo/crates/karat-x/src" "$repo/crates/karat-x/tests" "$repo/crates/karat-difftest/src" \
  "$repo/scenarios/read/x" "$repo/e2e/tests"
g() { GIT_AUTHOR_NAME=test GIT_AUTHOR_EMAIL=test GIT_COMMITTER_NAME=test GIT_COMMITTER_EMAIL=test \
  git -C "$repo" -c commit.gpgsign=false "$@" >/dev/null 2>&1; }
g init -q
printf 'fn a() {}\nfn b() {}\nfn c() {}\n#[cfg(test)]\n#[test]\nfn t() {}\n' >"$repo/crates/karat-x/src/a.rs"
echo 'x: 1' >"$repo/scenarios/read/x/a.yaml"
echo '// spec' >"$repo/e2e/tests/a.spec.ts"
g add -A && g commit -q -m "start (ORCH)"
printf 'fn d() {}\nfn e() {}\n' >"$repo/crates/karat-x/src/b.rs"
printf 'fn h() {}\n#[cfg(test)]\n#[tokio::test]\n' >"$repo/crates/karat-difftest/src/h.rs"
printf 'use x;\n#[test]\nfn u() {}\n// end\n' >"$repo/crates/karat-x/tests/t.rs"
g add -A && g commit -q -m "FR-X (S1): add b"
mkdir -p "$repo/crates/karat-x/src/a" && g mv crates/karat-x/src/a.rs crates/karat-x/src/a/mod.rs &&
  g commit -q -m "FR-Y, M5-D1 (S3b): move a"
python3 -I "$loc" --repo "$repo" snapshot --json >"$work/loc-snap.json" 2>&1
python3 -I "$loc" --repo "$repo" --json stages HEAD >"$work/loc-stages.json" 2>&1
python3 -I - "$work/loc-snap.json" "$work/loc-stages.json" >"$work/checks-loc.txt" 2>&1 <<'PY'
import json, sys
try:
    snap, st = json.load(open(sys.argv[1])), json.load(open(sys.argv[2]))
except (OSError, ValueError) as e:
    print(f"FAILED\tcannot read the output of loc.py: {e}")
    sys.exit(0)
cases = [
    (snap.get("production_lines"), 7, "loc snapshot: production the M1-M4 way (a 3, b 2+1 artifact, h 1)"),
    (snap.get("production_lines_exact"), 6, "loc snapshot: production without the artifact"),
    (snap.get("test_lines"), 12, "loc snapshot: tests the M1-M4 way (src after cfg(test), all of tests/)"),
    (snap.get("test_lines_exact"), 9, "loc snapshot: tests without the artifact"),
    (snap.get("production_lines_harness"), 1, "loc snapshot: production of the karat-difftest harness"),
    (snap.get("rust_tests"), 3, "loc snapshot: #[test] and #[tokio::test]"),
    (snap.get("scenarios_by_dir"), {"read": 1}, "loc snapshot: scenarios per directory"),
    (snap.get("e2e_specs"), 1, "loc snapshot: E2E specs"),
    ((st.get("ORCH") or {}).get("production_added"), 3, "loc stages: the root commit counts"),
    ((st.get("S1") or {}).get("production_added"), 2, "loc stages: production S1 (tests/ does not count)"),
    ((st.get("S1") or {}).get("harness_production_added"), 1, "loc stages: harness production S1"),
    ((st.get("S1") or {}).get("harness_test_added"), 2, "loc stages: harness tests S1"),
    ((st.get("S3b") or {}).get("production_removed"), 3, "loc stages: moved file = deleted (no rename detection)"),
    ((st.get("S3b") or {}).get("test_src_added"), 3, "loc stages: tests in src of a moved file"),
    ((st.get("S3b") or {}).get("commits"), 1, "loc stages: stage S3b from the commit subject"),
]
for got, want, desc in cases:
    print(f"{'ok' if got == want else 'FAILED'}\t{desc}" + ("" if got == want else f": {got!r}, want {want!r}"))
PY
while IFS=$'\t' read -r st desc; do
  [ "$st" = ok ]
  check $? "$desc" "$desc"
done <"$work/checks-loc.txt"

# No embedded local values (U9, K-M5-2): home path, session ID (UUID), email address, host user name. The host values
# are read when the test runs, not written in this script.
uuid='[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}'
email='[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[a-z]{2,}'
hits="$(grep -nE "/home/|/Users/|/tmp/claude-|$uuid|$email" "$here"/*.py 2>/dev/null
  grep -nF -e "$HOME" -e "$(id -un)" "$here"/*.py 2>/dev/null)"
[ -z "$hits" ]
check $? "scripts/report/*.py without a home path, session ID, or email address" "$hits"
hits="$(grep -nE '"claude-[a-z0-9-]+"\s*:\s*\(' "$here"/*.py 2>/dev/null)"
[ -z "$hits" ]
check $? "cost.py without an embedded table of model prices" "$hits"

echo "test-cost: $pass passed, $fail failed"
if [ "$fail" -eq 0 ]; then
  rm -rf "$work"
  exit 0
fi
echo "work directory kept: $work"
exit 1
