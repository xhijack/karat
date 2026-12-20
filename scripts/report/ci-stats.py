#!/usr/bin/env python3
"""Statistik CI lokal Karat dari target/ci/history.tsv (docs/m5/plan.md tahap S3, M5-D4 W7, docs/m5/ci.md 7.8).

Pemakaian (jalankan dengan `python3 -I`):

  scripts/report/ci-stats.py [--history target/ci/history.tsv] [--ci-dir target/ci] [--milestone M5] [--full-only]
                             [--since STAMP] [--until STAMP] [--last N] [--budget DTK] [--add DETIK] [--json FILE]
  scripts/report/ci-stats.py acceptance --map scripts/ci-acceptance-map.tsv [--report FILE.json --target karat|oracle
                             [--mode bergerbang|laporan]] [--log FILE]... [--only N]...
  scripts/report/ci-stats.py latensi-server --a KARAT_A.log --b KARAT_B.log [--write REGEX] [--probe REGEX]
                             [--batas-ms 2000] [--json FILE]
  scripts/report/ci-stats.py tengah-malam --bagian full|self-check|oracle-vs-karat --now EPOCH [--history FILE]
                             [--margin DTK] [--milestone Mx]
  scripts/report/ci-stats.py batas-waktu --tahap TAHAP [--history FILE] [--milestone Mx]
  scripts/report/ci-stats.py --self-test

Laporan utama (Markdown ke stdout): jumlah run per milestone gerbang (baris `gerbang` history.tsv), lulus/gagal per
tahap, median/maks durasi per tahap dan per bagian tahap (`difftest:self-check`, `prepare:e2e-karat`, ...), durasi
badan skenario per direktori (`dir` di `<stamp>/difftest-summary.tsv` oracle vs Karat dan
`<stamp>/difftest-self-summary.tsv` self-check), dan total dinding run `full` terhadap anggaran gerbang (M5-D4: dinilai
terhadap run terlama, bukan rata-rata): 45 menit (K-GATE2-12) bawaan, 55 menit untuk gerbang M5 (K-M5-60, keputusan user
19 Des 2026, opsi C ADR 0009). Gerbang anggaran = `--milestone` bila diberikan, selain itu milestone run `full`
terpilih yang terakhir; `--budget` menimpanya. Total dinding diambil dari baris `total` (ci.sh sejak M5 S3);
untuk run lama diperkirakan dari durasi tahap dengan pasangan `pair_of` ci.sh (tahap latar dihitung dari awal
pasangan, jadi total = jumlah maks tiap kelompok). `--add` menambah detik rencana (skenario baru) ke proyeksi.

Subperintah `acceptance` (data laporan M5 bagian 11): baris `acceptance:<n><TAB><hasil><TAB><metrik>` dari peta
`scripts/ci-acceptance-map.tsv` (`<n><TAB>spec|log<TAB><sumber><TAB><catatan>`). Jenis `spec`: hasil test spec di laporan
JSON Playwright (`E2E_JSON_REPORT`), latensi p50/maks dari annotation `eventually` (`<label>\\t<ms>`). Jenis `log`:
baris `acceptance:<n>\\t<ok|GAGAL>\\t<metrik>` yang dicetak uji (S20 acceptance 3, S22 acceptance 5) di log tahap.
Hasil `belum ada` bila sumbernya tidak muncul di laporan/log (spec atau uji belum ditulis); untuk acceptance dengan
beberapa spec, cukup satu spec peta yang hilang (G1B-1). `dilewati` bila ada spec peta yang semua test-nya dilewati
(mis. `requireRestoredRun` di oracle hidup); `GAGAL` menang atas keduanya. `--only N` membatasi ke
acceptance tertentu (tahap rust hanya acceptance 3, tahap backup-rt hanya acceptance 5).

Subperintah `latensi-server` (jenis log, M5-D11 e, handoff-s18 bagian 2): latensi acceptance 2 dari cap waktu sisi
server, dibaca dari log JSON `karat serve` proses A dan B (baris span `request` NFR-4 `crates/karat-http/src/lib.rs:
trace_request`: `timestamp` dicatat sesudah respons, jadi sesudah commit; mulai request = `timestamp - duration_ms`).
Untuk setiap request tulis A berstatus 200 (`--write`, bawaan `permission_manager.add/update/remove/reset` dan
`savedocs`) dan setiap user B yang meminta probe (`--probe`, bawaan `/api/resource/KT Restricted`) sebelum dan sesudah
tulis itu: status probe B terakhir sebelum akhir request A, lalu probe B yang mulai sesudahnya sampai tulis A berikutnya.
Latensi = mulai probe B pertama yang statusnya berubah dikurangi akhir request A; probe B di antaranya yang masih
berstatus lama dihitung `basi`. Tulis tanpa perubahan status probe (tulis lain) atau tanpa probe sesudahnya hanya
dicetak. Baris akhir `latensi-server<TAB><ok|GAGAL><TAB><metrik>`; GAGAL bila ada latensi > `--batas-ms` (bawaan 2.000,
`eventually(2000 ms)` M5-D2 butir 2). Angka otoritatif hanya di jendela gerbang atau CI tanpa agen tahap (M5-D11 e).

Subperintah `batas-waktu` (K-M5-82 c): batas waktu keras tahap latar `scripts/ci.sh` (`bg_limit`), dicetak
`batas-waktu<TAB><detik><TAB><rincian>`; aturannya di komentar BG_LIMIT_* di bawah.

Tanpa dependency di luar pustaka standar; tanpa nilai lokal tertanam (path dari argumen, K-M5-2).
"""

import argparse
import datetime
import json
import math
import os
import re
import statistics
import sys
import tempfile

BUDGET = 2700  # 45 menit (K-GATE2-12, M5-D4): gerbang tanpa anggaran sendiri di BUDGETS
# Anggaran per milestone gerbang. K-M5-60 (keputusan user 19 Des 2026, opsi C docs/adr/0009-oracle-kedua-self-check-o6.md):
# setiap run gerbang M5 (gladi G4 dan tiga run penutupan S26b) 55 menit, dinilai terhadap run terlama; aturan M5-D4 lain
# (termasuk ambang informatif WARN) tetap.
BUDGETS = {"M5": 3300}
WARN = 2520  # 42 menit: ambang O2b/ADR O6 (M5-D4)
# Pasangan tahap depan -> tahap latar, sama dengan scripts/ci.sh: pair_of.
PAIRS = {"difftest": ["e2e-karat", "backup-rt"], "rust": ["e2e-oracle"]}
FULL_CORE = {"oracle", "rust", "e2e-oracle", "audit", "difftest", "e2e-karat"}
SECS = re.compile(r"^(\d+(?:\.\d+)?)s$")


def secs(v):
    m = SECS.match(v or "")
    return float(m.group(1)) if m else None


