#!/usr/bin/env python3
"""Biaya dan waktu workflow Karat dari transkrip agen (docs/m5/plan.md bagian 11 butir 1-2; metode docs/m4/bench.md 7.7,
dipakai skrip biaya S18 M4 dan docs/m4/report.md bagian 3-4).

Repo ini publik (docs/m5/plan.md K-M5-2, U9): skrip tidak menanam nilai lokal. Path transkrip, batas sesi
orchestrator, dan harga model semuanya datang dari argumen atau env. Transkrip tidak disalin ke repo; yang masuk ke
laporan hanya angka agregat, label agen, dan ID workflow.

Pemakaian:
  python3 -I scripts/report/cost.py --session-jsonl <proyek>/<sesi>.jsonl --prices <harga.json> \\
      [--workflows docs/m5/workflows.tsv] [--cutoff ISO8601|HEAD|now] [--focus M5] \\
      [--orch-period 2026-12-11T02:32:00Z=M4 ...] [--orch-first M0-M3] [--compaction-model MODEL] \\
      [--out DIR] [--json FILE] [--repo DIR]

Env pengganti argumen: KARAT_COST_SESSION_JSONL, KARAT_COST_PRICES.

Masukan:
- --session-jsonl: transkrip sesi orchestrator. Direktori sesi (bawaan: path yang sama tanpa `.jsonl`, ubah dengan
  --session-dir) berisi `subagents/workflows/<wf>/{journal.jsonl,agent-<id>.jsonl}`, `subagents/agent-*.jsonl`
  (subagen lepas), dan `subagents/model-calls/calls.jsonl.record` (panggilan kompaksi).
- --prices: berkas JSON bertanggal (contoh scripts/report/prices-20261103.json): `models.<id>.{input,output,
  cache_read}` dan opsional `fast.{...}` dalam USD per juta token, serta `cache_write_5m_x_input` dan
  `cache_write_1h_x_input`. Harga dibaca ulang dari skill claude-api saat laporan, bukan dari ingatan.
- --workflows: peta workflow -> milestone (format di kepala docs/m5/workflows.tsv). Baris berlabel menimpa baris `*`.
- --orch-period ISO=LABEL (boleh berulang): baris sesi orchestrator, panggilan kompaksi, dan subagen lepas sejak ISO
  diberi LABEL sampai periode berikutnya. Sebelum periode pertama: --orch-first (bawaan "awal").
- --cutoff: titik potong (bawaan HEAD = waktu commit HEAD --repo). Baris transkrip sesudahnya diabaikan seluruhnya
  (usage dan timestamp).

Algoritma (bench.md 7.7):
- `message.usage` dibaca sekali per `message.id` di setiap transkrip (satu respons ditulis ke beberapa baris); model
  `<synthetic>` dilewati. Kompaksi: `attachment.came.usage` sekali per `requestId`, model dari `attachment.sent`
  terakhir sebelumnya.
- Kategori: input, cache write 5 menit, cache write 1 jam (`cache_creation.ephemeral_*`; tanpa rincian:
  `cache_creation_input_tokens` dianggap 5 menit), cache read, output. `usage.speed == "fast"` memakai harga `fast`.
- Tool call unik per `tool_use.id`.
- Jam aktif = gabungan interval [timestamp pertama, terakhir] per agen; agen-jam = jumlah durasi agen. Agen tanpa baris
  bertimestamp sebelum titik potong tidak dihitung.
- Biaya orchestrator milestone fokus dibagi per workflow menurut jam mulai workflow (baris sebelum workflow pertama
  milestone itu masuk workflow pertama).

Keluaran: <out>/cost-<cutoff>.md (tabel), <out>/stage-<cutoff>.tsv (per kata pertama label agen milestone fokus:
jumlah agen, agen-jam, biaya), dan --json (semua angka mentah). Kode keluar 2 untuk masukan tidak sah (model tanpa
harga, workflow tanpa milestone, argumen salah).
"""
import argparse
import bisect
import datetime as dt
import json
import os
import subprocess
import sys
from collections import Counter, defaultdict

