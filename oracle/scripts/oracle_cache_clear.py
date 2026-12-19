"""Pembersih cache worker oracle G4-B (K-M5-74; review G4 G4E-3, verifikator E OE v95).

Dijalankan DI DALAM container backend oracle (hidup atau OE) dengan python bench, lewat
`oracle/scripts/oracle_cache_clear.sh` (jangan langsung): stdin = berkas ini, cwd = frappe-bench.

Langkah:
1. Worker gunicorn = proses ber-cmdline `gunicorn` yang induknya juga gunicorn (`/proc`).
2. Setiap worker yang sudah membuka koneksi ke Redis cache (pernah melayani request, jadi `_SITE_CACHE` bisa terisi)
   wajib punya koneksi pelanggan pubsub `clear_persistent_cache` (`frappe/utils/redis_wrapper.py:ClientCache.
   run_invalidator_thread`): koneksi Redis `CLIENT LIST TYPE pubsub` dicocokkan dengan soket worker lewat
   `/proc/<pid>/fd` dan `/proc/net/tcp`. Worker tanpa koneksi Redis cache belum memuat cache apa pun (segar).
   Worker berkoneksi tanpa pelanggan = gagal (status 1): siaran di bawah tidak sampai ke `_SITE_CACHE`-nya.
3. `frappe.cache_manager.clear_global_cache()` (`cache_manager.py:114`): `clear_doctype_cache()` tanpa doctype
   menerbitkan `erase_persistent_caches(doctype=None)`, yang di setiap worker pelanggan menjalankan
   `_handle_persistent_cache_invalidation` -> `frappe.utils.caching._SITE_CACHE.clear()` (`redis_wrapper.py:696-707`;
   termasuk `@site_cache(ttl=12 jam)` `frappe/utils/telemetry/__init__.py:site_age`, `boot.telemetry_site_age`).
   `frappe.clear_cache()` penuh dan `bench clear-cache` TIDAK menyiarkan (`cache_manager.py:297`, verifikator E).
   Tanpa tulisan DB: transaksi di-rollback sebelum `frappe.destroy()` (tidak ada commit seperti `bench execute`).
4. Jeda terukur (`--delay`, bawaan 3 dtk; OE G4-fix-h: siaran diproses semua worker < 1 dtk, lihat
   docs/m5/handoff-g4fixh.md) supaya thread pubsub setiap worker sempat mengosongkan cache sebelum run berikutnya,
   lalu langkah 2 diulang (pelanggan masih hidup).

Keluaran: satu baris `oracle-cache: ...` per langkah; status 0 lulus, 1 gagal, 2 salah pakai.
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
    """Proses gunicorn = argv[0] atau argv[1] berbasis nama `gunicorn` (bukan `bash -c '... gunicorn ...'`); worker =
    proses gunicorn yang induknya master gunicorn."""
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
    """inode soket -> ((ip lokal, port), (ip remote, port)) untuk koneksi TCP terbuka di netns ini."""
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


def worker_states(r, redis_addrs):
    """[(pid, keadaan)] dengan keadaan `pelanggan`, `tanpa-cache`, atau `TANPA-PELANGGAN`."""
    procs = read_procs()
    table = tcp_table()
    subs = subscriber_addrs(r)
    states = []
    for pid in gunicorn_workers(procs):
        conns = [table[i] for i in socket_inodes(pid) if i in table]
        to_redis = [local for local, remote in conns if remote in redis_addrs]
        if not to_redis:
            states.append((pid, "tanpa-cache"))
        elif any(local in subs for local in to_redis):
            states.append((pid, "pelanggan"))
        else:
            states.append((pid, "TANPA-PELANGGAN"))
    return states


def describe(states):
    return ", ".join(f"pid {p} {s}" for p, s in states) or "tidak ada"


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--site", default="oracle.localhost")
    ap.add_argument("--delay", type=float, default=3.0)
    ap.add_argument("--check-only", action="store_true", help="langkah 2 saja, tanpa siaran")
    a = ap.parse_args()
    os.chdir("sites")
    with open("common_site_config.json") as f:
        common = json.load(f)
    url = common.get("redis_cache") or ""
    if not url:
        print("oracle-cache: GAGAL redis_cache tidak ada di common_site_config.json", file=sys.stderr)
        return 1
    import redis

    r = redis.Redis.from_url(url)
    redis_addrs = redis_target(url)
    before = worker_states(r, redis_addrs)
    print(f"oracle-cache: worker gunicorn sebelum siaran: {describe(before)}")
    if not before:
        print("oracle-cache: GAGAL tidak ada worker gunicorn di container ini", file=sys.stderr)
        return 1
    if any(s == "TANPA-PELANGGAN" for _p, s in before):
        print(
            "oracle-cache: GAGAL worker berkoneksi Redis cache tanpa pelanggan clear_persistent_cache "
            "(thread invalidasi ClientCache mati); siaran tidak mengosongkan _SITE_CACHE-nya",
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
    print(f"oracle-cache: clear_global_cache selesai ({time.monotonic() - t0:.2f} dtk, tanpa commit)")
    time.sleep(max(a.delay, 0.0))
    after = worker_states(r, redis_addrs)
    print(f"oracle-cache: worker gunicorn sesudah jeda {a.delay:g} dtk: {describe(after)}")
    if any(s == "TANPA-PELANGGAN" for _p, s in after):
        print("oracle-cache: GAGAL worker berkoneksi Redis cache tanpa pelanggan sesudah siaran", file=sys.stderr)
        return 1
    print("oracle-cache: LULUS semua worker gunicorn berpelanggan atau tanpa cache; siaran dan jeda selesai")
    return 0


if __name__ == "__main__":
    sys.exit(main())
