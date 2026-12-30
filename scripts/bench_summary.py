#!/usr/bin/env python3
"""Helper of scripts/bench.sh (NFR-2, M4-D15, docs/bench.md): /proc CPU accounting and the summary.

Subcommands (all without dependencies outside the Python 3 standard library):

  snap GROUPS.json
      Print the CPU ticks (utime+stime of /proc/<pid>/stat) per PID group as JSON, plus busy and total of /proc/stat.
      GROUPS.json: {"karat": [pid], "gunicorn": [pid, ...], ...}.

  record --tag T --point P --c C --side S --oha OUT.json --before A.json --after B.json [--meta k=v]...
      Combine the output of oha (`--output-format json`) and the CPU difference per group into one JSON line (stdout,
      which bench.sh appends to runs.jsonl). CPU per request = CPU seconds of the group / number of completed requests.

  summary --runs RUNS.jsonl --env ENV.txt --mem MEM.tsv --body BODY.tsv --tsv OUT.tsv --md OUT.md
      Median rps and p99 per (point, c, side) of all rounds (the order O/K alternates), ratio K/O, CPU per request per
      component, and memory. Writes a small TSV (docs/bench/<stamp>.tsv) and a Markdown summary. The memory rows that
      NFR-2 judges (idle M4-D15 and the M5a-M5d process points, plan M5 section 3.2 S25) get the decision
      "< 150 MB per process" (SPEC.md:461; MB = 1000 kB as in docs/bench.md); other rows are information. The M5d
      decision depends on valid Custom Field cycles: `m5d_non2xx` in ENV.txt must be 0 (K-M5-77 G4E-6) and
      `m5d_cycles` must be there and >= 50, the M5d definition in docs/bench.md section 11.1 (K-M5-88 VW-6). ENV.txt
      is read by lines of `key: value`; the old combined line of bench.sh `idle_s: N settle_s: N m5d_cycles: N
      port_b: N` (before K-M5-88) is split too, so that old bench data stays readable. The points M6a-M6c
      (docs/bench.md section 12) are judged in the same way, if `m6_failed` in ENV.txt gives 0 failed warm-up requests
      for that point. T13 and T14 have only the Karat side: the table of their pairs (T13 against T1, T14 against T7)
      is indicative and is not part of the decision against the oracle.

  selftest
      Smoke test without a server: median, ratio, and TSV form from synthetic data (used by `bench.sh --dry-run`).
"""

import json
import os
import statistics
import sys
import tempfile

CLK = os.sysconf("SC_CLK_TCK")


def ticks(pid):
    try:
        with open(f"/proc/{pid}/stat") as f:
            s = f.read()
    except OSError:
        return None
    rest = s[s.rindex(")") + 2 :].split()
    # rest[0] = field 3 (state); utime = field 14 -> rest[11], stime = field 15 -> rest[12]
    return int(rest[11]) + int(rest[12])


def system_ticks():
    with open("/proc/stat") as f:
        vals = [int(x) for x in f.readline().split()[1:9]]
    idle = vals[3] + vals[4]
    return sum(vals) - idle, sum(vals)


def cmd_snap(args):
    with open(args[0]) as f:
        groups = json.load(f)
    out = {name: {str(p): ticks(p) for p in pids} for name, pids in groups.items()}
    busy, total = system_ticks()
    out["_system_busy"] = busy
    out["_system_total"] = total
    json.dump(out, sys.stdout)
    sys.stdout.write("\n")


def cpu_delta(a, b):
    d = {}
    for name, pids in a.items():
        if name.startswith("_"):
            continue
        tot = 0
        missing = []
        for pid, t0 in pids.items():
            t1 = b.get(name, {}).get(pid)
            if t0 is None or t1 is None:
                missing.append(pid)
                continue
            tot += t1 - t0
        d[name] = {"cpu_s": tot / CLK, "missing": missing}
    d["_system_busy_s"] = (b["_system_busy"] - a["_system_busy"]) / CLK
    d["_system_total_s"] = (b["_system_total"] - a["_system_total"]) / CLK
    return d


