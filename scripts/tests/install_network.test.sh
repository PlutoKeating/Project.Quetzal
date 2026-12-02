#!/usr/bin/env bash
# Stronger Linux gate: exercise the entire fixture with no interface except loopback,
# and fail even on an unsuccessful attempt to connect/send to a non-loopback IP.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
for cmd in unshare ip strace; do
  command -v "$cmd" >/dev/null || { echo "SKIP: missing $cmd"; exit 77; }
done
unshare --user --map-root-user --net true || { echo 'SKIP: network namespace unavailable'; exit 77; }
work=$(mktemp -d "${TMPDIR:-/tmp}/gleanit-net.XXXXXX")
trap 'rm -rf "$work"' EXIT
unshare --user --map-root-user --net -- bash -eu -c '
  ip link set lo up
  ip -br addr
  test "$(ip -o link show | wc -l)" -eq 1
  strace -qq -f -e trace=connect,sendto,sendmsg -o "$2" bash "$1/install_verify_sig.test.sh"
' _ "$here" "$work/trace"
awk '
  /sin_addr=inet_addr\(/ || /inet_pton\(AF_INET6,/ {
    if ($0 !~ /inet_addr\("127\.0\.0\.1"\)/ && $0 !~ /inet_pton\(AF_INET6, "::1"/) {
      print "Unexpected network destination: " $0; bad++
    }
    count++
  }
  END { printf "%d IP destination calls, %d non-loopback\n", count, bad; exit (!count || bad) }
' "$work/trace"
