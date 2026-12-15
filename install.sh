#!/bin/sh
# Install hslint from GitHub Releases (macOS and Linux).
#
# Usage:
#   curl -fsSL https://raw.githubusercontent.com/rgoomar/hslint/main/install.sh | sh
#
# Options (via environment variables or flags):
#   HSLINT_INSTALL_DIR  Target directory (default: $HOME/.local/bin)
#   HSLINT_VERSION      Specific release tag, e.g. v0.2.0 (default: latest)
#   HSLINT_REPO         GitHub repository (default: rgoomar/hslint)
#   --as-hlint          Also create a `hlint` symlink pointing to `hslint`
set -eu

REPO="${HSLINT_REPO:-rgoomar/hslint}"
INSTALL_DIR="${HSLINT_INSTALL_DIR:-$HOME/.local/bin}"
VERSION="${HSLINT_VERSION:-}"
AS_HLINT=0

for arg in "$@"; do
  case "$arg" in
    --as-hlint) AS_HLINT=1 ;;
    -h|--help)
      cat <<'EOF'
Install hslint from GitHub Releases (macOS and Linux).

Usage:
  curl -fsSL https://raw.githubusercontent.com/rgoomar/hslint/main/install.sh | sh

Options (via environment variables or flags):
  HSLINT_INSTALL_DIR  Target directory (default: $HOME/.local/bin)
  HSLINT_VERSION      Specific release tag, e.g. v0.2.0 (default: latest)
  HSLINT_REPO         GitHub repository (default: rgoomar/hslint)
  --as-hlint          Also create a `hlint` symlink pointing to `hslint`
EOF
      exit 0
      ;;
    *)
      echo "Unknown option: $arg" >&2
      exit 1
      ;;
  esac
done

OS=$(uname -s)
ARCH=$(uname -m)

case "$OS" in
  Darwin)
    case "$ARCH" in
      arm64|aarch64) TARGET="aarch64-apple-darwin" ;;
      x86_64)        TARGET="x86_64-apple-darwin" ;;
      *) echo "Unsupported macOS architecture: $ARCH" >&2; exit 1 ;;
    esac
    ;;
  Linux)
    case "$ARCH" in
      x86_64|amd64)  TARGET="x86_64-unknown-linux-gnu" ;;
      aarch64|arm64) TARGET="aarch64-unknown-linux-gnu" ;;
      *) echo "Unsupported Linux architecture: $ARCH" >&2; exit 1 ;;
    esac
    ;;
  *)
    echo "Unsupported OS: $OS (build from source with cargo build --release)" >&2
    exit 1
    ;;
esac

fetch() {
  if command -v curl >/dev/null 2>&1; then
    curl -fsSL "$1"
  elif command -v wget >/dev/null 2>&1; then
    wget -qO- "$1"
  else
    echo "Neither curl nor wget found" >&2
    exit 1
  fi
}

download() {
  if command -v curl >/dev/null 2>&1; then
    curl -fsSL "$1" -o "$2"
  elif command -v wget >/dev/null 2>&1; then
    wget -q "$1" -O "$2"
  else
    echo "Neither curl nor wget found" >&2
    exit 1
  fi
}

if [ -z "$VERSION" ]; then
  VERSION=$(fetch "https://api.github.com/repos/$REPO/releases/latest" \
    | sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' \
    | head -n 1)
  if [ -z "$VERSION" ]; then
    echo "Could not determine latest release tag from https://github.com/$REPO/releases" >&2
    exit 1
  fi
fi

ARCHIVE="hslint-${VERSION}-${TARGET}.tar.gz"
BASE_URL="https://github.com/$REPO/releases/download/$VERSION"

TMP=$(mktemp -d "${TMPDIR:-/tmp}/hslint-install.XXXXXX")
trap 'rm -rf "$TMP"' EXIT

echo "Downloading $ARCHIVE..." >&2
download "$BASE_URL/$ARCHIVE" "$TMP/$ARCHIVE"

if download "$BASE_URL/SHA256SUMS.txt" "$TMP/SHA256SUMS.txt" 2>/dev/null; then
  EXPECTED=$(awk -v f="$ARCHIVE" '$2 == f || $2 == ("*" f) { print $1 }' "$TMP/SHA256SUMS.txt")
  if [ -n "$EXPECTED" ]; then
    if command -v sha256sum >/dev/null 2>&1; then
      ACTUAL=$(sha256sum "$TMP/$ARCHIVE" | awk '{ print $1 }')
    elif command -v shasum >/dev/null 2>&1; then
      ACTUAL=$(shasum -a 256 "$TMP/$ARCHIVE" | awk '{ print $1 }')
    else
      ACTUAL=""
    fi
    if [ -n "$ACTUAL" ] && [ "$ACTUAL" != "$EXPECTED" ]; then
      echo "Checksum mismatch for $ARCHIVE: expected $EXPECTED, got $ACTUAL" >&2
      exit 1
    fi
  fi
fi

tar -xzf "$TMP/$ARCHIVE" -C "$TMP"
mkdir -p "$INSTALL_DIR"
install -m 0755 "$TMP/hslint-${VERSION}-${TARGET}/hslint" "$INSTALL_DIR/hslint"

echo "Installed hslint $VERSION to $INSTALL_DIR/hslint" >&2
if [ "$AS_HLINT" -eq 1 ]; then
  ln -sf "$INSTALL_DIR/hslint" "$INSTALL_DIR/hlint"
  echo "Created symlink $INSTALL_DIR/hlint -> $INSTALL_DIR/hslint" >&2
fi

case ":$PATH:" in
  *":$INSTALL_DIR:"*) ;;
  *) echo "Note: add $INSTALL_DIR to your PATH (for example: export PATH=\"$INSTALL_DIR:\$PATH\")" >&2 ;;
esac
