"""Generator of the croniter 6.0.0 golden corpus for Karat (FR-JOB-3, docs/m5/plan.md S11, jobs.md 3.6 and 7.8).

Pure computation (no site, no DB, no network), so it runs in a throw-away container of the pinned oracle image, not in
the live oracle container (plan section 9 "Oracle, Redis, port, DB, disk, docker"):

    docker run --rm --network none -i -w /home/frappe/frappe-bench --entrypoint env/bin/python \
      karat-oracle:v16.63.1 -I - < oracle/scripts/gen_croniter_golden.py \
      > crates/karat-jobs/tests/data/croniter.v6.0.0.json

The croniter use in frappe v16 that Karat replicates (`crates/karat-jobs/src/cron.rs`):

- `ScheduledJobType.validate`: `croniter(self.cron_format)`, where only `CroniterBadCronError` (with its subclasses
  `CroniterNotAlphaError`, `CroniterUnsupportedSyntaxError`) is caught
  (`core/doctype/scheduled_job_type/scheduled_job_type.py:55-69`);
- `get_next_execution`: `parse_cron(cron_format).get_next(datetime, start_time=last_execution)` with a naive datetime
  (`parse_cron = lru_cache(croniter)`, `scheduled_job_type.py:18`, `:141`).

Each case: `expr`, the result of `croniter(expr)` (`valid` or `error` = name of the exception class, MRO, message),
then for a valid expression `next` = a list of `get_next(datetime, start_time=<start>)` (result `YYYY-MM-DD HH:MM:SS`
or `error`). Expressions with `R` (random, `random.randint`) are marked `random: true` and only their validity is
recorded; Karat tests their range. The message of a `CroniterBadCronError` that wraps a `ValueError` holds a Python
traceback (cut to the last line). The random cases use a fixed seed so that the corpus can be generated again
identically.
"""

import datetime
import json
import random
import sys

import croniter as croniter_pkg
from croniter import croniter
from croniter.croniter import hash_expression_re

SEED = 0x5311C204
START_DEFAULT = datetime.datetime(2026, 12, 7, 7, 49, 46, 614779)
STARTS = [
    START_DEFAULT,  # creation SJT snapshot (jobs.md 3.6)
    datetime.datetime(2026, 12, 7, 7, 50, 0),  # exactly on a slot
    datetime.datetime(2026, 12, 7, 8, 0, 0, 1),
    datetime.datetime(2026, 12, 31, 23, 59, 59, 999999),  # end of the year
    datetime.datetime(2028, 2, 28, 23, 59, 30),  # leap year
    datetime.datetime(2027, 2, 28, 12, 0, 0),
    datetime.datetime(2019, 1, 1, 0, 0, 0),  # upstream test test_scheduled_job_type.py
    datetime.datetime(1999, 12, 31, 23, 59, 59),
    datetime.datetime(2026, 3, 29, 1, 30, 0),
    datetime.datetime(2026, 12, 13, 23, 59, 59),  # Sunday
]

