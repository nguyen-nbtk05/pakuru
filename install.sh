#!/bin/sh
set -eu

PAKURU_REPO="${PAKURU_REPO:-nguyen-nbtk05/pakuru}"
PAKURU_VERSION="${PAKURU_VERSION:-latest}"
PAKURU_INSTALL_DIR="${PAKURU_INSTALL_DIR:-$HOME/.local/bin}"

need_cmd() {
  if ! command -v "$1" >/dev/null 2>&1; then
    echo "Pakuru installer: Required command not found: $1" >&2
    exit 1
  fi
}

need_cmd curl
need_cmd tar
need_cmd uname
need_cmd mktemp

os_raw=$(uname -s)
arch_raw=$(uname -m)

case "$os_raw" in
  Linux) os_triple="unknown-linux-gnu" ;;
  Darwin) os_triple="apple-darwin" ;;
  *)
    echo "Pakuru installer: unsupported OS '$os_raw' (use cargo install or GitHub Releases)." >&2
    exit 1
    ;;
esac

case "$arch_raw" in
  x86_64|amd64) arch_triple="x86_64" ;;
  aarch64|arm64) arch_triple="aarch64" ;;
  *)
    echo "Pakuru installer: unsupported architecture '$arch_raw'." >&2
    exit 1
    ;;
esac

target="${arch_triple}-${os_triple}"

if [ "$PAKURU_VERSION" = "latest" ]; then
  latest_url=$(curl -fsSL -o /dev/null -w '%{url_effective}' "https://github.com/${PAKURU_REPO}/releases/latest")
  tag=$(printf '%s' "$latest_url" | sed 's#.*/tag/##')
  if [ -z "$tag" ] || [ "$tag" = "$latest_url" ]; then
    echo "Pakuru installer: could not determine latest release tag from ${PAKURU_REPO}." >&2
    exit 1
  fi
else
  tag="$PAKURU_VERSION"
fi

archive="pakuru-${tag}-${target}.tar.gz"
base_url="https://github.com/${PAKURU_REPO}/releases/download/${tag}"

tmpdir=$(mktemp -d)
trap 'rm -rf "$tmpdir"' EXIT INT TERM

echo "Installing pakuru ${tag} (${target})..."
curl -fsSL "${base_url}/${archive}" -o "${tmpdir}/${archive}"

if curl -fsSL "${base_url}/checksums.sha256" -o "${tmpdir}/checksums.sha256" 2>/dev/null; then
  expected=$(awk -v f="$archive" '$2 == f || $2 == ("./" f) { print $1; exit }' "${tmpdir}/checksums.sha256")
  if [ -n "$expected" ]; then
    if command -v sha256sum >/dev/null 2>&1; then
      actual=$(sha256sum "${tmpdir}/${archive}" | awk '{ print $1 }')
    elif command -v shasum >/dev/null 2>&1; then
      actual=$(shasum -a 256 "${tmpdir}/${archive}" | awk '{ print $1 }')
    else
      actual=""
    fi
    if [ -n "$actual" ] && [ "$actual" != "$expected" ]; then
      echo "Pakuru installer: SHA-256 checksum mismatch for ${archive}" >&2
      exit 1
    fi
  fi
fi

tar -xzf "${tmpdir}/${archive}" -C "$tmpdir"
mkdir -p "$PAKURU_INSTALL_DIR"
install -m 755 "${tmpdir}/pakuru" "${PAKURU_INSTALL_DIR}/pakuru"

echo "✓ Installed pakuru to ${PAKURU_INSTALL_DIR}/pakuru"
case ":${PATH}:" in
  *":${PAKURU_INSTALL_DIR}:"*) ;;
  *)
    echo "Add ${PAKURU_INSTALL_DIR} to your PATH:"
    echo "  export PATH=\"${PAKURU_INSTALL_DIR}:\$PATH\""
    ;;
esac
