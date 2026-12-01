#!/usr/bin/env bash
# Quetzalcoatl one-line installer for Linux.
#
#   curl -fsSL https://quetzal.plutokeating.beer/install | bash -s -- [options]
#
# The release signature is the root of trust: SHA256SUMS is signed with Ed25519
# (SHA256SUMS.sig, base64) and the public key is embedded below, so a compromised
# mirror or GitHub account cannot substitute a different binary. Nothing here
# downloads or executes unsigned code.
#
# Options (also accepted as environment variables):
#   --version X.Y.Z        QUETZALCOATL_VERSION      version to install (default: latest signed release)
#   --prefix DIR           QUETZALCOATL_PREFIX       install prefix (default: ~/.local); binaries go to DIR/bin
#   --no-desktop           QUETZALCOATL_NO_DESKTOP=1 do not write the desktop entry
#   --cn | --no-cn         QUETZALCOATL_CN=1|0       prefer this site's mirror over GitHub (default: GitHub first)
#   --uninstall [--purge]  remove the service, the binaries and the state dir;
#                          --purge also removes QUETZALCOATL_HOME (spine, memory, settings)
#   --print-platform       print "<os> <arch>" and exit (used by CI matrix checks)
#   --help
#
# Environment knobs used by tests and packagers:
#   QZ_RELEASE_BASE        whitespace-separated release bases to try, e.g. "http://127.0.0.1:8000/v1.0.0"
#   QZ_TEST_RELEASE_PUBKEY raw-32-byte Ed25519 public key (base64url) replacing the embedded one
#   QZ_VERIFIER            auto (default) | openssl | perl
#   QZ_SKIP_SERVICE=1      write the unit but do not call systemctl
#   QZ_SKIP_CONNECT=1      do not attach to (or detach from) the hosts on this machine
#   QZ_OS / QZ_ARCH        override platform detection (linux, x64|arm64)
#
# The whole program lives in main() and is invoked on the last line, so an
# interrupted download can only cause a syntax error, never a half-run install.

set -u
set -o pipefail

REPO="PlutoKeating/Project.Quetzal"
SITE="${QZ_SITE:-https://quetzal.plutokeating.beer}"
BRAND="quetzalcoatl"
# Ed25519, raw 32 bytes, base64url. Same key as the release workflow secret
# RELEASE_SIGNING_KEY. Rotating the key means updating this file and the docs
# page reference/release-signing in lockstep.
RELEASE_PUBKEY="QbWLzC1yhOWroLTHtHiAAvVWq1UtWDiQP--D9wHaLU8"

OS=""
ARCH=""
ASSET=""
VERSION=""
TAG=""
PREFIX=""
QZ_HOME=""
TMP=""
LOG=""
MODE="install"
PURGE=0
NO_DESKTOP=0
CN=0
PRINT_PLATFORM=0
ROLLED_BACK=0
PURGE_TARGET=""

say() { printf '%s\n' "$*"; }
note() { printf '  - %s\n' "$*"; }
warn() { printf '  ! %s\n' "$*" >&2; }
die() {
  printf '  x %s\n' "$*" >&2
  if [ -n "$LOG" ] && [ -s "$LOG" ]; then
    printf '  recent log (%s):\n' "$LOG" >&2
    tail -n 20 "$LOG" | sed 's/^/    /' >&2
  fi
  exit 1
}
have() { command -v "$1" >/dev/null 2>&1; }

# 缺依赖时给出这台机器对应的安装命令，但绝不替用户执行 sudo。
advise_missing() { # what apt-pkg dnf-pkg pacman-pkg apk-pkg brew-pkg
  printf '  missing %s; install it and re-run:\n' "$1" >&2
  if have apt-get; then printf '    sudo apt-get install -y %s\n' "$2" >&2
  elif have dnf; then printf '    sudo dnf install -y %s\n' "$3" >&2
  elif have pacman; then printf '    sudo pacman -S --needed %s\n' "$4" >&2
  elif have apk; then printf '    sudo apk add %s\n' "$5" >&2
  elif have brew; then printf '    brew install %s\n' "$6" >&2
  else printf '    no supported package manager detected\n' >&2; fi
}

require_tools() {
  if ! have curl && ! have wget; then
    advise_missing "curl or wget" curl curl curl curl curl
    die "cannot download the release without curl or wget"
  fi
  if ! have tar; then
    advise_missing "tar" tar tar tar tar gnu-tar
    die "tar is required to unpack the release"
  fi
  if ! have sha256sum && ! have shasum && ! have openssl; then
    advise_missing "sha256sum (coreutils) or openssl" coreutils coreutils coreutils coreutils coreutils
    die "no sha256 tool is available"
  fi
  if ! have openssl && ! have perl; then
    advise_missing "openssl 1.1.1+ or perl" openssl openssl openssl openssl openssl@3
    die "no Ed25519 verifier is available (openssl 1.1.1+ or perl)"
  fi
}

cleanup() {
  if [ -n "$TMP" ] && [ -d "$TMP" ]; then rm -rf "$TMP"; fi
}
trap cleanup EXIT

