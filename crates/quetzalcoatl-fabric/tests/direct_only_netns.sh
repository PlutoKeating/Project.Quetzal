#!/usr/bin/env bash
# Run manually at unified acceptance. No sudo, host routes, or real accounts.
set -euo pipefail
if [[ ${1:-} != --inside ]]; then
    cd "$(dirname "$0")/../../.."
    script=$PWD/crates/quetzalcoatl-fabric/tests/direct_only_netns.sh
    for cmd in ip nft conntrack sysctl unshare mount python3 cargo go timeout; do command -v "$cmd" >/dev/null; done
    work=$(mktemp -d); trap 'rm -rf -- "$work"' EXIT
    cargo test --locked --no-run --message-format=json -p quetzalcoatl-fabric --features direct-objects \
        --test direct_only_punch --test real_iroh_go_hub_interop >"$work/artifacts"
    binary() { python3 -c 'import json,sys; (exe,)=[v["executable"] for line in open(sys.argv[1]) if (v:=json.loads(line)).get("executable") and v["target"]["name"]==sys.argv[2]];print(exe)' "$work/artifacts" "$1"; }
    export QUETZALCOATL_DIRECT_OBJECTS=local-acceptance
    unshare --user --map-root-user --net --mount --pid --fork --mount-proc --kill-child \
        bash "$script" --inside "$work" "$(binary direct_only_punch)" "$(binary real_iroh_go_hub_interop)"
    exit
fi
# Only operate in the fresh namespaces created above (never on the caller's network).
[[ $$ == 1 && $(id -u) == 0 && $(ip -o link show | wc -l) == 1 ]] || { echo 'isolated namespaces required' >&2; exit 1; }
work=$2; probe=$3; relay=$4
mount --make-rprivate /
mount -t tmpfs tmpfs /run; mkdir -p /run/netns
ip link set lo up
# A real, local bootstrap relay is separately exercised with no direct route.
GOPROXY=off "$relay" --exact available_bootstrap_relay_cannot_carry_data_rpc --nocapture | tee "$work/relay.log"
grep -q '1 passed; 0 failed' "$work/relay.log"
ns() { ip netns exec "$@"; }
for pair in 'a 1' 'b 2'; do
    read -r side i <<<"$pair"
    ip netns add "$side"; ip netns add "gw$side"
    ip link add lan type veth peer name inner
    ip link set lan netns "$side"; ip link set inner netns "gw$side"
    ns "$side" ip link set lo up
    ns "$side" ip addr add "10.77.$i.2/24" dev lan; ns "$side" ip link set lan up
    ns "$side" ip route add default via "10.77.$i.1"
    ns "gw$side" ip addr add "10.77.$i.1/24" dev inner; ns "gw$side" ip link set inner up
    ns "gw$side" sysctl -qw net.ipv4.ip_forward=1
done
ip link add public-a type veth peer name public-b
for pair in 'a 1' 'b 2'; do
    read -r side i <<<"$pair"
    ip link set "public-$side" netns "gw$side"
    ns "gw$side" ip addr add "198.18.0.$i/24" dev "public-$side"; ns "gw$side" ip link set "public-$side" up
    ns "gw$side" nft -f - <<EOF
table ip fixture {
 chain nat_out { type nat hook postrouting priority srcnat; oifname "public-$side" udp sport 41000 snat to 198.18.0.$i:41000 }
 chain forward { type filter hook forward priority filter; policy drop; iifname "inner" accept; ct state established,related accept; }
}
EOF
done
run_pair() {
    local round=$1 blocked=$2 failed=0
    export FABRIC_ROUND_DIR="$work/$round" FABRIC_BLOCKED="$blocked"
    mkdir -m 700 "$FABRIC_ROUND_DIR"; head -c 32 /dev/urandom >"$FABRIC_ROUND_DIR/seed"
    local -a pids=()
    for pair in 'a 1 2' 'b 2 1'; do
        read -r side i other <<<"$pair"
        ns "$side" env FABRIC_SIDE="$side" FABRIC_BIND="10.77.$i.2:41000" FABRIC_PEER="198.18.0.$other:41000" \
            timeout 55 "$probe" --ignored --exact namespace_device --nocapture >"$FABRIC_ROUND_DIR/$side.log" 2>&1 & pids+=("$!")
    done
    for pid in "${pids[@]}"; do wait "$pid" || failed=1; done
    cat "$FABRIC_ROUND_DIR/"{a,b}.log
    for side in a b; do grep -q "side=$side selected=" "$FABRIC_ROUND_DIR/$side.log" || failed=1; done
    return "$failed"
}
ok=0
for ((r=1; r<=20; ++r)); do
    # Clear only the fixture namespaces' conntrack mappings between trials.
    for side in a b; do ns "gw$side" conntrack -F >/dev/null; done
    if run_pair "$r" 0; then ok=$((ok+1)); fi
done
for side in a b; do ns "gw$side" nft insert rule ip fixture forward udp dport 41000 counter drop; done
run_pair blocked 1
echo "dual NAT verified pack rounds: $ok/20; blocked: refused"
[[ $ok == 20 ]]
