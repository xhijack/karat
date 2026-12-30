#!/usr/bin/env python3
"""Cost and time of the Karat workflows from the agent transcripts (docs/m5/plan.md section 11 items 1-2; method of
docs/m4/bench.md 7.7, used by the cost script of S18 M4 and docs/m4/report.md sections 3-4).

This repo is public (docs/m5/plan.md K-M5-2, U9): the script embeds no local values. The transcript paths, the bounds of
the orchestrator session, and the model prices all come from arguments or the environment. Transcripts are not copied
into the repo; only aggregate numbers, agent labels, and workflow IDs go into the report.

Usage:
  python3 -I scripts/report/cost.py --session-jsonl <project>/<session>.jsonl --prices <prices.json> \\
      [--workflows docs/m5/workflows.tsv] [--cutoff ISO8601|HEAD|now] [--focus M5] \\
      [--orch-period 2026-12-11T02:32:00Z=M4 ...] [--orch-first M0-M3] [--compaction-model MODEL] \\
      [--label-map docs/m6/owners.tsv] [--out DIR] [--json FILE] [--repo DIR]

Environment instead of arguments: KARAT_COST_SESSION_JSONL, KARAT_COST_PRICES.

Input:
- --session-jsonl: transcript of the orchestrator session. The session directory (default: the same path without
  `.jsonl`, change it with --session-dir) holds `subagents/workflows/<wf>/{journal.jsonl,agent-<id>.jsonl}`,
  `subagents/agent-*.jsonl` (loose subagents), and `subagents/model-calls/calls.jsonl.record` (compaction calls).
- --prices: a dated JSON file (example scripts/report/prices-20261103.json): `models.<id>.{input,output,cache_read}` and
  optionally `fast.{...}` in USD per million tokens, plus `cache_write_5m_x_input` and `cache_write_1h_x_input`. Read
  the prices again from the claude-api skill at report time, not from memory.
- --workflows: map workflow -> milestone (format in the header of docs/m5/workflows.tsv). A line with a label overrides
  the `*` line.
- --orch-period ISO=LABEL (repeatable): lines of the orchestrator session, compaction calls, and loose subagents from
  ISO on get LABEL until the next period. Before the first period: --orch-first (default "initial").
- --label-map: agent label -> kind of work (M6-D26). Two forms: the ownership table (docs/m6/owners.tsv: first column =
  stage name; the first stage name in the label decides the kind stage, gate, fix, review, closing, ORCH), or lines
  `<regex><TAB><kind>` (the first match wins). Labels of workflow agents come from journal.jsonl, labels of loose
  subagents from `description` in agent-<id>.meta.json. What does not match goes to `other`; it is not dropped.
- --cutoff: cut-off point (default HEAD = commit time of HEAD in --repo). Transcript lines after it are ignored
  completely (usage and timestamps).

Algorithm (bench.md 7.7):
- `message.usage` is read once per `message.id` in every transcript (one response is written to several lines); the
  model `<synthetic>` is skipped. Compaction: `attachment.came.usage` once per `requestId`, the model from the last
  `attachment.sent` before it.
- Categories: input, cache write 5 minutes, cache write 1 hour (`cache_creation.ephemeral_*`; without a breakdown:
  `cache_creation_input_tokens` counts as 5 minutes), cache read, output. `usage.speed == "fast"` uses the `fast`
  prices.
- Unique tool calls per `tool_use.id`.
- Active hours = union of the intervals [first, last assistant message] per agent; agent-hours = sum of the agent
  durations. Other lines are not used: transcripts of continued agents carry inherited attachments with timestamps from
  before their agent started (docs/m6/ci.md pitfall 13; rule of docs/m5/handoff-keputusan.md section 1). Agents without
  an assistant message before the cut-off point do not count.
- The orchestrator cost of the focus milestone is split per workflow by the start time of the workflows (lines before
  the first workflow of that milestone go to the first workflow).

Output: <out>/cost-<cutoff>.md (tables), <out>/stage-<cutoff>.tsv (per first word of the agent label of the focus
milestone: number of agents, agent-hours, cost), with --label-map also <out>/label-<cutoff>.tsv (kind, name, agents,
active hours, agent-hours, cost; workflow agents and loose subagents of the focus milestone), and --json (all raw
numbers). Exit code 2 for invalid input (model without a price, workflow without a milestone, wrong arguments).
"""
import argparse
import bisect
import datetime as dt
import json
import os
import re
import subprocess
import sys
from collections import Counter, defaultdict