def parse_opts(args):
    opts = {"meta": {}}
    i = 0
    while i < len(args):
        k = args[i]
        if not k.startswith("--") or i + 1 >= len(args):
            raise SystemExit(f"unknown argument: {k}")
        v = args[i + 1]
        if k == "--meta":
            mk, _, mv = v.partition("=")
            opts["meta"][mk] = mv
        else:
            opts[k[2:]] = v
        i += 2
    return opts


def cmd_record(args):
    o = parse_opts(args)
    with open(o["before"]) as f:
        a = json.load(f)
    with open(o["after"]) as f:
        b = json.load(f)
    rec = {
        "tag": o["tag"],
        "point": o["point"],
        "c": int(o["c"]),
        "side": o["side"],
        "cpu": cpu_delta(a, b),
    }
    rec.update(o["meta"])
    try:
        with open(o["oha"]) as f:
            j = json.load(f)
        s = j["summary"]
        lp = j["latencyPercentiles"]
        status = j.get("statusCodeDistribution") or {}
        done = sum(int(v) for v in status.values())
        rec.update(
            {
                "rps": s["requestsPerSec"],
                "p50_ms": lp["p50"] * 1000 if lp.get("p50") is not None else None,
                "p99_ms": lp["p99"] * 1000 if lp.get("p99") is not None else None,
                "status": status,
                "errors": j.get("errorDistribution") or {},
                "requests": done,
                "success": s.get("successRate"),
                "size_per_request": s.get("sizePerRequest"),
            }
        )
        if done:
            rec["cpu_ms_per_req"] = {
                k: v["cpu_s"] * 1000 / done for k, v in rec["cpu"].items() if not k.startswith("_")
            }
    except (OSError, ValueError, KeyError, TypeError) as e:
        rec["parse_error"] = str(e)
    json.dump(rec, sys.stdout)
    sys.stdout.write("\n")


def read_jsonl(path):
    out = []
    try:
        with open(path) as f:
            for line in f:
                line = line.strip()
                if line:
                    out.append(json.loads(line))
    except OSError:
        pass
    return out


def read_tsv(path):
    rows = []
    try:
        with open(path) as f:
            lines = [ln.rstrip("\n") for ln in f if ln.strip()]
    except OSError:
        return rows
    if not lines:
        return rows
    head = lines[0].split("\t")
    for ln in lines[1:]:
        rows.append(dict(zip(head, ln.split("\t"))))
    return rows


def med(xs):
    xs = [x for x in xs if x is not None]
    return statistics.median(xs) if xs else None


def fmt(x, nd=2):
    if x is None:
        return ""
    if isinstance(x, float):
        return f"{x:.{nd}f}"
    return str(x)


# Stack components per side for "requests per CPU second of the stack" (bench.md research 5.4 d).
STACK = {
    "oracle": ["gunicorn", "nginx", "mariadbd", "redis_oracle", "dproxy_8020"],
    "karat": ["karat", "mariadbd", "redis_karat", "dproxy_6320", "dproxy_3320"],
}


