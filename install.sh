#!/bin/sh
set -eu

REPO="jeigisolutions/shk"
INSTALL_DIR="${SHK_INSTALL_DIR:-$HOME/.local/bin}"
VERSION="${SHK_VERSION:-latest}"

error() {
    printf 'shk install: %s\n' "$*" >&2
    exit 1
}

detect_os() {
    case "$(uname -s)" in
        Linux*)               OS="linux" ;;
        Darwin*)              OS="darwin" ;;
        CYGWIN*|MINGW*|MSYS*) OS="windows" ;;
        *)                    error "Unsupported operating system: $(uname -s)" ;;
    esac
}

detect_arch() {
    case "$(uname -m)" in
        x86_64|amd64)  ARCH="x86_64" ;;
        arm64|aarch64) ARCH="aarch64" ;;
        *)             error "Unsupported architecture: $(uname -m)" ;;
    esac
}

resolve_target() {
    case "${OS}-${ARCH}" in
        darwin-aarch64)  TARGET="aarch64-apple-darwin"; EXT="tar.gz" ;;
        darwin-x86_64)   TARGET="x86_64-apple-darwin"; EXT="tar.gz" ;;
        linux-x86_64)    TARGET="x86_64-unknown-linux-gnu"; EXT="tar.gz" ;;
        linux-aarch64)   TARGET="aarch64-unknown-linux-gnu"; EXT="tar.gz" ;;
        windows-x86_64)  TARGET="x86_64-pc-windows-msvc"; EXT="zip" ;;
        *)               error "No pre-built binary for ${OS}/${ARCH}. Build from source with: cargo install --git https://github.com/${REPO}.git" ;;
    esac
}

install_from_release() {
    ARTIFACT="shk-${TARGET}.${EXT}"
    if [ "$VERSION" = "latest" ]; then
        URL="https://github.com/${REPO}/releases/latest/download/${ARTIFACT}"
    else
        URL="https://github.com/${REPO}/releases/download/${VERSION}/${ARTIFACT}"
    fi

    TMP_DIR="$(mktemp -d)"
    trap 'rm -rf "$TMP_DIR"' EXIT

    printf 'Downloading %s (%s)...\n' "$ARTIFACT" "$VERSION"
    if command -v curl >/dev/null 2>&1; then
        curl -fsSL "$URL" -o "${TMP_DIR}/${ARTIFACT}" || return 1
    elif command -v wget >/dev/null 2>&1; then
        wget -qO "${TMP_DIR}/${ARTIFACT}" "$URL" || return 1
    else
        error "Neither curl nor wget found"
    fi

    mkdir -p "$INSTALL_DIR"
    if [ "$EXT" = "tar.gz" ]; then
        tar -xzf "${TMP_DIR}/${ARTIFACT}" -C "$TMP_DIR"
        mv "${TMP_DIR}/shk" "${INSTALL_DIR}/shk"
        chmod +x "${INSTALL_DIR}/shk"
        BIN_PATH="${INSTALL_DIR}/shk"
    else
        unzip -qo "${TMP_DIR}/${ARTIFACT}" -d "$TMP_DIR"
        mv "${TMP_DIR}/shk.exe" "${INSTALL_DIR}/shk.exe"
        BIN_PATH="${INSTALL_DIR}/shk.exe"
    fi
}

detect_os
detect_arch
resolve_target

if ! install_from_release; then
    error "Download failed (no published release yet or network unavailable). Build from source with: cargo install --git https://github.com/${REPO}.git"
fi

printf '\nInstalled %s\n' "$("$BIN_PATH" --version)"
case ":${PATH}:" in
    *":$(dirname "$BIN_PATH"):"*) ;;
    *) printf 'Add to your PATH: export PATH="%s:$PATH"\n' "$(dirname "$BIN_PATH")" ;;
esac

printf '\nNext steps:\n'
printf '  %s init          # Wire PreToolUse hooks only (recommended)\n' "$BIN_PATH"
printf '  %s init --all    # Wire hooks + optional SHK.md hygiene instructions\n' "$BIN_PATH"