CATS = ("input", "cw5", "cw1h", "cr", "output")
CAT_LABEL = {"input": "input", "cw5": "cache write 5m", "cw1h": "cache write 1h", "cr": "cache read",
             "output": "output"}


class InputError(Exception):
    pass


def ts(s):
    return dt.datetime.fromisoformat(s.replace("Z", "+00:00")).astimezone(dt.timezone.utc)


def iso(t):
    return t.strftime("%Y-%m-%dT%H:%M:%SZ")


class Prices:
    def __init__(self, path):
        try:
            with open(path) as f:
                d = json.load(f)
        except (OSError, ValueError) as e:
            raise InputError(f"cannot read the price file: {path}: {e}")
        self.file = os.path.basename(path)
        self.date = d.get("date", "")
        self.source = d.get("source", "")
        try:
            self.x5 = float(d["cache_write_5m_x_input"])
            self.x1h = float(d["cache_write_1h_x_input"])
            models = d["models"]
        except (KeyError, TypeError, ValueError) as e:
            raise InputError(f"price file {path} without {e}")
        if not isinstance(models, dict) or not models:
            raise InputError(f"price file {path}: models is empty")
        self.models = models

    def rates(self, model, fast):
        m = self.models.get(model)
        if m is None:
            raise InputError(f"model without a price in {self.file}: {model!r}")
        if fast:
            m = m.get("fast")
            if m is None:
                raise InputError(f"model {model!r} uses fast mode but {self.file} has no fast price")
        try:
            pi, po, pcr = float(m["input"]), float(m["output"]), float(m["cache_read"])
        except (KeyError, TypeError, ValueError) as e:
            raise InputError(f"the price of {model!r} in {self.file} is incomplete: {e}")
        return {"input": pi, "cw5": pi * self.x5, "cw1h": pi * self.x1h, "cr": pcr, "output": po}


class Acc:
    def __init__(self):
        self.tok = Counter()
        self.cost = defaultdict(float)
        self.calls = 0
        self.tools = 0
        self.fast = 0
        self.models = Counter()

    def add_usage(self, prices, model, u):
        cc = u.get("cache_creation") or {}
        cw5 = cc.get("ephemeral_5m_input_tokens")
        cw1h = cc.get("ephemeral_1h_input_tokens")
        if cw5 is None and cw1h is None:
            cw5, cw1h = u.get("cache_creation_input_tokens", 0) or 0, 0
        vals = {"input": u.get("input_tokens", 0) or 0, "cw5": cw5 or 0, "cw1h": cw1h or 0,
                "cr": u.get("cache_read_input_tokens", 0) or 0, "output": u.get("output_tokens", 0) or 0}
        fast = u.get("speed") == "fast"
        rates = prices.rates(model, fast)
        for k in CATS:
            self.tok[k] += vals[k]
            self.cost[k] += vals[k] * rates[k] / 1e6
        self.calls += 1
        self.fast += int(fast)
        self.models[model] += 1

    def merge(self, o):
        self.tok.update(o.tok)
        for k in CATS:
            self.cost[k] += o.cost[k]
        self.calls += o.calls
        self.tools += o.tools
        self.fast += o.fast
        self.models.update(o.models)

    @property
    def total(self):
        return sum(self.cost[k] for k in CATS)

    def as_dict(self):
        return {"calls": self.calls, "tools": self.tools, "fast_calls": self.fast,
                "tokens": {k: self.tok[k] for k in CATS}, "cost_by_category": {k: self.cost[k] for k in CATS},
                "cost": self.total, "models": dict(self.models)}


class Stats:
    def __init__(self):
        self.no_ts = 0
        self.synthetic = 0
        self.bad_json = 0


def iter_json(path, stats):
    with open(path, errors="replace") as f:
        for line in f:
            try:
                yield json.loads(line)
            except ValueError:
                stats.bad_json += 1