def read_history(path):
    runs = {}
    order = []
    with open(path, encoding="utf-8") as f:
        for line in f:
            cols = line.rstrip("\n").split("\t")
            if len(cols) < 5:
                continue
            stamp, rev, name, result, dur = cols[:5]
            if stamp not in runs:
                runs[stamp] = {"stamp": stamp, "rev": rev, "milestone": None, "stages": None, "lines": []}
                order.append(stamp)
            r = runs[stamp]
            if name == "gerbang":
                parts = result.split()
                r["milestone"] = parts[0] if parts else None
                r["stages"] = parts[1:]
            else:
                r["lines"].append((name, result, dur))
    return [runs[s] for s in order]


def stage_results(run):
    """Baris tahap tingkat atas (nama tanpa `:`) -> (hasil, detik)."""
    out = {}
    for name, result, dur in run["lines"]:
        if ":" in name or name == "total":
            continue
        out[name] = (result, secs(dur))
    return out


def run_total(run):
    for name, result, dur in run["lines"]:
        if name == "total":
            return secs(dur), "total"
    st = stage_results(run)
    stages = run["stages"] or list(st)
    total = 0.0
    i = 0
    while i < len(stages):
        s = stages[i]
        group = [s]
        j = i + 1
        for c in PAIRS.get(s, []):
            if j < len(stages) and stages[j] == c:
                group.append(c)
                j += 1
        vals = [st.get(g, (None, None))[1] for g in group]
        if any(v is None for v in vals):
            return None, "tidak lengkap"
        total += max(vals)
        i = j
    return total, "perkiraan"


def is_full(run):
    return run["stages"] is not None and FULL_CORE.issubset(set(run["stages"]))


def run_ok(run):
    st = stage_results(run)
    return all(r == "ok" for r, _ in st.values()) and bool(st)


def dir_durations(ci_dir, stamp, name):
    path = os.path.join(ci_dir, stamp, name)
    out = {}
    try:
        with open(path, encoding="utf-8") as f:
            for line in f:
                cols = line.rstrip("\n").split("\t")
                if len(cols) >= 3 and cols[0] == "dir":
                    try:
                        out[cols[1]] = float(cols[2])
                    except ValueError:
                        pass
    except OSError:
        pass
    return out


def med_max(vals):
    vals = [v for v in vals if v is not None]
    if not vals:
        return None, None, 0
    return statistics.median(vals), max(vals), len(vals)


def fmt(v):
    return "-" if v is None else f"{v:.1f}"


def select(runs, a):
    out = []
    for r in runs:
        if a.milestone and r["milestone"] != a.milestone:
            continue
        if a.since and r["stamp"] < a.since:
            continue
        if a.until and r["stamp"] > a.until:
            continue
        if a.full_only and not is_full(r):
            continue
        out.append(r)
    if a.last:
        out = out[-a.last :]
    return out


def budget_for(milestone):
    """Anggaran dinding run `full` (dtk) untuk milestone gerbang `M<n>` (BUDGETS, bawaan BUDGET)."""
    return BUDGETS.get(milestone or "", BUDGET)


def resolve_budget(a, runs):
    """(anggaran, milestone acuan): `--budget` bila diberikan; selain itu menurut `--milestone`, atau milestone run
    `full` terpilih yang terakhir (K-M5-60: run gerbang M5 dinilai terhadap 55 menit)."""
    ref = a.milestone or next((r["milestone"] for r in reversed(runs) if is_full(r)), None)
    if a.budget is not None:
        return a.budget, ref
    return float(budget_for(ref)), ref


def report(a):
    runs = select(read_history(a.history), a)
    a.budget, budget_ms = resolve_budget(a, runs)
    data = {"runs": len(runs), "per_milestone": {}, "stages": {}, "parts": {}, "dirs": {}, "totals": []}
    lines = [f"# Statistik CI ({len(runs)} run terpilih dari {a.history})", ""]
    lines += ["## Run per milestone gerbang", "", "| Milestone | Run | Full | Lulus | Gagal |", "| --- | --- | --- | --- | --- |"]
    per = {}
    for r in runs:
        m = r["milestone"] or "?"
        p = per.setdefault(m, [0, 0, 0, 0])
        p[0] += 1
        p[1] += is_full(r)
        p[2] += run_ok(r)
        p[3] += not run_ok(r)
    for m, (n, full, ok, bad) in sorted(per.items()):
        lines.append(f"| {m} | {n} | {full} | {ok} | {bad} |")
        data["per_milestone"][m] = {"runs": n, "full": full, "ok": ok, "failed": bad}
    lines += ["", "## Tahap", "", "| Tahap | Lulus | Gagal | Median (dtk) | Maks (dtk) |", "| --- | --- | --- | --- | --- |"]
    stage_vals = {}
    part_vals = {}
    for r in runs:
        for name, result, dur in r["lines"]:
            if name == "total":
                continue
            target = part_vals if ":" in name else stage_vals
            e = target.setdefault(name, {"ok": 0, "bad": 0, "secs": []})
            if result.split()[0] in ("ok",) or ":" in name:
                e["ok"] += result.split()[0] == "ok"
            if result.startswith("GAGAL"):
                e["bad"] += 1
            e["secs"].append(secs(dur))
    for name, e in sorted(stage_vals.items()):
        md, mx, _ = med_max(e["secs"])
        lines.append(f"| {name} | {e['ok']} | {e['bad']} | {fmt(md)} | {fmt(mx)} |")
        data["stages"][name] = {"ok": e["ok"], "failed": e["bad"], "median": md, "max": mx}
    timed = {k: v for k, v in part_vals.items() if any(s is not None for s in v["secs"])}
    if timed:
        lines += ["", "## Bagian tahap (berdurasi)", "", "| Bagian | n | Median (dtk) | Maks (dtk) |", "| --- | --- | --- | --- |"]
        for name, e in sorted(timed.items()):
            md, mx, n = med_max(e["secs"])
            lines.append(f"| {name} | {n} | {fmt(md)} | {fmt(mx)} |")
            data["parts"][name] = {"n": n, "median": md, "max": mx}
    dirs = {}
    for r in runs:
        for label, fname in (("self", "difftest-self-summary.tsv"), ("ovk", "difftest-summary.tsv")):
            for d, v in dir_durations(a.ci_dir, r["stamp"], fname).items():
                dirs.setdefault(d, {"self": [], "ovk": []})[label].append(v)
    if dirs:
        lines += ["", "## Durasi badan skenario per direktori (dtk)", "",
                  "| Direktori | self median | self maks | ovk median | ovk maks |", "| --- | --- | --- | --- | --- |"]
        for d, v in sorted(dirs.items(), key=lambda kv: -(max(kv[1]["ovk"] or [0]) + max(kv[1]["self"] or [0]))):
            sm, sx, _ = med_max(v["self"])
            om, ox, _ = med_max(v["ovk"])
            lines.append(f"| {d} | {fmt(sm)} | {fmt(sx)} | {fmt(om)} | {fmt(ox)} |")
            data["dirs"][d] = {"self_median": sm, "self_max": sx, "ovk_median": om, "ovk_max": ox}
    lines += ["", f"## Total dinding run `full` terhadap anggaran {a.budget:.0f} dtk ({a.budget / 60:.0f} menit, gerbang "
              f"{budget_ms or '?'})", ""]
    totals = []
    for r in runs:
        if not is_full(r):
            continue
        t, how = run_total(r)
        if t is None:
            continue
        totals.append(t)
        data["totals"].append({"stamp": r["stamp"], "rev": r["rev"], "seconds": t, "source": how, "ok": run_ok(r)})
        lines.append(f"- {r['stamp']} {r['rev']}: {t:.0f} dtk ({t / 60:.1f} menit, {how}, {'lulus' if run_ok(r) else 'GAGAL'})")
    if totals:
        md, mx, n = med_max(totals)
        proj = mx + a.add
        data["projection"] = {"median": md, "max": mx, "add": a.add, "projected": proj, "budget": a.budget,
                              "budget_milestone": budget_ms, "within": proj <= a.budget}
        lines += ["", f"Median {md:.0f} dtk, maks {mx:.0f} dtk dari {n} run; proyeksi = maks + {a.add:.0f} = {proj:.0f} dtk "
                  f"({proj / 60:.1f} menit): {'di dalam' if proj <= a.budget else 'MELEBIHI'} anggaran, sisa "
                  f"{a.budget - proj:.0f} dtk" + (" (di atas ambang 42 menit M5-D4)" if proj > WARN else "")]
    else:
        lines.append("Tidak ada run `full` lengkap terpilih.")
    print("\n".join(lines))
    if a.json:
        with open(a.json, "w", encoding="utf-8") as f:
            json.dump(data, f, indent=2, ensure_ascii=False)
    return 0


