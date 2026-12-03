# Sourced by install_verify_sig.test.sh; real HTTP and verifier, safe locally built qz.
api="$SRV/api/distribution/v1"
mkdir -p "$api/channels/"{stable,preview} "$api/releases" "$WORK/shims"
stable=2.1.5; preview=2.1.6
mk_release "$stable" 1 "$api/releases/v$stable"
mk_release "$preview" 1 "$api/releases/v$preview"
mk_release "$preview" 1 "$api/releases/v$preview" '' arm64
# Publish one immutable manifest for both preview packages, using the real signing tool.
bash "$ROOT/scripts/gen-sums.sh" "$api/releases/v$preview" --tag "v$preview" --commit 0123456789abcdef0123456789abcdef01234567 --key "$WORK/keys/release.pem" >/dev/null || exit 1
head_record() { printf 'v1 %s linux-%s %s\n' "$1" "$2" "$3" >"$api/channels/$1/linux-$2"; }
head_record stable x64 "v$stable"
head_record stable arm64 none
head_record preview arm64 "v$preview"
head_record preview x64 "v$preview"

# Keep production trust immutable. Replace just the known public key in a private copy
# for this generated signer; a changed/missing embedded key will fail the positive cases.
sed "s/^RELEASE_PUBKEY=\"QbWLzC1yhOWroLTHtHiAAvVWq1UtWDiQP--D9wHaLU8\"$/RELEASE_PUBKEY=\"$PUB\"/" "$INSTALLER" >"$WORK/signed-fixture-installer"
export REAL_CURL=$(command -v curl) OFFICIAL=https://gleanit.plutokeating.beer BASE WORK
cat >"$WORK/shims/curl" <<'SH'
#!/usr/bin/env bash
url=${!#}
printf '%s\n' "$url" >>"$WORK/requests${FIXTURE_RUN:-}"
case "$url" in "$OFFICIAL"/*) ;; *) echo "$url" >>"$WORK/forbidden"; exit 22 ;; esac
if [[ -n ${PAUSE_ARCHIVE:-} && $url = *.tar.gz ]]; then
  echo ready >"$WORK/archive-ready"
  read -r -t 30 _ <"$WORK/archive-resume" || exit 1
fi
# Any redirect accidentally followed goes through a loopback-only proxy (including CONNECT).
exec "$REAL_CURL" "${@:1:$#-1}" "$BASE${url#"$OFFICIAL"}"
SH
for tool in wget npm npx gh; do
  printf '#!/bin/sh\necho "%s $*" >>"$WORK/forbidden"; exit 1\n' "$tool" >"$WORK/shims/$tool"
done
chmod +x "$WORK/shims/"*
official_install() { # home arch [flags]
  local home=$1 arch=$2; shift 2
  : >"$WORK/requests${FIXTURE_RUN:-}"
  HOME="$home" PATH="${FIXTURE_PATH:-$WORK/shims:$PATH}" QZ_ARCH="$arch" QZ_OS=Linux QZ_SKIP_SERVICE=1 \
    QZ_PREFIX="$home/.local" QUETZALCOATL_HOME="$home/qzhome" QZ_SKIP_CONNECT=0 QUETZALCOATL_VERSION='' QZ_RELEASE_BASE='' QZ_TEST_RELEASE_PUBKEY='' \
    FIXTURE_NETNS="${FIXTURE_NETNS:-}" \
    no_proxy=127.0.0.1 NO_PROXY=127.0.0.1 http_proxy="$BASE" https_proxy="$BASE" ALL_PROXY="$BASE" \
    QZ_SITE=https://invalid.example QZ_CN_MIRROR=https://invalid.example QUETZALCOATL_CN=1 \
    bash "${FIXTURE_INSTALLER:-$WORK/signed-fixture-installer}" "$@" >"$WORK/stdout${FIXTURE_RUN:-}" 2>"$WORK/stderr${FIXTURE_RUN:-}"
}
exact_requests() {
  printf "$OFFICIAL/api/distribution/v1/%s\n" "$@" | diff -u - "$WORK/requests"
}
release_requests() { # optional channel requests, then one immutable verified package
  local v=$1 arch=$2; shift 2
  exact_requests "$@" "releases/v$v/SHA256SUMS" "releases/v$v/SHA256SUMS.sig" "releases/v$v/quetzalcoatl-$v-linux-$arch.tar.gz"
}
s="$WORK/official-stable"; p="$WORK/official-preview"; bad="$WORK/official-reject"
export FIXTURE_NETNS="$WORK/host.netns"
check 'default --cn uses the stable x64 head' official_install "$s" x64 --cn
unset FIXTURE_NETNS
check 'host attachment requests an isolated network namespace' expect_contains "$WORK/host.netns" 1
check 'stable resolution and all three downloads use only the official origin' release_requests "$stable" x64 channels/stable/linux-x64

# Pause default stable *after* its optimistic version check. While it is in flight,
# a second installer publishes preview to the same prefix. No wall-clock sleeps.
concurrent_upgrade() (
  local home="$WORK/concurrent" rc=0
  mkfifo "$WORK/archive-ready" "$WORK/archive-resume" || return 1
  exec 7<>"$WORK/archive-ready" 8<>"$WORK/archive-resume"
  FIXTURE_RUN=-older PAUSE_ARCHIVE=1 official_install "$home" x64 & local older=$!
  read -r -t 15 -u 7 || rc=1
  if [ "$rc" = 0 ]; then PROBE_PREFIX_LOCK="$WORK/lock-at-health" official_install "$home" x64 --channel preview || rc=1; fi
  printf 'resume\n' >&8
  if wait "$older"; then echo 'delayed stable installer overwrote preview'; return 1; fi
  [ "$rc" = 0 ] && grep -Fxq held "$WORK/lock-at-health" &&
    grep -Fq "keeping installed v$preview" "$WORK/stderr-older" &&
    grep -Fxq "$preview" "$home/.local/share/quetzalcoatl/installed-version" &&
    [ "$("$home/.local/bin/qz" --version)" = "qz $preview" ]
)
check 'delayed default install refuses to overwrite concurrent preview binary and receipt' concurrent_upgrade
check 'stable absent for arm64 selects the signed arm64 preview' official_install "$WORK/arm-preview" arm64 --no-cn
check 'fallback reason and actual tag go to stderr' expect_contains "$WORK/stderr" "no stable package for linux-arm64; selecting preview v$preview"
check 'fallback fetches exactly two same-arch heads and one preview release' release_requests "$preview" arm64 channels/stable/linux-arm64 channels/preview/linux-arm64
check 'explicit preview (--mirror compatibility flag)' official_install "$p" x64 --channel preview --mirror
check 'preview does not consult stable' release_requests "$preview" x64 channels/preview/linux-x64
check 'legacy explicit mirror origin is ignored for pins' official_install "$s" x64 --mirror https://quetzal.plutokeating.beer --version "v$stable"
check 'legacy mirror never changes requested origin' release_requests "$stable" x64
mkdir "$WORK/no-userns"
printf '#!/bin/sh\nexit 1\n' >"$WORK/no-userns/unshare"; chmod +x "$WORK/no-userns/unshare"
FIXTURE_PATH="$WORK/no-userns:$WORK/shims:$PATH" check 'disabled user namespaces defer host attachment, not installation' official_install "$WORK/deferred" x64 --version "$stable"
check 'disabled isolation never invokes connect with the normal network' expect_absent "$WORK/deferred/.local/bin/qz.calls"
check 'offline attachment failure explains manual attachment' expect_contains "$WORK/stdout" 'No host attached yet'
FIXTURE_PATH="$WORK/no-userns:$WORK/shims:$PATH" check 'disabled user namespaces still permit checking an installed version' official_install "$WORK/deferred" x64
check 'foreign mirror fails before any fetch' expect_nonzero official_install "$bad" x64 --mirror=https://registry.npmjs.org
check 'foreign mirror attempted no requests' test ! -s "$WORK/requests"
head_record preview x64 none
check 'preview refuses to substitute stable when preview is absent' expect_nonzero official_install "$bad" x64 --channel=preview
check 'absent preview stops at its index' exact_requests channels/preview/linux-x64
head_record preview x64 "v$preview"
check 'default does not downgrade the installed newer preview' expect_nonzero official_install "$p" x64
check 'automatic downgrade stops before manifest' exact_requests channels/stable/linux-x64
check 'installed newer preview is untouched' grep -Fxq "$preview" "$p/.local/share/quetzalcoatl/installed-version"
echo "$stable" >"$p/.local/share/quetzalcoatl/installed-version"
check 'stale shared receipt cannot authorize a downgrade of this prefix' expect_nonzero official_install "$p" x64
check 'stale receipt failure precedes any manifest' exact_requests channels/stable/linux-x64
check 'explicit pin authorizes downgrade' official_install "$p" x64 --version="v$stable"
check 'explicit pin bypasses all channel lookups' release_requests "$stable" x64
cp "$api/releases/v$stable/SHA256SUMS.sig" "$WORK/stable.sig"
printf 'invalid' >"$api/releases/v$stable/SHA256SUMS.sig"
check 'bad stable signature aborts even with a valid signed same-arch preview available' expect_nonzero official_install "$bad" x64
check 'bad stable signature did not consult preview' exact_requests channels/stable/linux-x64 "releases/v$stable/SHA256SUMS" "releases/v$stable/SHA256SUMS.sig"
mv "$WORK/stable.sig" "$api/releases/v$stable/SHA256SUMS.sig"
check 'unavailable pin stops without substituting preview' expect_nonzero official_install "$bad" arm64 --version 9.0.0
check 'unavailable pin attempted only its tag' exact_requests releases/v9.0.0/SHA256SUMS

mk_release 2.1.7-rc.1 1 "$api/releases/v2.1.7-rc.1" '' arm64
head_record stable arm64 v2.1.7-rc.1
check 'a signed rc tag in the stable slot does not switch channels' official_install "$WORK/rc-stable" arm64
check 'rc suffix does not imply preview lookup' release_requests 2.1.7-rc.1 arm64 channels/stable/linux-arm64
for record in 'v1 stable linux-arm64 v02.1.6' 'v1 preview linux-arm64 v2.1.6' 'v1 stable linux-x64 v2.1.6'; do
  printf '%s\n' "$record" >"$api/channels/stable/linux-arm64"
  check "reject invalid tag or mismatched channel/arch: $record" expect_nonzero official_install "$bad" arm64
  check 'invalid record stops at stable' exact_requests channels/stable/linux-arm64
done

printf 'v1 stable linux-arm64 none\njunk\n' >"$api/channels/stable/linux-arm64"
check 'corrupt index never authorizes fallback' expect_nonzero official_install "$bad" arm64
check 'malformed head stops at stable' exact_requests channels/stable/linux-arm64
rm "$api/channels/stable/linux-arm64"
check 'HTTP failure never authorizes fallback' expect_nonzero official_install "$bad" arm64
check '404 on stable stops at stable' exact_requests channels/stable/linux-arm64
touch "$SRV/redirect-head"
check 'cross-origin redirect fails without following Location' expect_nonzero official_install "$bad" x64
check 'redirect stops at first request' exact_requests channels/stable/linux-x64
rm "$SRV/redirect-head"
if command -v wget >/dev/null; then
  # Exercise the alternate transport, including HTTP redirect handling, without curl in PATH.
  mkdir "$WORK/wget-only"
  for tool in awk bash cat chmod cmp cp cut dirname flock grep head ls mkdir mktemp mv od openssl readlink rm sed sha256sum sleep tail tar timeout tr gzip unshare basename; do
    target=$(command -v "$tool") && ln -s "$target" "$WORK/wget-only/$tool"
  done
  export REAL_WGET=$(command -v wget)
  sed 's/REAL_CURL/REAL_WGET/' "$WORK/shims/curl" >"$WORK/wget-only/wget"; chmod +x "$WORK/wget-only/wget"
  FIXTURE_PATH="$WORK/wget-only" check 'wget-only installation verifies stable' official_install "$s" x64
  check 'wget-only requests stay on official origin' release_requests "$stable" x64 channels/stable/linux-x64
  touch "$SRV/redirect-head"
  FIXTURE_PATH="$WORK/wget-only" check 'wget also refuses cross-origin redirect' expect_nonzero official_install "$bad" x64
  check 'wget stops at redirect' exact_requests channels/stable/linux-x64
  rm "$SRV/redirect-head"
  head_record stable arm64 none
  : >"$SRV/cut-index"
  FIXTURE_PATH="$WORK/wget-only" check 'wget aborts when a 200 stable index is cut short' expect_nonzero official_install "$WORK/cut" arm64
  check 'wget made one full index GET without a Range retry' diff -u <(printf 'full\n') "$SRV/cut-index"
  check 'truncated stable index never triggers preview lookup' exact_requests channels/stable/linux-arm64
  check 'truncated index installed no binary' expect_absent "$WORK/cut/.local/bin/qz"
  check 'truncated index wrote no receipt' expect_absent "$WORK/cut/.local/share/quetzalcoatl/installed-version"
  rm "$SRV/cut-index"
  for driver in curl wget; do
    if [ "$driver" = wget ]; then driver_path="$WORK/wget-only"; else driver_path="$WORK/shims:$PATH"; fi
    for resource in channels/stable/linux-arm64 "releases/v$stable/SHA256SUMS" "releases/v$stable/SHA256SUMS.sig"; do
      printf '/api/distribution/v1/%s\n' "$resource" >"$SRV/partial-path"
      case "$resource" in
        channels/*) args=(arm64); requests=("$resource") ;;
        */SHA256SUMS) args=(x64 --version "$stable"); requests=("$resource") ;;
        *) args=(x64 --version "$stable"); requests=("releases/v$stable/SHA256SUMS" "$resource") ;;
      esac
      FIXTURE_PATH="$driver_path" check "$driver rejects HTTP 206 for $resource" expect_nonzero official_install "$WORK/partial-$driver" "${args[@]}"
      check "$driver does not continue after partial metadata" exact_requests "${requests[@]}"
    done
  done
  rm "$SRV/partial-path"