def aggregate(runs):
    groups = {}
    for r in runs:
        if r.get("rps") is None:
            continue
        groups.setdefault((r["point"], r["c"], r["side"]), []).append(r)
    agg = {}
    for key, rs in groups.items():
        rps = [r["rps"] for r in rs]
        p99 = [r.get("p99_ms") for r in rs]
        m = med(rps)
        # the run with the median rps (the p99 of that run is recorded too, like B0)
        mid = sorted(rs, key=lambda r: r["rps"])[len(rs) // 2]
        cpu = {}
        for comp in STACK[key[2]] + (["redis_karat"] if key[2] == "oracle" else []):
            vals = [r.get("cpu_ms_per_req", {}).get(comp) for r in rs]
            cpu[comp] = med(vals)
        stack = sum(v for k, v in cpu.items() if v is not None and k in STACK[key[2]])
        bad = sum(
            sum(int(n) for code, n in (r.get("status") or {}).items() if not str(code).startswith("2"))
            for r in rs
        )
        errs = sum(sum(int(n) for n in (r.get("errors") or {}).values()) for r in rs)
        agg[key] = {
            "n_runs": len(rs),
            "rps_median": m,
            "rps_min": min(rps),
            "rps_max": max(rps),
            "p50_ms_median": med([r.get("p50_ms") for r in rs]),
            "p99_ms_median": med(p99),
            "p99_ms_of_median_run": mid.get("p99_ms"),
            "cpu_ms": cpu,
            "stack_cpu_ms": stack or None,
            "req_per_cpu_s": (1000 / stack) if stack else None,
            "non2xx": bad,
            "errors": errs,
            "load_before": med([float(r["load1"]) for r in rs if r.get("load1") not in (None, "")]),
        }
    return agg


# Memory points judged as "< 150 MB per process" (SPEC.md:461): idle (definition M4-D15) and the M5 process points (plan
# M5 section 3.2 S25: M5a worker, M5b schedule, M5c dev, M5d serve after the Custom Field cycles). M1-M4, M5d-pre and
# M5d-1 are only information (M4, the worst case, is not the idle definition, docs/bench.md section 10).
MEM_JUDGED = ("idle", "M5a", "M5b", "M5c", "M5d", "M6a", "M6b", "M6c")
MEM_LIMIT_KB = 150_000
# Definition of the point M5d (docs/bench.md section 11.1): `karat serve` after 50 Custom Field cycles. A run with a
# smaller BENCH_M5D_CYCLES is only information (K-M5-88, review G4 VW-6).
M5D_MIN_CYCLES = 50
# (M6 point, its comparison point in the same run); docs/bench.md section 12.
PAIRS = (("T13", "T1"), ("T14", "T7"))
# The combined env.txt line of bench.sh before K-M5-88: `idle_s: 60 settle_s: 5 m5d_cycles: 200 port_b: 19425`.
LEGACY_ENV_KEYS = ("idle_s", "settle_s", "m5d_cycles", "port_b")
# Old key names in the env.txt of bench data before K-M6-135.
LEGACY_ENV_NAMES = {"m6_gagal": "m6_failed"}


def parse_env(lines):
    """{key: value} from env.txt lines of `key: value` (split at the first `: `). An old combined line that starts with
    `idle_s: ` and has only LEGACY_ENV_KEYS pairs is split per key (K-M5-88 VW-6: `m5d_cycles` was never read before,
    because its value was part of the value of `idle_s`). LEGACY_ENV_NAMES maps old key names."""
    env = {}
    for ln in lines:
        ln = ln.rstrip("\n")
        k, _, v = ln.partition(": ")
        if not k:
            continue
        toks = ln.split(" ")
        pairs = list(zip(toks[0::2], toks[1::2]))
        if (
            k == LEGACY_ENV_KEYS[0]
            and len(toks) % 2 == 0
            and len(pairs) > 1
            and all(a.endswith(":") and a[:-1] in LEGACY_ENV_KEYS for a, _ in pairs)
        ):
            for a, b in pairs:
                env[a[:-1]] = b
            continue
        env[LEGACY_ENV_NAMES.get(k, k)] = v
    return env


def m5d_cycle_invalid(m5d_non2xx, m5d_cycles=None):
    """The reason why the M5d Custom Field cycles are invalid, or "" if they are valid (K-M5-77 G4E-6, K-M5-88 VW-6).

    `m5d_non2xx` = the value of `m5d_non2xx` in env.txt (bench.sh: number of responses other than 2xx of all cycle
    requests, a failed curl = `000`). Missing or not a number = the cycles are not proven; > 0 = some cycles did not
    run, so VmRSS does not measure the claimed load. `m5d_cycles` = number of cycles (`BENCH_M5D_CYCLES`, an env.txt
    line of its own): missing or not a number = not proven; < M5D_MIN_CYCLES = not the M5d point by its definition.
    Several reasons are joined with `; `."""
    why = []
    try:
        n = int(m5d_non2xx)
    except (TypeError, ValueError):
        why.append("M5d cycles not proven: m5d_non2xx is missing")
    else:
        if n != 0:
            why.append(f"M5d cycles invalid: {n} responses other than 2xx")
    try:
        c = int(m5d_cycles)
    except (TypeError, ValueError):
        why.append("M5d cycles not proven: m5d_cycles is missing")
    else:
        if c < M5D_MIN_CYCLES:
            why.append(f"M5d cycles invalid: only {c}, the M5d definition is {M5D_MIN_CYCLES}")
    return "; ".join(why)


def m6_warm_invalid(point, m6_failed):
    """The reason why the warm-up of an M6 point is invalid, or "". `m6_failed` = the env.txt value, for example
    `M6a=0 M6c=2`: number of warm-up requests that were not answered with 200. A point without a record = not proven."""
    n = dict(x.partition("=")[::2] for x in (m6_failed or "").split()).get(point, "")
    if not n.isdigit():
        return f"{point} warm-up not proven"
    return f"{point} warm-up invalid: {n} failed requests" if int(n) else ""


def mem_verdict(point, vmrss_kb, m5d_non2xx=None, m5d_cycles=None, m6_failed=None):
    """The decision "< 150 MB" for one memory row: "yes", "NO", or "" (not judged).

    The point M5d depends on valid cycles (`m5d_non2xx` and `m5d_cycles` of env.txt, K-M5-77 G4E-6, K-M5-88 VW-6):
    cycles that are invalid or not proven never give "yes" ("NO (<reason>)")."""
    if point not in MEM_JUDGED:
        return ""
    if point == "M5d":
        why = m5d_cycle_invalid(m5d_non2xx, m5d_cycles)
        if why:
            return f"NO ({why})"
    if point.startswith("M6"):
        why = m6_warm_invalid(point, m6_failed)
        if why:
            return f"NO ({why})"
    try:
        kb = int(vmrss_kb)
    except (TypeError, ValueError):
        return "NO"  # the process is dead or not readable: no silent pass
    return "yes" if kb < MEM_LIMIT_KB else "NO"


def pair_rows(agg):
    """[(point, comparison point, c, aggregate of the point, aggregate of the comparison or None)] on the Karat side
    for PAIRS."""
    return [(p, q, c, agg[(p, c, "karat")], agg.get((q, c, "karat")))
            for p, q in PAIRS for c in sorted(c for (x, c, side) in agg if x == p and side == "karat")]


def cmd_summary(args):
    o = parse_opts(args)
    runs = read_jsonl(o["runs"])
    agg = aggregate(runs)
    env = {}
    try:
        with open(o["env"]) as f:
            env = parse_env(f)
    except OSError:
        pass
    mem = read_tsv(o.get("mem", ""))
    body = read_tsv(o.get("body", ""))
    keys = sorted({(p, c) for (p, c, _) in agg}, key=lambda k: (int(k[0][1:]) if k[0][1:].isdigit() else 99, k[1]))

    head = [
        "point", "c", "side", "n_runs", "rps_median", "rps_min", "rps_max", "ratio_k_o", "p50_ms_median",
        "p99_ms_median", "p99_ms_of_median_run", "p99_ratio_k_o", "app_cpu_ms", "mariadbd_cpu_ms", "stack_cpu_ms",
        "req_per_cpu_s", "non2xx", "errors", "load1_median",
    ]
    tsv = []
    for k in ["stamp", "git_rev", "binary_rev", "binary_sha256", "topology", "polite", "rounds", "duration", "pool"]:
        tsv.append(f"# {k}: {env.get(k, '')}")
    tsv.append("\t".join(head))
    md = [
        f"# NFR-2 bench {env.get('stamp', '')}",
        "",
        f"- git `{env.get('git_rev', '')}`"
        + (f", binary from rev `{env['binary_rev']}`" if env.get("binary_rev") else "")
        + f", binary sha256 `{env.get('binary_sha256', '')}`",
        f"- topology {env.get('topology', '')}; pool {env.get('pool', '')}; rounds {env.get('rounds', '')}; "
        f"duration {env.get('duration', '')}; polite mode {env.get('polite', '')}",
        f"- host: {env.get('host', '')}",
        f"- oha: {env.get('oha', '')}",
        "",
        "| Point | c | Oracle rps median (min-max) | Karat rps median (min-max) | Ratio K/O | p99 O ms | p99 K ms "
        "| CPU app O/K ms | Stack O/K ms | non-2xx O/K |",
        "| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |",
    ]
    for p, c in keys:
        o_ = agg.get((p, c, "oracle"))
        k_ = agg.get((p, c, "karat"))
        ratio = (k_["rps_median"] / o_["rps_median"]) if (o_ and k_ and o_["rps_median"]) else None
        p99r = (
            k_["p99_ms_median"] / o_["p99_ms_median"]
            if (o_ and k_ and o_["p99_ms_median"] and k_["p99_ms_median"] is not None)
            else None
        )
        for side, a in (("oracle", o_), ("karat", k_)):
            if not a:
                continue
            app = a["cpu_ms"].get("gunicorn" if side == "oracle" else "karat")
            tsv.append(
                "\t".join(
                    fmt(x)
                    for x in [
                        p, c, side, a["n_runs"], a["rps_median"], a["rps_min"], a["rps_max"], ratio,
                        a["p50_ms_median"], a["p99_ms_median"], a["p99_ms_of_median_run"], p99r, app,
                        a["cpu_ms"].get("mariadbd"), a["stack_cpu_ms"], a["req_per_cpu_s"], a["non2xx"],
                        a["errors"], a["load_before"],
                    ]
                )
            )

        def rng(a):
            if not a:
                return "-"
            return f"{fmt(a['rps_median'], 1)} ({fmt(a['rps_min'], 1)}-{fmt(a['rps_max'], 1)})"

        def cpu(a, comp):
            return fmt(a["cpu_ms"].get(comp)) if a else "-"

        md.append(
            f"| {p} | {c} | {rng(o_)} | {rng(k_)} | {fmt(ratio) + 'x' if ratio is not None else '-'} "
            f"| {fmt(o_['p99_ms_median']) if o_ else '-'} "
            f"| {fmt(k_['p99_ms_median']) if k_ else '-'} | {cpu(o_, 'gunicorn')}/{cpu(k_, 'karat')} "
            f"| {fmt(o_['stack_cpu_ms']) if o_ else '-'}/{fmt(k_['stack_cpu_ms']) if k_ else '-'} "
            f"| {o_['non2xx'] if o_ else '-'}/{k_['non2xx'] if k_ else '-'} |"
        )
    pairs = pair_rows(agg)
    if pairs:
        tsv += ["", "# pair (Karat only, indicative)\tcomparison\tc\trps\tcomparison_rps\tratio\tp99_ms"
                "\tcomparison_p99_ms\tapp_cpu_ms\tcomparison_app_cpu_ms"]
        md += ["", "Pairs on the Karat side, indicative, outside the NFR-2 decision:", "",
               "| Point | Comparison | c | rps | comparison rps | Ratio | p99 ms | comparison p99 ms | CPU app ms "
               "| comparison CPU app ms |",
               "| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |"]
        for p, q, c, a, b in pairs:
            row = [p, q, c, fmt(a["rps_median"], 1), fmt(b["rps_median"], 1) if b else "",
                   fmt(a["rps_median"] / b["rps_median"]) if b and b["rps_median"] else "", fmt(a["p99_ms_median"]),
                   fmt(b["p99_ms_median"]) if b else "", fmt(a["cpu_ms"].get("karat")),
                   fmt(b["cpu_ms"].get("karat")) if b else ""]
            tsv.append("pair\t" + "\t".join(map(str, row)))
            md.append("| " + " | ".join(str(x) or "-" for x in row) + " |")
    if mem:
        tsv.append("")
        tsv.append("# memory\t" + "\t".join(mem[0].keys()) + "\tlt_150mb")
        for m in mem:
            verdict = mem_verdict(m.get("point"), m.get("vmrss_kb"), env.get("m5d_non2xx"), env.get("m5d_cycles"),
                                  env.get("m6_failed"))
            tsv.append("mem\t" + "\t".join(m.values()) + "\t" + verdict)
        md += [
            "",
            "| Memory | Process | VmRSS kB | VmHWM kB | RssAnon kB | VmSwap kB | CPU ms (window s) | < 150 MB | Note |",
            "| --- | --- | --- | --- | --- | --- | --- | --- | --- |",
        ]
        for m in mem:
            verdict = mem_verdict(m.get("point"), m.get("vmrss_kb"), env.get("m5d_non2xx"), env.get("m5d_cycles"),
                                  env.get("m6_failed"))
            cpu = m.get("cpu_ms") or ""
            win = f" ({m.get('window_s')})" if cpu and m.get("window_s") else ""
            md.append(
                f"| {m.get('point', '')} | {m.get('proc', '')} | {m.get('vmrss_kb', '')} | {m.get('vmhwm_kb', '')} "
                f"| {m.get('rssanon_kb', '')} | {m.get('vmswap_kb', '')} | {cpu}{win} "
                f"| {verdict} | {m.get('note', '')} |"
            )
    if body:
        md += ["", "| Point | Status O/K | Bytes O/K | Same md5 |", "| --- | --- | --- | --- |"]
        for b in body:
            md.append(
                f"| {b.get('point', '')} | {b.get('status_o', '')}/{b.get('status_k', '')} "
                f"| {b.get('bytes_o', '')}/{b.get('bytes_k', '')} | {b.get('same', '')} |"
            )
    with open(o["tsv"], "w") as f:
        f.write("\n".join(tsv) + "\n")
    with open(o["md"], "w") as f:
        f.write("\n".join(md) + "\n")
    print(f"summary: {o['tsv']} and {o['md']} ({len(runs)} runs, {len(agg)} groups)")


def cmd_selftest(_args):
    runs = []
    for rnd, (o_rps, k_rps) in enumerate([(100.0, 310.0), (120.0, 290.0), (110.0, 330.0)], start=1):
        for side, rps, app in (("oracle", o_rps, ("gunicorn", 10.0)), ("karat", k_rps, ("karat", 3.0))):
            runs.append(
                {
                    "tag": f"r{rnd}-T1-c8-{side[0].upper()}", "point": "T1", "c": 8, "side": side, "rps": rps,
                    "p50_ms": 5.0, "p99_ms": 10.0 * rnd, "status": {"200": 100}, "errors": {}, "requests": 100,
                    "cpu_ms_per_req": {app[0]: app[1], "mariadbd": 0.5}, "load1": "1.0",
                }
            )
    agg = aggregate(runs)
    o_ = agg[("T1", 8, "oracle")]
    k_ = agg[("T1", 8, "karat")]
    assert o_["rps_median"] == 110.0, o_
    assert k_["rps_median"] == 310.0, k_
    assert o_["p99_ms_median"] == 20.0
    assert abs(k_["stack_cpu_ms"] - 3.5) < 1e-9, k_
    assert abs(o_["stack_cpu_ms"] - 10.5) < 1e-9, o_
    a = {"_system_busy": 0, "_system_total": 0, "karat": {"1": 100, "2": None}}
    b = {"_system_busy": CLK, "_system_total": 2 * CLK, "karat": {"1": 100 + CLK, "2": 5}}
    d = cpu_delta(a, b)
    assert d["karat"]["cpu_s"] == 1.0 and d["karat"]["missing"] == ["2"], d
    assert d["_system_busy_s"] == 1.0 and d["_system_total_s"] == 2.0
    assert med([3, None, 1, 2]) == 2
    assert mem_verdict("M5a", "41000") == "yes" and mem_verdict("M5d", "150000", "0", "50") == "NO"
    assert mem_verdict("M5c", "") == "NO" and mem_verdict("M4", "190000") == "" and mem_verdict("M5d-1", "9") == ""
    assert mem_verdict("idle", "103304") == "yes"
    # M6 points: "yes" only if the warm-up is recorded without failed requests.
    assert mem_verdict("M6a", "120000", m6_failed="M6a=0 M6c=3") == "yes"
    assert mem_verdict("M6a", "150000", m6_failed="M6a=0") == "NO"
    assert mem_verdict("M6c", "90000", m6_failed="M6a=0 M6c=3") == "NO (M6c warm-up invalid: 3 failed requests)"
    assert mem_verdict("M6b", "90000", m6_failed="M6a=0") == "NO (M6b warm-up not proven)"
    assert mem_verdict("M6b", "90000") == "NO (M6b warm-up not proven)"
    # K-M5-77 G4E-6 and K-M5-88 VW-6: M5d is only "yes" if the cycles are valid (m5d_non2xx 0 and m5d_cycles >= 50);
    # other points are not affected.
    missing = "M5d cycles not proven: m5d_cycles is missing"
    assert mem_verdict("M5d", "99000", "0", "50") == "yes" and mem_verdict("M5d", "99000", "0", "200") == "yes"
    assert mem_verdict("M5d", "99000", "801", "200") == "NO (M5d cycles invalid: 801 responses other than 2xx)"
    assert mem_verdict("M5d", "99000") == f"NO (M5d cycles not proven: m5d_non2xx is missing; {missing})"
    assert mem_verdict("M5d", "99000", "x", "50") == "NO (M5d cycles not proven: m5d_non2xx is missing)"
    assert mem_verdict("M5d", "99000", "0") == f"NO ({missing})"
    assert mem_verdict("M5d", "99000", "0", "x") == f"NO ({missing})"
    for n in ("0", "1", "49"):
        want = f"NO (M5d cycles invalid: only {n}, the M5d definition is 50)"
        assert mem_verdict("M5d", "99000", "0", n) == want, n
    assert mem_verdict("M5d", "99000", "3", "1") == (
        "NO (M5d cycles invalid: 3 responses other than 2xx; M5d cycles invalid: only 1, the M5d definition is 50)"
    )
    assert mem_verdict("M5d", "160000", "0", "50") == "NO" and mem_verdict("M5a", "41000", "5", "1") == "yes"
    # env.txt: a line of its own (bench.sh since K-M5-88) and the old combined line (bench data before K-M5-88, e.g.
    # s25m5d-20261219T094739Z) both give m5d_cycles; other values are not split.
    assert parse_env(["idle_s: 60 settle_s: 5 m5d_cycles: 200 port_b: 19425\n"]) == {
        "idle_s": "60", "settle_s": "5", "m5d_cycles": "200", "port_b": "19425"}
    assert parse_env(["idle_s: 60\n", "settle_s: 5\n", "m5d_cycles: 1\n", "port_b: 19425\n"])["m5d_cycles"] == "1"
    assert parse_env(["host: Intel CPU: E3 x: y\n", "points: none\n", "\n"]) == {
        "host": "Intel CPU: E3 x: y", "points": "none"}
    assert parse_env(["idle_s: 60 other: 5\n"]) == {"idle_s": "60 other: 5"}
    assert parse_env(["m6_gagal: M6a=0 M6c=2\n"]) == parse_env(["m6_failed: M6a=0 M6c=2\n"]) == {
        "m6_failed": "M6a=0 M6c=2"}

    # End-to-end summary with M5 memory rows (columns cpu_ms/window_s) in a temporary directory.
    def summary_e2e(env_text, m5d_note):
        with tempfile.TemporaryDirectory() as d:
            runs_p, env_p, mem_p, body_p = (os.path.join(d, n) for n in ("r.jsonl", "env.txt", "mem.tsv", "body.tsv"))
            with open(runs_p, "w") as f:
                for r in runs:
                    f.write(json.dumps(r) + "\n")
            with open(env_p, "w") as f:
                f.write(env_text)
            with open(mem_p, "w") as f:
                f.write("point\tproc\tpid\tvmrss_kb\tvmhwm_kb\trssanon_kb\tvmswap_kb\tcpu_ms\twindow_s\tnote\n")
                f.write("M5b\tschedule\t7\t30000\t31000\t9000\t0\t40\t60\tidle\n")
                f.write("M5c\tdev\t-\t\t\t\t\t\t\tPROCESS MISSING\n")
                f.write(f"M5d\tkarat\t8\t99000\t99500\t60000\t0\t\t\t{m5d_note}\n")
            with open(body_p, "w") as f:
                f.write("point\tstatus_o\tstatus_k\tbytes_o\tbytes_k\tmd5_o\tmd5_k\tsame\n")
            out_t, out_m = os.path.join(d, "o.tsv"), os.path.join(d, "o.md")
            saved = sys.stdout
            sys.stdout = open(os.devnull, "w")
            try:
                cmd_summary(
                    ["--runs", runs_p, "--env", env_p, "--mem", mem_p, "--body", body_p, "--tsv", out_t, "--md", out_m]
                )
            finally:
                sys.stdout.close()
                sys.stdout = saved
            with open(out_t) as f:
                t = f.read()
            with open(out_m) as f:
                m = f.read()
        return t, m

    note = "serve after 200 cycles (0/801 responses 2xx)"
    t, m = summary_e2e("stamp: selftest\nm5d_cycles: 200\nm5d_non2xx: 801\n", note)
    assert "pair" not in (t + m).lower(), (t, m)
    assert "mem\tM5b\tschedule\t7\t30000\t31000\t9000\t0\t40\t60\tidle\tyes" in t, t
    assert "mem\tM5c\tdev\t-\t\t\t\t\t\t\tPROCESS MISSING\tNO" in t, t
    assert "| M5b | schedule | 30000 | 31000 | 9000 | 0 | 40 (60) | yes | idle |" in m, m
    # Evidence case of review G4 (m5d_non2xx 801): M5d is not "yes" in the TSV or the Markdown.
    bad = "NO (M5d cycles invalid: 801 responses other than 2xx)"
    assert f"mem\tM5d\tkarat\t8\t99000\t99500\t60000\t0\t\t\t{note}\t{bad}" in t, t
    assert f"| {bad} |" in m, m
    # Evidence case of review G4 VW-6 (K-M5-88): BENCH_M5D_CYCLES=1 with all responses 2xx does not give "yes".
    one = "M5d cycles invalid: only 1, the M5d definition is 50"
    t, m = summary_e2e("stamp: selftest\nidle_s: 60\nsettle_s: 5\nm5d_cycles: 1\nport_b: 19425\nm5d_non2xx: 0\n",
                       "serve after 1 cycle (5/5 responses 2xx)")
    assert f"\tserve after 1 cycle (5/5 responses 2xx)\tNO ({one})\n" in t, t
    assert f"| NO ({one}) |" in m, m
    # The old combined line with 1 cycle is invalid too, and no m5d_cycles line = not proven.
    t, m = summary_e2e("idle_s: 60 settle_s: 5 m5d_cycles: 1 port_b: 19425\nm5d_non2xx: 0\n", "x")
    assert f"\tx\tNO ({one})\n" in t and f"| NO ({one}) |" in m, (t, m)
    t, m = summary_e2e("stamp: selftest\nm5d_non2xx: 0\n", "x")
    assert f"\tx\tNO ({missing})\n" in t and f"| NO ({missing}) |" in m, (t, m)
    # The real data of s25m5d-20261219T094739Z (old combined line, 200 cycles, 801/801 responses 2xx) stays valid.
    t, m = summary_e2e("idle_s: 60 settle_s: 5 m5d_cycles: 200 port_b: 19425\nm5d_non2xx: 0\n", note)
    assert f"\t{note}\tyes\n" in t and "| yes | serve after 200 cycles" in m, (t, m)
    # T13 has a comparison at c = 8; T14 has not, so its ratio is empty. Both are without an oracle side.
    k1 = [r for r in runs if r["side"] == "karat"]
    runs += [dict(r, point="T13", rps=r["rps"] / 2) for r in k1] + [dict(r, point="T14") for r in k1]
    t, m = summary_e2e("stamp: selftest\n", "x")
    assert "pair\tT13\tT1\t8\t155.0\t310.0\t0.50\t20.00\t20.00\t3.00\t3.00" in t, t
    assert "pair\tT14\tT7\t8\t310.0\t\t\t20.00\t\t3.00\t" in t and "| T14 | T7 | 8 | 310.0 | - | - |" in m, (t, m)
    assert "| T13 | 8 | - | 155.0 (145.0-165.0) | - |" in m, m
    print("bench_summary selftest: ok")


def main():
    if len(sys.argv) < 2:
        print(__doc__)
        return 2
    cmd, args = sys.argv[1], sys.argv[2:]
    fn = {"snap": cmd_snap, "record": cmd_record, "summary": cmd_summary, "selftest": cmd_selftest}.get(cmd)
    if fn is None:
        print(f"unknown subcommand: {cmd}", file=sys.stderr)
        return 2
    fn(args)
    return 0


if __name__ == "__main__":
    sys.exit(main())