def read_transcript(path, cutoff, prices, stats):
    """(Acc, first, last, last_ctx) of one transcript; last_ctx = input+cache write+cache read of the last call."""
    acc, seen, tools = Acc(), set(), set()
    first = last = None
    last_ctx = 0
    for j in iter_json(path, stats):
        t = j.get("timestamp")
        if not t:
            if j.get("type") == "assistant":
                stats.no_ts += 1
            continue
        tt = ts(t)
        if tt > cutoff:
            continue
        if j.get("type") != "assistant":
            continue
        first = first or tt
        last = tt
        m = j.get("message") or {}
        for b in m.get("content") or []:
            if isinstance(b, dict) and b.get("type") == "tool_use" and b.get("id"):
                tools.add(b["id"])
        mid, u = m.get("id"), m.get("usage")
        if not mid or not u or mid in seen:
            continue
        seen.add(mid)
        if m.get("model") == "<synthetic>":  # synthetic client message (e.g. an API error), not a model call
            stats.synthetic += 1
            continue
        acc.add_usage(prices, m.get("model"), u)
        last_ctx = sum(u.get(k, 0) or 0 for k in ("input_tokens", "cache_creation_input_tokens",
                                                   "cache_read_input_tokens"))
    acc.tools = len(tools)
    return acc, first, last, last_ctx


def union_hours(intervals):
    iv = sorted((a, b) for a, b in intervals if a and b)
    total, cur = 0.0, None
    for a, b in iv:
        if cur is None or a > cur[1]:
            if cur:
                total += (cur[1] - cur[0]).total_seconds()
            cur = [a, b]
        else:
            cur[1] = max(cur[1], b)
    if cur:
        total += (cur[1] - cur[0]).total_seconds()
    return total / 3600


def load_workflows(path):
    """{wf: {"*": (ms, content), label: (ms, content)}} and the milestones in order of appearance."""
    table, order, header = {}, [], None
    try:
        lines = open(path).read().splitlines()
    except OSError as e:
        raise InputError(f"cannot read the workflow map: {path}: {e}")
    for n, line in enumerate(lines, 1):
        if not line.strip() or line.startswith("#"):
            continue
        cols = line.split("\t")
        if header is None:
            header = cols
            if cols[:3] != ["workflow", "milestone", "agen"]:
                raise InputError(f"{path}:{n}: the header must start with workflow, milestone, agen")
            continue
        if len(cols) < 3 or not cols[0] or not cols[1] or not cols[2]:
            raise InputError(f"{path}:{n}: line with too few columns")
        wf, ms, agent = cols[0], cols[1], cols[2]
        content = cols[3] if len(cols) > 3 else ""
        if agent in table.setdefault(wf, {}):
            raise InputError(f"{path}:{n}: duplicate line for {wf} agent {agent!r}")
        table[wf][agent] = (ms, content)
        if ms not in order:
            order.append(ms)
    if header is None:
        raise InputError(f"{path}: no header")
    return table, order


OWNER_STAGE = re.compile(r"\*|S\d+[ab]?|G\d+(?:-fix(?:-[a-z])?)?|B\d+|R\d+[A-Z]?|ORCH")
LABEL_STAGE = re.compile(r"(?<![\w-])(S\d+[ab]?|G\d+(?:-fix(?:-[a-z])?)?|R\d+[A-Z]?|ORCH)(?![\w])")


def owner_kind(label, known):
    """(kind, name) of an agent label by the first stage name in it; a name outside the ownership table = `other`."""
    m = LABEL_STAGE.search(label)
    name = m.group(1) if m else None
    if name is None:
        return ("research" if re.search(r"\briset\b", label, re.I) else "other"), "-"
    if name.startswith("R") or re.search(r"\breview", label, re.I):
        return "review", name
    if name == "ORCH":
        return "ORCH", name
    if re.sub(r"-fix(-[a-z])?$", "", name) not in known:
        return "other", name
    if name.startswith("G"):
        return ("fix" if "-fix" in name else "gate"), name
    return ("closing" if name.startswith("S22") else "stage"), name


