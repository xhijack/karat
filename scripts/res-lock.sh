#!/usr/bin/env bash
# Semafor sumber daya host untuk kerja paralel M5 (docs/m5/plan.md bagian 9 "Sumber daya host", M5-D24). Ditulis
# Bootstrap ORCH M5 bagian B, kriteria memori diganti ORCH pasca-gelombang 1 (K-M5-4, 14 Des 2026); penulisnya hanya
# ORCH (plan bagian 9 "Satu penulis per file bersama").
#
# Kelas dan kapasitas (flock per slot di target/locks/res-<kelas>-<n>.lock):
#   oe          salinan oracle sekali pakai (scripts/oracle-sandbox.sh)      2 slot
#   playwright  satu run Playwright (TARGET=oracle atau TARGET=karat)        2 slot
#   release     build release di /mnt (cargo build --release, bench)         1 slot (eksklusif)
# Sebelum memberi slot (semua kelas) skrip memeriksa dua hal (kriteria K-M5-4, docs/m5/decisions.md "Keputusan ORCH
# sesudah gelombang 1"):
#   - MemAvailable /proc/meminfo >= 3 GiB (satuan sama dengan `free -m`);
#   - laju swap-in <= 512 halaman/detik: selisih `pswpin` /proc/vmstat antara dua sampel berjarak 2 detik, dibagi 2.
# Swap terpakai (SwapTotal - SwapFree) hanya dicetak di pesan dan tidak menahan slot: swap host bisa penuh oleh halaman
# dingin layanan lain tanpa thrash (14 Des 2026: 7,5 dari 8 GiB terpakai, swap-in ±4 halaman/detik, MemAvailable
# ±7,8 GiB), sedangkan thrash terlihat dari laju swap-in. Satu pemeriksaan memakan ±2 detik karena sampel vmstat.
# Bila slot penuh atau ambang memori tidak terpenuhi, skrip menunggu dan memeriksa ulang setiap RES_LOCK_POLL detik,
# paling lama RES_LOCK_WAIT detik (bawaan 900 = 15 menit). Sesudah itu skrip gagal dengan kode 3 dan pesan yang
# menyebut penyebab terakhir: siapa pemegang slot, atau angka memori. Agen yang gagal melapor ke ORCH, tanpa
# melonggarkan ambang (plan bagian 9). Meminfo tanpa MemAvailable atau vmstat tanpa `pswpin` = galat kode 1, bukan
# lulus diam-diam.
#
# Pemakaian:
#   scripts/res-lock.sh run <kelas> [--label L] -- <perintah> [argumen...]
#       Ambil satu slot, jalankan perintah selagi slot dipegang, lalu lepas saat perintah selesai. Kode keluar = kode
#       perintah, atau 3 bila slot tidak didapat. Fd kunci tidak diwariskan ke perintah: proses latar yang tertinggal
#       tidak menahan slot.
#   scripts/res-lock.sh hold <kelas> [--label L] [--max-seconds N]
#       Untuk slot yang melewati beberapa panggilan shell (mis. OE dari `oracle-sandbox.sh serve` sampai `down`, karena
#       shell agen tidak bertahan antar-panggilan). Proses penahan di latar (setsid) memegang slot, dan token dicetak
#       ke stdout. Slot lepas saat `release <token>`, saat umur penahan melewati --max-seconds (bawaan 14400 = 4 jam),
#       atau saat penahan mati.
#   scripts/res-lock.sh release <token>
#       Lepas slot `hold`. Idempoten: token yang sudah lepas (release, umur habis) dilaporkan dengan kode 0.
#   scripts/res-lock.sh status
#       Direktori kunci, keadaan memori, dan setiap slot (bebas, atau dipegang: pid, mode, label, sejak, token).
#   scripts/res-lock.sh mem
#       Cek ambang memori sekali (kode 0 memenuhi, 3 tidak, 1 meminfo/vmstat tak terbaca); angka dicetak ke stderr.
#   scripts/res-lock.sh --self-test
#       Uji kecil di direktori sementara dengan meminfo dan vmstat palsu (tidak menyentuh target/locks).
#   source scripts/res-lock.sh; res_lock_acquire <kelas> [label]; ...; res_lock_release [kelas]
#       Di dalam satu skrip bash: slot dipegang fd shell itu sampai res_lock_release atau shell keluar. Satu slot per
#       kelas per shell. Fd ini diwarisi proses anak skrip; tutup untuk proses latar yang hidup lebih lama
#       (`perintah {_fd}>&-` dengan `_fd=${_RES_HELD_FD[<kelas>]}`), atau pakai `run`/`hold`.
#
# Contoh:
#   scripts/res-lock.sh run playwright --label S3 -- scripts/e2e-oracle-local.sh --grep @M5
#   tok="$(scripts/res-lock.sh hold oe --label S2)" && echo "$tok" >"$scratch/oe.token"
#   ...; scripts/res-lock.sh release "$(cat "$scratch/oe.token")"
#
# Env:
#   RES_LOCK_DIR      direktori kunci (bawaan <repo>/target/locks)
#   RES_LOCK_WAIT     detik tunggu paling lama (bawaan 900; 0 = gagal cepat sesudah satu percobaan)
#   RES_LOCK_POLL     detik antar-pemeriksaan (bawaan 10; pecahan boleh)
#   RES_LOCK_MEMINFO  berkas format /proc/meminfo (bawaan /proc/meminfo; untuk uji)
#   RES_LOCK_VMSTAT   berkas format /proc/vmstat untuk sampel pertama (bawaan /proc/vmstat; untuk uji)
#   RES_LOCK_VMSTAT2  berkas sampel kedua (untuk uji). Bila diisi, sampel kedua dibaca dari berkas ini tanpa tidur dan
#                     jarak sampel tetap dihitung 2 detik; bila kosong, skrip tidur 2 detik lalu membaca ulang
#                     RES_LOCK_VMSTAT.
# Ambang memori (3 GiB, 512 halaman/detik) dan jarak sampel (2 detik) sengaja tidak bisa diubah lewat env; env di atas
# hanya mengganti berkas sumber.
#
# Kode keluar: 0 berhasil, 2 pemakaian salah, 3 slot tidak didapat dalam RES_LOCK_WAIT, 1 galat lain.

