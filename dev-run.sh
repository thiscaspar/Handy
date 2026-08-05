#!/usr/bin/env bash
# Incremental dev build + run of the from-source Handy on this machine.
# First run pays Rust codegen once; subsequent runs are seconds (cargo reuses
# target/, unlike `nix build` which recompiles everything hermetically).
#
# Usage:
#   ./dev-run.sh          build frontend + backend, then run
#   ./dev-run.sh build    build only (no run)
set -euo pipefail
cd "$(dirname "$0")"

ACTION="${1:-run}"

nix develop -c bash -c '
  set -euo pipefail
  echo "[deps] bun install"; bun install >/dev/null 2>&1 || bun install
  echo "[frontend] bun run build"; bun run build >/dev/null
  echo "[backend] cargo build (incremental)"; ( cd src-tauri && cargo build )

  if [ "'"$ACTION"'" = "build" ]; then
    echo "[done] src-tauri/target/debug/handy"
    exit 0
  fi

  LIB64="$(dirname "$(find src-tauri/target/debug/build -path "*transcribe-cpp-sys-*/out/lib64/libtranscribe.so" | head -1)")"
  WTYPE_BIN="$(nix build --no-link --print-out-paths nixpkgs#wtype)/bin"

  echo "[run] backends: $LIB64"
  export LD_LIBRARY_PATH="$LIB64:${LD_LIBRARY_PATH:-}"
  export PATH="$WTYPE_BIN:$PATH"
  export WAYLAND_DISPLAY=wayland-1
  export XDG_RUNTIME_DIR=/run/user/1000
  export DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus
  exec src-tauri/target/debug/handy
'
