#!/bin/sh
set -eu

fail() {
    printf 'alunan: %s\n' "$*" >&2
    exit 1
}

install_alunan() {
    [ "$#" -le 1 ] || fail 'usage: sh install.sh [latest|vX.Y.Z]'
    version=${1-${ALUNAN_VERSION:-latest}}
    releases=https://github.com/roberts-pumpurs/alunan/releases
    case "$version" in
        latest) url=$releases/latest/download ;;
        *[!v0-9.]*) fail "invalid release tag: $version" ;;
        *)
            printf '%s\n' "$version" | grep -Eq '^v[0-9]+\.[0-9]+\.[0-9]+$' ||
                fail 'expected a release tag such as v0.1.0'
            url=$releases/download/$version
            ;;
    esac

    [ "$(uname -s)" = Darwin ] && [ "$(uname -m)" = arm64 ] ||
        fail 'expected macOS 27 or later in a native Apple silicon shell'
    macos=$(sw_vers -productVersion)
    [ "${macos%%.*}" -ge 27 ] || fail "expected macOS 27 or later, found $macos"
    if ! xcrun --find clang >/dev/null 2>&1 ||
        ! xcrun --find ld >/dev/null 2>&1 ||
        ! xcrun --sdk macosx --show-sdk-path >/dev/null 2>&1; then
        fail 'Alunan needs the Apple Command Line Tools and macOS SDK. Run xcode-select --install'
    fi

    bin=${HOME:?}/.local/bin
    command_path=$bin/alunan
    store=$HOME/.local/share/alunan/releases
    if [ -L "$command_path" ]; then
        case "$(readlink "$command_path")" in
            "$store"/*/bin/alunan) ;;
            *) fail "refusing to replace unrelated link $command_path" ;;
        esac
    elif [ -e "$command_path" ]; then
        fail "refusing to replace $command_path"
    fi

    mkdir -p "$store" "$bin"
    work=$(mktemp -d "$store/.install.XXXXXXXX")
    pending=
    trap 'rm -rf "$work" "$pending"' EXIT
    trap 'exit 1' HUP INT TERM
    name=alunan-arm64-macos
    archive=$name.tar.gz
    for file in "$archive" "$archive.sha256"; do
        if [ -n "${ALUNAN_DIST_DIR:-}" ]; then
            cp "$ALUNAN_DIST_DIR/$file" "$work/$file"
        else
            curl -fsSL --proto '=https' -o "$work/$file" "$url/$file"
        fi
    done

    # Compare the packager's entire record, including the archive name.
    cd "$work"
    shasum -a 256 "$archive" > actual
    cmp -s actual "$archive.sha256" || fail "SHA-256 mismatch for $archive"
    read -r digest _ < actual
    release=$store/$digest
    tar -xzf "$archive" "$name"
    for tool in bin/alunan libexec/alunan/alunan-opt libexec/alunan/mlir-translate \
        libexec/alunan/llvm-link libexec/alunan/opt libexec/alunan/llc; do
        [ -f "$name/$tool" ] && [ -x "$name/$tool" ] || fail "missing executable $tool"
        if [ -d "$release" ]; then
            if [ ! -x "$release/$tool" ] || ! cmp -s "$name/$tool" "$release/$tool"; then
                fail "installed executable differs from release: $release/$tool"
            fi
        fi
    done

    if [ ! -d "$release" ]; then
        mv "$name" "$digest"
        mv "$digest" "$store/"
    fi

    # Rename on the same filesystem even if ~/.local/bin is a separate mount.
    pending=$(mktemp -d "$bin/.alunan.XXXXXXXX")
    ln -s "$release/bin/alunan" "$pending/alunan"
    mv -f "$pending/alunan" "$command_path"
    printf 'Installed %s -> %s/bin/alunan\n' "$command_path" "$release"
    case ":$PATH:" in
        *":$bin:"*) ;;
        *) printf '%s\n' "Add this line to your shell profile: export PATH=\"\$HOME/.local/bin:\$PATH\"" ;;
    esac
}

install_alunan "$@"