_RES_SELF="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/$(basename "${BASH_SOURCE[0]}")"
_RES_REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
_RES_MIN_AVAIL_KB=$((3 * 1024 * 1024))
_RES_MAX_SWPIN_RATE=512 # halaman/detik
_RES_SWPIN_SAMPLE_S=2   # jarak dua sampel pswpin, detik
declare -gA _RES_HELD_FD=() _RES_HELD_SLOT=() _RES_HELD_TOKEN=()

_res_dir() { printf '%s\n' "${RES_LOCK_DIR:-$_RES_REPO/target/locks}"; }

# _res_cap KELAS: kapasitas kelas, kode 2 bila kelas tidak dikenal.
_res_cap() {
  case "$1" in
    oe | playwright) echo 2 ;;
    release) echo 1 ;;
    *)
      echo "res-lock: kelas tidak dikenal: '$1' (oe, playwright, release)" >&2
      return 2
      ;;
  esac
}

_res_check_num() { # NAMA NILAI: bilangan bulat atau pecahan non-negatif
  case "$2" in
    '' | *[!0-9.]* | *.*.* | .)
      echo "res-lock: $1 bukan angka: '$2'" >&2
      return 2
      ;;
  esac
}

_res_check_int() {
  case "$2" in
    '' | *[!0-9]*)
      echo "res-lock: $1 bukan bilangan bulat: '$2'" >&2
      return 2
      ;;
  esac
}

# _res_pswpin BERKAS: cetak nilai `pswpin` berkas format /proc/vmstat; kode 1 bila tidak terbaca atau bukan angka.
_res_pswpin() {
  awk '$1 == "pswpin" && $2 ~ /^[0-9]+$/ {v = $2; found = 1} END {if (!found) exit 1; print v}' "$1" 2>/dev/null
}

# _res_mem: isi _RES_MEM_MSG dan kembalikan 0 bila ambang memori terpenuhi (MemAvailable >= 3 GiB dan laju swap-in
# <= 512 halaman/detik, K-M5-4), 3 bila tidak, 1 bila meminfo atau vmstat tak terbaca. Swap terpakai hanya dicetak.
_res_mem() {
  local f="${RES_LOCK_MEMINFO:-/proc/meminfo}" vf="${RES_LOCK_VMSTAT:-/proc/vmstat}" vf2="${RES_LOCK_VMSTAT2:-}"
  local vals avail used p1 p2 delta rate
  if ! vals="$(awk '/^MemAvailable:/ {a = $2} /^SwapTotal:/ {t = $2} /^SwapFree:/ {f = $2}
      END {if (a == "") exit 1; printf "%d %d\n", a, t - f}' "$f" 2>/dev/null)"; then
    _RES_MEM_MSG="MemAvailable tidak terbaca dari $f"
    return 1
  fi
  read -r avail used <<<"$vals"
  if ! p1="$(_res_pswpin "$vf")"; then
    _RES_MEM_MSG="pswpin tidak terbaca dari $vf"
    return 1
  fi
  if [ -n "$vf2" ]; then
    p2="$(_res_pswpin "$vf2")" || { _RES_MEM_MSG="pswpin tidak terbaca dari $vf2"; return 1; }
  else
    sleep "$_RES_SWPIN_SAMPLE_S"
    p2="$(_res_pswpin "$vf")" || { _RES_MEM_MSG="pswpin tidak terbaca dari $vf (sampel kedua)"; return 1; }
  fi
  delta=$((p2 - p1))
  if [ "$delta" -lt 0 ]; then
    _RES_MEM_MSG="pswpin menurun antara dua sampel ($p1 lalu $p2)"
    return 1
  fi
  # Laju = delta / 2 detik; dibandingkan sebagai delta <= 512 * 2 supaya 512,5 ditolak.
  rate="$((delta / _RES_SWPIN_SAMPLE_S))"
  [ $((delta % _RES_SWPIN_SAMPLE_S)) -eq 0 ] || rate="$rate,5"
  _RES_MEM_MSG="MemAvailable $((avail / 1024)) MiB (ambang >= $((_RES_MIN_AVAIL_KB / 1024))), laju swap-in $rate \
halaman/detik (sampel $_RES_SWPIN_SAMPLE_S detik, ambang <= $_RES_MAX_SWPIN_RATE), swap terpakai $((used / 1024)) MiB \
(informasi, tidak menahan slot)"
  [ "$avail" -ge "$_RES_MIN_AVAIL_KB" ] && [ "$delta" -le $((_RES_MAX_SWPIN_RATE * _RES_SWPIN_SAMPLE_S)) ] && return 0
  return 3
}

_res_info_get() { # BERKAS KUNCI
  sed -n "s/^$2=//p" "$1" 2>/dev/null | head -n 1
}