usage() {
  cat <<'USAGE'
Usage: curl -fsSL https://quetzal.plutokeating.beer/install | bash -s -- [options]
  --version X.Y.Z        install this version (default: latest signed release)
  --prefix DIR           install prefix, binaries land in DIR/bin (default: ~/.local)
  --no-desktop           do not write a desktop entry
  --cn | --no-cn         prefer this site's mirror over GitHub (default: GitHub first)
  --uninstall [--purge]  remove service and binaries; --purge also removes QUETZALCOATL_HOME
  --print-platform       print "<os> <arch>" and exit
  --help                 this text
USAGE
}

# ---------------------------------------------------------------- arguments
parse_args() {
  while [ $# -gt 0 ]; do
    case "$1" in
      --version) [ $# -ge 2 ] || die "--version needs a value"; VERSION=$2; shift 2 ;;
      --version=*) VERSION=${1#*=}; shift ;;
      --prefix) [ $# -ge 2 ] || die "--prefix needs a value"; PREFIX=$2; shift 2 ;;
      --prefix=*) PREFIX=${1#*=}; shift ;;
      --uninstall) MODE=uninstall; shift ;;
      --purge) PURGE=1; shift ;;
      --no-desktop) NO_DESKTOP=1; shift ;;
      --cn) CN=1; shift ;;
      --no-cn) CN=0; shift ;;
      --print-platform) PRINT_PLATFORM=1; shift ;;
      --help|-h) usage; exit 0 ;;
      *) die "unknown option: $1 (see --help)" ;;
    esac
  done
  [ -n "${QUETZALCOATL_VERSION:-}" ] && VERSION=$QUETZALCOATL_VERSION
  [ -n "${QUETZALCOATL_PREFIX:-}" ] && PREFIX=$QUETZALCOATL_PREFIX
  [ -n "${QZ_PREFIX:-}" ] && PREFIX=$QZ_PREFIX
  [ "${QUETZALCOATL_NO_DESKTOP:-0}" = 1 ] && NO_DESKTOP=1
  [ "${QUETZALCOATL_CN:-}" = 1 ] && CN=1
  [ "${QUETZALCOATL_CN:-}" = 0 ] && CN=0
}

# ---------------------------------------------------------------- platform
detect_platform() {
  local os arch
  os=${QZ_OS:-$(uname -s 2>/dev/null || echo unknown)}
  case "$os" in
    Linux) OS=linux ;;
    *) die "unsupported operating system: $os (official one-line install is Linux only; macOS and Windows build from source)" ;;
  esac
  arch=${QZ_ARCH:-$(uname -m 2>/dev/null || echo unknown)}
  case "$arch" in
    x86_64|amd64|x64) ARCH=x64 ;;
    arm64|aarch64) ARCH=arm64 ;;
    *) die "no official builds for CPU architecture: $arch (build from source: https://github.com/$REPO)" ;;
  esac
}