FIXED = [
    # jobs.md 3.6 (checked on the oracle, 13 Dec 2026)
    "*/4 * * * *", "0/5 * * * *", "0 * * * *", "* * * * * */2", "*/10 * * * * *", "0 0 * * 7", "0 0 * * sun",
    "0 0 L * *", "0 0 * * 1#2", "0 0 * * fri#5", "0 0 1,15 * mon", "0 0 1-7 * sun", "0 0 1 * 1", "0 0 * * * * 2027",
    "0 0 * * * 2027", "H * * * *", "0 0 15W * *", "0 0 * * 5L", "a b c d e", "60 * * * *", "0 0 * * 8",
    "*/0 * * * *", "* * *", "", "@reboot", "0 0 31 2 *", "0 0 29 2 *", "@midnight", "0 0 ? * *",
    # CRON_MAP and the crons of the snapshot SJTs (scheduled_job_type.py:113-127, tabScheduled Job Type of the oracle)
    "0 0 1 1 *", "0 0 1 * *", "0 0 * * 0", "0 0 * * *", "*/1 * * * *", "*/2 * * * *", "*/5 * * * *",
    "0/15 * * * *", "0/10 * * * *", "0 */3 * * *", "0 6 * * *",
    # alias
    "@hourly", "@daily", "@weekly", "@monthly", "@yearly", "@annually", "@MIDNIGHT", "@Hourly", "@every",
    # names and upper case
    "0 0 * jan-mar mon-fri", "0 12 * DEC SAT", "0 0 * * Mon,Wed,Fri", "0 0 1 feb,aug *", "0 0 * apr-jan *",
    "0 0 * * sat-sun", "0 0 * * fri-mon", "0 0 * * 5-7", "0 0 * * 6-0", "0 0 * nov-feb/2 *", "0 0 * * sun-sat",
    "0 0 * jan-jan *", "0 0 * * mon-mon", "0 0 * * 7-7", "0 0 * * 0-6", "0 0 * * 1-7",
    # ranges, steps, lists
    "1-5/2 * * * *", "5-1 * * * *", "50-10/7 * * * *", "10/25 * * * *", "*/7 */5 * * *", "0 0-23/6 * * *",
    "0,30 9-17 * * 1-5", "15,45 */2 1,15 * *", "0 0 1-31/10 * *", "59 23 31 12 *", "0 0 30 * *", "0 0 31 * *",
    "0 0 31 4 *", "0 0 L 2 *", "0 0 1-L/7 * *", "0 0 15-L * *", "0 0 L-5 * *", "0 0 L,15 * *", "0 0 l * *",
    "*,5 * * * *", "1,1,1 * * * *", "0 0 1 1,1 *",
    # nth and last dow
    "0 0 * * mon#1", "0 0 * * 0#5", "0 0 * * 1#5", "0 0 * * L5", "0 0 * * l0", "0 0 * * 1#6", "0 0 * * 1#0",
    "0 0 * * mon-wed#2", "0 0 * * 1#2,3", "0 0 * * 1#2,1#4", "0 0 * * 1#2,L5", "0 0 15 * 1#2", "0 0 * * jan#2",
    "0 0 * * *#2", "0 0 * * mon-sun#1", "0 0 1 * L1",
    # ? and seconds/years
    "0 0 * * ?", "0 0 ? * mon", "? * * * *", "0 0 ?,1 * *", "0 0 * * * ?", "* * * * * 0-59/20",
    "* * * * * 30", "0 0 * * * 0 2026-2028", "0 0 1 1 * 0 2030", "0 0 * * * 0 1969", "0 0 * * * 0 2100",
    "0 0 * * * 0 2025", "0 0 * * 7 0", "0 0 0 * * 0", "0 0 * 0 * 0", "0 0 * * 7 0 2027", "0 0 1 1 * 0 */10",
    # R and H
    "R * * * *", "R R * * *", "R(0-9) * * * *", "R/15 * * * *", "R(5-9)/2 * * * *", "R(9-5) * * * *",
    "R/0 * * * *", "H/5 * * * *", "h * * * *",
    # invalid
    "-5 * * * *", "5- * * * *", "*/-1 * * * *", "1-2-3 * * * *", "0 0 0 * *", "0 0 * 0 *", "0 0 32 * *",
    "0 24 * * *", "0 0 * 13 *", "0 0 * * -1", "1/0 * * * *", "1-5/0 * * * *", "5-1/0 * * * *",
    "0 0 * * mon#", "0 0 * * #2", "0 0 1W * *", "0 0 LW * *", "0 0 * * 5#L", "x * * * *", "1.5 * * * *",
    "* * * * * * * *", "* * * *", "0 0 * * * 60", "0 0 * * * * 1969", "@", "0 0 * * * * 2027-2026",
    "99999999999999999999 * * * *", "*/99999999999999999999 * * * *", "5-1/99999999999999999999 * * * *",
    # Unicode spaces and digits (str.split(), `\d`, int())
    "0  0 * * *", "\t0 0 * * *\n", "0\x1c0 * * * *", "0 0 * * * *", "٥ * * * *", "١-٣ * * * *",
    "*/٥ * * * *", "² * * * *", "５ * * * *",
]


def exc_record(e):
    msg = str(e)
    if "Traceback" in msg:
        msg = msg.strip().splitlines()[-1]
    return {
        "exc": type(e).__name__,
        "mro": [c.__name__ for c in type(e).__mro__ if c.__module__.startswith("croniter")],
        "message": msg,
    }


def fmt(dt):
    return dt.strftime("%Y-%m-%d %H:%M:%S.%f")