# _res_slot_desc KELAS N: "bebas" atau uraian pemegang. Mencoba flock -n sesaat pada fd baru.
_res_slot_desc() {
  local lock info fd pid
  lock="$(_res_dir)/res-$1-$2.lock"
  info="$(_res_dir)/res-$1-$2.info"
  [ -e "$lock" ] || { echo bebas; return; }
  exec {fd}<"$lock" || { echo "tak terbaca"; return; }
  if flock -n "$fd"; then
    exec {fd}<&-
    echo bebas
    return
  fi
  exec {fd}<&-
  if [ -e "$info" ]; then
    pid="$(_res_info_get "$info" pid)"
    printf 'dipegang pid %s%s (%s, label "%s", sejak %s, token %s)\n' "$pid" \
      "$(kill -0 "$pid" 2>/dev/null || echo ' [pid tercatat sudah mati; fd diwarisi proses lain]')" \
      "$(_res_info_get "$info" mode)" "$(_res_info_get "$info" label)" "$(_res_info_get "$info" since)" \
      "$(_res_info_get "$info" token)"
  else
    echo "dipegang (tanpa berkas info)"
  fi
}

_res_holders() { # KELAS: ringkasan pemegang untuk pesan tunggu/gagal
  local cap i out=
  cap="$(_res_cap "$1")" || return 2
  for ((i = 1; i <= cap; i++)); do
    out+="${out:+; }slot $i $(_res_slot_desc "$1" "$i")"
  done
  printf '%s\n' "$out"
}

# _res_try KELAS: coba setiap slot sekali (flock -n). Berhasil: _RES_TRY_FD dan _RES_TRY_SLOT terisi.
_res_try() {
  local cap i fd lock
  cap="$(_res_cap "$1")" || return 2
  for ((i = 1; i <= cap; i++)); do
    lock="$(_res_dir)/res-$1-$i.lock"
    exec {fd}>>"$lock" || return 1
    if flock -n "$fd"; then
      _RES_TRY_FD=$fd
      _RES_TRY_SLOT=$i
      return 0
    fi
    exec {fd}>&-
  done
  return 4
}

# res_lock_acquire KELAS [LABEL] [MODE] [TOKEN]: ambil satu slot untuk shell ini (fd tetap terbuka). MODE bawaan
# `shell`; `run` dan `hold` dipakai skrip ini sendiri.
res_lock_acquire() {
  local cls="${1:-}" label="${2:-}" mode="${3:-shell}" token="${4:-}" cap wait poll start now reason rc dir
  cap="$(_res_cap "$cls")" || return 2
  if [ -n "${_RES_HELD_FD[$cls]:-}" ]; then
    echo "res-lock: shell ini sudah memegang slot $cls ${_RES_HELD_SLOT[$cls]}" >&2
    return 2
  fi
  wait="${RES_LOCK_WAIT:-900}"
  poll="${RES_LOCK_POLL:-10}"
  _res_check_int RES_LOCK_WAIT "$wait" || return 2
  _res_check_num RES_LOCK_POLL "$poll" || return 2
  dir="$(_res_dir)"
  mkdir -p "$dir" || return 1
  [ -n "$token" ] || token="$cls-$(date -u +%Y%m%dT%H%M%SZ)-$$-$RANDOM"
  start="$(date +%s)"
  local announced=0
  while :; do
    # `|| rc=$?`: aman di skrip pemanggil yang memakai `set -e` (kode bukan nol di sini bukan galat).
    rc=0
    _res_mem || rc=$?
    if [ "$rc" -eq 0 ]; then
      _res_try "$cls" || rc=$?
      if [ "$rc" -eq 0 ]; then
        _RES_HELD_FD[$cls]=$_RES_TRY_FD
        _RES_HELD_SLOT[$cls]=$_RES_TRY_SLOT
        _RES_HELD_TOKEN[$cls]=$token
        printf 'token=%s\npid=%s\nmode=%s\nlabel=%s\nsince=%s\n' "$token" "${_RES_PID:-$$}" "$mode" "$label" \
          "$(date -u +%Y-%m-%dT%H:%M:%SZ)" >"$dir/res-$cls-$_RES_TRY_SLOT.info.tmp" &&
          mv "$dir/res-$cls-$_RES_TRY_SLOT.info.tmp" "$dir/res-$cls-$_RES_TRY_SLOT.info"
        return 0
      fi
      [ "$rc" -eq 4 ] || return "$rc"
      reason="semua $cap slot $cls dipegang: $(_res_holders "$cls")"
    elif [ "$rc" -eq 3 ]; then
      reason="ambang memori tidak terpenuhi: $_RES_MEM_MSG"
    else
      echo "res-lock: $_RES_MEM_MSG" >&2
      return 1
    fi
    now="$(date +%s)"
    if [ $((now - start)) -ge "$wait" ]; then
      echo "res-lock: slot $cls tidak didapat dalam $wait detik; penyebab terakhir: $reason. Laporkan ke ORCH" \
        "(docs/m5/plan.md bagian 9 \"Sumber daya host\"), jangan melonggarkan ambang." >&2
      return 3
    fi
    if [ "$announced" -eq 0 ]; then
      echo "res-lock: menunggu slot $cls (paling lama $wait detik): $reason" >&2
      announced=1
    fi
    sleep "$poll"
  done
}