def read_map(path):
    rows = []
    with open(path, encoding="utf-8") as f:
        for line in f:
            if not line.strip() or line.startswith("#"):
                continue
            cols = line.rstrip("\n").split("\t")
            if len(cols) < 3 or cols[1] not in ("spec", "log") or not cols[0].isdigit():
                raise SystemExit(f"ci-stats: baris peta tidak valid: {line.rstrip()}")
            rows.append((int(cols[0]), cols[1], cols[2]))
    return rows


def walk_specs(report):
    """(berkas spec, status hasil, annotations) per test dari laporan JSON Playwright."""
    out = []

    def suite(s, file_hint):
        f = s.get("file") or file_hint
        for spec in s.get("specs", []):
            sf = spec.get("file") or f
            for t in spec.get("tests", []):
                results = t.get("results", [])
                status = t.get("status") or (results[-1].get("status") if results else None)
                ann = list(t.get("annotations", []))
                for r in results:
                    ann += r.get("annotations", [])
                out.append((os.path.basename(sf or ""), status, ann))
        for c in s.get("suites", []):
            suite(c, f)

    for s in report.get("suites", []):
        suite(s, None)
    return out


def acceptance(a):
    rows = read_map(a.map)
    tests = []
    if a.report:
        try:
            with open(a.report, encoding="utf-8") as f:
                tests = walk_specs(json.load(f))
        except (OSError, ValueError) as e:
            print(f"ci-stats: laporan {a.report} tidak terbaca: {e}", file=sys.stderr)
    logged = {}
    for path in a.log or []:
        try:
            with open(path, encoding="utf-8", errors="replace") as f:
                for line in f:
                    m = re.match(r"^acceptance:(\d+)\t(ok|GAGAL)\t?(.*)$", line.rstrip("\n"))
                    if m:
                        logged.setdefault(int(m.group(1)), []).append((m.group(2), m.group(3)))
        except OSError:
            pass
    out = []
    only = set(a.only or [])
    for n in sorted({r[0] for r in rows}):
        if only and n not in only:
            continue
        specs = [src for k, kind, src in rows if k == n and kind == "spec"]
        logs = [src for k, kind, src in rows if k == n and kind == "log"]
        if specs and a.report:
            mine = [t for t in tests if t[0] in specs]
            if not mine:
                out.append((n, "belum ada", f"{a.target}: spec {','.join(specs)} tidak ada di laporan"))
            else:
                bad = [t for t in mine if t[1] not in ("expected", "skipped", "passed")]
                skipped = sum(1 for t in mine if t[1] == "skipped")
                # G1B-1 (review G1): setiap spec peta wajib muncul di laporan dengan sedikitnya satu test yang benar-benar
                # berjalan. Spec yang hilang memberi `belum ada`, spec yang semua test-nya dilewati memberi `dilewati`
                # (keduanya bukan `ok`); test yang gagal tetap `GAGAL`.
                missing = [s for s in specs if not any(t[0] == s for t in mine)]
                all_skipped = [
                    s for s in specs if s not in missing and all(t[1] == "skipped" for t in mine if t[0] == s)
                ]
                lat = []
                for _, _, ann in mine:
                    for x in ann:
                        if x.get("type") == "eventually":
                            parts = str(x.get("description", "")).split("\t")
                            if len(parts) == 2 and parts[1].isdigit():
                                lat.append(int(parts[1]))
                metric = f"{a.target} {len(mine)} test, {skipped} dilewati"
                if lat:
                    metric += f", latensi p50 {statistics.median(lat):.0f} ms maks {max(lat)} ms"
                if missing:
                    metric += f"; spec {','.join(missing)} tidak ada di laporan"
                if all_skipped:
                    metric += f"; spec {','.join(all_skipped)} semua test dilewati"
                if a.mode == "laporan":
                    metric += " (laporan)"
                res = "GAGAL" if bad else "belum ada" if missing else "dilewati" if all_skipped else "ok"
                out.append((n, res, metric))
        if logs and a.log:
            got = logged.get(n, [])
            if not got:
                out.append((n, "belum ada", f"log: tanpa baris acceptance:{n}"))
            else:
                res = "GAGAL" if any(r == "GAGAL" for r, _ in got) else "ok"
                out.append((n, res, "; ".join(m for _, m in got if m)))
    for n, res, metric in out:
        print(f"acceptance:{n}\t{res}\t{metric}")
    return 0


WRITE_RE = (r"^/api/method/frappe\.core\.page\.permission_manager\.permission_manager\.(add|update|remove|reset)$"
            r"|^/api/method/frappe\.desk\.form\.save\.savedocs$")
PROBE_RE = r"^/api/resource/KT(%20| )Restricted$"


def read_requests(path):
    """Baris span `request` log JSON `karat serve`: daftar (mulai, akhir, path, status, user), detik epoch, urut akhir."""
    out = []
    with open(path, encoding="utf-8", errors="replace") as f:
        for line in f:
            line = line.strip()
            if not line.startswith("{"):
                continue
            try:
                d = json.loads(line)
            except ValueError:
                continue
            sp = d.get("span") or {}
            if sp.get("name") != "request" or (d.get("fields") or {}).get("message") != "request":
                continue
            try:
                # Python 3.10 `fromisoformat` hanya menerima pecahan detik 3 atau 6 digit dan tanpa `Z`.
                ts = re.sub(r"(\.\d{6})\d+", r"\1", str(d["timestamp"])).replace("Z", "+00:00")
                end = datetime.datetime.fromisoformat(ts).timestamp()
                dur = float(sp.get("duration_ms") or 0.0) / 1000.0
            except (KeyError, ValueError):
                continue
            out.append((end - dur, end, str(sp.get("path") or ""), sp.get("status"), str(sp.get("user") or "")))
    out.sort(key=lambda r: r[1])
    return out