def rand_field(r, idx):
    lo, hi = croniter.RANGES[idx]
    k = r.random()
    if k < 0.18:
        return "*"
    if k < 0.33:
        return str(r.randint(lo, hi))
    if k < 0.45:
        a, b = sorted(r.sample(range(lo, hi + 1), 2))
        return f"{a}-{b}"
    if k < 0.55:
        return f"*/{r.randint(1, max(2, (hi - lo) // 2))}"
    if k < 0.63:
        a, b = sorted(r.sample(range(lo, hi + 1), 2))
        return f"{a}-{b}/{r.randint(1, 7)}"
    if k < 0.70:
        return f"{r.randint(lo, hi)}/{r.randint(1, 9)}"
    if k < 0.78:
        return ",".join(str(r.randint(lo, hi)) for _ in range(r.randint(2, 4)))
    if k < 0.84:
        a, b = sorted(r.sample(range(lo, hi + 1), 2))
        return f"{b}-{a}"  # reversed range
    if k < 0.90 and idx == 3:
        names = list(croniter_pkg.croniter.ALPHACONV[3])
        return r.choice(names) if r.random() < 0.5 else f"{r.choice(names)}-{r.choice(names)}"
    if k < 0.90 and idx == 4:
        names = list(croniter_pkg.croniter.ALPHACONV[4])
        c = r.random()
        if c < 0.4:
            return r.choice(names).upper()
        if c < 0.7:
            return f"{r.randint(0, 7)}#{r.randint(1, 5)}"
        return f"L{r.randint(0, 6)}"
    if k < 0.90 and idx == 2:
        return r.choice(["L", "?", f"{r.randint(1, 28)}-L", "L,1"])
    if k < 0.95:
        return str(r.randint(hi + 1, hi + 5))  # out of range
    return r.choice(["W", "?", "5L", "1-", "-", "a"])


def random_exprs(r, n):
    out = []
    for _ in range(n):
        ncol = r.choices([5, 6, 7], weights=[80, 14, 6])[0]
        fields = [rand_field(r, i) for i in range(5)]
        if ncol >= 6:
            fields.append(rand_field(r, 5))
        if ncol == 7:
            y = r.random()
            fields.append(
                "*" if y < 0.3 else str(r.randint(2024, 2040)) if y < 0.7 else f"{r.randint(2024, 2030)}-{r.randint(2031, 2045)}"
            )
        out.append(" ".join(fields))
    return out


def random_starts(r, n):
    base = datetime.datetime(2000, 1, 1)
    return [
        base + datetime.timedelta(seconds=r.randint(0, 40 * 366 * 86400), microseconds=r.randint(0, 999999))
        for _ in range(n)
    ]


def case(expr, starts):
    rec = {"expr": expr}
    is_random = any(
        (m := hash_expression_re.match(tok)) is not None and m.group("hash_type") == "r" for tok in expr.lower().split()
    )
    try:
        c = croniter(expr, START_DEFAULT)
    except Exception as e:  # noqa: BLE001 (the exception class is corpus content)
        rec["valid"] = False
        rec["error"] = exc_record(e)
        return rec
    rec["valid"] = True
    if is_random:
        rec["random"] = True
        return rec
    nxt = []
    for s in starts:
        try:
            nxt.append({"start": fmt(s), "result": c.get_next(datetime.datetime, start_time=s).strftime("%Y-%m-%d %H:%M:%S")})
        except Exception as e:  # noqa: BLE001
            nxt.append({"start": fmt(s), "error": exc_record(e)})
    # chain: a result becomes the next start (the semantics of iterating get_next repeatedly)
    s = starts[0]
    for _ in range(4):
        try:
            res = c.get_next(datetime.datetime, start_time=s)
        except Exception as e:  # noqa: BLE001
            nxt.append({"start": fmt(s), "error": exc_record(e)})
            break
        nxt.append({"start": fmt(s), "result": res.strftime("%Y-%m-%d %H:%M:%S")})
        s = res
    rec["next"] = nxt
    return rec


def main():
    r = random.Random(SEED)
    exprs = list(dict.fromkeys(FIXED + random_exprs(r, 240)))
    cases = []
    for e in exprs:
        starts = STARTS if e in FIXED else [START_DEFAULT, *random_starts(r, 3)]
        cases.append(case(e, starts))
    out = {
        "generator": "oracle/scripts/gen_croniter_golden.py",
        "croniter": croniter_pkg.__version__ if hasattr(croniter_pkg, "__version__") else "6.0.0",
        "python": sys.version.split()[0],
        "seed": SEED,
        "cases": cases,
    }
    json.dump(out, sys.stdout, ensure_ascii=True, indent=1, sort_keys=False)
    sys.stdout.write("\n")


main()
