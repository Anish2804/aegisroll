#!/usr/bin/env bash
# Run a command while watching system memory; kill it if MemAvailable drops below a floor.
# Protects the shared dev laptop from swap thrash. Prints peak RSS and wall time.
# Usage: scripts/run-guarded.sh <floor_mib> <timeout_s> -- <command...>
set -uo pipefail
floor_mib=$1; timeout_s=$2; shift 3
/usr/bin/time -f "guard: peak_rss_kib=%M wall_s=%e exit=%x" "$@" &
pid=$!
start=$(date +%s); min_avail=999999
while kill -0 "$pid" 2>/dev/null; do
  avail=$(( $(awk '/^MemAvailable:/ {print $2}' /proc/meminfo) / 1024 ))
  (( avail < min_avail )) && min_avail=$avail
  if (( avail < floor_mib )); then
    echo "guard: MemAvailable ${avail} MiB < floor ${floor_mib} MiB, killing" >&2
    pkill -TERM -P "$pid" 2>/dev/null; kill -TERM "$pid" 2>/dev/null; sleep 2; pkill -KILL -P "$pid" 2>/dev/null
    wait "$pid" 2>/dev/null; echo "guard: min_avail_mib=${min_avail} result=killed-low-memory" >&2; exit 137
  fi
  if (( $(date +%s) - start > timeout_s )); then
    echo "guard: timeout ${timeout_s}s, killing" >&2
    pkill -TERM -P "$pid" 2>/dev/null; kill -TERM "$pid" 2>/dev/null; wait "$pid" 2>/dev/null
    echo "guard: min_avail_mib=${min_avail} result=timeout" >&2; exit 124
  fi
  sleep 1
done
wait "$pid"; rc=$?
echo "guard: min_avail_mib=${min_avail} result=exit-${rc}" >&2
exit "$rc"