# res_lock_release [KELAS]: lepas slot KELAS (atau semua slot) yang dipegang shell ini.
res_lock_release() {
  local cls info fd classes=("$@")
  [ "${#classes[@]}" -gt 0 ] || classes=("${!_RES_HELD_FD[@]}")
  for cls in "${classes[@]}"; do
    fd="${_RES_HELD_FD[$cls]:-}"
    [ -n "$fd" ] || continue
    info="$(_res_dir)/res-$cls-${_RES_HELD_SLOT[$cls]}.info"
    [ "$(_res_info_get "$info" token)" = "${_RES_HELD_TOKEN[$cls]}" ] && rm -f "$info"
    flock -u "$fd" 2>/dev/null || true
    exec {fd}>&-
    unset "_RES_HELD_FD[$cls]" "_RES_HELD_SLOT[$cls]" "_RES_HELD_TOKEN[$cls]"
  done
  return 0
}

_res_usage() {
  sed -n '/^# Pemakaian:/,/^# Contoh:/p' "$_RES_SELF" | sed '$d' | sed 's/^# \{0,1\}//' >&2
  return 2
}

_res_check_token() {
  case "$1" in
    oe-* | playwright-* | release-*) ;;
    *) echo "res-lock: token tidak sah: '$1'" >&2; return 2 ;;
  esac
  case "$1" in
    *[!A-Za-z0-9-]*) echo "res-lock: token tidak sah: '$1'" >&2; return 2 ;;
  esac
}

_res_cmd_run() {
  local cls="" label="" rc fd
  cls="${1:-}"
  shift || true
  _res_cap "$cls" >/dev/null || return 2
  while [ $# -gt 0 ]; do
    case "$1" in
      --label) label="${2:-}"; shift 2 || return 2 ;;
      --) shift; break ;;
      *) echo "res-lock: argumen tidak dikenal untuk run: '$1' (perintah diletakkan sesudah --)" >&2; return 2 ;;
    esac
  done
  [ $# -gt 0 ] || { echo "res-lock: run butuh perintah sesudah --" >&2; return 2; }
  res_lock_acquire "$cls" "$label" run || return
  fd="${_RES_HELD_FD[$cls]}"
  "$@" {fd}>&-
  rc=$?
  res_lock_release "$cls"
  return "$rc"
}

_res_cmd_hold() {
  local cls="" label="" max=14400 dir token state pid deadline now rc slot hpid
  cls="${1:-}"
  shift || true
  _res_cap "$cls" >/dev/null || return 2
  while [ $# -gt 0 ]; do
    case "$1" in
      --label) label="${2:-}"; shift 2 || return 2 ;;
      --max-seconds) max="${2:-}"; shift 2 || return 2 ;;
      *) echo "res-lock: argumen tidak dikenal untuk hold: '$1'" >&2; return 2 ;;
    esac
  done
  _res_check_int --max-seconds "$max" || return 2
  _res_check_int RES_LOCK_WAIT "${RES_LOCK_WAIT:-900}" || return 2
  _res_check_num RES_LOCK_POLL "${RES_LOCK_POLL:-10}" || return 2
  dir="$(_res_dir)"
  mkdir -p "$dir" || return 1
  token="$cls-$(date -u +%Y%m%dT%H%M%SZ)-$$-$RANDOM"
  state="$dir/hold-$token"
  RES_LOCK_DIR="$dir" setsid -w bash "$_RES_SELF" __holder "$cls" "$token" "$label" "$max" </dev/null \
    >/dev/null 2>"$state.log" &
  pid=$!
  deadline=$(($(date +%s) + ${RES_LOCK_WAIT:-900} + 60))
  while :; do
    if [ -e "$state.ok" ]; then
      [ -s "$state.log" ] && cat "$state.log" >&2
      rm -f "$state.log"
      read -r slot hpid <"$state.ok"
      echo "res-lock: slot $cls $slot dipegang penahan pid $hpid; lepas dengan: $_RES_SELF release $token" >&2
      printf '%s\n' "$token"
      return 0
    fi
    if [ -e "$state.fail" ]; then
      cat "$state.log" >&2 2>/dev/null
      rc="$(cat "$state.fail")"
      rm -f "$state.fail" "$state.log"
      return "${rc:-3}"
    fi
    if ! kill -0 "$pid" 2>/dev/null && [ ! -e "$state.ok" ] && [ ! -e "$state.fail" ]; then
      cat "$state.log" >&2 2>/dev/null
      rm -f "$state.log"
      echo "res-lock: penahan pid $pid keluar tanpa hasil" >&2
      return 1
    fi
    now="$(date +%s)"
    if [ "$now" -gt "$deadline" ]; then
      kill "$pid" 2>/dev/null
      echo "res-lock: penahan pid $pid tidak memberi hasil sebelum batas waktu" >&2
      return 1
    fi
    sleep 0.1
  done
}

# Proses penahan `hold` (internal): ambil slot, tandai .ok, tunggu berkas .hold dihapus atau umur habis.
_res_holder() {
  local cls="$1" token="$2" label="$3" max="$4" state start now rc fd
  state="$(_res_dir)/hold-$token"
  _RES_PID=$$
  res_lock_acquire "$cls" "$label" hold "$token"
  rc=$?
  if [ "$rc" -ne 0 ]; then
    echo "$rc" >"$state.fail"
    return "$rc"
  fi
  : >"$state.hold"
  fd="${_RES_HELD_FD[$cls]}"
  echo "${_RES_HELD_SLOT[$cls]} $$" >"$state.ok.tmp" && mv "$state.ok.tmp" "$state.ok" {fd}>&-
  # Jam dari builtin printf dan `sleep` tanpa fd kunci: anak proses tidak memegang slot sesudah penahan mati.
  printf -v start '%(%s)T' -1
  printf -v now '%(%s)T' -1
  while [ -e "$state.hold" ] && [ $((now - start)) -lt "$max" ]; do
    sleep 0.2 {fd}>&-
    printf -v now '%(%s)T' -1
  done
  res_lock_release "$cls"
  rm -f "$state.hold" "$state.ok"
}