CATS = ("input", "cw5", "cw1h", "cr", "output")
CAT_LABEL = {"input": "input", "cw5": "cache write 5m", "cw1h": "cache write 1j", "cr": "cache read",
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
            raise InputError(f"berkas harga tidak terbaca: {path}: {e}")
        self.file = os.path.basename(path)
        self.date = d.get("tanggal", "")
        self.source = d.get("sumber", "")
        try:
            self.x5 = float(d["cache_write_5m_x_input"])
            self.x1h = float(d["cache_write_1h_x_input"])
            models = d["models"]
        except (KeyError, TypeError, ValueError) as e:
            raise InputError(f"berkas harga {path} tanpa {e}")
        if not isinstance(models, dict) or not models:
            raise InputError(f"berkas harga {path}: models kosong")
        self.models = models

    def rates(self, model, fast):
        m = self.models.get(model)
        if m is None:
            raise InputError(f"model tanpa harga di {self.file}: {model!r}")
        if fast:
            m = m.get("fast")
            if m is None:
                raise InputError(f"model {model!r} memakai fast mode tetapi {self.file} tanpa harga fast")
        try:
            pi, po, pcr = float(m["input"]), float(m["output"]), float(m["cache_read"])
        except (KeyError, TypeError, ValueError) as e:
            raise InputError(f"harga {model!r} di {self.file} tidak lengkap: {e}")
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
    """(Acc, first, last, last_ctx) satu transkrip; last_ctx = input+cache write+cache read panggilan terakhir."""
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
        first = first or tt
        last = tt
        if j.get("type") != "assistant":
            continue
        m = j.get("message") or {}
        for b in m.get("content") or []:
            if isinstance(b, dict) and b.get("type") == "tool_use" and b.get("id"):
                tools.add(b["id"])
        mid, u = m.get("id"), m.get("usage")
        if not mid or not u or mid in seen:
            continue
        seen.add(mid)
        if m.get("model") == "<synthetic>":  # pesan sintetis klien (mis. galat API), bukan panggilan model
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
    """{wf: {"*": (ms, isi), label: (ms, isi)}} dan urutan milestone sesuai kemunculan."""
    table, order, header = {}, [], None
    try:
        lines = open(path).read().splitlines()
    except OSError as e:
        raise InputError(f"peta workflow tidak terbaca: {path}: {e}")
    for n, line in enumerate(lines, 1):
        if not line.strip() or line.startswith("#"):
            continue
        cols = line.split("\t")
        if header is None:
            header = cols
            if cols[:3] != ["workflow", "milestone", "agen"]:
                raise InputError(f"{path}:{n}: header harus diawali workflow, milestone, agen")
            continue
        if len(cols) < 3 or not cols[0] or not cols[1] or not cols[2]:
            raise InputError(f"{path}:{n}: baris kurang kolom")
        wf, ms, agent = cols[0], cols[1], cols[2]
        isi = cols[3] if len(cols) > 3 else ""
        if agent in table.setdefault(wf, {}):
            raise InputError(f"{path}:{n}: baris ganda untuk {wf} agen {agent!r}")
        table[wf][agent] = (ms, isi)
        if ms not in order:
            order.append(ms)
    if header is None:
        raise InputError(f"{path}: tanpa header")
    return table, order


def parse_periods(specs):
    out = []
    for s in specs:
        if "=" not in s:
            raise InputError(f"--orch-period harus ISO=LABEL: {s!r}")
        t, label = s.rsplit("=", 1)
        try:
            out.append((ts(t), label))
        except ValueError:
            raise InputError(f"--orch-period waktu tidak sah: {t!r}")
        if not label:
            raise InputError(f"--orch-period tanpa label: {s!r}")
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
        raise InputError(f"waktu commit HEAD {repo} tidak terbaca: {e}")
    return ts(out)


def collect(a, prices, cutoff, wf_table, periods, stats):
    session_dir = a.session_dir or (a.session_jsonl[:-6] if a.session_jsonl.endswith(".jsonl") else None)
    if not session_dir:
        raise InputError("--session-dir wajib bila --session-jsonl tidak berakhiran .jsonl")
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
                raise InputError(f"workflow tanpa milestone di peta: {wf} (agen {label!r} aktif sebelum titik "
                                 f"potong)")
            ms, isi = rows.get(label) or rows.get("*") or (None, None)
            if ms is None:
                raise InputError(f"agen {label!r} workflow {wf} tanpa baris `*` atau label di peta")
            agents.append(dict(wf=wf, ms=ms, isi=(rows.get("*") or (ms, isi))[1], aid=aid, label=label,
                               phase=phase, acc=acc, first=first, last=last, ctx=ctx))

    # Sesi orchestrator: dedupe message.id, label per periode.
    orch = defaultdict(Acc)
    orch_lines = []  # (t, model, usage) untuk pembagian per workflow
    seen = set()
    if not os.path.exists(a.session_jsonl):
        raise InputError(f"transkrip sesi tidak ada: {a.session_jsonl}")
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

    # Panggilan kompaksi: dedupe requestId, model dari `sent` terakhir.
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
                raise InputError("panggilan kompaksi tanpa `sent` sebelumnya; beri --compaction-model")
            comp[period_of(periods, a.orch_first, ts(t))].add_usage(prices, last_model, came["usage"])

    # Subagen lepas: label periode dari timestamp pertama.
    loose = defaultdict(Acc)
    loose_n = Counter()
    ld = os.path.join(session_dir, "subagents")
    for fn in sorted(os.listdir(ld)) if os.path.isdir(ld) else []:
        if fn.startswith("agent-") and fn.endswith(".jsonl"):
            acc, first, _, _ = read_transcript(os.path.join(ld, fn), cutoff, prices, stats)
            if first:
                lab = period_of(periods, a.orch_first, first)
                loose[lab].merge(acc)
                loose_n[lab] += 1
    return agents, orch, orch_lines, comp, loose, loose_n


def fmt_m(n):
    return f"{n / 1e6:,.2f}".replace(",", "X").replace(".", ",").replace("X", ".")


def num(n):
    return f"{n:,}".replace(",", ".")


def money(x):
    if abs(x) < 10:
        return "$" + f"{x:,.2f}".replace(",", "X").replace(".", ",").replace("X", ".")
    return "$" + f"{x:,.0f}".replace(",", ".")


def hrs(x):
    return f"{x:.2f}".replace(".", ",")


def tok_cells(acc):
    return " | ".join(f"{fmt_m(acc.tok[k])} jt" for k in CATS)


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
    ap.add_argument("--orch-first", default="awal")
    ap.add_argument("--compaction-model")
    ap.add_argument("--out")
    ap.add_argument("--json")
    ap.add_argument("--repo", default=repo_default)
    a = ap.parse_args(argv)
    try:
        if not a.session_jsonl:
            raise InputError("--session-jsonl (atau KARAT_COST_SESSION_JSONL) wajib")
        if not a.prices:
            raise InputError("--prices (atau KARAT_COST_PRICES) wajib: harga tidak ditanam di skrip")
        prices = Prices(a.prices)
        if a.cutoff == "HEAD":
            cutoff = git_head_time(a.repo)
        elif a.cutoff == "now":
            cutoff = dt.datetime.now(dt.timezone.utc).replace(microsecond=0)
        else:
            try:
                cutoff = ts(a.cutoff)
            except ValueError:
                raise InputError(f"--cutoff tidak sah: {a.cutoff!r}")
        wf_table, ms_order = load_workflows(a.workflows)
        periods = parse_periods(a.orch_period)
        stats = Stats()
        agents, orch, orch_lines, comp, loose, loose_n = collect(a, prices, cutoff, wf_table, periods, stats)
        report(a, prices, cutoff, ms_order, agents, orch, orch_lines, comp, loose, loose_n, stats)
    except InputError as e:
        print(f"cost.py: {e}", file=sys.stderr)
        return 2
    return 0


def report(a, prices, cutoff, ms_order, agents, orch, orch_lines, comp, loose, loose_n, stats):
    present = [m for m in ms_order if any(x["ms"] == m for x in agents)]
    focus = a.focus or (present[-1] if present else None)
    out, data = [], {"cutoff": iso(cutoff), "focus": focus,
                     "prices": {"file": prices.file, "tanggal": prices.date, "sumber": prices.source},
                     "milestones": {}, "orchestrator": {}, "compaction": {}, "loose": {}, "totals": {}}
    P = out.append
    P(f"# Biaya dan waktu (titik potong {iso(cutoff)})\n")
    P(f"Harga: `{prices.file}` (tanggal {prices.date or '-'}); usage sekali per `message.id`, kompaksi per "
      f"`requestId`; jam aktif = gabungan interval per agen.\n")
    P("## Per milestone (agen workflow)\n")
    P("| Milestone | Workflow | Agen | Panggilan API | Tool call | Input | Cache write 5m | Cache write 1j | "
      "Cache read | Output | Jam aktif (gabungan) | Jam aktif (Σ per workflow) | Agen-jam | Biaya setara API |")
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
    P("\n## Sesi orchestrator, kompaksi, subagen lepas (per periode)\n")
    P("| Komponen | Periode | Agen | Panggilan API | Tool call | Input | Cache write 5m | Cache write 1j | "
      "Cache read | Output | Biaya setara API |")
    P("|" + " --- |" * 11)
    labels = [a.orch_first] + [p for _, p in parse_periods(a.orch_period)]
    seen_l = []
    for lab in labels + sorted(set(orch) | set(comp) | set(loose)):
        if lab not in seen_l:
            seen_l.append(lab)
    for name, src, key in (("Orchestrator (sesi utama)", orch, "orchestrator"),
                           ("Panggilan kompaksi (model-calls)", comp, "compaction"),
                           ("Subagen lepas", loose, "loose")):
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
    P("\n## Total per label (workflow + orchestrator + kompaksi + subagen lepas)\n")
    P("| Label | Workflow | Orchestrator | Kompaksi | Subagen lepas | Total |")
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
    P(f"| **Semua** | | | | | **{money(grand)}** |")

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
        P(f"\nKomposisi biaya {focus} (semua komponen): {comp_txt}.")
        P(f"Model {focus}: {dict(acc_f.models)}; panggilan fast mode: {acc_f.fast}.")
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
        P(f"\n## Workflow {focus}\n")
        P("| Workflow | Isi | Agen | Panggilan | Jam aktif | Agen-jam | Biaya agen | Biaya orchestrator | "
          "Konteks panggilan terakhir (gaya orchestrator, bukan konsumsi) |")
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
            data["focus_workflows"].append(dict(workflow=w, isi=xs[0]["isi"], agents=len(xs), calls=acc.calls,
                                                active_hours=act, agent_hours=ah, cost_agents=acc.total,
                                                cost_orchestrator=oc, last_ctx_tokens=ctx))
            P(f"| `{w}` | {xs[0]['isi']} | {len(xs)} | {num(acc.calls)} | {hrs(act)} | {hrs(ah)} | "
              f"{money(acc.total)} | {money(oc)} | {fmt_m(ctx)} jt |")
        P(f"\n## Agen {focus} per label\n")
        P("| Workflow | Label | Fase | Mulai (UTC) | Selesai (UTC) | Jam | Panggilan | Biaya |")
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
    data["skipped"] = {"assistant_without_timestamp": stats.no_ts, "synthetic": stats.synthetic,
                       "bad_json_lines": stats.bad_json}
    P(f"\nDilewati: baris assistant tanpa timestamp {stats.no_ts}, pesan `<synthetic>` {stats.synthetic}, baris "
      f"JSON rusak {stats.bad_json}.")
    text = "\n".join(out) + "\n"
    stamp = cutoff.strftime("%Y%m%dT%H%M%SZ")
    if a.out:
        os.makedirs(a.out, exist_ok=True)
        with open(os.path.join(a.out, f"cost-{stamp}.md"), "w") as f:
            f.write(text)
        with open(os.path.join(a.out, f"stage-{stamp}.tsv"), "w") as f:
            for k, v in (data.get("stages") or {}).items():
                f.write(f"{k}\t{v['agents']}\t{v['agent_hours']:.2f}\t{v['cost']:.2f}\n")
    if a.json:
        with open(a.json, "w") as f:
            json.dump(data, f, indent=1, sort_keys=True)
    if not a.out and not a.json:
        sys.stdout.write(text)


if __name__ == "__main__":
    sys.exit(main())
