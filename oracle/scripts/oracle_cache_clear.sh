#!/usr/bin/env bash
# Pembersih cache worker oracle G4-B (K-M5-74; review G4 G4E-3): `frappe.cache_manager.clear_global_cache()` di
# container backend oracle, lalu jeda terukur dan pemeriksaan pelanggan pubsub setiap worker gunicorn
# (oracle/scripts/oracle_cache_clear.py, dijalankan di dalam container dengan python bench). Tanpa tulisan DB.
#
#   oracle/scripts/oracle_cache_clear.sh [--target live|oe] [--delay DTK] [--check-only]
#
#   live (bawaan)  oracle hidup (compose karat-oracle, layanan backend). HANYA di dalam jendela oracle
#                  (KARAT_ORACLE_WINDOW = token jendela aktif, scripts/harness.sh require_oracle_window); di luar
#                  jendela ditolak status 2 "TIDAK-DIJALANKAN" tanpa menyentuh oracle.
#   oe             OE tahap SANDBOX_STAGE (scripts/oracle-sandbox.sh exec).
#   --delay        jeda sesudah siaran sebelum pemeriksaan ulang (bawaan ORACLE_CACHE_CLEAR_DELAY atau 3 dtk).
#   --check-only   hanya pemeriksaan pelanggan, tanpa siaran.
#
# Dipanggil scripts/difftest.sh sebelum self-check (oracle) dan sebelum oracle vs Karat bila oracle hidup dan jendela
# dipegang (DIFFTEST_ORACLE_CACHE_CLEAR=0 mematikannya, dicatat di log). Status: 0 lulus, 1 gagal, 2 salah pakai atau di
# luar jendela.
set -euo pipefail
cd "$(dirname "$0")/../.."
target=live
delay="${ORACLE_CACHE_CLEAR_DELAY:-3}"
extra=()
while [ $# -gt 0 ]; do
  case "$1" in
    --target) target="${2:-}"; shift 2 ;;
    --delay) delay="${2:-}"; shift 2 ;;
    --check-only) extra+=(--check-only); shift ;;
    *) sed -n '6,13p' "$0" >&2; exit 2 ;;
  esac
done
[[ "$delay" =~ ^[0-9]+([.][0-9]+)?$ ]] || { echo "oracle-cache: --delay bukan angka: '$delay'" >&2; exit 2; }
py=oracle/scripts/oracle_cache_clear.py
case "$target" in
  live)
    # shellcheck source=scripts/harness.sh
    source scripts/harness.sh
    require_oracle_window "pembersih cache oracle (clear_global_cache, K-M5-74)" || exit 2
    oracle_running || { echo "oracle-cache: oracle belum jalan" >&2; exit 2; }
    "${compose[@]}" exec -T -w /home/frappe/frappe-bench backend env/bin/python - \
      --site oracle.localhost --delay "$delay" "${extra[@]}" <"$py"
    ;;
  oe)
    [ -n "${SANDBOX_STAGE:-}" ] || { echo "oracle-cache: --target oe butuh SANDBOX_STAGE" >&2; exit 2; }
    scripts/oracle-sandbox.sh exec env/bin/python - --site oracle.localhost --delay "$delay" "${extra[@]}" <"$py"
    ;;
  *) echo "oracle-cache: --target '$target' tidak dikenal (live, oe)" >&2; exit 2 ;;
esac