_res_cmd_release() {
  local token="${1:-}" state i slot hpid
  _res_check_token "$token" || return 2
  state="$(_res_dir)/hold-$token"
  if [ ! -e "$state.hold" ]; then
    echo "res-lock: token $token sudah lepas (release sebelumnya atau umur habis)" >&2
    return 0
  fi
  slot= hpid=
  [ -e "$state.ok" ] && read -r slot hpid <"$state.ok"
  rm -f "$state.hold"
  if [ -z "$hpid" ] || ! kill -0 "$hpid" 2>/dev/null; then
    # Penahan mati (mis. SIGKILL): kunci flock sudah lepas bersama prosesnya; bersihkan berkas keadaan.
    rm -f "$state.ok"
    echo "res-lock: penahan token $token sudah mati; slot sudah lepas" >&2
    return 0
  fi
  for ((i = 0; i < 100; i++)); do
    [ -e "$state.ok" ] || { echo "res-lock: slot $slot token $token dilepas" >&2; return 0; }
    sleep 0.1
  done
  echo "res-lock: penahan token $token belum keluar dalam 10 detik" >&2
  return 1
}

_res_cmd_status() {
  local cls cap i
  echo "direktori kunci: $(_res_dir)"
  if _res_mem; then echo "memori: $_RES_MEM_MSG: memenuhi"; else echo "memori: $_RES_MEM_MSG: TIDAK memenuhi"; fi
  for cls in oe playwright release; do
    cap="$(_res_cap "$cls")"
    for ((i = 1; i <= cap; i++)); do
      echo "$cls $i/$cap: $(_res_slot_desc "$cls" "$i")"
    done
  done
}

