#!/bin/sh
# Installs CodeMozo on macOS and Linux.
#
#   curl -fsSL https://raw.githubusercontent.com/attentions-ai/CodeMozo/main/install.sh | sh
#
# It finds the built binary for this computer in the newest release, checks the download against
# the release's SHA256SUMS, and puts `codemozo` in ~/.local/bin. It says what it will do before it
# does it. It never asks for a password and never uses sudo.
#
# Two settings, both optional:
#   CODEMOZO_VERSION   a version to install, as 0.1.3, in place of the newest
#   CODEMOZO_INSTALL   the folder to put the program in, in place of ~/.local/bin
#
# On Windows use install.ps1.

set -eu

repo="attentions-ai/CodeMozo"

say() {
    printf '%s\n' "$*"
}

fail() {
    printf 'install.sh: %s\n' "$*" >&2
    exit 1
}

need() {
    command -v "$1" >/dev/null 2>&1 || fail "this needs the program $1, and it is not on this computer"
}

# The checksum of a file
sum_of() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | awk '{ print $1 }'
    elif command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$1" | awk '{ print $1 }'
    else
        fail "this needs sha256sum or shasum to check the download, and neither is on this computer"
    fi
}

# All of it is in one function, which is called on the last line. So a script that arrives only in
# part runs nothing.
main() {
    need curl
    need tar
    need uname
    need mktemp
    need awk

    case "$(uname -s)" in
        Darwin) system="apple-darwin" ;;
        Linux) system="unknown-linux-gnu" ;;
        *) fail "there is no built binary for $(uname -s). On Windows use install.ps1. Or build it from source: https://github.com/$repo#quick-start" ;;
    esac
    case "$(uname -m)" in
        x86_64 | amd64) chip="x86_64" ;;
        arm64 | aarch64) chip="aarch64" ;;
        *) fail "there is no built binary for the chip $(uname -m). Build it from source: https://github.com/$repo#quick-start" ;;
    esac
    target="$chip-$system"

    # The Linux binaries need glibc. Alpine and others have musl in its place.
    if [ "$system" = "unknown-linux-gnu" ] && command -v ldd >/dev/null 2>&1 && ldd --version 2>&1 | grep -qi musl; then
        fail "the built binary needs glibc, and this Linux has musl. Build it from source: https://github.com/$repo#quick-start"
    fi

    version="${CODEMOZO_VERSION:-}"
    if [ -z "$version" ]; then
        # The page of the newest release sends on to the page of its tag, as .../releases/tag/v0.1.3
        newest="$(curl -fsSL -o /dev/null -w '%{url_effective}' "https://github.com/$repo/releases/latest")" ||
            fail "cannot reach github.com to find the newest version"
        version="${newest##*/}"
    fi
    version="${version#v}"
    case "$version" in
        "" | *[!0-9A-Za-z.+-]*) fail "'$version' is not a version. Say one as CODEMOZO_VERSION=0.1.3" ;;
    esac

    folder="${CODEMOZO_INSTALL:-$HOME/.local/bin}"
    name="codemozo-$version-$target"
    from="https://github.com/$repo/releases/download/v$version"

    say "CodeMozo $version for $target"
    say "  download  $from/$name.tar.gz"
    say "  install   $folder/codemozo"

    work="$(mktemp -d)"
    trap 'rm -rf "$work"' EXIT

    curl -fsSL -o "$work/$name.tar.gz" "$from/$name.tar.gz" ||
        fail "cannot download $from/$name.tar.gz. The releases are at https://github.com/$repo/releases"
    curl -fsSL -o "$work/SHA256SUMS" "$from/SHA256SUMS" ||
        fail "cannot download $from/SHA256SUMS, so the download cannot be checked. Nothing was installed"

    wanted="$(awk -v file="$name.tar.gz" '$2 == file { print $1 }' "$work/SHA256SUMS")"
    [ -n "$wanted" ] || fail "SHA256SUMS does not name $name.tar.gz, so the download cannot be checked. Nothing was installed"
    [ "$(sum_of "$work/$name.tar.gz")" = "$wanted" ] ||
        fail "the download does not match its checksum. Nothing was installed"

    tar -xzf "$work/$name.tar.gz" -C "$work"
    [ -f "$work/$name/codemozo" ] || fail "the archive does not hold the program. Nothing was installed"

    mkdir -p "$folder"
    # Written beside the old program and then moved over it, so that there is never half a program.
    cp "$work/$name/codemozo" "$folder/.codemozo.new.$$"
    chmod 755 "$folder/.codemozo.new.$$"
    mv -f "$folder/.codemozo.new.$$" "$folder/codemozo"

    said="$("$folder/codemozo" --version)" || fail "$folder/codemozo is there but does not start"
    say "Installed $said."

    case ":$PATH:" in
        *":$folder:"*) ;;
        *)
            say ""
            say "$folder is not on your PATH. Add this line to the file that your shell reads when it"
            say "starts, as ~/.zshrc or ~/.bashrc, and open a new terminal:"
            say ""
            say "  export PATH=\"$folder:\$PATH\""
            ;;
    esac

    say ""
    say "Next:"
    say "  codemozo index ~/code     # map the folder that holds your repositories"
    say "  codemozo install          # set up Claude Code and Codex"
}

main "$@"
