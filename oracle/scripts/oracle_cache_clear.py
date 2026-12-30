"""Oracle worker cache cleaner G4-B (K-M5-74; review G4 G4E-3, verifier E OE v95).

Run INSIDE the oracle backend container (live or OE) with the bench python, through
`oracle/scripts/oracle_cache_clear.sh` (not directly): stdin = this file, cwd = frappe-bench.

Steps:
1. Gunicorn worker = a process with cmdline `gunicorn` whose parent is gunicorn too (`/proc`).
2. Every worker that has opened a connection to the Redis cache (has served a request, so `_SITE_CACHE` may hold data)
   must have a pubsub subscriber connection for `clear_persistent_cache` (`frappe/utils/redis_wrapper.py:ClientCache.
   run_invalidator_thread`): the Redis connections of `CLIENT LIST TYPE pubsub` are matched with the worker sockets
   through `/proc/<pid>/fd` and `/proc/net/tcp`. A connected worker without a subscriber = failure (status 1): the
   broadcast below does not reach its `_SITE_CACHE`. A worker without a Redis cache connection only counts as fresh if
   it has never served a request, that is, it has just one thread: the gthread `ThreadPoolExecutor` creates threads at
   the first request. A Redis cache that restarts breaks the worker sockets, and after 10 attempts the invalidation
   thread dies without clearing `_SITE_CACHE` (`redis_wrapper.py: ClientCache._exception_handler`), so a warm worker
   without a socket fails too (C-M5-2 #16).
3. `frappe.cache_manager.clear_global_cache()` (`cache_manager.py:114`): `clear_doctype_cache()` without a doctype
   publishes `erase_persistent_caches(doctype=None)`, which in every subscribed worker runs
   `_handle_persistent_cache_invalidation` -> `frappe.utils.caching._SITE_CACHE.clear()` (`redis_wrapper.py:696-707`;
   including `@site_cache(ttl=12 hours)` `frappe/utils/telemetry/__init__.py:site_age`, `boot.telemetry_site_age`).
   A full `frappe.clear_cache()` and `bench clear-cache` do NOT broadcast (`cache_manager.py:297`, verifier E).
   No DB writes: the transaction is rolled back before `frappe.destroy()` (there is no commit as in `bench execute`).
4. A measured pause (`--delay`, default 3 s; OE G4-fix-h: all workers process the broadcast in < 1 s, see
   docs/m5/handoff-g4fixh.md) so that the pubsub thread of every worker has time to clear its cache before the next run,
   then step 2 is repeated (the subscribers are still alive).

Output: one `oracle-cache: ...` line per step; status 0 passed, 1 failed, 2 wrong usage.
"""

import argparse
import json
import os
import socket
import sys
import time


def read_procs():
    procs = {}
    for d in os.listdir("/proc"):
        if not d.isdigit():
            continue
        try:
            with open(f"/proc/{d}/cmdline", "rb") as f:
                cmd = f.read().split(b"\0")
            with open(f"/proc/{d}/stat") as f:
                stat = f.read()
        except OSError:
            continue
        ppid = int(stat.rsplit(")", 1)[1].split()[1])
        procs[int(d)] = (ppid, cmd)
    return procs


def gunicorn_workers(procs):
    """Gunicorn process = argv[0] or argv[1] with the base name `gunicorn` (not `bash -c '... gunicorn ...'`); worker =
    a gunicorn process whose parent is the gunicorn master."""
    guni = {p for p, (_pp, argv) in procs.items() if any(os.path.basename(x) == b"gunicorn" for x in argv[:2])}
    return sorted(p for p in guni if procs[p][0] in guni)


def _hex_addr(h):
    ip, port = h.split(":")
    if len(ip) == 8:
        addr = socket.inet_ntop(socket.AF_INET, bytes.fromhex(ip)[::-1])
    else:
        raw = bytes.fromhex(ip)
        raw = b"".join(raw[i : i + 4][::-1] for i in range(0, 16, 4))
        addr = socket.inet_ntop(socket.AF_INET6, raw)
        if addr.startswith("::ffff:"):
            addr = addr[7:]
    return addr, int(port, 16)


def tcp_table():
    """socket inode -> ((local ip, port), (remote ip, port)) for the open TCP connections in this netns."""
    out = {}
    for path in ("/proc/net/tcp", "/proc/net/tcp6"):
        try:
            with open(path) as f:
                rows = f.read().splitlines()[1:]
        except OSError:
            continue
        for row in rows:
            cols = row.split()
            if len(cols) < 10 or cols[3] != "01":  # 01 = ESTABLISHED
                continue
            out[cols[9]] = (_hex_addr(cols[1]), _hex_addr(cols[2]))
    return out