# ===== --self-test =====================================================================================
_res_self_test() {
  local tmp pass=0 fail=0 out out2 rc rc2 rc3 tok tok2 tok3 t0 t1 bgpid self="$_RES_SELF"
  tmp="$(mktemp -d "${TMPDIR:-/tmp}/res-lock-test.XXXXXX")" || return 1
  export RES_LOCK_DIR="$tmp/locks" RES_LOCK_MEMINFO="$tmp/meminfo" RES_LOCK_POLL=0.1 RES_LOCK_WAIT=0
  # Dua sampel vmstat palsu: sampel kedua dari RES_LOCK_VMSTAT2 tanpa tidur (jarak tetap dihitung 2 detik).
  export RES_LOCK_VMSTAT="$tmp/vmstat1" RES_LOCK_VMSTAT2="$tmp/vmstat2"
  mem() { # AVAIL_MiB SWAPTOTAL_MiB SWAPFREE_MiB (kosong = baris swap tidak ada)
    {
      echo "MemTotal:       16326656 kB"
      echo "MemAvailable:   $(($1 * 1024)) kB"
      if [ -n "${2:-}" ]; then
        echo "SwapTotal:      $(($2 * 1024)) kB"
        echo "SwapFree:       $(($3 * 1024)) kB"
      fi
    } >"$RES_LOCK_MEMINFO.tmp" && mv "$RES_LOCK_MEMINFO.tmp" "$RES_LOCK_MEMINFO"
  }
  swpin() { # DELTA_PSWPIN_DALAM_2_DETIK: tulis dua sampel vmstat dengan selisih pswpin itu
    printf 'nr_free_pages 51234\npswpin %d\npswpout 9869806\n' 8025682 >"$RES_LOCK_VMSTAT.tmp" &&
      mv "$RES_LOCK_VMSTAT.tmp" "$RES_LOCK_VMSTAT"
    printf 'nr_free_pages 51234\npswpin %d\npswpout 9869806\n' $((8025682 + $1)) >"$RES_LOCK_VMSTAT2.tmp" &&
      mv "$RES_LOCK_VMSTAT2.tmp" "$RES_LOCK_VMSTAT2"
  }
  ok() {
    if [ "$1" -eq 0 ]; then
      pass=$((pass + 1))
      [ -z "${RES_LOCK_TEST_VERBOSE:-}" ] || echo "ok   - $2"
    else
      fail=$((fail + 1))
      echo "GAGAL - $2"
      [ -z "${3:-}" ] || printf '       %s\n' "$3"
    fi
  }
  free_slot() { # KELAS: 0 bila satu slot kelas itu bisa diambil segera
    RES_LOCK_WAIT=0 bash "$self" run "$1" -- true 2>/dev/null
  }
  mem 7987 8191 518
  swpin 8

  # 1-10. Ambang memori K-M5-4 (MiB seperti free -m; laju swap-in = selisih pswpin / 2 detik): batas tepat.
  out="$(bash "$self" mem 2>&1)"
  rc=$?
  [ "$rc" -eq 0 ] && [[ "$out" == *"laju swap-in 4 halaman/detik"* ]] && [[ "$out" == *"swap terpakai 7673 MiB"* ]]
  ok $? "memori host 14 Des (available 7987, swap terpakai 7673, swap-in 4/detik) memenuhi; swap dicetak" \
    "rc=$rc out=$out"
  mem 3072 8192 0
  swpin 1024
  out="$(bash "$self" mem 2>&1)"
  rc=$?
  [ "$rc" -eq 0 ] && [[ "$out" == *"laju swap-in 512 halaman/detik"* ]]
  ok $? "available tepat 3072 MiB dan laju tepat 512 halaman/detik memenuhi" "rc=$rc out=$out"
  mem 3071 8192 4096
  swpin 0
  out="$(bash "$self" mem 2>&1)"
  rc=$?
  [ "$rc" -eq 3 ] && [[ "$out" == *"MemAvailable 3071 MiB"* ]]
  ok $? "available 3071 MiB ditolak (kode 3, angka disebut)" "rc=$rc out=$out"
  mem 8000 8192 4096
  swpin 1026
  out="$(bash "$self" mem 2>&1)"
  rc=$?
  [ "$rc" -eq 3 ] && [[ "$out" == *"laju swap-in 513 halaman/detik"* ]]
  ok $? "laju swap-in 513 halaman/detik ditolak (kode 3, angka disebut)" "rc=$rc out=$out"
  swpin 1025
  out="$(bash "$self" mem 2>&1)"
  rc=$?
  [ "$rc" -eq 3 ] && [[ "$out" == *"laju swap-in 512,5 halaman/detik"* ]]
  ok $? "laju swap-in 512,5 halaman/detik ditolak (tanpa pembulatan ke bawah)" "rc=$rc out=$out"
  mem 8000 8192 0
  swpin 0
  out="$(bash "$self" mem 2>&1)"
  rc=$?
  [ "$rc" -eq 0 ] && [[ "$out" == *"swap terpakai 8192 MiB (informasi"* ]]
  ok $? "swap penuh (8192 dari 8192 MiB) dengan laju 0 memenuhi" "rc=$rc out=$out"
  mem 4000
  bash "$self" mem >/dev/null 2>&1
  ok $? "meminfo tanpa baris swap: swap terpakai 0, memenuhi"
  echo "MemTotal: 1 kB" >"$RES_LOCK_MEMINFO"
  bash "$self" mem >/dev/null 2>&1
  [ $? -eq 1 ]
  ok $? "meminfo tanpa MemAvailable: galat (kode 1), bukan lulus diam-diam"
  mem 7987 8191 518
  out="$(RES_LOCK_VMSTAT="$tmp/tidak-ada" bash "$self" mem 2>&1)"
  rc=$?
  out2="$(RES_LOCK_WAIT=1 RES_LOCK_VMSTAT="$tmp/tidak-ada" bash "$self" run oe -- true 2>&1)"
  rc2=$?
  printf 'nr_free_pages 1\npswpout 2\n' >"$tmp/vmstat-tanpa-pswpin"
  RES_LOCK_VMSTAT2="$tmp/vmstat-tanpa-pswpin" bash "$self" mem >/dev/null 2>&1
  rc3=$?
  [ "$rc" -eq 1 ] && [[ "$out" == *"pswpin tidak terbaca dari $tmp/tidak-ada"* ]] && [ "$rc2" -eq 1 ] && [ "$rc3" -eq 1 ]
  ok $? "vmstat tidak terbaca atau tanpa pswpin: galat (kode 1) untuk mem dan run, bukan lulus atau menunggu" \
    "rc=$rc out=$out rc2=$rc2 out2=$out2 rc3=$rc3"
  swpin 8
  printf 'pswpin 100\n' >"$tmp/vmstat-turun"
  RES_LOCK_VMSTAT2="$tmp/vmstat-turun" bash "$self" mem >/dev/null 2>&1
  [ $? -eq 1 ]
  ok $? "pswpin menurun antara dua sampel: galat (kode 1)"
  out="$(RES_LOCK_VMSTAT2='' bash -c 'source "$1"; RES_LOCK_VMSTAT="$2"; t0=$SECONDS; _res_mem; rc=$?
    echo "rc=$rc dt=$((SECONDS - t0)) $_RES_MEM_MSG"' _ "$self" "$tmp/vmstat1" 2>&1)"
  [[ "$out" == "rc=0 dt="[23]" "*"laju swap-in 0 halaman/detik (sampel 2 detik"* ]]
  ok $? "tanpa RES_LOCK_VMSTAT2: tidur 2 detik lalu membaca ulang berkas yang sama (laju 0)" "$out"
  # Ambang tidak bisa diubah lewat env: variabel internal dari lingkungan diabaikan.
  swpin 2000
  out="$(_RES_MAX_SWPIN_RATE=99999 _RES_SWPIN_SAMPLE_S=60 _RES_MIN_AVAIL_KB=1 bash "$self" mem 2>&1)"
  rc=$?
  [ "$rc" -eq 3 ] && [[ "$out" == *"laju swap-in 1000 halaman/detik (sampel 2 detik, ambang <= 512)"* ]]
  ok $? "ambang dan jarak sampel tidak bisa diubah lewat env" "rc=$rc out=$out"
  swpin 8

  # 5-6. run: kode keluar diteruskan, slot lepas sesudahnya, perintah tidak mewarisi fd kunci.
  bash "$self" run release --label uji -- sh -c 'exit 7' 2>/dev/null
  rc=$?
  [ "$rc" -eq 7 ] && free_slot release
  ok $? "run meneruskan kode keluar perintah (7) dan melepas slot" "rc=$rc"
  bash "$self" run release -- bash -c 'sleep 3 </dev/null >/dev/null 2>&1 & echo $! >"$1"' _ "$tmp/bg.pid"
  free_slot release
  ok $? "proses latar tinggalan perintah run tidak menahan slot"
  kill "$(cat "$tmp/bg.pid")" 2>/dev/null

  # 7. Selama run berjalan: status menyebut pemegang, percobaan lain gagal cepat dengan kode 3 dan nama pemegang.
  bash "$self" run release --label "S99 uji" -- bash -c ': >"$1"; while [ ! -e "$2" ]; do sleep 0.05; done' _ \
    "$tmp/run.started" "$tmp/run.stop" 2>/dev/null &
  bgpid=$!
  for _ in $(seq 100); do [ -e "$tmp/run.started" ] && break; sleep 0.05; done
  out="$(RES_LOCK_WAIT=0 bash "$self" run release -- true 2>&1)"
  rc=$?
  [ "$rc" -eq 3 ] && [[ "$out" == *'label "S99 uji"'* ]] && [[ "$out" == *"Laporkan ke ORCH"* ]]
  ok $? "run kedua untuk release eksklusif gagal kode 3 dan menyebut pemegang" "rc=$rc out=$out"
  out="$(bash "$self" status 2>&1)"
  [[ "$out" == *"release 1/1: dipegang pid"*"(run, label \"S99 uji\""* ]] && [[ "$out" == *"oe 1/2: bebas"* ]]
  ok $? "status menampilkan slot release dipegang (mode run, label) dan slot oe bebas" "$out"
  : >"$tmp/run.stop"
  wait "$bgpid"
  free_slot release
  ok $? "slot release bebas lagi sesudah run selesai"

  # 8-10. hold: kapasitas oe 2, kelas terpisah, release, token idempoten.
  tok="$(bash "$self" hold oe --label A 2>/dev/null)"
  tok2="$(bash "$self" hold oe --label B 2>/dev/null)"
  [[ "$tok" == oe-* ]] && [[ "$tok2" == oe-* ]] && [ "$tok" != "$tok2" ]
  ok $? "dua hold oe mendapat token berbeda" "tok=$tok tok2=$tok2"
  out="$(RES_LOCK_WAIT=1 bash "$self" hold oe --label C 2>&1)"
  rc=$?
  [ "$rc" -eq 3 ] && [[ "$out" == *"semua 2 slot oe dipegang"* ]] && [[ "$out" == *'label "A"'* ]] &&
    [[ "$out" == *'label "B"'* ]]
  ok $? "hold oe ketiga gagal sesudah RES_LOCK_WAIT dengan daftar pemegang" "rc=$rc out=$out"
  free_slot playwright
  ok $? "slot playwright tidak terpengaruh oe penuh"
  bash "$self" release "$tok" 2>/dev/null
  rc=$?
  tok3="$(RES_LOCK_WAIT=0 bash "$self" hold oe --label C 2>/dev/null)"
  [ "$rc" -eq 0 ] && [[ "$tok3" == oe-* ]]
  ok $? "release membebaskan satu slot oe untuk hold berikutnya" "rc=$rc tok3=$tok3"
  out="$(bash "$self" release "$tok" 2>&1)"
  ok $? "release token yang sudah lepas idempoten (kode 0)" "$out"
  bash "$self" release "$tok2" 2>/dev/null && bash "$self" release "$tok3" 2>/dev/null
  free_slot oe
  ok $? "semua slot oe bebas sesudah release"

  # 11. Menunggu slot: hold release dipegang, run menunggu lalu dapat begitu slot dilepas.
  tok="$(bash "$self" hold release --label tahan 2>/dev/null)"
  t0="$(date +%s.%N)"
  RES_LOCK_WAIT=20 bash "$self" run release -- true 2>"$tmp/wait.err" &
  bgpid=$!
  sleep 1
  bash "$self" release "$tok" 2>/dev/null
  wait "$bgpid"
  rc=$?
  t1="$(date +%s.%N)"
  [ "$rc" -eq 0 ] && grep -q "menunggu slot release" "$tmp/wait.err" &&
    awk -v a="$t0" -v b="$t1" 'BEGIN {exit !(b - a >= 0.9 && b - a < 15)}'
  ok $? "run menunggu slot yang dipegang lalu berhasil sesudah release" "rc=$rc $(cat "$tmp/wait.err")"

  # 12-14. Memori: kurang -> perintah tidak dijalankan; pulih saat menunggu -> berhasil.
  mem 2048 8192 4096
  rm -f "$tmp/ran"
  out="$(RES_LOCK_WAIT=1 bash "$self" run oe -- touch "$tmp/ran" 2>&1)"
  rc=$?
  [ "$rc" -eq 3 ] && [ ! -e "$tmp/ran" ] && [[ "$out" == *"ambang memori tidak terpenuhi: MemAvailable 2048 MiB"* ]]
  ok $? "available kurang: slot oe tidak diberi, perintah tidak dijalankan, angka disebut" "rc=$rc out=$out"
  mem 8000 8192 1024
  swpin 4000
  out="$(RES_LOCK_WAIT=0 bash "$self" hold playwright 2>&1)"
  rc=$?
  [ "$rc" -eq 3 ] && [[ "$out" == *"laju swap-in 2000 halaman/detik"* ]]
  ok $? "swap thrash (laju 2000/detik): hold playwright ditolak dengan angka laju" "rc=$rc out=$out"
  mem 8000 8192 0
  swpin 8
  out="$(RES_LOCK_WAIT=0 bash "$self" hold playwright 2>/dev/null)"
  rc=$?
  [ "$rc" -eq 0 ] && [[ "$out" == playwright-* ]] && bash "$self" release "$out" 2>/dev/null
  ok $? "swap penuh tanpa thrash: hold playwright diberi" "rc=$rc out=$out"
  mem 2048 8192 4096
  RES_LOCK_WAIT=20 bash "$self" run oe -- touch "$tmp/ran" 2>/dev/null &
  bgpid=$!
  sleep 0.7
  mem 6000 8192 4096
  wait "$bgpid"
  rc=$?
  [ "$rc" -eq 0 ] && [ -e "$tmp/ran" ]
  ok $? "memori pulih selama menunggu: slot diberi dan perintah dijalankan" "rc=$rc"

  # 15-16. Penahan mati (SIGKILL) atau umur habis: slot lepas sendiri.
  tok="$(bash "$self" hold release --label mati 2>/dev/null)"
  pid="$(sed -n 's/^pid=//p' "$RES_LOCK_DIR/res-release-1.info")"
  kill -9 "$pid" 2>/dev/null
  for _ in $(seq 50); do kill -0 "$pid" 2>/dev/null || break; sleep 0.05; done
  [ -n "$pid" ] && free_slot release
  ok $? "penahan hold dibunuh SIGKILL: slot release bebas" "tok=$tok pid=$pid"
  out="$(bash "$self" release "$tok" 2>&1)"
  ok $? "release sesudah penahan mati tetap kode 0" "$out"
  tok="$(bash "$self" hold release --label umur --max-seconds 1 2>/dev/null)"
  free_slot release && fail_now=1 || fail_now=0
  sleep 2
  free_slot release
  rc=$?
  [[ "$tok" == release-* ]] && [ "$fail_now" -eq 0 ] && [ "$rc" -eq 0 ]
  ok $? "hold --max-seconds 1: dipegang lalu lepas sendiri sesudah umur habis" "tok=$tok awal_bebas=$fail_now rc=$rc"

  # 17. Mode source: slot dipegang fd shell, dilepas res_lock_release.
  out="$(bash -c '
    source "$1" || exit 9
    res_lock_acquire release "skrip" || exit 8
    RES_LOCK_WAIT=0 bash "$1" run release -- true 2>/dev/null && exit 7
    res_lock_acquire release "lagi" 2>/dev/null && exit 6
    res_lock_release release
    RES_LOCK_WAIT=0 bash "$1" run release -- true 2>/dev/null || exit 5
    echo selesai
  ' _ "$self" 2>&1)"
  rc=$?
  [ "$rc" -eq 0 ] && [ "$out" = selesai ]
  ok $? "source: res_lock_acquire menahan slot, ganda ditolak, res_lock_release melepas" "rc=$rc out=$out"

  # 18. Mode source di skrip `set -euo pipefail`: slot penuh -> tetap menunggu lalu kode 3 dengan pesan, bukan keluar
  # di tengah fungsi.
  tok="$(bash "$self" hold release --label penuh 2>/dev/null)"
  out="$(bash -c 'set -euo pipefail; source "$1"; RES_LOCK_WAIT=1 res_lock_acquire release skrip; echo dapat' _ \
    "$self" 2>&1)"
  rc=$?
  bash "$self" release "$tok" 2>/dev/null
  [ "$rc" -eq 3 ] && [[ "$out" == *"tidak didapat dalam 1 detik"* ]] && [[ "$out" != *dapat$'\n'* ]]
  ok $? "source di bawah set -e: menunggu lalu kode 3 dengan pesan" "rc=$rc out=$out"

  # 19-24. Pemakaian salah: kode 2.
  bash "$self" run gpu -- true 2>/dev/null
  [ $? -eq 2 ]
  ok $? "kelas tidak dikenal ditolak kode 2"
  bash "$self" run oe true 2>/dev/null
  [ $? -eq 2 ]
  ok $? "run tanpa -- ditolak kode 2"
  bash "$self" release "../../etc/x" 2>/dev/null
  [ $? -eq 2 ]
  ok $? "token tidak sah ditolak kode 2"
  RES_LOCK_WAIT=abc bash "$self" run oe -- true 2>/dev/null
  [ $? -eq 2 ]
  ok $? "RES_LOCK_WAIT bukan angka ditolak kode 2"
  bash "$self" hold oe --max-seconds 1h 2>/dev/null
  [ $? -eq 2 ]
  ok $? "--max-seconds bukan bilangan bulat ditolak kode 2"
  bash "$self" bogus 2>/dev/null
  [ $? -eq 2 ]
  ok $? "subperintah tidak dikenal ditolak kode 2"

  # 25. Tidak ada penahan tersisa dan direktori kunci bawaan tidak disentuh.
  [ -z "$(ls "$RES_LOCK_DIR" | grep '^hold-.*\.hold$')" ]
  ok $? "tidak ada berkas .hold tersisa" "$(ls "$RES_LOCK_DIR")"

  echo "res-lock --self-test: $pass lulus, $fail gagal"
  if [ "$fail" -eq 0 ]; then
    rm -rf "$tmp"
    return 0
  fi
  echo "direktori uji disimpan: $tmp"
  return 1
}

_res_main() {
  local sub="${1:-}"
  shift || true
  case "$sub" in
    run) _res_cmd_run "$@" ;;
    hold) _res_cmd_hold "$@" ;;
    release) _res_cmd_release "$@" ;;
    status) _res_cmd_status ;;
    mem)
      _res_mem
      local rc=$?
      echo "res-lock: $_RES_MEM_MSG" >&2
      return "$rc"
      ;;
    __holder) _res_holder "$@" ;;
    --self-test) _res_self_test ;;
    -h | --help | help) _res_usage; return 0 ;;
    *) _res_usage ;;
  esac
}

if [ "${BASH_SOURCE[0]}" = "$0" ]; then
  set -u
  _res_main "$@"
  exit $?
fi