def load_label_map(path):
    """Function label -> (kind, name) from --label-map (two forms, see the module docstring)."""
    try:
        with open(path, encoding="utf-8") as f:
            rows = [x.rstrip("\n").split("\t") for x in f if x.strip() and not x.startswith("#")]
    except OSError as e:
        raise InputError(f"cannot read the label map: {path}: {e}")
    if not rows or any(len(r) < 2 or not r[0] or not r[1] for r in rows):
        raise InputError(f"label map is empty or has a line with too few columns: {path}")
    if all(OWNER_STAGE.fullmatch(r[0]) for r in rows):
        known = {re.sub(r"-fix(-[a-z])?$", "", r[0]) for r in rows}
        # The rows of closed gates are removed from the table (owners.tsv), so G1..G4 are always known.
        known |= {f"G{i}" for i in range(1, 5)}
        return lambda label: owner_kind(label, known)
    try:
        rules = [(re.compile(r[0]), r[1]) for r in rows]
    except re.error as e:
        raise InputError(f"label map {path}: invalid regex: {e}")

    def by_regex(label):
        for rx, kind in rules:
            m = rx.search(label)
            if m:
                return kind, m.group(0) or "-"
        return "other", "-"
    return by_regex


def parse_periods(specs):
    out = []
    for s in specs:
        if "=" not in s:
            raise InputError(f"--orch-period must be ISO=LABEL: {s!r}")
        t, label = s.rsplit("=", 1)
        try:
            out.append((ts(t), label))
        except ValueError:
            raise InputError(f"--orch-period with an invalid time: {t!r}")
        if not label:
            raise InputError(f"--orch-period without a label: {s!r}")
    out.sort()
    return out


def period_of(periods, first_label, t):
    starts = [p[0] for p in periods]
    i = bisect.bisect_right(starts, t)
    return periods[i - 1][1] if i else first_label


def git_head_time(repo):
    try:
        out = subprocess.run(["git", "-C", repo, "log", "-1", "--format=%cI"], capture_output=True, text=True,
                             check=True).stdout.strip()
    except (OSError, subprocess.CalledProcessError) as e:
        raise InputError(f"cannot read the commit time of HEAD in {repo}: {e}")
    return ts(out)