def socket_inodes(pid):
    inodes = set()
    try:
        fds = os.listdir(f"/proc/{pid}/fd")
    except OSError:
        return inodes
    for fd in fds:
        try:
            link = os.readlink(f"/proc/{pid}/fd/{fd}")
        except OSError:
            continue
        if link.startswith("socket:["):
            inodes.add(link[8:-1])
    return inodes


def redis_target(url):
    rest = url.split("://", 1)[1].split("/", 1)[0]
    host, _, port = rest.rpartition(":")
    host = host.split("@")[-1]
    infos = socket.getaddrinfo(host, int(port or 6379), proto=socket.IPPROTO_TCP)
    return {(i[4][0], int(port or 6379)) for i in infos}


def subscriber_addrs(r):
    addrs = set()
    for c in r.client_list(_type="pubsub"):
        if int(c.get("sub", 0) or 0) < 1:
            continue
        host, _, port = str(c["addr"]).rpartition(":")
        addrs.add((host.strip("[]"), int(port)))
    return addrs


def thread_count(pid):
    try:
        return len(os.listdir(f"/proc/{pid}/task"))
    except OSError:
        return 0


def worker_states(r, redis_addrs):
    """[(pid, state)] with state `subscriber`, `no-cache`, or `NO-SUBSCRIBER`."""
    procs = read_procs()
    table = tcp_table()
    subs = subscriber_addrs(r)
    states = []
    for pid in gunicorn_workers(procs):
        conns = [table[i] for i in socket_inodes(pid) if i in table]
        to_redis = [local for local, remote in conns if remote in redis_addrs]
        if not to_redis:
            states.append((pid, "no-cache" if thread_count(pid) == 1 else "NO-SUBSCRIBER"))
        elif any(local in subs for local in to_redis):
            states.append((pid, "subscriber"))
        else:
            states.append((pid, "NO-SUBSCRIBER"))
    return states


def describe(states):
    return ", ".join(f"pid {p} {s}" for p, s in states) or "none"


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--site", default="oracle.localhost")
    ap.add_argument("--delay", type=float, default=3.0)
    ap.add_argument("--check-only", action="store_true", help="only step 2, without the broadcast")
    a = ap.parse_args()
    os.chdir("sites")
    with open("common_site_config.json") as f:
        common = json.load(f)
    url = common.get("redis_cache") or ""
    if not url:
        print("oracle-cache: FAILED redis_cache is missing in common_site_config.json", file=sys.stderr)
        return 1
    import redis

    r = redis.Redis.from_url(url)
    redis_addrs = redis_target(url)
    before = worker_states(r, redis_addrs)
    print(f"oracle-cache: gunicorn workers before the broadcast: {describe(before)}")
    if not before:
        print("oracle-cache: FAILED no gunicorn worker in this container", file=sys.stderr)
        return 1
    if any(s == "NO-SUBSCRIBER" for _p, s in before):
        print(
            "oracle-cache: FAILED workers that have served requests have no clear_persistent_cache subscriber "
            "(the ClientCache invalidation thread is dead, e.g. after a Redis cache restart); the broadcast does not "
            "clear their _SITE_CACHE; the gunicorn workers must be restarted",
            file=sys.stderr,
        )
        return 1
    if a.check_only:
        return 0
    import frappe
    from frappe.cache_manager import clear_global_cache

    t0 = time.monotonic()
    frappe.init(site=a.site, sites_path=".")
    try:
        frappe.connect()
        clear_global_cache()
        frappe.db.rollback()
    finally:
        frappe.destroy()
    print(f"oracle-cache: clear_global_cache done ({time.monotonic() - t0:.2f} s, no commit)")
    time.sleep(max(a.delay, 0.0))
    after = worker_states(r, redis_addrs)
    print(f"oracle-cache: gunicorn workers after a pause of {a.delay:g} s: {describe(after)}")
    if any(s == "NO-SUBSCRIBER" for _p, s in after):
        print("oracle-cache: FAILED workers without a subscriber after the broadcast", file=sys.stderr)
        return 1
    print("oracle-cache: PASSED every gunicorn worker has a subscriber or no cache; broadcast and pause done")
    return 0


if __name__ == "__main__":
    sys.exit(main())