def server_latency(a_reqs, b_reqs, write_re=WRITE_RE, probe_re=PROBE_RE, limit_ms=2000.0):
    """(baris laporan, data) latensi sisi server acceptance 2 (lihat docstring modul, `latensi-server`)."""
    writes = [r for r in a_reqs if re.search(write_re, r[2]) and r[3] == 200]
    probes = {}
    for r in b_reqs:
        if re.search(probe_re, r[2]):
            probes.setdefault(r[4], []).append(r)
    rows, lines = [], []
    for i, w in enumerate(writes):
        t_end = w[1]
        t_next = writes[i + 1][1] if i + 1 < len(writes) else float("inf")
        for user, ps in sorted(probes.items()):
            before = [p for p in ps if p[0] < t_end]
            after = [p for p in ps if t_end <= p[0] < t_next]
            if not before or not after:
                continue
            s0 = before[-1][3]
            changed = next((k for k, p in enumerate(after) if p[3] != s0), None)
            row = {"write": w[2], "write_end": t_end, "user": user, "from": s0, "first_ms": (after[0][0] - t_end) * 1000}
            if changed is None:
                row.update({"to": s0, "latency_ms": None, "stale": None})
                lines.append(f"- {w[2].rsplit('.', 1)[-1]} ({w[4]}) -> {user}: status probe tetap {s0} "
                             f"({len(after)} request sebelum tulis berikutnya)")
            else:
                p = after[changed]
                row.update({"to": p[3], "latency_ms": (p[0] - t_end) * 1000, "stale": changed})
                lines.append(f"- {w[2].rsplit('.', 1)[-1]} ({w[4]}) -> {user}: {s0} -> {p[3]} pada request B ke-{changed + 1} "
                             f"sesudah commit, +{row['latency_ms']:.0f} ms" + (f", {changed} basi" if changed else ""))
            rows.append(row)
    lat = [r["latency_ms"] for r in rows if r["latency_ms"] is not None]
    stale = sum(r["stale"] or 0 for r in rows)
    bad = [x for x in lat if x > limit_ms]
    if lat:
        metric = (f"sisi server {len(lat)} tulis berubah, latensi p50 {statistics.median(lat):.0f} ms maks {max(lat):.0f} ms "
                  f"(batas {limit_ms:.0f}), {stale} request B basi")
    else:
        metric = "sisi server: tidak ada tulis A yang mengubah status probe B"
    res = "GAGAL" if bad else "ok" if lat else "belum ada"
    lines.append(f"latensi-server\t{res}\t{metric}")
    return lines, {"rows": rows, "result": res, "max_ms": max(lat) if lat else None, "stale": stale}


def latency_cmd(a):
    lines, data = server_latency(read_requests(a.a), read_requests(a.b), a.write, a.probe, a.batas_ms)
    print("\n".join(lines))
    if a.json:
        with open(a.json, "w", encoding="utf-8") as f:
            json.dump(data, f, indent=2, ensure_ascii=False)
    return 1 if data["result"] == "GAGAL" else 0


# --- Penjaga tengah malam (K-M5-74, G4-B; review G4 G4E-3, G4E-5) ----------------------------------------------------
# `boot.telemetry_site_age` dihitung per worker oracle (`@site_cache` 12 jam) dan per proses Karat dari tanggal
# Asia/Jakarta, jadi self-check (oracle vs oracle) dan oracle vs Karat yang melewati 00.00 WIB bisa membandingkan nilai
# dari dua tanggal. Bentuk TOLAK-MULAI (tanpa tunggu, jadi tanpa waktu tunggu di anggaran M5-D4): `ci.sh full` menolak
# mulai bila interval proyeksi self-check atau oracle vs Karat memuat 00.00 WIB, dan setiap bagian itu memeriksa lagi
# saat mulai. Proyeksi dari history.tsv: offset terhadap awal run (`difftest:offset`, ditulis ci.sh sejak G4-fix-h) atau
# diturunkan dari durasi tahap run lama (tahap sebelum difftest per kelompok pair_of + `prepare:e2e-karat`, lalu
# `difftest:self-check`, tunggu ciopt `difftest:profil`, `difftest:oracle-vs-karat`). Mulai = minimum, selesai = p95
# (peringkat terdekat) dari 10 run `full` terakhir gerbang yang sama (semua gerbang bila tidak ada), ditambah margin.
WIB = datetime.timezone(datetime.timedelta(hours=7))
MIDNIGHT_MARGIN = 300
MIDNIGHT_RUNS = 10
# Bawaan tanpa data history (gladi W7b 20261219T163102Z: difftest mulai ±328 dtk, self-check 1.401 dtk, oracle vs Karat
# 940 dtk), dibulatkan ke atas.
MIDNIGHT_DEFAULT = {"self-check": (300.0, 1800.0, 1500.0), "oracle-vs-karat": (1700.0, 2800.0, 1000.0)}
OFFSET = re.compile(r"^(self-check|oracle-vs-karat) mulai (\d+(?:\.\d+)?) selesai (\d+(?:\.\d+)?)$")
WAIT = re.compile(r"tunggu (\d+)s")