resolve_paths() {
  if [ -z "$PREFIX" ]; then PREFIX="$HOME/.local"; fi
  case "$PREFIX" in
    /*) : ;;
    *) PREFIX="$PWD/$PREFIX" ;;
  esac
  if [ -z "$QZ_HOME" ]; then
    QZ_HOME=${QUETZALCOATL_HOME:-$HOME/.quetzalcoatl}
  fi
  STATE_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/quetzalcoatl"
  CONFIG_DIR="${XDG_CONFIG_HOME:-$HOME/.config}"
}

# ---------------------------------------------------------------- network
fetch_text() { # url [timeout]
  local url=$1 t=${2:-10}
  if have curl; then curl -fsSL -m "$t" "$url" 2>>"${LOG:-/dev/null}"
  elif have wget; then wget -q -T "$t" -O - "$url" 2>>"${LOG:-/dev/null}"
  else return 1; fi
}
fetch_file() { # url dest [timeout]
  local url=$1 dest=$2 t=${3:-300}
  if have curl; then curl -fsSL -m "$t" -o "$dest" "$url" 2>>"${LOG:-/dev/null}"
  elif have wget; then wget -q -T "$t" -O "$dest" "$url" 2>>"${LOG:-/dev/null}"
  else return 1; fi
}
# The release archive is tens of megabytes. A fixed wall-clock cap fails slow but
# healthy links (tens of KB/s is common behind some networks), so give up only when
# the transfer stalls, and resume what already arrived on the next attempt.
fetch_large() { # url dest
  local url=$1 dest=$2 try rc
  for try in 1 2 3 4 5 6; do
    if have curl; then
      curl -fsSL -C - --connect-timeout 20 --speed-limit 1024 --speed-time 60 \
        -o "$dest" "$url" 2>>"${LOG:-/dev/null}" && return 0
      rc=$?
      # 33: the source ignores byte ranges; 36: the partial file cannot be resumed.
      if [ "$rc" = 33 ] || [ "$rc" = 36 ]; then rm -f "$dest"; fi
      # 22: an HTTP error (404 and the like) will not get better by retrying.
      [ "$rc" = 22 ] && return 1
    elif have wget; then
      wget -q -c -T 60 -O "$dest" "$url" 2>>"${LOG:-/dev/null}" && return 0
    else
      return 1
    fi
    note "download interrupted, resuming (attempt $((try + 1)))"
  done
  return 1
}
fetch_ok() { # url [timeout]
  local url=$1 t=${2:-6}
  if have curl; then curl -fsSL -m "$t" -o /dev/null "$url" 2>/dev/null
  elif have wget; then wget -q -T "$t" -O /dev/null "$url" 2>/dev/null
  else return 1; fi
}

sha256_of() { # file -> lowercase hex on stdout, non-zero when no tool is available
  if have sha256sum; then sha256sum "$1" | cut -d' ' -f1
  elif have shasum; then shasum -a 256 "$1" | cut -d' ' -f1
  elif have openssl; then openssl dgst -sha256 -r "$1" 2>/dev/null | cut -d' ' -f1
  else return 1; fi
}

resolve_version() {
  [ -n "$VERSION" ] && return 0
  local body tag site_tag="" github_tag=""
  # 官网边缘缓存可能长期落后。两个来源都读，选版本更高的；绝不因官网命中旧缓存而降级。
  for url in "$SITE/api/releases/latest" "https://api.github.com/repos/$REPO/releases/latest"; do
    body=$(fetch_text "$url" 20) || continue
    tag=$(printf '%s' "$body" | tr ',' '\n' | sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -n 1)
    case "$url" in
      "$SITE"*) site_tag=$tag ;;
      *) github_tag=$tag ;;
    esac
  done
  [ -n "$site_tag" ] && [ -n "$github_tag" ] && {
    local newer
    newer=$(printf '%s\n%s\n' "${site_tag#v}" "${github_tag#v}" | sort -V | tail -n 1)
    if [ "$newer" = "${github_tag#v}" ]; then VERSION=${github_tag#v}; else VERSION=${site_tag#v}; fi
    return 0
  }
  if [ -n "$github_tag" ]; then VERSION=${github_tag#v}; return 0; fi
  if [ -n "$site_tag" ]; then VERSION=${site_tag#v}; return 0; fi
  die "could not determine the latest version; pass --version X.Y.Z"
}

release_bases() {
  if [ -n "${QZ_RELEASE_BASE:-}" ]; then printf '%s\n' ${QZ_RELEASE_BASE}; return 0; fi
  local github="https://github.com/$REPO/releases/download/$TAG"
  local site="$SITE/dl/$TAG"
  # 默认先 GitHub（海外通常更快）；--cn 把本站/自定义镜像放到第一位（大陆网络更稳）。
  if [ "$CN" = 1 ]; then
    printf '%s\n%s\n' "${QZ_CN_MIRROR:-$site}" "$github"
  else
    printf '%s\n%s\n' "$github" "$site"
  fi
}

# ---------------------------------------------------------------- signature verification
hex_to_bin() { # hex -> stdout (bash 3.2 printf %b understands \xHH)
  local h=$1 esc=""
  while [ ${#h} -gt 0 ]; do
    esc="$esc\\x${h%${h#??}}"
    h=${h#??}
  done
  printf '%b' "$esc"
}

pubkey_der_hex() { # base64url pubkey -> DER hex (SPKI prefix 302a300506032b6570032100)
  local b64=$1 raw
  b64=$(printf '%s' "$b64" | tr '_-' '/+')
  case $((${#b64} % 4)) in
    2) b64="$b64==" ;;
    3) b64="$b64=" ;;
  esac
  raw=$(printf '%s' "$b64" | openssl base64 -d -A 2>/dev/null | od -An -tx1 -v 2>/dev/null | tr -d ' \n')
  [ ${#raw} -eq 64 ] || return 1
  printf '302a300506032b6570032100%s' "$raw"
}

verify_openssl() { # sums sig pubkey
  local sums=$1 sig=$2 pub=$3 der sumspem sigbin
  have openssl || return 1
  case "$(openssl version 2>/dev/null)" in
    "OpenSSL 1."|"OpenSSL 0."*) return 1 ;; # Ed25519 needs 1.1.1+; macOS LibreSSL falls back to perl
  esac
  der=$(pubkey_der_hex "$pub") || return 1
  hex_to_bin "$der" >"$TMP/pub.der" || return 1
  {
    printf -- '-----BEGIN PUBLIC KEY-----\n'
    openssl base64 -A -in "$TMP/pub.der" 2>/dev/null
    printf '\n-----END PUBLIC KEY-----\n'
  } >"$TMP/pub.pem" || return 1
  sumspem="$sums"
  sigbin="$TMP/sig.bin"
  openssl base64 -d -A -in "$sig" -out "$sigbin" 2>/dev/null || return 1
  openssl pkeyutl -verify -pubin -inkey "$TMP/pub.pem" -rawin -in "$sumspem" -sigfile "$sigbin" >>"$LOG" 2>&1
}

verify_perl() { # sums sig pubkey — portable fallback (macOS ships perl 5, Linux usually does too)
  local sums=$1 sig=$2 pub=$3
  have perl || return 1
  perl - "$pub" "$sums" "$sig" >>"$LOG" 2>&1 <<'PERL'
use strict;
use warnings;
use Digest::SHA qw(sha512);
use Math::BigInt;
use MIME::Base64 qw(decode_base64);

my ($pub_b64, $msgfile, $sigfile) = @ARGV;
$pub_b64 =~ tr{-_}{+/};
$pub_b64 .= '=' x ((4 - length($pub_b64) % 4) % 4);
my $pub = decode_base64($pub_b64);
die "public key is not 32 bytes\n" unless length($pub) == 32;
open(my $mf, '<:raw', $msgfile) or die "open $msgfile: $!\n";
my $msg = do { local $/; <$mf> };
close $mf;
open(my $sf, '<:raw', $sigfile) or die "open $sigfile: $!\n";
my $sig_b64 = do { local $/; <$sf> };
close $sf;
$sig_b64 =~ s/\s+//g;
my $sig = decode_base64($sig_b64);
die "signature is not 64 bytes\n" unless length($sig) == 64;

my $p = Math::BigInt->new(2)->bpow(255)->bsub(19);
my $L = Math::BigInt->new(2)->bpow(252)
      ->badd(Math::BigInt->new('27742317777372353535851937790883648493'));

sub modp { my $x = shift; my $r = $x->copy->bmod($p); $r->badd($p) if $r->is_neg; $r }
sub mulp { my ($a, $b) = @_; modp($a->copy->bmul($b)) }
sub addp { my ($a, $b) = @_; modp($a->copy->badd($b)) }
sub subp { my ($a, $b) = @_; modp($a->copy->bsub($b)) }
sub invp { my $a = shift; modp($a->copy->bmodpow($p->copy->bsub(2), $p)) }
sub from_le {
  my $s = shift;
  my $n = Math::BigInt->new(0);
  my $m = Math::BigInt->new(1);
  for my $b (unpack('C*', $s)) {
    $n->badd($m->copy->bmul($b)) if $b;
    $m->bmul(256);
  }
  return $n;
}

my $d = modp(Math::BigInt->new(-121665)->bmul(invp(Math::BigInt->new(121666))));
my $d2 = mulp($d, Math::BigInt->new(2));
my $exp4 = $p->copy->bsub(1)->bdiv(4);
my $sqrt_m1 = Math::BigInt->new(2)->bmodpow($exp4, $p);

sub recover_x { # y, sign bit -> x or undef
  my ($y, $sign) = @_;
  return undef if $y->bcmp($p) >= 0;
  my $yy = mulp($y, $y);
  my $u = subp($yy, Math::BigInt->new(1));
  my $v = addp(mulp($d, $yy), Math::BigInt->new(1));
  my $x2 = mulp($u, invp($v));
  if ($x2->is_zero) { return $sign ? undef : Math::BigInt->new(0); }
  my $exp8 = $p->copy->badd(3)->bdiv(8);
  my $x = $x2->copy->bmodpow($exp8, $p);
  if (!modp($x->copy->bmul($x)->bsub($x2))->is_zero) { $x = mulp($x, $sqrt_m1); }
  return undef unless modp($x->copy->bmul($x)->bsub($x2))->is_zero;
  my $odd = $x->is_odd ? 1 : 0;
  $x = subp($p, $x) if $odd != $sign;
  return $x;
}

sub decompress { # 32 bytes -> [X, Y, Z, T] or undef
  my $bytes = shift;
  return undef unless length($bytes) == 32;
  my $sign = (ord(substr($bytes, 31, 1)) >> 7) & 1;
  my $copy = $bytes;
  substr($copy, 31, 1) = chr(ord(substr($copy, 31, 1)) & 0x7f);
  my $y = from_le($copy);
  my $x = recover_x($y, $sign);
  return undef unless defined $x;
  return [$x, $y, Math::BigInt->new(1), mulp($x, $y)];
}

sub padd {
  my ($P, $Q) = @_;
  my ($x1, $y1, $z1, $t1) = @$P;
  my ($x2, $y2, $z2, $t2) = @$Q;
  my $a = mulp(subp($y1, $x1), subp($y2, $x2));
  my $b = mulp(addp($y1, $x1), addp($y2, $x2));
  my $c = mulp($t1, mulp($d2, $t2));
  my $dd = mulp($z1, mulp($z2, Math::BigInt->new(2)));
  my $e = subp($b, $a);
  my $f = subp($dd, $c);
  my $g = addp($dd, $c);
  my $h = addp($b, $a);
  return [mulp($e, $f), mulp($g, $h), mulp($f, $g), mulp($e, $h)];
}

sub smul {
  my ($k, $P) = @_;
  my $q = [Math::BigInt->new(0), Math::BigInt->new(1), Math::BigInt->new(1), Math::BigInt->new(0)];
  my $bits = $k->as_bin();
  $bits =~ s/^0b//;
  for my $bit (split //, $bits) {
    $q = padd($q, $q);
    $q = padd($q, $P) if $bit eq '1';
  }
  return $q;
}

sub peq {
  my ($P, $Q) = @_;
  return 0 unless modp($P->[0]->copy->bmul($Q->[2])->bsub($Q->[0]->copy->bmul($P->[2])))->is_zero;
  return 0 unless modp($P->[1]->copy->bmul($Q->[2])->bsub($Q->[1]->copy->bmul($P->[2])))->is_zero;
  return 1;
}

my $gy = modp(Math::BigInt->new(4)->bmul(invp(Math::BigInt->new(5))));
my $gx = recover_x($gy, 0);
die "base point\n" unless defined $gx;
my $G = [$gx, $gy, Math::BigInt->new(1), mulp($gx, $gy)];

my $A = decompress($pub) or die "public key is not a point\n";
my $rb = substr($sig, 0, 32);
my $R = decompress($rb) or die "signature R is not a point\n";
my $S = from_le(substr($sig, 32, 32));
die "signature S is out of range\n" if $S->bcmp($L) >= 0;
my $h = from_le(sha512($rb . $pub . $msg))->bmod($L);
my $sB = smul($S, $G);
my $rhs = padd($R, smul($h, $A));
exit(peq($sB, $rhs) ? 0 : 3);
PERL
}

verify_signature() { # sums sig
  local sums=$1 sig=$2 pub=$RELEASE_PUBKEY mode
  if [ -n "${QZ_TEST_RELEASE_PUBKEY:-}" ]; then
    # 测试专用覆盖：必须显式打开闸门，避免生产里被环境变量悄悄换掉信任根。
    [ "${QZ_ALLOW_TEST_PUBKEY:-0}" = 1 ] \
      || die "QZ_TEST_RELEASE_PUBKEY is for tests only; set QZ_ALLOW_TEST_PUBKEY=1 to use it"
    pub=$QZ_TEST_RELEASE_PUBKEY
  fi
  mode=${QZ_VERIFIER:-auto}
  case "$mode" in
    openssl) verify_openssl "$sums" "$sig" "$pub" ;;
    perl) verify_perl "$sums" "$sig" "$pub" ;;
    *) verify_openssl "$sums" "$sig" "$pub" || verify_perl "$sums" "$sig" "$pub" ;;
  esac
}

sums_hash() { # sums asset tag -> hex, fails when the commit line or the asset is missing
  awk -v asset="$2" -v tag="$3" '
    $1 == "commit" { if (length($2) == 40 && $2 ~ /^[0-9a-f]+$/ && $3 == tag) found = 1; next }
    $2 == asset && length($1) == 64 && $1 ~ /^[0-9a-f]+$/ { print $1; hit = 1 }
    END { if (!found || !hit) exit 1 }' "$1"
}

# ---------------------------------------------------------------- download + verify
fetch_release() {
  local base expected got
  for base in $(release_bases); do
    note "source: $base"
    rm -f "$TMP/SHA256SUMS" "$TMP/SHA256SUMS.sig" "$TMP/$ASSET"
    if ! fetch_file "$base/SHA256SUMS" "$TMP/SHA256SUMS" 60 || ! fetch_file "$base/SHA256SUMS.sig" "$TMP/SHA256SUMS.sig" 60; then
      warn "could not download the signed manifest from $base"
      continue
    fi
    if ! verify_signature "$TMP/SHA256SUMS" "$TMP/SHA256SUMS.sig"; then
      warn "SHA256SUMS signature verification failed for $base"
      continue
    fi
    if ! expected=$(sums_hash "$TMP/SHA256SUMS" "$ASSET" "$TAG"); then
      warn "$base/SHA256SUMS has no signed entry for $ASSET at $TAG"
      continue
    fi
    if ! fetch_large "$base/$ASSET" "$TMP/$ASSET"; then
      warn "could not download $ASSET from $base"
      continue
    fi
    got=$(sha256_of "$TMP/$ASSET") || die "no sha256 tool (sha256sum / shasum / openssl)"
    if [ "$got" != "$expected" ]; then
      warn "$ASSET sha256 mismatch (got $got, signed $expected)"
      continue
    fi
    say "  signature and sha256 verified: $ASSET"
    return 0
  done
  return 1
}

# ---------------------------------------------------------------- install
backup_current() {
  if [ -d "$PREFIX/bin" ] && [ -n "$(ls -A "$PREFIX/bin" 2>/dev/null)" ]; then
    rm -rf "$STATE_DIR/backup"
    mkdir -p "$STATE_DIR/backup"
    cp -R "$PREFIX/bin" "$STATE_DIR/backup/bin" || die "could not back up $PREFIX/bin"
    if [ -f "$STATE_DIR/installed-version" ]; then
      cp "$STATE_DIR/installed-version" "$STATE_DIR/backup/installed-version" 2>/dev/null || true
    fi
    say "  previous version kept aside for rollback"
  fi
}

restore_backup() {
  if [ -d "$STATE_DIR/backup/bin" ]; then
    rm -rf "$PREFIX/bin"
    mkdir -p "$(dirname "$PREFIX/bin")"
    cp -R "$STATE_DIR/backup/bin" "$PREFIX/bin" || return 1
    if [ -f "$STATE_DIR/backup/installed-version" ]; then
      cp "$STATE_DIR/backup/installed-version" "$STATE_DIR/installed-version" 2>/dev/null || true
    fi
    ROLLED_BACK=1
  fi
}

install_binaries() {
  local stage=$1 f
  mkdir -p "$PREFIX/bin" || die "could not create $PREFIX/bin"
  for f in "$stage"/bin/*; do
    [ -f "$f" ] || continue
    # 先写到同目录的临时名，再改名换上：正在运行的旧守护进程不挡升级（直接覆盖会 Text file busy）。
    local name tmp
    name=$(basename "$f")
    tmp="$PREFIX/bin/.$name.new.$$"
    cp "$f" "$tmp" || die "could not install $name"
    chmod 0755 "$tmp" || die "could not chmod $name"
    mv -f "$tmp" "$PREFIX/bin/$name" || { rm -f "$tmp"; die "could not install $name"; }
  done
  # Web 控制台随包安装：bin/web 与 quetzalcoatld 同目录，守护进程零环境变量即可托管。
  if [ -d "$stage/bin/web" ]; then
    rm -rf "$PREFIX/bin/web"
    cp -R "$stage/bin/web" "$PREFIX/bin/web" || die "could not install bin/web"
  fi
  [ -x "$PREFIX/bin/qz" ] || die "the archive does not contain bin/qz"
}

# 首次安装健康检查失败时，只撤掉这次拷进去的文件；不碰用户原有的其它文件。
remove_installed_binaries() {
  local stage=$1 f
  for f in "$stage"/bin/*; do
    [ -f "$f" ] || continue
    rm -f "$PREFIX/bin/$(basename "$f")" 2>/dev/null || true
  done
  [ -d "$stage/bin/web" ] && rm -rf "$PREFIX/bin/web" 2>/dev/null
  rmdir "$PREFIX/bin" 2>/dev/null || true
}

# A daemon started outside the service (an older `qz up`) keeps the spine lock, so the
# service's new binary cannot start and the old version keeps running. Ask it to stop first.
stop_stray_daemon() {
  QUETZALCOATL_HOME="$QZ_HOME" "$PREFIX/bin/qz" down >>"$LOG" 2>&1 || true
}

# systemd 对 % 做 specifier 展开，路径与 home 即使在引号里也必须转义。
systemd_escape() {
  local v="$1"
  v=${v//\\/\\\\}
  v=${v//\"/\\\"}
  v=${v//%/%%}
  printf '%s' "$v"
}

write_service_linux() {
  local unit="$CONFIG_DIR/systemd/user/quetzalcoatld.service"
  mkdir -p "$(dirname "$unit")" || return 1
  {
    printf '[Unit]\n'
    printf 'Description=Quetzalcoatl spine daemon (quetzalcoatld)\n'
    printf 'Documentation=%s/docs/reference/release-signing\n' "$SITE"
    printf 'After=network-online.target\n\n'
    printf '[Service]\n'
    printf 'Type=simple\n'
    printf 'ExecStart="%s"\n' "$(systemd_escape "$PREFIX/bin/quetzalcoatld")"
    printf 'Environment="QUETZALCOATL_HOME=%s"\n' "$(systemd_escape "$QZ_HOME")"
    printf 'Restart=on-failure\n'
    printf 'RestartSec=3\n\n'
    printf '[Install]\n'
    printf 'WantedBy=default.target\n'
  } >"$unit" || return 1
  # 托盘是独立的桌面用户服务；无桌面会话时由 ConditionEnvironment 跳过，不影响守护进程。
  if [ -x "$PREFIX/bin/quetzalcoatl-tray" ]; then
    local tray_unit="$CONFIG_DIR/systemd/user/quetzalcoatl-tray.service"
    {
      printf '[Unit]\n'
      printf 'Description=Quetzalcoatl native system tray\n'
      printf 'ConditionEnvironment=DBUS_SESSION_BUS_ADDRESS\n\n'
      printf '[Service]\n'
      printf 'ExecStart="%s"\n' "$(systemd_escape "$PREFIX/bin/quetzalcoatl-tray")"
      printf 'Environment="QUETZALCOATL_HOME=%s"\n' "$(systemd_escape "$QZ_HOME")"
      printf 'Restart=on-failure\nRestartSec=5\n\n'
      printf '[Install]\nWantedBy=default.target\n'
    } >"$tray_unit" || return 1
  fi
  say "  systemd user unit: $unit"
  if [ "${QZ_SKIP_SERVICE:-0}" = 1 ]; then
    note "QZ_SKIP_SERVICE=1: not calling systemctl"
    return 0
  fi
  if have systemctl && systemctl --user daemon-reload >>"$LOG" 2>&1; then
    stop_stray_daemon
    systemctl --user enable quetzalcoatld.service >>"$LOG" 2>&1 && systemctl --user restart quetzalcoatld.service >>"$LOG" 2>&1 \
      || warn "could not start quetzalcoatld.service; run: systemctl --user enable --now quetzalcoatld"
    if [ -f "$CONFIG_DIR/systemd/user/quetzalcoatl-tray.service" ]; then
      systemctl --user enable --now quetzalcoatl-tray.service >>"$LOG" 2>&1 \
        || note "tray skipped until a desktop session is available"
    fi
  else
    # 没有用户 systemd 时也必须把守护进程拉起来，不能假装安装完成。
    if QZ_NO_USER_SERVICE=1 QUETZALCOATL_HOME="$QZ_HOME" "$PREFIX/bin/qz" up >>"$LOG" 2>&1; then
      note "no user systemd; started the daemon directly for this session"
    else
      die "could not start quetzalcoatld; see $LOG"
    fi
  fi
}

write_desktop_entry() {
  [ "$NO_DESKTOP" = 1 ] && { note "--no-desktop: no desktop entry"; return 0; }
  [ -x "$PREFIX/bin/quetzalcoatl-desktop" ] || return 0
  local app="$HOME/.local/share/applications/quetzalcoatl.desktop"
  mkdir -p "$(dirname "$app")" || return 1
  {
    printf '[Desktop Entry]\nType=Application\nName=Quetzalcoatl\n'
    printf 'Comment=A sovereign, spine-backed agent body\n'
    printf 'Exec=%s/bin/quetzalcoatl-desktop\n' "$PREFIX"
    printf 'Terminal=false\nCategories=Utility;\n'
  } >"$app" || return 1
  say "  desktop entry: $app"
}

health_check() {
  local out rc pid watcher
  [ -x "$PREFIX/bin/qz" ] || return 1
  out="$TMP/health.out"
  "$PREFIX/bin/qz" --version >"$out" 2>>"$LOG" &
  pid=$!
  ( sleep 30; kill "$pid" 2>/dev/null ) >/dev/null 2>&1 &
  watcher=$!
  wait "$pid"
  rc=$?
  kill "$watcher" 2>/dev/null
  wait "$watcher" 2>/dev/null
  [ $rc -eq 0 ] || return 1
  # 精确版本令牌：允许 `qz 2.0.0` / `qz (Quetzalcoatl CLI) 2.0.0` / `v2.0.0`，
  # 但 `2.0.0-alpha.1` 不得冒充 `2.0.0`（发布 tag 与二进制必须完全一致）。
  local esc
  esc=$(printf '%s' "$VERSION" | sed 's/[.]/\\./g')
  grep -Eq "(^|[^0-9A-Za-z.+-])v?${esc}([^0-9A-Za-z.+-]|$)" "$out" || return 1
  return 0
}

# Attach to the hosts already on this machine (Claude Code). Installing IS attaching: there is
# no "installed but not in use yet" state. A missing or signed-out host is not an install
# failure - the user gets one line telling them what to run later.
ATTACHED=0
connect_hosts() {
  if [ "${QZ_SKIP_CONNECT:-0}" = 1 ]; then
    note "QZ_SKIP_CONNECT=1: not attaching to hosts"
    return 0
  fi
  if QUETZALCOATL_HOME="$QZ_HOME" "$PREFIX/bin/qz" connect >>"$LOG" 2>&1; then
    ATTACHED=1
  fi
  return 0
}

do_install() {
  VERSION=${VERSION#v}
  case "$VERSION" in
    *[!0-9A-Za-z.-]*|"") die "invalid version: $VERSION" ;;
  esac
  case "$VERSION" in
    [0-9]*) : ;;
    *) die "invalid version: $VERSION" ;;
  esac
  TAG="v$VERSION"
  ASSET="$BRAND-$VERSION-$OS-$ARCH.tar.gz"
  require_tools

  say ""
  say "Quetzalcoatl installer"
  say "  version  $VERSION"
  say "  platform $OS $ARCH"
  say "  prefix   $PREFIX"
  say "  home     $QZ_HOME"
  say ""

  TMP=$(mktemp -d "${TMPDIR:-/tmp}/quetzalcoatl.XXXXXX") || die "could not create a temp dir"
  LOG="$TMP/install.log"

  say "Downloading the signed release"
  fetch_release || die "no trusted source could provide $ASSET"
  say ""

  mkdir -p "$TMP/stage" || die "could not create $TMP/stage"
  tar -xzf "$TMP/$ASSET" -C "$TMP/stage" >>"$LOG" 2>&1 || die "could not extract $ASSET"
  [ -f "$TMP/stage/bin/qz" ] || die "unexpected archive layout: bin/qz missing"

  local fresh=1
  if [ -d "$PREFIX/bin" ] && [ -n "$(ls -A "$PREFIX/bin" 2>/dev/null)" ]; then fresh=0; fi
  backup_current
  install_binaries "$TMP/stage"
  if ! health_check; then
    if [ -d "$STATE_DIR/backup/bin" ]; then
      warn "the new version did not pass its health check; rolling back"
      restore_backup || die "health check failed and the rollback failed too; your previous binaries were not replaced safely"
      say "  rolled back to the previous version"
      die "quetzalcoatl $VERSION failed its health check (qz --version); the previous version was restored"
    fi
    remove_installed_binaries "$TMP/stage"
    if [ "$fresh" = 1 ]; then
      die "quetzalcoatl $VERSION failed its health check (qz --version); this first install was removed and nothing is active"
    fi
    die "quetzalcoatl $VERSION failed its health check (qz --version); the files this run wrote were removed"
  fi

  mkdir -p "$STATE_DIR" || die "could not create $STATE_DIR"
  mkdir -p "$QZ_HOME" 2>/dev/null && chmod 700 "$QZ_HOME" 2>/dev/null || true
  printf '%s\n' "$VERSION" >"$STATE_DIR/installed-version"
  write_service_linux
  write_desktop_entry
  connect_hosts

  say ""
  say "Quetzalcoatl $VERSION installed."
  case ":$PATH:" in
    *":$PREFIX/bin:"*) : ;;
    *) say "Add $PREFIX/bin to PATH." ;;
  esac
  if [ "$ATTACHED" = 1 ]; then
    say "Attached to the hosts on this machine (Claude Code, Codex, OpenCode, DeepSeek Harness). Open one as you always do: he is there."
    say "  detach any time: qz connect --undo"
  else
    say "No host attached yet. Install and sign in to Claude Code, Codex, OpenCode or DeepSeek Harness, then run: qz connect"
  fi
  say "Start the daemon if it is not running: qz up      Check every step: qz doctor"
  say "Docs: $SITE/docs/start/install"
}

# ---------------------------------------------------------------- uninstall
# 把路径规范化：解析符号链接、去掉尾部斜杠与 `.`/`..`；路径还不存在时解析最近的存在祖先。
canonical_target() {
  local p=$1 parent base
  if [ -d "$p" ]; then
    ( cd -P -- "$p" 2>/dev/null && pwd -P )
    return $?
  fi
  parent=$(dirname -- "$p")
  base=$(basename -- "$p")
  [ "$parent" = "$p" ] && return 1
  parent=$(canonical_target "$parent") || return 1
  case "$parent" in
    /) printf '/%s\n' "$base" ;;
    *) printf '%s/%s\n' "$parent" "$base" ;;
  esac
}

# --purge 的安全闸门：拒绝空路径、根、$HOME 本身、$HOME 的祖先，以及任何符号链接。
purge_guard() {
  local target=$1 canon home_canon
  [ -n "$target" ] || die "refusing to purge an empty path"
  [ -L "$target" ] && die "refusing to purge $target: it is a symlink"
  canon=$(canonical_target "$target") || die "cannot resolve $target"
  home_canon=$(canonical_target "$HOME") || die "cannot resolve HOME"
  case "$canon" in
    ""|"/") die "refusing to purge $canon" ;;
  esac
  [ "$canon" = "$home_canon" ] && die "refusing to purge $target: it resolves to your home directory"
  case "$home_canon/" in
    "$canon"/*) die "refusing to purge $target: it is an ancestor of your home directory" ;;
  esac
  PURGE_TARGET=$canon
}

do_uninstall() {
  local unit="$CONFIG_DIR/systemd/user/quetzalcoatld.service"
  say "Removing Quetzalcoatl"

  if [ "${QZ_SKIP_SERVICE:-0}" != 1 ] && have systemctl; then
    systemctl --user disable --now quetzalcoatld.service quetzalcoatl-tray.service >>"${LOG:-/dev/null}" 2>&1 || true
  fi
  # Detach from the hosts first, while qz is still there to do it: nothing of ours may stay
  # behind in the user's host configuration.
  if [ "${QZ_SKIP_CONNECT:-0}" != 1 ] && [ -x "$PREFIX/bin/qz" ]; then
    QUETZALCOATL_HOME="$QZ_HOME" "$PREFIX/bin/qz" connect --undo >>"${LOG:-/dev/null}" 2>&1 || true
  fi
  rm -f "$unit" "$CONFIG_DIR/systemd/user/quetzalcoatl-tray.service" "$HOME/.local/share/applications/quetzalcoatl.desktop"
  rm -f "$PREFIX/bin/qz" "$PREFIX/bin/quetzalcoatld" "$PREFIX/bin/quetzalcoatl-sandbox-exec" "$PREFIX/bin/quetzalcoatl-desktop" "$PREFIX/bin/quetzalcoatl-tray"
  rm -rf "$PREFIX/bin/web"
  rm -rf "$STATE_DIR"
  say "  service, binaries and state removed"

  if [ "$PURGE" = 1 ]; then
    purge_guard "$QZ_HOME"
    if [ -d "$PURGE_TARGET" ]; then
      rm -rf -- "$PURGE_TARGET" || die "could not remove $PURGE_TARGET"
      say "  purged $PURGE_TARGET (spine, memory, settings)"
    else
      note "$QZ_HOME does not exist"
    fi
  else
    say "  kept $QZ_HOME (add --purge to remove your spine, memory and settings)"
  fi
}

main() {
  parse_args "$@"
  detect_platform
  if [ "$PRINT_PLATFORM" = 1 ]; then
    printf '%s %s\n' "$OS" "$ARCH"
    return 0
  fi
  resolve_paths
  if [ "$MODE" = uninstall ]; then
    TMP=$(mktemp -d "${TMPDIR:-/tmp}/quetzalcoatl.XXXXXX") || die "could not create a temp dir"
    LOG="$TMP/uninstall.log"
    do_uninstall
    return 0
  fi
  resolve_version
  do_install
}

main "$@"
