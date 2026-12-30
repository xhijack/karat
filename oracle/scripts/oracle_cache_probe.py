"""Probe of `boot.telemetry_site_age` per gunicorn worker, ONLY for an OE (proof for K-M5-74, method of verifier E OE
v95).

Run in the OE backend container: `SANDBOX_STAGE=<stage> scripts/oracle-sandbox.sh exec env/bin/python - [options] <
oracle/scripts/oracle_cache_probe.py`. Refused (status 2) if `/oe-ctl/alive` does not exist (not an OE): this probe
logs in as Administrator (writes a session, Activity Log, `tabUser.last_*`) and deletes the Redis hash `bootinfo`, so
it must not touch the live oracle.

Every request in order: delete `bootinfo` of Administrator in the Redis cache (the boot is computed again,
`frappe/sessions.py:get`), record the CPU ticks (`/proc/<pid>/stat` utime+stime) of all workers, `GET /desk`, take
`telemetry_site_age` from `frappe.boot`; the worker is then the one whose ticks grew most. Output: `probe: pid <p>
site_age {<value>: <n>}` per worker and the line `probe: summary ...`; status 0 if every worker was seen at least once.
"""

import argparse
import http.cookiejar
import json
import os
import re
import sys
import urllib.parse
import urllib.request

AGE_RE = re.compile(r'"telemetry_site_age":\s*(-?\d+|null)')


def workers():
    procs = {}
    for d in os.listdir("/proc"):
        if not d.isdigit():
            continue
        try:
            with open(f"/proc/{d}/cmdline", "rb") as f:
                argv = f.read().split(b"\0")
            with open(f"/proc/{d}/stat") as f:
                stat = f.read()
        except OSError:
            continue
        procs[int(d)] = (int(stat.rsplit(")", 1)[1].split()[1]), argv)
    guni = {p for p, (_pp, argv) in procs.items() if any(os.path.basename(x) == b"gunicorn" for x in argv[:2])}
    return sorted(p for p in guni if procs[p][0] in guni)


def ticks(pid):
    with open(f"/proc/{pid}/stat") as f:
        cols = f.read().rsplit(")", 1)[1].split()
    return int(cols[11]) + int(cols[12])


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--url", required=True, help="e.g. http://127.0.0.1:197NN")
    ap.add_argument("--host", default="oracle.localhost")
    ap.add_argument("--n", type=int, default=20)
    ap.add_argument("--password", default="admin")
    a = ap.parse_args()
    if not os.path.exists("/oe-ctl/alive"):
        print("probe: REFUSED not an OE container (/oe-ctl/alive does not exist)", file=sys.stderr)
        return 2
    with open("sites/common_site_config.json") as f:
        common = json.load(f)
    with open("sites/oracle.localhost/site_config.json") as f:
        db_name = json.load(f)["db_name"]
    import redis

    r = redis.Redis.from_url(common["redis_cache"])
    jar = http.cookiejar.CookieJar()
    op = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(jar))

    def req(path, data=None):
        rq = urllib.request.Request(a.url + path, data=data, headers={"Host": a.host})
        with op.open(rq, timeout=60) as resp:
            return resp.read().decode("utf-8", "replace")

    req("/api/method/login", urllib.parse.urlencode({"usr": "Administrator", "pwd": a.password}).encode())
    ws = workers()
    seen = {p: {} for p in ws}
    for _ in range(a.n):
        r.hdel(f"{db_name}|bootinfo", "Administrator")
        before = {p: ticks(p) for p in ws}
        body = req("/desk")
        after = {p: ticks(p) for p in ws}
        pid = max(ws, key=lambda p: after[p] - before[p])
        m = AGE_RE.search(body)
        age = m.group(1) if m else "?"
        seen[pid][age] = seen[pid].get(age, 0) + 1
    csrf = re.search(r'csrf_token\s*=\s*"([0-9a-f]+)"', body)
    try:
        rq = urllib.request.Request(
            a.url + "/api/method/logout",
            data=b"",
            headers={"Host": a.host, "X-Frappe-CSRF-Token": csrf.group(1) if csrf else ""},
        )
        op.open(rq, timeout=60).close()
    except OSError as e:  # an OE session left behind does not change the probe result
        print(f"probe: logout failed ({e})", file=sys.stderr)
    for p in ws:
        print(f"probe: pid {p} site_age {json.dumps(seen[p], sort_keys=True)}")
    ages = sorted({age for d in seen.values() for age in d})
    print(f"probe: summary {len(ws)} workers, values {ages}, workers seen {sum(1 for d in seen.values() if d)}")
    return 0 if all(seen.values()) else 1


if __name__ == "__main__":
    sys.exit(main())
