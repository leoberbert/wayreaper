#!/usr/bin/env bash
# Smoke test of wayreaper against the CURRENT graphical session, using disposable windows only.
#
#   scripts/smoke.sh [path/to/wayreaper]
#
# Backends that can report the focused window are tested fully automatically
# (--focused). Backends without it (e.g. KDE) need you to click the test window:
# the script tells you when. Set SMOKE_CLIENT to a command that opens one Wayland
# window and stays alive; by default a terminal running `sleep` is used.
set -u

BIN=${1:-./target/release/wayreaper}
PASS=0
FAIL=0

say() { printf '\n== %s\n' "$*"; }
ok() { printf '  ok    %s\n' "$*"; PASS=$((PASS + 1)); }
bad() { printf '  FAIL  %s\n' "$*"; FAIL=$((FAIL + 1)); }
check() { # check "description" command...
  local what=$1
  shift
  if "$@" >/dev/null 2>&1; then ok "$what"; else bad "$what"; fi
}

[ -x "$BIN" ] || { echo "binary not found: $BIN (run cargo build --release)"; exit 2; }
command -v jq >/dev/null || { echo "jq is required"; exit 2; }

pick_client() {
  if [ -n "${SMOKE_CLIENT:-}" ]; then echo "$SMOKE_CLIENT"; return; fi
  if command -v foot >/dev/null; then echo "foot -e sleep 600"
  elif command -v alacritty >/dev/null; then echo "alacritty --class wr-smoke -e sleep 600"
  elif command -v konsole >/dev/null; then echo "konsole --separate -e sleep 600"
  else echo ""; fi
}
CLIENT=$(pick_client)
[ -n "$CLIENT" ] || { echo "no terminal found; set SMOKE_CLIENT"; exit 2; }

spawn() { setsid $CLIENT >/dev/null 2>&1 & sleep 3; }
cleanup() { pkill -f "sleep 600" 2>/dev/null; true; }
trap cleanup EXIT

caps=$("$BIN" --doctor --json) || { echo "doctor failed: backend unavailable"; exit 3; }
backend=$(jq -r '.selected_backend' <<<"$caps")
cap() { jq -r ".capabilities.$1.status" <<<"$caps"; }
say "backend: $backend"

check "doctor reports an operational backend" jq -e '.operational' <<<"$caps"
check "compositor PID is reported" jq -e '.security.compositor_pid != null' <<<"$caps"

# Contradictory flags are usage errors (exit 2) and never reach the backend.
"$BIN" --graceful --force >/dev/null 2>&1
[ $? -eq 2 ] && ok "conflicting flags exit 2" || bad "conflicting flags exit 2"

if [ "$(cap focused_window)" = "supported" ]; then
  say "automatic mode (--focused)"
  gone() { sleep 1; ! pgrep -f "sleep 600" >/dev/null; }

  spawn
  "$BIN" --focused --dry-run >/dev/null 2>&1
  [ $? -eq 0 ] && pgrep -f "sleep 600" >/dev/null && ok "dry-run leaves the window alone" || bad "dry-run leaves the window alone"
  cleanup; sleep 1

  if [ "$(cap graceful_close)" = "supported" ]; then
    spawn
    "$BIN" --focused --graceful >/dev/null 2>&1
    [ $? -eq 0 ] && gone && ok "graceful close ends the window" || bad "graceful close ends the window"
    cleanup; sleep 1
  fi

  if [ "$(cap disconnect_client)" = "supported" ]; then
    spawn
    "$BIN" --focused --disconnect >/dev/null 2>&1
    [ $? -eq 0 ] && gone && ok "--disconnect drops the client through the compositor" || bad "--disconnect drops the client through the compositor"
    cleanup; sleep 1
  else
    "$BIN" --focused --disconnect --dry-run >/dev/null 2>&1
    [ $? -eq 4 ] && ok "--disconnect exits 4 where unsupported" || bad "--disconnect exits 4 where unsupported"
  fi

  spawn
  "$BIN" --focused --timeout 5 >/dev/null 2>&1
  [ $? -eq 0 ] && gone && ok "SIGTERM with --timeout confirms exit" || bad "SIGTERM with --timeout confirms exit"
  cleanup; sleep 1

  spawn
  "$BIN" --focused --force >/dev/null 2>&1
  [ $? -eq 0 ] && gone && ok "--force kills the window's process" || bad "--force kills the window's process"
  cleanup
else
  say "backend has no focused-window support: --focused must refuse explicitly"
  "$BIN" --focused --dry-run >/dev/null 2>&1
  [ $? -eq 4 ] && ok "--focused exits 4 (unsupported)" || bad "--focused exits 4 (unsupported)"
fi

if [ "$(cap list_windows)" = "supported" ]; then
  say "listing"
  check "--list --json is valid JSON" bash -c "'$BIN' --list --json | jq -e 'type==\"array\"'"
else
  "$BIN" --list >/dev/null 2>&1
  [ $? -eq 4 ] && ok "--list exits 4 (unsupported)" || bad "--list exits 4 (unsupported)"
fi

if [ "$(cap interactive_select)" = "supported" ] && [ -n "${SMOKE_INTERACTIVE:-}" ]; then
  say "interactive mode: follow the prompts"
  spawn
  echo ">> CLICK the test window (inspect)"
  "$BIN" --inspect >/dev/null 2>&1
  [ $? -eq 0 ] && ok "pick + inspect" || bad "pick + inspect"
  echo ">> press ESC"
  "$BIN" --dry-run >/dev/null 2>&1
  [ $? -eq 6 ] && ok "Esc cancels with exit 6" || bad "Esc cancels with exit 6"
  echo ">> CLICK the test window (SIGTERM)"
  "$BIN" --timeout 5 >/dev/null 2>&1
  [ $? -eq 0 ] && ok "pick + SIGTERM confirmed" || bad "pick + SIGTERM confirmed"
  cleanup
elif [ "$(cap interactive_select)" = "supported" ]; then
  say "interactive checks skipped (set SMOKE_INTERACTIVE=1 to click/Esc by hand)"
fi

printf '\n%s passed, %s failed\n' "$PASS" "$FAIL"
[ "$FAIL" -eq 0 ]