fi
FIXTURE_INSTALLER=$INSTALLER check 'production key refuses the synthetic release' expect_nonzero official_install "$bad" x64
check 'signature failure stops before asset or preview' exact_requests channels/stable/linux-x64 "releases/v$stable/SHA256SUMS" "releases/v$stable/SHA256SUMS.sig"
printf 'corruption' >>"$api/releases/v$stable/quetzalcoatl-$stable-linux-x64.tar.gz"
check 'bad signed asset digest aborts' expect_nonzero official_install "$bad" x64
check 'asset mismatch never switches channel or source' release_requests "$stable" x64 channels/stable/linux-x64
cp -R "$api/releases/v$stable" "$api/releases/v1.0.1"
# Correct requested asset name and valid signature, but signed commit line still names stable.
sed -i "s/quetzalcoatl-$stable/quetzalcoatl-1.0.1/" "$api/releases/v1.0.1/SHA256SUMS"
openssl pkeyutl -sign -inkey "$WORK/keys/release.pem" -rawin -in "$api/releases/v1.0.1/SHA256SUMS" | openssl base64 -A >"$api/releases/v1.0.1/SHA256SUMS.sig"
check 'valid signature from wrong tag cannot satisfy pin' expect_nonzero official_install "$bad" x64 --version 1.0.1
check 'wrong tag stops before archive' exact_requests releases/v1.0.1/SHA256SUMS releases/v1.0.1/SHA256SUMS.sig
check 'all failed installs left prefix absent' expect_absent "$bad/.local/bin/qz"
check 'no foreign URL or registry client invoked in any case' expect_absent "$WORK/forbidden"
check 'no proxy request to foreign destination reached loopback server' bash -c '! grep -E "(CONNECT |GET https?://)" "$WORK/server.log"'
