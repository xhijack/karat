#!/usr/bin/env python3
"""Pembantu scripts/bench.sh (NFR-2, M4-D15, docs/bench.md): akuntansi CPU /proc dan ringkasan.

Subperintah (semua tanpa dependency di luar pustaka standar Python 3):

  snap GROUPS.json
      Cetak JSON detik-tick CPU (utime+stime /proc/<pid>/stat) per kelompok PID, ditambah busy dan total
      /proc/stat. GROUPS.json: {"karat": [pid], "gunicorn": [pid, ...], ...}.

  record --tag T --point P --c C --side S --oha OUT.json --before A.json --after B.json [--meta k=v]...
      Gabungkan keluaran oha (`--output-format json`) dan selisih CPU per kelompok menjadi satu baris JSON (stdout,
      ditambahkan bench.sh ke runs.jsonl). CPU per request = detik CPU kelompok / jumlah request selesai.

  summary --runs RUNS.jsonl --env ENV.txt --mem MEM.tsv --body BODY.tsv --tsv OUT.tsv --md OUT.md
      Median rps dan p99 per (titik, c, sisi) dari semua putaran (urutan O/K berselang-seling), rasio K/O, CPU per
      request per komponen, dan memori. Menulis TSV kecil (docs/bench/<stamp>.tsv) dan ringkasan Markdown. Baris
      memori yang dinilai NFR-2 (idle M4-D15 dan titik proses M5a-M5d, plan M5 bagian 3.2 S25) mendapat putusan
      "< 150 MB per proses" (SPEC.md:461; MB = 1000 kB seperti docs/bench.md); baris lain informasi. Putusan M5d
      bergantung keabsahan siklus Custom Field (`m5d_non2xx` di ENV.txt harus 0; K-M5-77 G4E-6).

  selftest
      Uji asap tanpa server: median, rasio, dan bentuk TSV dari data sintetis (dipakai `bench.sh --dry-run`).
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
            raise SystemExit(f"argumen tidak dikenal: {k}")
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


# Komponen tumpukan per sisi untuk "request per detik-CPU tumpukan" (bench.md riset 5.4 d).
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
        # run ber-rps median (p99 dari run itu juga dicatat, seperti B0)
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


# Titik memori yang dinilai "< 150 MB per proses" (SPEC.md:461): idle (definisi M4-D15) dan titik proses M5 (plan M5
# bagian 3.2 S25: M5a worker, M5b schedule, M5c dev, M5d serve sesudah siklus Custom Field). M1-M4, M5d-pre, dan M5d-1
# hanya informasi (M4 kasus terburuk bukan definisi idle, docs/bench.md bagian 10).
MEM_JUDGED = ("idle", "M5a", "M5b", "M5c", "M5d")
MEM_LIMIT_KB = 150_000


def m5d_cycle_invalid(m5d_non2xx):
    """Alasan siklus Custom Field M5d tidak sah, atau "" bila sah (K-M5-77, review G4 G4E-6).

    `m5d_non2xx` = nilai `m5d_non2xx` di env.txt (bench.sh: jumlah respons bukan 2xx dari semua request siklus, curl
    gagal = `000`). Hilang atau bukan angka = siklus tidak terbukti; > 0 = sebagian siklus tidak berjalan, jadi VmRSS
    tidak mengukur beban yang diklaim."""
    try:
        n = int(m5d_non2xx)
    except (TypeError, ValueError):
        return "siklus M5d tidak terbukti: m5d_non2xx tidak ada"
    return f"siklus M5d tidak sah: {n} respons bukan 2xx" if n != 0 else ""


def mem_verdict(point, vmrss_kb, m5d_non2xx=None):
    """Putusan "< 150 MB" untuk satu baris memori: "ya", "TIDAK", atau "" (tidak dinilai / tidak terbaca).

    Titik M5d bergantung keabsahan siklus (`m5d_non2xx` env.txt, K-M5-77 G4E-6): siklus tidak sah atau tidak terbukti
    tidak pernah memberi "ya" ("TIDAK (<alasan>)")."""
    if point not in MEM_JUDGED:
        return ""
    if point == "M5d":
        why = m5d_cycle_invalid(m5d_non2xx)
        if why:
            return f"TIDAK ({why})"
    try:
        kb = int(vmrss_kb)
    except (TypeError, ValueError):
        return "TIDAK"  # proses mati atau tidak terbaca: tidak lulus diam-diam
    return "ya" if kb < MEM_LIMIT_KB else "TIDAK"


def cmd_summary(args):
    o = parse_opts(args)
    runs = read_jsonl(o["runs"])
    agg = aggregate(runs)
    env = {}
    try:
        with open(o["env"]) as f:
            for ln in f:
                k, _, v = ln.rstrip("\n").partition(": ")
                if k:
                    env[k] = v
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
        f"# Bench NFR-2 {env.get('stamp', '')}",
        "",
        f"- git `{env.get('git_rev', '')}`"
        + (f", binary dari rev `{env['binary_rev']}`" if env.get("binary_rev") else "")
        + f", binary sha256 `{env.get('binary_sha256', '')}`",
        f"- topologi {env.get('topology', '')}; pool {env.get('pool', '')}; putaran {env.get('rounds', '')}; "
        f"durasi {env.get('duration', '')}; mode sopan {env.get('polite', '')}",
        f"- host: {env.get('host', '')}",
        f"- oha: {env.get('oha', '')}",
        "",
        "| Titik | c | Oracle rps median (min-maks) | Karat rps median (min-maks) | Rasio K/O | p99 O ms | p99 K ms "
        "| CPU app O/K ms | Tumpukan O/K ms | non-2xx O/K |",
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
    if mem:
        tsv.append("")
        tsv.append("# memori\t" + "\t".join(mem[0].keys()) + "\tlt_150mb")
        for m in mem:
            verdict = mem_verdict(m.get("point"), m.get("vmrss_kb"), env.get("m5d_non2xx"))
            tsv.append("mem\t" + "\t".join(m.values()) + "\t" + verdict)
        md += [
            "",
            "| Memori | Proses | VmRSS kB | VmHWM kB | RssAnon kB | VmSwap kB | CPU ms (jendela dtk) | < 150 MB | Keterangan |",
            "| --- | --- | --- | --- | --- | --- | --- | --- | --- |",
        ]
        for m in mem:
            cpu = m.get("cpu_ms") or ""
            win = f" ({m.get('window_s')})" if cpu and m.get("window_s") else ""
            md.append(
                f"| {m.get('point', '')} | {m.get('proc', '')} | {m.get('vmrss_kb', '')} | {m.get('vmhwm_kb', '')} "
                f"| {m.get('rssanon_kb', '')} | {m.get('vmswap_kb', '')} | {cpu}{win} "
                f"| {mem_verdict(m.get('point'), m.get('vmrss_kb'), env.get('m5d_non2xx'))} | {m.get('note', '')} |"
            )
    if body:
        md += ["", "| Titik | Status O/K | Byte O/K | md5 sama |", "| --- | --- | --- | --- |"]
        for b in body:
            md.append(
                f"| {b.get('point', '')} | {b.get('status_o', '')}/{b.get('status_k', '')} "
                f"| {b.get('bytes_o', '')}/{b.get('bytes_k', '')} | {b.get('same', '')} |"
            )
    with open(o["tsv"], "w") as f:
        f.write("\n".join(tsv) + "\n")
    with open(o["md"], "w") as f:
        f.write("\n".join(md) + "\n")
    print(f"ringkasan: {o['tsv']} dan {o['md']} ({len(runs)} run, {len(agg)} kelompok)")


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
    assert mem_verdict("M5a", "41000") == "ya" and mem_verdict("M5d", "150000", "0") == "TIDAK"
    assert mem_verdict("M5c", "") == "TIDAK" and mem_verdict("M4", "190000") == "" and mem_verdict("M5d-1", "9") == ""
    assert mem_verdict("idle", "103304") == "ya"
    # K-M5-77 G4E-6: M5d hanya "ya" bila siklus sah (m5d_non2xx 0); titik lain tidak terpengaruh.
    assert mem_verdict("M5d", "99000", "0") == "ya"
    assert mem_verdict("M5d", "99000", "801") == "TIDAK (siklus M5d tidak sah: 801 respons bukan 2xx)"
    assert mem_verdict("M5d", "99000") == "TIDAK (siklus M5d tidak terbukti: m5d_non2xx tidak ada)"
    assert mem_verdict("M5d", "99000", "x") == "TIDAK (siklus M5d tidak terbukti: m5d_non2xx tidak ada)"
    assert mem_verdict("M5d", "160000", "0") == "TIDAK" and mem_verdict("M5a", "41000", "5") == "ya"
    # Ringkasan ujung ke ujung dengan baris memori M5 (kolom cpu_ms/window_s) di direktori sementara.
    with tempfile.TemporaryDirectory() as d:
        runs_p, env_p, mem_p, body_p = (os.path.join(d, n) for n in ("r.jsonl", "env.txt", "mem.tsv", "body.tsv"))
        with open(runs_p, "w") as f:
            for r in runs:
                f.write(json.dumps(r) + "\n")
        with open(env_p, "w") as f:
            f.write("stamp: selftest\nm5d_non2xx: 801\n")
        with open(mem_p, "w") as f:
            f.write("point\tproc\tpid\tvmrss_kb\tvmhwm_kb\trssanon_kb\tvmswap_kb\tcpu_ms\twindow_s\tnote\n")
            f.write("M5b\tschedule\t7\t30000\t31000\t9000\t0\t40\t60\tidle\n")
            f.write("M5c\tdev\t-\t\t\t\t\t\t\tPROSES TIDAK ADA\n")
            f.write("M5d\tkarat\t8\t99000\t99500\t60000\t0\t\t\tserve sesudah 200 siklus (0/801 respons 2xx)\n")
        with open(body_p, "w") as f:
            f.write("point\tstatus_o\tstatus_k\tbytes_o\tbytes_k\tmd5_o\tmd5_k\tsame\n")
        out_t, out_m = os.path.join(d, "o.tsv"), os.path.join(d, "o.md")
        saved = sys.stdout
        sys.stdout = open(os.devnull, "w")
        try:
            cmd_summary(["--runs", runs_p, "--env", env_p, "--mem", mem_p, "--body", body_p, "--tsv", out_t, "--md", out_m])
        finally:
            sys.stdout.close()
            sys.stdout = saved
        with open(out_t) as f:
            t = f.read()
        with open(out_m) as f:
            m = f.read()
        assert "mem\tM5b\tschedule\t7\t30000\t31000\t9000\t0\t40\t60\tidle\tya" in t, t
        assert "mem\tM5c\tdev\t-\t\t\t\t\t\t\tPROSES TIDAK ADA\tTIDAK" in t, t
        assert "| M5b | schedule | 30000 | 31000 | 9000 | 0 | 40 (60) | ya | idle |" in m, m
        # Kasus bukti review G4 (m5d_non2xx 801): M5d tidak "ya" di TSV maupun Markdown.
        assert "mem\tM5d\tkarat\t8\t99000\t99500\t60000\t0\t\t\tserve sesudah 200 siklus (0/801 respons 2xx)\t" \
            "TIDAK (siklus M5d tidak sah: 801 respons bukan 2xx)" in t, t
        assert "| TIDAK (siklus M5d tidak sah: 801 respons bukan 2xx) |" in m, m
    print("bench_summary selftest: ok")


def main():
    if len(sys.argv) < 2:
        print(__doc__)
        return 2
    cmd, args = sys.argv[1], sys.argv[2:]
    fn = {"snap": cmd_snap, "record": cmd_record, "summary": cmd_summary, "selftest": cmd_selftest}.get(cmd)
    if fn is None:
        print(f"subperintah tidak dikenal: {cmd}", file=sys.stderr)
        return 2
    fn(args)
    return 0


if __name__ == "__main__":
    sys.exit(main())
