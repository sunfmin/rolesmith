#!/bin/sh
# sendoff and the tap call build with a version tag and an output directory.
# The gate also builds the development version with check. Use dry-run to
# preview the formula without building.
set -eu
cd "$(dirname "$0")/.."

# Fall back to rustup's cargo when the caller's PATH lacks one.
PATH="$PATH:$HOME/.cargo/bin"
export PATH

REPO=https://github.com/sunfmin/rolesmith
TARGETS="aarch64-apple-darwin x86_64-apple-darwin"

usage() {
    echo "usage: release.sh build <vX.Y.Z> <outdir> | dry-run <vX.Y.Z> | check" >&2
    exit 2
}

require_version_tag() {
    case "$1" in
    v*[!0-9.]* | v*.*.*.*) usage ;;
    v[0-9]*.[0-9]*.[0-9]*) ;;
    *) usage ;;
    esac
}

# Name the install command for each missing build tool before calling cargo.
build_tools() {
    lacks=
    for tool in rustup cargo lipo ruby; do
        command -v "$tool" >/dev/null && continue
        case "$tool" in
        rustup | cargo) fix="curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh" ;;
        lipo) fix="xcode-select --install" ;;
        ruby) fix="brew install ruby" ;;
        esac
        printf 'release: %s is not installed:\n    %s\n' "$tool" "$fix" >&2
        lacks=yes
    done
    [ -z "$lacks" ]
}

# desc: Cargo.toml's description, the formula's desc; fails, saying why, when
# it is empty, over 80 characters, starts with the tool's name, says `binary`
# or `parses a command`, or ends with a period.
desc() {
    d=$(sed -n 's/^description = "\(.*\)"$/\1/p' Cargo.toml | head -n1)
    why=
    case "$d" in
    "") why="is empty" ;;
    [Rr]olesmith*) why="starts with the tool's name" ;;
    *[Bb]inary* | *[Pp]arses\ a\ command*) why="says 'binary' or 'parses a command'" ;;
    *.) why="ends with a period" ;;
    esac
    [ -n "$why" ] || [ "${#d}" -le 80 ] || why="is over 80 characters (${#d})"
    [ -z "$why" ] || {
        echo "release: Cargo.toml's description, the formula's desc, $why: '$d'" >&2
        return 1
    }
    echo "$d"
}

# The formula's agent-when starts with `Use when` and has at most 150 characters.
# Without the skill, print nothing.
when() {
    [ -f skills/rolesmith/SKILL.md ] || return 0
    # Count characters even when the caller's locale is C.
    LC_ALL=C.UTF-8
    w=$(sed -n '2,/^---$/s/^description: //p' skills/rolesmith/SKILL.md | head -n1)
    why=
    case "$w" in
    "Use when"*) [ "${#w}" -le 150 ] || why="is over 150 characters (${#w})" ;;
    *) why="does not begin 'Use when'" ;;
    esac
    [ -z "$why" ] || {
        echo "release: skills/rolesmith/SKILL.md's description, the formula's agent-when, $why: '$w'" >&2
        return 1
    }
    printf '%s\n' "$w"
}

# sentences: sets $desc and $agent, the formula's lines naming its audience,
# or exits 1, naming every sentence off its rule.
sentences() {
    ok=yes
    desc=$(desc) || ok=no
    w=$(when) || ok=no
    [ "$ok" = yes ] || exit 1
    # A formula whose tool ships an agent skill is one an agent reads first.
    agent=
    [ -z "$w" ] || agent="  # audience: agent
  # agent-when: $w
"
}

# formula <version>: the formula at <version>, its url and sha256 left as
# @URL@ and @SHA256@ for the tap to fill in.
formula() {
    cat <<FORMULA
class Rolesmith < Formula
$agent  desc "$desc"
  homepage "$REPO"
  url "@URL@"
  sha256 "@SHA256@"
  version "$1"
  license "MIT"

  depends_on :macos

  def install
    bin.install "rolesmith"
  end

  test do
    assert_equal "rolesmith #{version}", shell_output("#{bin}/rolesmith --version").strip
  end
end
FORMULA
}

# build <release or empty> <outdir>: the universal binary and the formula in
# <outdir>; answers (in $version) the version the binary says. An empty
# release builds the development form.
build() {
    sentences
    build_tools
    # shellcheck disable=SC2086 # the targets are words
    rustup target add $TARGETS >/dev/null 2>&1 || true
    # build.rs takes a set ROLESMITH_RELEASE, even an empty one, as the version.
    if [ -n "$1" ]; then export ROLESMITH_RELEASE="$1"; else unset ROLESMITH_RELEASE; fi
    slices=
    for target in $TARGETS; do
        cargo build --release --locked --quiet -p rolesmith --target "$target"
        slices="$slices target/$target/release/rolesmith"
    done
    mkdir -p "$2"
    # shellcheck disable=SC2086 # the slices are paths without spaces
    lipo -create -output "$2/rolesmith" $slices
    archs=$(lipo -archs "$2/rolesmith")
    [ "$archs" = "x86_64 arm64" ] || {
        echo "release: $2/rolesmith holds '$archs', not 'x86_64 arm64'" >&2
        exit 1
    }
    version=$("$2/rolesmith" --version | sed 's/^rolesmith //')
    [ -z "$1" ] || [ "$version" = "$1" ] || {
        echo "release: $2/rolesmith --version says 'rolesmith $version', not 'rolesmith $1'" >&2
        exit 1
    }
    formula "$version" >"$2/rolesmith.rb"
    ruby -c "$2/rolesmith.rb" >/dev/null
}

case "${1:-}" in
build)
    [ $# -eq 3 ] || usage
    require_version_tag "$2"
    build "${2#v}" "$3"
    echo "release: built rolesmith $version, universal, in $3"
    ;;
dry-run)
    [ $# -eq 2 ] || usage
    require_version_tag "$2"
    sentences
    formula "${2#v}"
    ;;
check)
    [ $# -eq 1 ] || usage
    DIST=${DIST:-dist}
    build "" "$DIST"
    case "$version" in
    *[!0-9a-z.+]* | *+*+*) dev=no ;;
    [0-9]*.[0-9]*.[0-9]*+[0-9]*.g[0-9a-f]*) dev=yes ;;
    *) dev=no ;;
    esac
    [ "$dev" = yes ] || {
        echo "release: $DIST/rolesmith --version says '$version', not X.Y.Z+<commits>.g<commit>[.dirty]" >&2
        exit 1
    }
    echo "release: check ok (rolesmith $version, universal, $DIST)"
    ;;
*) usage ;;
esac
