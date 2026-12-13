#!/usr/bin/env bash
# Refuse to start a heavy task when available memory is below a threshold (default 1.5 GiB).
# The dev laptop is shared with other projects (docs/ENVIRONMENT.md). Override for CI or the
# benchmark machine with AEGIS_MEM_GUARD=off.
set -euo pipefail
[[ "${AEGIS_MEM_GUARD:-on}" == "off" ]] && exit 0
need_mib="${1:-1536}"
avail_kib=$(awk '/^MemAvailable:/ {print $2}' /proc/meminfo)
avail_mib=$((avail_kib / 1024))
if (( avail_mib < need_mib )); then
  echo "mem-guard: only ${avail_mib} MiB available (< ${need_mib} MiB). Stop other heavy work first." >&2
  exit 1
fi
echo "mem-guard: ${avail_mib} MiB available (need ${need_mib})"