def collect(a, prices, cutoff, wf_table, periods, stats):
    session_dir = a.session_dir or (a.session_jsonl[:-6] if a.session_jsonl.endswith(".jsonl") else None)
    if not session_dir:
        raise InputError("--session-dir is required if --session-jsonl does not end in .jsonl")
    wf_dir = os.path.join(session_dir, "subagents", "workflows")
    agents = []
    for wf in sorted(os.listdir(wf_dir)) if os.path.isdir(wf_dir) else []:
        d = os.path.join(wf_dir, wf)
        jp = os.path.join(d, "journal.jsonl")
        if not os.path.exists(jp):
            continue
        started = []
        for j in iter_json(jp, stats):
            if j.get("type") == "started" and j.get("agentId"):
                started.append((j["agentId"], j.get("label") or "", j.get("phase") or ""))
        for aid, label, phase in started:
            p = os.path.join(d, f"agent-{aid}.jsonl")
            if not os.path.exists(p):
                continue
            acc, first, last, ctx = read_transcript(p, cutoff, prices, stats)
            if first is None:
                continue
            rows = wf_table.get(wf)
            if rows is None:
                raise InputError(f"workflow without a milestone in the map: {wf} (agent {label!r} was active before "
                                 f"the cut-off point)")
            ms, content = rows.get(label) or rows.get("*") or (None, None)
            if ms is None:
                raise InputError(f"agent {label!r} of workflow {wf} has no `*` or label line in the map")
            agents.append(dict(wf=wf, ms=ms, content=(rows.get("*") or (ms, content))[1], aid=aid, label=label,
                               phase=phase, acc=acc, first=first, last=last, ctx=ctx))

    # Orchestrator session: dedupe message.id, label per period.
    orch = defaultdict(Acc)
    orch_lines = []  # (t, label, model, usage) for the split per workflow
    seen = set()
    if not os.path.exists(a.session_jsonl):
        raise InputError(f"the session transcript does not exist: {a.session_jsonl}")
    for j in iter_json(a.session_jsonl, stats):
        if j.get("type") != "assistant":
            continue
        t = j.get("timestamp")
        if not t:
            stats.no_ts += 1
            continue
        tt = ts(t)
        if tt > cutoff:
            continue
        m = j.get("message") or {}
        mid, u = m.get("id"), m.get("usage")
        if not mid or not u or mid in seen:
            continue
        seen.add(mid)
        if m.get("model") == "<synthetic>":
            stats.synthetic += 1
            continue
        lab = period_of(periods, a.orch_first, tt)
        orch[lab].add_usage(prices, m.get("model"), u)
        orch_lines.append((tt, lab, m.get("model"), u))

    # Compaction calls: dedupe requestId, model from the last `sent`.
    comp = defaultdict(Acc)
    mc = os.path.join(session_dir, "subagents", "model-calls", "calls.jsonl.record")
    if os.path.exists(mc):
        seen, last_model = set(), a.compaction_model
        for j in iter_json(mc, stats):
            at = j.get("attachment") or {}
            if isinstance(at.get("sent"), dict) and at["sent"].get("model"):
                last_model = at["sent"]["model"]
            came = at.get("came")
            if not isinstance(came, dict) or not came.get("usage"):
                continue
            t = j.get("timestamp")
            rid = came.get("requestId") or j.get("uuid")
            if not t or rid in seen or ts(t) > cutoff:
                continue
            seen.add(rid)
            if not last_model:
                raise InputError("compaction call without a `sent` before it; pass --compaction-model")
            comp[period_of(periods, a.orch_first, ts(t))].add_usage(prices, last_model, came["usage"])

    # Loose subagents: period label from the first timestamp.
    loose = defaultdict(Acc)
    loose_n = Counter()
    loose_agents = []
    ld = os.path.join(session_dir, "subagents")
    for fn in sorted(os.listdir(ld)) if os.path.isdir(ld) else []:
        if fn.startswith("agent-") and fn.endswith(".jsonl"):
            acc, first, last, _ = read_transcript(os.path.join(ld, fn), cutoff, prices, stats)
            if first:
                lab = period_of(periods, a.orch_first, first)
                loose[lab].merge(acc)
                loose_n[lab] += 1
                try:
                    with open(os.path.join(ld, fn[:-6] + ".meta.json"), encoding="utf-8") as f:
                        label = str(json.load(f).get("description") or "")
                except (OSError, ValueError, AttributeError):
                    label = ""
                loose_agents.append(dict(ms=lab, label=label, acc=acc, first=first, last=last))
    return agents, orch, orch_lines, comp, loose, loose_n, loose_agents


def label_table(agents, classify):
    """{(kind, name): summary} of the agents (workflow and loose) by the label map."""
    groups = defaultdict(list)
    for x in agents:
        groups[classify(x["label"])].append(x)
    out = {}
    for key, xs in sorted(groups.items()):
        out[key] = {"agents": len(xs), "active_hours": union_hours([(x["first"], x["last"]) for x in xs]),
                    "agent_hours": sum((x["last"] - x["first"]).total_seconds() for x in xs) / 3600,
                    "calls": sum(x["acc"].calls for x in xs), "cost": sum(x["acc"].total for x in xs)}
    return out


def fmt_m(n):
    return f"{n / 1e6:,.2f}"


def num(n):
    return f"{n:,}"


def money(x):
    if abs(x) < 10:
        return f"${x:,.2f}"
    return f"${x:,.0f}"


def hrs(x):
    return f"{x:.2f}"


