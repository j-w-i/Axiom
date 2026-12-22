#!/usr/bin/env bash
# The notifications of the Linux window, against a service of the test's own on a bus of its own.
# Nothing is shown on a desktop: the bus of the session it runs in is not used.
set -euo pipefail
cd "$(dirname "$0")/../app/linux/runner"
for tool in c++ pkg-config dbus-daemon; do
  command -v "$tool" >/dev/null || { echo "notices: not tested here, $tool is missing"; exit 0; }
done
pkg-config --exists gio-2.0 || { echo "notices: not tested here, gio-2.0 is missing"; exit 0; }
out="$(mktemp -d)"
trap 'rm -rf "$out"' EXIT
# shellcheck disable=SC2046
c++ -std=c++14 -Wall -Werror -g ${AXIOM_SANITIZE:+-fsanitize=address,undefined} \
  notices_bus.cc notices_test.cc -o "$out/test" $(pkg-config --cflags --libs gio-2.0)
env -u DBUS_SESSION_BUS_ADDRESS -u DISPLAY -u WAYLAND_DISPLAY "$out/test" >"$out/said" 2>&1 ||
  { grep -v "GLib-DEBUG" "$out/said" >&2; exit 1; }
echo "notices: $(grep -c "^ok" "$out/said") tests passed"