def p95(vals):
    v = sorted(vals)
    return v[max(0, -(-len(v) * 95 // 100) - 1)]


def run_offsets(run):
    """{bagian: (mulai, selesai, durasi)} offset detik dari awal run, dari baris `difftest:offset` atau diturunkan."""
    out = {}
    for name, result, _dur in run["lines"]:
        m = OFFSET.match(result) if name == "difftest:offset" else None
        if m:
            a, b = float(m.group(2)), float(m.group(3))
            out[m.group(1)] = (a, b, b - a)
    if len(out) == 2:
        return out
    st = stage_results(run)
    stages = run["stages"] or []
    if "difftest" not in stages:
        return {}
    d0 = 0.0
    i = 0
    while i < len(stages) and stages[i] != "difftest":
        group = [stages[i]]
        j = i + 1
        for c in PAIRS.get(stages[i], []):
            if j < len(stages) and stages[j] == c:
                group.append(c)
                j += 1
        vals = [st.get(g, (None, None))[1] for g in group]
        if any(v is None for v in vals):
            return {}
        d0 += max(vals)
        i = j
    lines = {name: (result, dur) for name, result, dur in run["lines"]}
    d0 += secs(lines.get("prepare:e2e-karat", ("", ""))[1]) or 0.0
    sc = secs(lines.get("difftest:self-check", ("", ""))[1])
    ovk = secs(lines.get("difftest:oracle-vs-karat", ("", ""))[1])
    if sc is None or ovk is None:
        return {}
    m = WAIT.search(lines.get("difftest:profil", ("", ""))[0])
    wait = float(m.group(1)) if m else 0.0
    return {
        "self-check": (d0, d0 + sc, sc),
        "oracle-vs-karat": (d0 + sc + wait, d0 + sc + wait + ovk, ovk),
    }


def midnight_projection(runs, milestone=None):
    """{bagian: (mulai minimum, selesai p95, durasi p95)} dan jumlah run sumbernya (0 = bawaan)."""
    full = [r for r in runs if is_full(r) and run_offsets(r)]
    same = [r for r in full if milestone and r["milestone"] == milestone]
    pick = (same or full)[-MIDNIGHT_RUNS:]
    if not pick:
        return dict(MIDNIGHT_DEFAULT), 0
    proj = {}
    for part in ("self-check", "oracle-vs-karat"):
        offs = [run_offsets(r)[part] for r in pick]
        proj[part] = (min(o[0] for o in offs), p95([o[1] for o in offs]), p95([o[2] for o in offs]))
    return proj, len(pick)


def wib(t):
    return datetime.datetime.fromtimestamp(t, WIB)


def midnight_decision(runs, part, now, margin=MIDNIGHT_MARGIN, milestone=None):
    """(lolos, rincian). part `full`: interval kedua bagian relatif terhadap awal run (mulai minimum - margin, selesai
    p95 + margin); part `self-check`/`oracle-vs-karat`: [now, now + durasi p95 + margin] saat bagian itu mulai."""
    proj, n = midnight_projection(runs, milestone)
    src = f"{n} run full" if n else "bawaan tanpa history"
    spans = []
    if part == "full":
        for name in ("self-check", "oracle-vs-karat"):
            a, b, _d = proj[name]
            spans.append((name, now + a - margin, now + b + margin))
    elif part in proj:
        spans.append((part, now, now + proj[part][2] + margin))
    else:
        raise ValueError(f"bagian tidak dikenal: {part}")
    bad = [s for s in spans if wib(s[1]).date() != wib(s[2]).date()]
    desc = ", ".join(f"{name} {wib(a):%d %H:%M:%S}-{wib(b):%d %H:%M:%S} WIB" for name, a, b in spans)
    detail = f"{part}: proyeksi {desc} (p95 {src}, margin {margin} dtk)"
    if bad:
        return False, detail + f"; melewati 00.00 WIB: {', '.join(s[0] for s in bad)}"
    return True, detail


def midnight_cmd(a):
    runs = read_history(a.history) if os.path.exists(a.history) else []
    try:
        ok, detail = midnight_decision(runs, a.bagian, a.now, a.margin, a.milestone)
    except ValueError as e:
        print(f"tengah-malam: {e}", file=sys.stderr)
        return 2
    print(f"tengah-malam\t{'ok' if ok else 'harus diulang'}\t{detail}")
    return 0 if ok else 3


# --- Batas waktu tahap latar (K-M5-82 c; handoff-wave4 13.14 butir 6) ------------------------------------------------
# `scripts/ci.sh` dulu menunggu tahap latar (e2e-oracle, e2e-karat, backup-rt, rust-db) tanpa batas, sehingga macet
# seperti backup-rt R3 gladi ulang G4 (3.081 dtk) menahan run. Batas keras per tahap = p95 (peringkat terdekat) durasi
# tahap itu sendiri (baris `latar:<tahap>` berhasil `ok`, ditulis ci.sh sejak S3b; tahap gagal tidak dihitung supaya
# macet lama tidak menaikkan batas) dari BG_LIMIT_SAMPLES sampel terakhir gerbang yang sama x2, dibulatkan ke atas, dan
# tidak kurang dari BG_LIMIT_MIN (lantai untuk riwayat pendek yang kebetulan cepat). Bila sampel gerbang itu kurang
# dari BG_LIMIT_MIN_SAMPLES: nilai tetap BG_LIMIT_DEFAULT (±3x durasi ok terlama M5: e2e-karat 399 dtk).
BG_LIMIT_SAMPLES = 10
BG_LIMIT_MIN_SAMPLES = 3
BG_LIMIT_MIN = 600
BG_LIMIT_DEFAULT = 1200


def bg_limit(runs, stage, milestone=None):
    """(detik, rincian) batas waktu keras tahap latar `stage` untuk gerbang `milestone` (None = semua gerbang)."""
    vals = []
    for r in runs:
        if milestone and r["milestone"] != milestone:
            continue
        for name, result, dur in r["lines"]:
            v = secs(dur)
            if name == f"latar:{stage}" and result == "ok" and v is not None:
                vals.append(v)
    vals = vals[-BG_LIMIT_SAMPLES:]
    gate = f"gerbang {milestone}" if milestone else "semua gerbang"
    if len(vals) < BG_LIMIT_MIN_SAMPLES:
        return BG_LIMIT_DEFAULT, (f"tetap {BG_LIMIT_DEFAULT} dtk: {len(vals)} sampel latar:{stage} ok {gate} "
                                  f"< {BG_LIMIT_MIN_SAMPLES}")
    p = p95(vals)
    limit = max(math.ceil(2 * p), BG_LIMIT_MIN)
    floor = f", lantai {BG_LIMIT_MIN} dtk" if limit == BG_LIMIT_MIN and 2 * p < BG_LIMIT_MIN else ""
    return limit, f"p95 {p:.0f} dtk x2 dari {len(vals)} sampel latar:{stage} ok {gate}{floor}"


def bg_limit_cmd(a):
    runs = read_history(a.history) if os.path.exists(a.history) else []
    limit, detail = bg_limit(runs, a.tahap, a.milestone)
    print(f"batas-waktu\t{limit}\t{detail}")
    return 0


def self_test():
    fails = []

    def check(name, got, want):
        if got != want:
            fails.append(f"{name}: dapat {got!r}, harap {want!r}")

    with tempfile.TemporaryDirectory() as d:
        hist = os.path.join(d, "history.tsv")
        full = "oracle rust e2e-oracle audit difftest e2e-karat"
        rows = [
            ("A", "r1", "gerbang", f"M4 {full}", "-"), ("A", "r1", "oracle", "ok", "8s"), ("A", "r1", "rust", "ok", "180s"),
            ("A", "r1", "e2e-oracle", "ok", "200s"), ("A", "r1", "audit", "ok", "3s"),
            ("A", "r1", "difftest:self-check", "ok", "900s"), ("A", "r1", "difftest", "ok", "2000s"),
            ("A", "r1", "e2e-karat", "ok", "190s"),
            ("B", "r2", "gerbang", f"M5 {full} backup-rt", "-"), ("B", "r2", "oracle", "ok", "8s"),
            ("B", "r2", "rust", "GAGAL", "100s"), ("B", "r2", "e2e-oracle", "ok", "90s"), ("B", "r2", "audit", "ok", "3s"),
            ("B", "r2", "prepare:e2e-karat", "ok", "5s"), ("B", "r2", "difftest", "ok", "1500s"),
            ("B", "r2", "e2e-karat", "ok", "1600s"), ("B", "r2", "backup-rt", "ok", "300s"), ("B", "r2", "total", "GAGAL", "1711s"),
            ("C", "r3", "gerbang", "M5 rust audit", "-"), ("C", "r3", "rust", "ok", "150s"), ("C", "r3", "audit", "ok", "4s"),
        ]
        with open(hist, "w") as f:
            for r in rows:
                f.write("\t".join(r) + "\n")
        os.makedirs(os.path.join(d, "A"))
        with open(os.path.join(d, "A", "difftest-summary.tsv"), "w") as f:
            f.write("ok\t1\ndir\tdesk/realtime\t143.800\t11\ndir\tread\t31.400\t38\n")
        runs = read_history(hist)
        check("jumlah run", len(runs), 3)
        check("full", [is_full(r) for r in runs], [True, True, False])
        check("total A perkiraan", run_total(runs[0]), (8 + 200 + 3 + 2000, "perkiraan"))
        check("total B dari baris total", run_total(runs[1]), (1711.0, "total"))
        runs[1]["lines"] = [x for x in runs[1]["lines"] if x[0] != "total"]
        check("total B perkiraan tiga tahap", run_total(runs[1])[0], 8 + 100 + 3 + 1600)
        check("lulus", [run_ok(r) for r in runs], [True, False, True])
        check("dir", dir_durations(d, "A", "difftest-summary.tsv"), {"desk/realtime": 143.8, "read": 31.4})
        m = os.path.join(d, "map.tsv")
        with open(m, "w") as f:
            f.write("# n\tjenis\tsumber\n2\tspec\tdesk-user-role.spec.ts\tS18\n3\tlog\tscheduler_two_procs\tS20\n"
                    "4\tspec\tdesk-timeline.spec.ts\tS19\n")
        rep = {"suites": [{"file": "desk-user-role.spec.ts", "specs": [
            {"file": "desk-user-role.spec.ts", "tests": [
                {"status": "expected", "results": [{"status": "passed", "annotations": [
                    {"type": "eventually", "description": "grant\t120"}, {"type": "eventually", "description": "revoke\t340"}]}]},
                {"status": "skipped", "results": []}]}]}]}
        rp = os.path.join(d, "r.json")
        with open(rp, "w") as f:
            json.dump(rep, f)
        lg = os.path.join(d, "rust.log")
        with open(lg, "w") as f:
            f.write("x\nacceptance:3\tok\tI0 pengalihan 11,2 dtk\n")
        import contextlib
        import io

        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            acceptance(argparse.Namespace(map=m, report=rp, target="karat", mode="laporan", log=[lg], only=None))
        check("acceptance", buf.getvalue().splitlines(), [
            "acceptance:2\tok\tkarat 2 test, 1 dilewati, latensi p50 230 ms maks 340 ms (laporan)",
            "acceptance:3\tok\tI0 pengalihan 11,2 dtk",
            "acceptance:4\tbelum ada\tkarat: spec desk-timeline.spec.ts tidak ada di laporan",
        ])
        rep["suites"][0]["specs"][0]["tests"][0]["status"] = "unexpected"
        with open(rp, "w") as f:
            json.dump(rep, f)
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            acceptance(argparse.Namespace(map=m, report=rp, target="oracle", mode="bergerbang", log=None, only=None))
        check("acceptance gagal", buf.getvalue().splitlines()[0].split("\t")[1], "GAGAL")
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            acceptance(argparse.Namespace(map=m, report=None, target="karat", mode="bergerbang", log=[lg], only=[3]))
        check("acceptance --only", buf.getvalue().splitlines(), ["acceptance:3\tok\tI0 pengalihan 11,2 dtk"])
        # G1B-1 (review G1): laporan rakitan reviewer. Dulu acceptance 2 `ok` walau spec utama hilang, acceptance 1 dan
        # 4 `ok` walau semua test-nya dilewati.
        m2 = os.path.join(d, "map2.tsv")
        with open(m2, "w") as f:
            f.write("1\tspec\tdesk-customize.spec.ts\tS16\n2\tspec\tdesk-user-role.spec.ts\tS18\n"
                    "2\tspec\tdesk-my-settings.spec.ts\tS18\n4\tspec\tdesk-timeline.spec.ts\tS19\n"
                    "4\tspec\tdesk-timeline-two.spec.ts\tS19\n")

        def spec(file, *statuses):
            return {"file": file, "specs": [{"file": file, "tests": [{"status": st, "results": []} for st in statuses]}]}

        rep2 = {"suites": [spec("desk-my-settings.spec.ts", "expected"), spec("desk-timeline.spec.ts", "skipped", "skipped"),
                           spec("desk-customize.spec.ts", "skipped")]}
        with open(rp, "w") as f:
            json.dump(rep2, f)
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            acceptance(argparse.Namespace(map=m2, report=rp, target="karat", mode="bergerbang", log=None, only=None))
        check("acceptance spec hilang/dilewati", buf.getvalue().splitlines(), [
            "acceptance:1\tdilewati\tkarat 1 test, 1 dilewati; spec desk-customize.spec.ts semua test dilewati",
            "acceptance:2\tbelum ada\tkarat 1 test, 0 dilewati; spec desk-user-role.spec.ts tidak ada di laporan",
            "acceptance:4\tbelum ada\tkarat 2 test, 2 dilewati; spec desk-timeline-two.spec.ts tidak ada di laporan; "
            "spec desk-timeline.spec.ts semua test dilewati",
        ])
        # Test gagal menang atas spec hilang; spec lengkap dengan sebagian test dilewati tetap `ok`.
        rep2["suites"] = [spec("desk-my-settings.spec.ts", "unexpected"), spec("desk-timeline.spec.ts", "expected", "skipped"),
                          spec("desk-timeline-two.spec.ts", "passed")]
        with open(rp, "w") as f:
            json.dump(rep2, f)
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            acceptance(argparse.Namespace(map=m2, report=rp, target="karat", mode="laporan", log=None, only=[2, 4]))
        check("acceptance gagal menang, sebagian dilewati ok", buf.getvalue().splitlines(), [
            "acceptance:2\tGAGAL\tkarat 1 test, 0 dilewati; spec desk-user-role.spec.ts tidak ada di laporan (laporan)",
            "acceptance:4\tok\tkarat 3 test, 1 dilewati (laporan)",
        ])
        # K-M5-60: anggaran mengikuti gerbang (M5 55 menit, M4 45 menit); `--budget` menimpa.
        check("anggaran M4", budget_for("M4"), 2700)
        check("anggaran M5", budget_for("M5"), 3300)
        check("anggaran tanpa milestone", budget_for(None), 2700)

        def ns(**kw):
            base = dict(history=hist, ci_dir=d, milestone=None, full_only=False, since=None, until=None, last=None,
                        budget=None, add=0.0, json=None)
            base.update(kw)
            return argparse.Namespace(**base)

        runs = read_history(hist)
        check("acuan anggaran run full terakhir", resolve_budget(ns(), runs), (3300.0, "M5"))
        check("acuan anggaran --milestone", resolve_budget(ns(milestone="M4"), runs), (2700.0, "M4"))
        check("--budget menimpa", resolve_budget(ns(budget=1800.0), runs), (1800.0, "M5"))
        check("acuan tanpa run full", resolve_budget(ns(), [r for r in runs if not is_full(r)]), (2700.0, None))
        for kw, want in ((dict(milestone="M5"), "anggaran 3300 dtk (55 menit, gerbang M5)"),
                         (dict(milestone="M4"), "anggaran 2700 dtk (45 menit, gerbang M4)")):
            buf = io.StringIO()
            with contextlib.redirect_stdout(buf):
                report(ns(**kw))
            check(f"judul anggaran {kw}", want in buf.getvalue(), True)
        # latensi-server (M5-D11 e): log JSON tiruan dua proses. Probe B user `u` 200 -> revoke di A -> request B pertama
        # 403 (+80 ms); grant -> satu request B basi (403) lalu 200 (+300 ms); savedocs tanpa probe sesudahnya dilewati;
        # tulis berstatus 417 diabaikan.
        def req(ts, ms, path, status, user):
            return json.dumps({"timestamp": ts, "level": "INFO", "fields": {"message": "request"}, "target": "karat_http",
                               "span": {"duration_ms": ms, "method": "GET", "path": path, "queries": 1,
                                        "site": "karat.localhost", "status": status, "user": user, "name": "request"},
                               "spans": []})

        pm = "/api/method/frappe.core.page.permission_manager.permission_manager.update"
        kr = "/api/resource/KT%20Restricted"
        la, lb = os.path.join(d, "a.log"), os.path.join(d, "b.log")
        with open(la, "w") as f:
            f.write("bukan json\n" + "\n".join([
                req("2026-12-19T10:00:01.000000Z", 20.0, pm, 200, "Administrator"),
                req("2026-12-19T10:00:02.000000Z", 20.0, pm, 417, "Administrator"),
                req("2026-12-19T10:00:03.000000Z", 20.0, pm, 200, "Administrator"),
                req("2026-12-19T10:00:05.000000Z", 20.0, "/api/method/frappe.desk.form.save.savedocs", 200, "Administrator"),
                req("2026-12-19T10:00:05.500000123Z", 5.0, "/api/method/ping", 200, "Guest"),
            ]) + "\n")
        with open(lb, "w") as f:
            f.write("\n".join([
                req("2026-12-19T10:00:00.510000Z", 10.0, kr, 200, "u"),
                req("2026-12-19T10:00:01.090000Z", 10.0, kr, 403, "u"),
                req("2026-12-19T10:00:01.500000Z", 10.0, kr, 403, "u"),
                req("2026-12-19T10:00:03.110000Z", 10.0, kr, 403, "u"),
                req("2026-12-19T10:00:03.310000Z", 10.0, kr, 200, "u"),
                req("2026-12-19T10:00:04.000000Z", 10.0, "/api/resource/KT%20Simple", 403, "u"),
            ]) + "\n")
        ra, rb = read_requests(la), read_requests(lb)
        check("read_requests", (len(ra), len(rb), ra[0][2], round(ra[0][1] - ra[0][0], 3)), (5, 6, pm, 0.02))
        lines, data = server_latency(ra, rb)
        check("latensi-server baris", lines, [
            "- update (Administrator) -> u: 200 -> 403 pada request B ke-1 sesudah commit, +80 ms",
            "- update (Administrator) -> u: 403 -> 200 pada request B ke-2 sesudah commit, +300 ms, 1 basi",
            "latensi-server\tok\tsisi server 2 tulis berubah, latensi p50 190 ms maks 300 ms (batas 2000), 1 request B basi",
        ])
        check("latensi-server batas", server_latency(ra, rb, limit_ms=250.0)[1]["result"], "GAGAL")
        check("latensi-server probe lain", server_latency(ra, rb, probe_re=r"KT%20Simple$")[1]["result"], "belum ada")
    # Penjaga tengah malam (K-M5-74) dengan jam palsu.
    with tempfile.TemporaryDirectory() as d:
        hist = os.path.join(d, "history.tsv")
        full = "oracle rust e2e-oracle audit difftest e2e-karat backup-rt rust-db"
        rows = [
            ("W", "r1", "gerbang", f"M5 {full}", "-"), ("W", "r1", "oracle", "ok", "8s"), ("W", "r1", "rust", "ok", "300s"),
            ("W", "r1", "e2e-oracle", "ok", "322s"), ("W", "r1", "audit", "ok", "3s"),
            ("W", "r1", "prepare:e2e-karat", "ok", "10s"), ("W", "r1", "difftest:self-check", "ok", "1400s"),
            ("W", "r1", "difftest:profil", "ciopt ok tunggu 20s", "60s"),
            ("W", "r1", "difftest:oracle-vs-karat", "GAGAL", "940s"), ("W", "r1", "difftest", "GAGAL", "2400s"),
            ("X", "r2", "gerbang", f"M5 {full}", "-"),
            ("X", "r2", "difftest:offset", "self-check mulai 350 selesai 1800", "-"),
            ("X", "r2", "difftest:offset", "oracle-vs-karat mulai 1800 selesai 2800", "-"),
        ]
        with open(hist, "w") as f:
            for r in rows:
                f.write("\t".join(r) + "\n")
        runs = read_history(hist)
        check("offset turunan W", run_offsets(runs[0]),
              {"self-check": (343.0, 1743.0, 1400.0), "oracle-vs-karat": (1763.0, 2703.0, 940.0)})
        check("offset baris X", run_offsets(runs[1])["oracle-vs-karat"], (1800.0, 2800.0, 1000.0))
        proj, n = midnight_projection(runs, "M5")
        check("proyeksi", (n, proj["self-check"][0], proj["oracle-vs-karat"][1]), (2, 343.0, 2800.0))

        def at(hms, day=19):
            h, m = map(int, hms.split(":"))
            return datetime.datetime(2026, 12, day, h, m, tzinfo=WIB).timestamp()

        # Proyeksi M5: self-check mulai >= 343 dtk, selesai p95 1800; oracle vs Karat mulai >= 1763, selesai p95 2800;
        # margin 300 di kedua ujung. 23.00: oracle vs Karat sampai 23.51.40 -> lolos.
        check("full 22.00", midnight_decision(runs, "full", at("22:00"), milestone="M5")[0], True)
        check("full 23.00", midnight_decision(runs, "full", at("23:00"), milestone="M5")[0], True)
        ok, det = midnight_decision(runs, "full", at("23:20"), milestone="M5")
        check("full 23.20", (ok, det.endswith("melewati 00.00 WIB: oracle-vs-karat")), (False, True))
        # 23.40: self-check 23.40.43-00.15 melewati; oracle vs Karat 00.04.23-00.31.40 seluruhnya sesudah tengah malam.
        ok, det = midnight_decision(runs, "full", at("23:40"), milestone="M5")
        check("full 23.40", (ok, det.endswith("melewati 00.00 WIB: self-check")), (False, True))
        check("full 00.10", midnight_decision(runs, "full", at("00:10", 20), milestone="M5")[0], True)
        # Pemeriksaan saat bagian mulai: [now, now + durasi p95 + 300].
        check("ovk 23.40", midnight_decision(runs, "oracle-vs-karat", at("23:40"))[0], False)
        check("ovk 23.30", midnight_decision(runs, "oracle-vs-karat", at("23:30"))[0], True)
        check("self 23.35", midnight_decision(runs, "self-check", at("23:35"))[0], False)
        check("self 23.30", midnight_decision(runs, "self-check", at("23:30"))[0], True)
        check("bawaan tanpa history", midnight_projection([], "M5"), (MIDNIGHT_DEFAULT, 0))
        check("bagian salah", midnight_cmd(argparse.Namespace(history=hist, bagian="x", now=0.0, margin=1.0,
                                                               milestone=None)), 2)
    # K-M5-82 c: batas waktu tahap latar. Sampel hanya `latar:<tahap>` ok gerbang yang sama, 10 terakhir; GAGAL (macet
    # 3.081 dtk) dan gerbang lain tidak dihitung; riwayat < 3 sampel = nilai tetap; lantai 600 dtk.
    with tempfile.TemporaryDirectory() as d:
        hist = os.path.join(d, "history.tsv")
        rows = []
        for i, v in enumerate([307, 308, 356, 344]):
            rows += [(f"M{i}", "r", "gerbang", "M5 difftest e2e-karat backup-rt", "-"),
                     (f"M{i}", "r", "latar:backup-rt", "ok", f"{v}s"), (f"M{i}", "r", "latar:e2e-karat", "ok", "350s")]
        rows += [("G", "r", "gerbang", "M5 difftest e2e-karat backup-rt", "-"),
                 ("G", "r", "latar:backup-rt", "GAGAL", "3081s"),
                 ("G", "r", "latar:backup-rt", "GAGAL batas-waktu 712s", "900s")]
        for i, v in enumerate([5, 131, 134, 145]):
            rows += [(f"Q{i}", "r", "gerbang", "M4 difftest e2e-karat rust-db", "-"),
                     (f"Q{i}", "r", "latar:rust-db", "ok", f"{v}s")]
        rows += [(f"R{i}", "r", "latar:rust-db", "ok", "200s") for i in range(2)]  # run tanpa baris gerbang
        rows += [(f"S{i}", "r", "gerbang", "M5 difftest rust-db", "-") for i in range(12)]
        rows += [(f"S{i}", "r", "latar:rust-db", "ok", f"{100 * (i + 1)}s") for i in range(12)]
        with open(hist, "w") as f:
            for r in rows:
                f.write("\t".join(r) + "\n")
        runs = read_history(hist)
        check("batas backup-rt M5", bg_limit(runs, "backup-rt", "M5"),
              (712, "p95 356 dtk x2 dari 4 sampel latar:backup-rt ok gerbang M5"))
        # M4 rust-db: p95 145 x2 = 290 < lantai 600.
        check("batas lantai", bg_limit(runs, "rust-db", "M4"),
              (600, "p95 145 dtk x2 dari 4 sampel latar:rust-db ok gerbang M4, lantai 600 dtk"))
        # 12 sampel M5 100..1200: 10 terakhir 300..1200, p95 1200 -> 2400.
        check("batas 10 sampel terakhir", bg_limit(runs, "rust-db", "M5")[0], 2400)
        check("batas sampel kurang", bg_limit(runs, "e2e-oracle", "M5"),
              (1200, "tetap 1200 dtk: 0 sampel latar:e2e-oracle ok gerbang M5 < 3"))
        check("batas gerbang lain tidak dihitung", bg_limit(runs, "e2e-karat", "M4")[0], 1200)
        check("batas semua gerbang", bg_limit(runs, "e2e-karat")[0], 700)
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            rc = bg_limit_cmd(argparse.Namespace(history=os.path.join(d, "tidak-ada.tsv"), tahap="rust-db",
                                                 milestone="M5"))
        check("batas tanpa history", (rc, buf.getvalue().split("\t")[:2]), (0, ["batas-waktu", "1200"]))
    for f in fails:
        print("GAGAL:", f, file=sys.stderr)
    print(f"ci-stats --self-test: {'0 gagal' if not fails else str(len(fails)) + ' gagal'}")
    return 1 if fails else 0


def main(argv):
    if argv[:1] == ["--self-test"]:
        return self_test()
    if argv[:1] == ["latensi-server"]:
        p = argparse.ArgumentParser(prog="ci-stats.py latensi-server")
        p.add_argument("--a", required=True, help="log JSON karat serve proses A (penulis)")
        p.add_argument("--b", required=True, help="log JSON karat serve proses B (pembaca)")
        p.add_argument("--write", default=WRITE_RE)
        p.add_argument("--probe", default=PROBE_RE)
        p.add_argument("--batas-ms", dest="batas_ms", type=float, default=2000.0)
        p.add_argument("--json")
        return latency_cmd(p.parse_args(argv[1:]))
    if argv[:1] == ["tengah-malam"]:
        p = argparse.ArgumentParser(prog="ci-stats.py tengah-malam")
        p.add_argument("--history", default="target/ci/history.tsv")
        p.add_argument("--bagian", required=True, choices=["full", "self-check", "oracle-vs-karat"])
        p.add_argument("--now", type=float, required=True, help="epoch detik (jam palsu untuk uji)")
        p.add_argument("--margin", type=float, default=MIDNIGHT_MARGIN)
        p.add_argument("--milestone")
        return midnight_cmd(p.parse_args(argv[1:]))
    if argv[:1] == ["batas-waktu"]:
        p = argparse.ArgumentParser(prog="ci-stats.py batas-waktu")
        p.add_argument("--history", default="target/ci/history.tsv")
        p.add_argument("--tahap", required=True)
        p.add_argument("--milestone")
        return bg_limit_cmd(p.parse_args(argv[1:]))
    if argv[:1] == ["acceptance"]:
        p = argparse.ArgumentParser(prog="ci-stats.py acceptance")
        p.add_argument("--map", required=True)
        p.add_argument("--report")
        p.add_argument("--target", default="karat")
        p.add_argument("--mode", default="bergerbang", choices=["bergerbang", "laporan"])
        p.add_argument("--log", action="append")
        p.add_argument("--only", action="append", type=int)
        return acceptance(p.parse_args(argv[1:]))
    p = argparse.ArgumentParser(prog="ci-stats.py")
    p.add_argument("--history", default="target/ci/history.tsv")
    p.add_argument("--ci-dir", default="target/ci")
    p.add_argument("--milestone")
    p.add_argument("--full-only", action="store_true")
    p.add_argument("--since")
    p.add_argument("--until")
    p.add_argument("--last", type=int)
    p.add_argument("--budget", type=float, default=None, help="detik; bawaan menurut gerbang (BUDGETS, K-M5-60)")
    p.add_argument("--add", type=float, default=0.0)
    p.add_argument("--json")
    return report(p.parse_args(argv))


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