def tok_cells(acc):
    return " | ".join(f"{fmt_m(acc.tok[k])} M" for k in CATS)


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    here = os.path.dirname(os.path.abspath(__file__))
    repo_default = os.path.dirname(os.path.dirname(here))
    ap.add_argument("--session-jsonl", default=os.environ.get("KARAT_COST_SESSION_JSONL"))
    ap.add_argument("--session-dir")
    ap.add_argument("--prices", default=os.environ.get("KARAT_COST_PRICES"))
    ap.add_argument("--workflows", default=os.path.join(repo_default, "docs", "m5", "workflows.tsv"))
    ap.add_argument("--cutoff", default="HEAD")
    ap.add_argument("--focus")
    ap.add_argument("--orch-period", action="append", default=[])
    ap.add_argument("--orch-first", default="initial")
    ap.add_argument("--compaction-model")
    ap.add_argument("--label-map")
    ap.add_argument("--out")
    ap.add_argument("--json")
    ap.add_argument("--repo", default=repo_default)
    a = ap.parse_args(argv)
    try:
        if not a.session_jsonl:
            raise InputError("--session-jsonl (or KARAT_COST_SESSION_JSONL) is required")
        if not a.prices:
            raise InputError("--prices (or KARAT_COST_PRICES) is required: the script embeds no prices")
        prices = Prices(a.prices)
        if a.cutoff == "HEAD":
            cutoff = git_head_time(a.repo)
        elif a.cutoff == "now":
            cutoff = dt.datetime.now(dt.timezone.utc).replace(microsecond=0)
        else:
            try:
                cutoff = ts(a.cutoff)
            except ValueError:
                raise InputError(f"invalid --cutoff: {a.cutoff!r}")
        wf_table, ms_order = load_workflows(a.workflows)
        periods = parse_periods(a.orch_period)
        classify = load_label_map(a.label_map) if a.label_map else None
        stats = Stats()
        agents, orch, orch_lines, comp, loose, loose_n, loose_agents = collect(a, prices, cutoff, wf_table, periods, stats)
        report(a, prices, cutoff, ms_order, agents, orch, orch_lines, comp, loose, loose_n, stats, loose_agents, classify)
    except InputError as e:
        print(f"cost.py: {e}", file=sys.stderr)
        return 2
    return 0


def report(a, prices, cutoff, ms_order, agents, orch, orch_lines, comp, loose, loose_n, stats, loose_agents, classify):
    present = [m for m in ms_order if any(x["ms"] == m for x in agents)]
    focus = a.focus or (present[-1] if present else None)
    out, data = [], {"cutoff": iso(cutoff), "focus": focus,
                     "prices": {"file": prices.file, "date": prices.date, "source": prices.source},
                     "milestones": {}, "orchestrator": {}, "compaction": {}, "loose": {}, "totals": {}}
    P = out.append
    P(f"# Cost and time (cut-off point {iso(cutoff)})\n")
    P(f"Prices: `{prices.file}` (date {prices.date or '-'}); usage once per `message.id`, compaction per "
      f"`requestId`; active hours = union of the intervals per agent.\n")
    P("## Per milestone (workflow agents)\n")
    P("| Milestone | Workflows | Agents | API calls | Tool calls | Input | Cache write 5m | Cache write 1h | "
      "Cache read | Output | Active hours (union) | Active hours (Σ per workflow) | Agent-hours | API-equivalent cost |")
    P("|" + " --- |" * 14)
    for ms in present:
        xs = [x for x in agents if x["ms"] == ms]
        acc = Acc()
        for x in xs:
            acc.merge(x["acc"])
        act = union_hours([(x["first"], x["last"]) for x in xs])
        wfs = sorted({x["wf"] for x in xs})
        act_wf = sum(union_hours([(x["first"], x["last"]) for x in xs if x["wf"] == w]) for w in wfs)
        ah = sum((x["last"] - x["first"]).total_seconds() for x in xs) / 3600
        data["milestones"][ms] = dict(acc.as_dict(), workflows=len(wfs), agents=len(xs), active_hours=act,
                                      active_hours_sum_workflow=act_wf, agent_hours=ah)
        P(f"| {ms} | {len(wfs)} | {len(xs)} | {num(acc.calls)} | {num(acc.tools)} | {tok_cells(acc)} | {hrs(act)} | "
          f"{hrs(act_wf)} | {hrs(ah)} | {money(acc.total)} |")
    P("\n## Orchestrator session, compaction, loose subagents (per period)\n")
    P("| Component | Period | Agents | API calls | Tool calls | Input | Cache write 5m | Cache write 1h | "
      "Cache read | Output | API-equivalent cost |")
    P("|" + " --- |" * 11)
    labels = [a.orch_first] + [p for _, p in parse_periods(a.orch_period)]
    seen_l = []
    for lab in labels + sorted(set(orch) | set(comp) | set(loose)):
        if lab not in seen_l:
            seen_l.append(lab)
    for name, src, key in (("Orchestrator (main session)", orch, "orchestrator"),
                           ("Compaction calls (model-calls)", comp, "compaction"),
                           ("Loose subagents", loose, "loose")):
        for lab in seen_l:
            if lab not in src:
                continue
            acc = src[lab]
            d = acc.as_dict()
            if key == "loose":
                d["agents"] = loose_n[lab]
            data[key][lab] = d
            P(f"| {name} | {lab} | {loose_n[lab] if key == 'loose' else ''} | {num(acc.calls)} | "
              f"{num(acc.tools) if key == 'loose' else ''} | {tok_cells(acc)} | {money(acc.total)} |")
    P("\n## Total per label (workflow + orchestrator + compaction + loose subagents)\n")
    P("| Label | Workflow | Orchestrator | Compaction | Loose subagents | Total |")
    P("| --- | --- | --- | --- | --- | --- |")
    all_labels = present + [lab for lab in seen_l if lab not in present]
    grand = 0.0
    for lab in all_labels:
        w = data["milestones"].get(lab, {}).get("cost", 0.0)
        o, c, lo = orch[lab].total if lab in orch else 0.0, comp[lab].total if lab in comp else 0.0, \
            loose[lab].total if lab in loose else 0.0
        t = w + o + c + lo
        if t == 0 and lab not in data["milestones"]:
            continue
        grand += t
        data["totals"][lab] = {"workflow": w, "orchestrator": o, "compaction": c, "loose": lo, "total": t}
        P(f"| {lab} | {money(w)} | {money(o)} | {money(c)} | {money(lo)} | {money(t)} |")
    data["grand_total"] = grand
    P(f"| **All** | | | | | **{money(grand)}** |")

    if focus:
        acc_f = Acc()
        for x in agents:
            if x["ms"] == focus:
                acc_f.merge(x["acc"])
        for src in (orch, comp, loose):
            if focus in src:
                acc_f.merge(src[focus])
        tot = max(acc_f.total, 1e-12)
        comp_txt = ", ".join(f"{CAT_LABEL[k]} {money(acc_f.cost[k])} ({acc_f.cost[k] / tot * 100:.0f}%)"
                             for k in CATS)
        P(f"\nCost composition of {focus} (all components): {comp_txt}.")
        P(f"Models of {focus}: {dict(acc_f.models)}; fast mode calls: {acc_f.fast}.")
        data["focus_composition"] = acc_f.as_dict()

        xs_f = [x for x in agents if x["ms"] == focus]
        wf_start = sorted((min(x["first"] for x in xs_f if x["wf"] == w), w) for w in {x["wf"] for x in xs_f})
        orch_wf = defaultdict(Acc)
        starts = [s for s, _ in wf_start]
        for tt, lab, model, u in orch_lines:
            if lab != focus or not wf_start:
                continue
            i = bisect.bisect_right(starts, tt)
            orch_wf[wf_start[max(i - 1, 0)][1]].add_usage(prices, model, u)
        P(f"\n## Workflows of {focus}\n")
        P("| Workflow | Content | Agents | Calls | Active hours | Agent-hours | Agent cost | Orchestrator cost | "
          "Context of the last calls (orchestrator style, not consumption) |")
        P("|" + " --- |" * 9)
        data["focus_workflows"] = []
        for _, w in wf_start:
            xs = [x for x in xs_f if x["wf"] == w]
            acc = Acc()
            for x in xs:
                acc.merge(x["acc"])
            act = union_hours([(x["first"], x["last"]) for x in xs])
            ah = sum((x["last"] - x["first"]).total_seconds() for x in xs) / 3600
            ctx = sum(x["ctx"] for x in xs)
            oc = orch_wf[w].total if w in orch_wf else 0.0
            data["focus_workflows"].append(dict(workflow=w, content=xs[0]["content"], agents=len(xs), calls=acc.calls,
                                                active_hours=act, agent_hours=ah, cost_agents=acc.total,
                                                cost_orchestrator=oc, last_ctx_tokens=ctx))
            P(f"| `{w}` | {xs[0]['content']} | {len(xs)} | {num(acc.calls)} | {hrs(act)} | {hrs(ah)} | "
              f"{money(acc.total)} | {money(oc)} | {fmt_m(ctx)} M |")
        P(f"\n## Agents of {focus} per label\n")
        P("| Workflow | Label | Phase | Start (UTC) | End (UTC) | Hours | Calls | Cost |")
        P("|" + " --- |" * 8)
        data["focus_agents"] = []
        stage = defaultdict(lambda: [0, 0.0, 0.0])
        for x in sorted(xs_f, key=lambda x: x["first"]):
            h = (x["last"] - x["first"]).total_seconds() / 3600
            data["focus_agents"].append(dict(workflow=x["wf"], label=x["label"], phase=x["phase"],
                                             first=iso(x["first"]), last=iso(x["last"]), hours=h,
                                             calls=x["acc"].calls, cost=x["acc"].total))
            P(f"| {x['wf']} | {x['label']} | {x['phase']} | {x['first'].strftime('%d %H:%M')} | "
              f"{x['last'].strftime('%d %H:%M')} | {hrs(h)} | {x['acc'].calls} | {money(x['acc'].total)} |")
            s = stage[(x["label"] or "?").split()[0]]
            s[0] += 1
            s[1] += h
            s[2] += x["acc"].total
        data["stages"] = {k: {"agents": n, "agent_hours": h, "cost": c} for k, (n, h, c) in sorted(stage.items())}
    if classify:
        mine = [x for x in agents + loose_agents if x["ms"] == focus]
        labels = label_table(mine, classify)
        P(f"\n## Per kind of work of {focus} (`{os.path.basename(a.label_map)}`; workflow agents and "
          f"loose subagents)\n")
        P("| Kind | Name | Agents | Active hours (union) | Agent-hours | Calls | Cost |")
        P("|" + " --- |" * 7)
        data["labels"] = [dict(kind=k, name=n, **v) for (k, n), v in labels.items()]
        for v in data["labels"]:
            P(f"| {v['kind']} | {v['name']} | {v['agents']} | {hrs(v['active_hours'])} | {hrs(v['agent_hours'])} | "
              f"{num(v['calls'])} | {money(v['cost'])} |")
        kinds = defaultdict(list)
        for x in mine:
            kinds[classify(x["label"])[0]].append((x["first"], x["last"]))
        P("\nUnion of active hours per kind: "
          + ", ".join(f"{k} {hrs(union_hours(v))}" for k, v in sorted(kinds.items())) + ".")
    data["skipped"] = {"assistant_without_timestamp": stats.no_ts, "synthetic": stats.synthetic,
                       "bad_json_lines": stats.bad_json}
    P(f"\nSkipped: assistant lines without a timestamp {stats.no_ts}, `<synthetic>` messages {stats.synthetic}, broken "
      f"JSON lines {stats.bad_json}.")
    text = "\n".join(out) + "\n"
    stamp = cutoff.strftime("%Y%m%dT%H%M%SZ")
    if a.out:
        os.makedirs(a.out, exist_ok=True)
        with open(os.path.join(a.out, f"cost-{stamp}.md"), "w") as f:
            f.write(text)
        with open(os.path.join(a.out, f"stage-{stamp}.tsv"), "w") as f:
            for k, v in (data.get("stages") or {}).items():
                f.write(f"{k}\t{v['agents']}\t{v['agent_hours']:.2f}\t{v['cost']:.2f}\n")
        if classify:
            with open(os.path.join(a.out, f"label-{stamp}.tsv"), "w") as f:
                for v in data["labels"]:
                    f.write(f"{v['kind']}\t{v['name']}\t{v['agents']}\t{v['active_hours']:.2f}\t{v['agent_hours']:.2f}\t"
                            f"{v['cost']:.2f}\n")
    if a.json:
        with open(a.json, "w") as f:
            json.dump(data, f, indent=1, sort_keys=True)
    if not a.out and not a.json:
        sys.stdout.write(text)


if __name__ == "__main__":
    sys.exit(main())
