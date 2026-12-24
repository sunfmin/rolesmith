#!/bin/sh
# One version of rolesmith (ADR 0002): this repo builds it; sunfmin/homebrew-tap's
# release workflow signs, notarizes and publishes it. factorium.toml's [cut] runs
# `packaging/release.sh prepare $FACTORIUM_VERSION` as its step and `publish` as
# its wait, off the host's heavy queue, in one worktree at the base's tip, then
# factorium tags what they left at HEAD and `brew upgrade`s the formula.
#
#   release.sh build <vX.Y.Z> <outdir>
#                             build aarch64 and x86_64 with the tag's version
#                             stamped (build.rs, ROLESMITH_RELEASE; Cargo.toml
#                             is not edited), check `rolesmith --version` says
#                             it, `lipo -create` them: <outdir> holds the
#                             universal `rolesmith` and the formula
#                             `rolesmith.rb`, its url and sha256 left as @URL@
#                             and @SHA256@ for the tap to fill in, its desc
#                             Cargo.toml's description (refused, before
#                             building, when empty, over 80 characters,
#                             starting with rolesmith, saying `binary` or
#                             `parses a command`, or ending with a period),
#                             and, when the repo holds
#                             skills/rolesmith/SKILL.md, `# audience: agent`
#                             and `# agent-when: <the skill's description>`
#                             (refused, before building, unless it begins
#                             `Use when`). Signs nothing, needs no secret.
#   release.sh dry-run <vX.Y.Z>
#                             those checks, then print the formula build
#                             would write at the version; builds, fetches
#                             and publishes nothing
#   release.sh prepare <vX.Y.Z>
#                             the cut's part that uses this Mac: refuse when it
#                             lacks a tool the cut runs, naming the line that
#                             installs it; build. Tags and dispatches nothing;
#                             leaves in target/cut what it prepared
#   release.sh publish <vX.Y.Z>
#                             the cut's part that waits, builds nothing, and is
#                             refused unless prepare passed for the version in
#                             this tree at this commit: push the tag to origin,
#                             run the tap's
#                             release.yml on it and wait for that run, bounded
#                             (RELEASE_WAIT_LIMIT seconds from publish's start,
#                             default 2400; a failing gh is asked again until
#                             then, a run with a job GitHub never gave a runner
#                             and none that ran and failed is run again, and a
#                             run unfinished at the end is
#                             cancelled before the tag is taken away),
#                             printing what GitHub says of a red run's jobs, and
#                             exit 75 when only the want of a runner kept it from
#                             a green run within the limit, for factorium to cut
#                             again; then
#                             fail unless the tap's formula says the version,
#                             the archive it names downloads at its sha256,
#                             and `signed` takes the binary in it;
#                             publishes nothing from this host. On TERM it
#                             leaves the tag and its run both while that run
#                             goes on or is green, else takes the tag away
#   release.sh cut <vX.Y.Z>   prepare, then publish, the limit counted from the
#                             cut's start: a release by hand
#   release.sh signed <file>  exit 0 if the file is universal and its signature
#                             verifies, with Developer ID Application authority
#                             and a TeamIdentifier; else 1, saying why
#   release.sh check-tag <vX.Y.Z>  exit 0 if cut would take the version, 2 if not
#   release.sh check          what the gate runs: build at the development form
#                             X.Y.Z+<commits>.g<commit>[.dirty], check the
#                             formula, publish nothing. rolesmith releases macOS
#                             alone (ADR 0002), so this build is the whole check
#                             `agent-cli help release` asks of `check`
#
# The formula installs the prebuilt binary and compiles nothing, so it
# installs on a standard account with Homebrew in ~/homebrew.
# DIST names another directory than dist/.
set -eu
cd "$(dirname "$0")/.."

# A cut runs under factorium's daemon, whose PATH may lack rustup's
# ~/.cargo/bin. Put it last, so a cargo already on PATH still comes first.
PATH="$PATH:$HOME/.cargo/bin"
export PATH

REPO=https://github.com/sunfmin/rolesmith
TAP=sunfmin/homebrew-tap
# EX_TEMPFAIL, how a cut tells factorium its release host had no room
# (`factorium help factorium-toml`, [cut]).
NO_ROOM=75
TARGETS="aarch64-apple-darwin x86_64-apple-darwin"
DIST=${DIST:-dist}

usage() {
    echo "usage: release.sh build <vX.Y.Z> <outdir> | dry-run <vX.Y.Z> | prepare <vX.Y.Z> | publish <vX.Y.Z> | cut <vX.Y.Z> | signed <file> | check | check-tag <vX.Y.Z>" >&2
    exit 2
}

# check_tag <tag>: a version tag vX.Y.Z, or usage.
check_tag() {
    case "$1" in
    v*[!0-9.]* | v*..* | v.* | v*.) usage ;;
    v[0-9]*.[0-9]*.[0-9]*) ;;
    *) usage ;;
    esac
    case "$1" in v*.*.*.*) usage ;; esac
}

# tools: fails, naming each tool the cut runs that this Mac lacks and the line
# that installs it. Installs nothing.
tools() {
    lacks=
    for tool in rustup cargo lipo codesign git ruby curl gh; do
        command -v "$tool" >/dev/null && continue
        case "$tool" in
        rustup | cargo) fix="curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh" ;;
        lipo | codesign | git) fix="xcode-select --install" ;;
        *) fix="brew install $tool" ;;
        esac
        printf 'release: %s is not installed:\n    %s\n' "$tool" "$fix" >&2
        lacks=yes
    done
    [ -z "$lacks" ]
}

# universal <file>: fails, saying why, unless the file holds both slices.
universal() {
    archs=$(lipo -archs "$1") || archs=
    [ "$archs" = "x86_64 arm64" ] || {
        echo "release: $1 holds '$archs', not 'x86_64 arm64'" >&2
        return 1
    }
}

# signed <file>: fails, saying why, unless the file is universal, its signature
# verifies, and codesign names a Developer ID Application authority and a team.
signed() {
    universal "$1" || return 1
    codesign --verify --strict "$1" || {
        echo "release: $1 has no valid signature: codesign --verify --strict fails" >&2
        return 1
    }
    said=$(codesign -dv --verbose=4 "$1" 2>&1) || true
    if ! echo "$said" | grep -q '^Authority=Developer ID Application: ' ||
        ! echo "$said" | grep -Eqx 'TeamIdentifier=[A-Z0-9]{10}'; then
        echo "release: $1 is not signed with Developer ID Application: codesign -dv --verbose=4 says:" >&2
        echo "$said" | grep -E '^(Authority|TeamIdentifier|Signature)=' >&2 || true
        return 1
    fi
}

# in_time: the limit is not up.
in_time() {
    [ $(($(date +%s) - started)) -lt "$limit" ]
}

# field <name>: the value of the published formula's first line `<name> "…"`.
field() {
    sed -n "s/^ *$1 \"\(.*\)\"\$/\1/p" "$work/rolesmith.rb" | head -n1
}

# published <version>: fails, saying why, unless what Homebrew installs now is
# <version>: the tap's formula says it, and the archive the formula names is at
# its sha256 and holds a binary `signed` takes. A failing gh is asked again
# until the limit; the download ends by itself within 3 minutes or so, inside
# what factorium.toml's [cut] limit leaves after RELEASE_WAIT_LIMIT.
published() {
    until gh api "repos/$TAP/contents/Formula/rolesmith.rb" \
        -H 'Accept: application/vnd.github.raw' >"$work/rolesmith.rb"; do
        in_time || {
            echo "release: $TAP's Formula/rolesmith.rb could not be read after ${limit}s" >&2
            return 1
        }
        sleep "${RELEASE_POLL:-5}"
    done
    says=$(field version)
    [ "$says" = "$1" ] || {
        echo "release: $TAP's Formula/rolesmith.rb says version '$says', not '$1'" >&2
        return 1
    }
    url=$(field url)
    want=$(field sha256)
    curl -fsSL --retry 2 --max-time 60 -o "$work/rolesmith.tar.gz" "$url" || {
        echo "release: $url, which the formula names, cannot be downloaded" >&2
        return 1
    }
    sum=$(shasum -a 256 "$work/rolesmith.tar.gz" | cut -d' ' -f1)
    [ "$sum" = "$want" ] || {
        echo "release: $url is at sha256 $sum, not the formula's $want" >&2
        return 1
    }
    tar -xzf "$work/rolesmith.tar.gz" -C "$work" rolesmith || {
        echo "release: $url holds no rolesmith" >&2
        return 1
    }
    signed "$work/rolesmith"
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

# when: the skill's description, when the repo holds skills/rolesmith/SKILL.md,
# the skill an agent installs to use rolesmith; fails, saying why, unless it
# begins `Use when`. Without the skill, nothing.
when() {
    [ -f skills/rolesmith/SKILL.md ] || return 0
    w=$(sed -n '2,/^---$/s/^description: //p' skills/rolesmith/SKILL.md | head -n1)
    case "$w" in
    "Use when"*) echo "$w" ;;
    *)
        echo "release: skills/rolesmith/SKILL.md's description, the formula's agent-when, does not begin 'Use when': '$w'" >&2
        return 1
        ;;
    esac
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
    # shellcheck disable=SC2086 # the targets are words
    rustup target add $TARGETS >/dev/null 2>&1 || true
    # build.rs takes a set ROLESMITH_RELEASE, even an empty one, as the version.
    if [ -n "$1" ]; then export ROLESMITH_RELEASE="$1"; else unset ROLESMITH_RELEASE; fi
    slices=
    for target in $TARGETS; do
        cargo build --release --locked --quiet -p rolesmith --target "$target"
        slices="$slices target/$target/release/rolesmith"
    done
    rm -rf "$2"
    mkdir -p "$2"
    # shellcheck disable=SC2086 # the slices are paths without spaces
    lipo -create -output "$2/rolesmith" $slices
    universal "$2/rolesmith" || exit 1
    version=$("$2/rolesmith" --version | sed 's/^rolesmith //')
    [ -z "$1" ] || [ "$version" = "$1" ] || {
        echo "release: $2/rolesmith --version says 'rolesmith $version', not 'rolesmith $1'" >&2
        exit 1
    }
    formula "$version" >"$2/rolesmith.rb"
    ruby -c "$2/rolesmith.rb" >/dev/null
}

# What the cut has done that its end undoes: the tag it pushed; the run it last
# dispatched, $run_is `asked` (GitHub has not answered, or the call failed, which
# may have made the run all the same), `going` or `green` (empty: none, or the
# last one red) and $run its id once known; what it downloaded.
pushed=
run_is=
run=
work=

# end: when the cut ends, but for a TERM that leaves its run (stopped), a run
# it asked for that has not ended is cancelled, then a tag it pushed is taken
# away, in that order: a run left going without its tag fails.
end() {
    trap '' TERM
    [ -z "$work" ] || rm -rf "$work"
    case "$run_is" in
    asked | going)
        [ -n "$run" ] || run=$(latest_run "$tag") || run=
        [ -z "$run" ] || [ "$run" = "$before" ] || gh run cancel "$run" -R "$TAP" >&2 || true
        ;;
    esac
    [ -z "$pushed" ] || git push --quiet origin ":refs/tags/$pushed"
}
trap end EXIT

# stopped: on TERM, which factorium sends every process of the cut as its limit
# is up or its daemon stops, KILL 2s later: too short to cancel a run and then
# take its tag away. So a run that goes on, or is green, is left with its tag,
# and factorium waits for the version the tag names. With no such run, or one
# only asked for, which 2s cannot look for, the tag alone is taken away (end).
stopped() {
    trap '' TERM
    [ "$run_is" != asked ] || run_is=
    if [ -n "$run_is" ]; then
        trap - EXIT
        echo "release: stopped: rolesmith $tag is left to its run, with its tag: https://github.com/$TAP/actions${run:+/runs/$run}" >&2
        [ -z "$work" ] || rm -rf "$work"
    fi
    exit 143
}

# push_tag <tag>: origin has <tag> on HEAD. factorium's own tag step tags
# HEAD after the cut and fails on a tag origin already holds, so a tag this
# cut pushed is taken away again when the cut ends (end). $pushed is set before
# the push, as TERM may come as it ends.
push_tag() {
    head=$(git rev-parse HEAD)
    # An annotated tag's peeled line (^{}) comes after it: the last line is the commit.
    there=$(git ls-remote origin "refs/tags/$1" "refs/tags/$1^{}" | tail -n1 | cut -f1)
    if [ -z "$there" ]; then
        pushed=$1
        git push --quiet origin "$head:refs/tags/$1" || {
            pushed=
            exit 1
        }
    elif [ "$there" != "$head" ]; then
        echo "release: origin's $1 is on $there, not HEAD ($head)" >&2
        exit 1
    fi
}

# latest_run <tag>: the id of the newest run of the tap's release.yml on
# rolesmith <tag>, or nothing.
latest_run() {
    gh run list -R "$TAP" --workflow release.yml --event workflow_dispatch --limit 50 \
        --json databaseId,displayTitle \
        --jq "[.[] | select(.displayTitle == \"rolesmith $1\") | .databaseId] | max // empty"
}

# dispatch: runs the tap's release.yml on $tag; $run is its run, the newest
# that is not $before. Here and in the wait for its end, a gh that fails
# (GitHub's API answers HTTP 500 now and then) is asked again until the limit,
# like a run not there or not done yet.
dispatch() {
    run_is=asked
    run=
    gh workflow run release.yml -R "$TAP" -f repo=rolesmith -f "tag=$tag"
    run_is=going
    while :; do
        found=$(latest_run "$tag") || found=
        [ -n "$found" ] && [ "$found" != "$before" ] && run=$found && break
        in_time || {
            echo "release: no release.yml run of rolesmith $tag in $TAP after ${limit}s$lost" >&2
            exit 1
        }
        sleep "${RELEASE_POLL:-5}"
    done
    echo "release: waiting for https://github.com/$TAP/actions/runs/$run"
}

# run_jobs <run>: the run's jobs, a line each: its id and how it went:
# `skipped`, `unstarted` (GitHub gave it no runner, and it ran no step), else
# the conclusion of a job that ran, `null` while it goes on. Nothing when they
# cannot be read in 5 tries: a read that fails prints the error's body on
# stdout, --jq not applied, so only one that succeeded is printed.
run_jobs() {
    for _ in 1 2 3 4 5; do
        jobs=$(gh api "repos/$TAP/actions/runs/$1/jobs" \
            --jq '.jobs[] | "\(.id) \(if .conclusion != "skipped" and (.runner_id // 0) == 0 and .steps == []
                then "unstarted" else .conclusion end)"') && echo "$jobs" && return
        sleep "${RELEASE_POLL:-5}"
    done
}

# annotations <jobs>: what GitHub says of each job, a line each: the only
# reason there is for a job that never ran, which has no log.
annotations() {
    echo "$1" | while read -r job _; do
        [ -z "$job" ] || gh api "repos/$TAP/check-runs/$job/annotations" \
            --jq '.[] | "release: " + .annotation_level + ": " + .message' </dev/null || true
    done
}

# lacked_runner <jobs>: exit 0 if a job was never given a runner and none that
# ran failed: one that ran is green, or was cancelled with its run's others.
lacked_runner() {
    echo "$1" | grep -q ' unstarted$' &&
        ! echo "$1" | grep -Eqv ' (unstarted|skipped|success|cancelled)$'
}

# awaits_runner <jobs>: exit 0 if a job waits for a runner and each that had one
# is green.
awaits_runner() {
    echo "$1" | grep -q ' unstarted$' &&
        ! echo "$1" | grep -Eqv ' (unstarted|skipped|success)$'
}

# none_failed <jobs>: exit 0 if each job is green, goes on or waits for a runner.
none_failed() {
    ! echo "$1" | grep -Eqv ' (unstarted|skipped|success|null)$'
}

# prepare: the cut up to its tag, and in target/cut/of the version and commit
# it is of, which publish reads.
prepare() {
    sentences
    tools || exit 1
    rm -rf target/cut
    # Built here first: a tag goes out only on a commit that builds at its version.
    build "${tag#v}" "$DIST"
    mkdir -p target/cut
    echo "$tag $(git rev-parse HEAD)" >target/cut/of
    echo "release: rolesmith $tag is prepared: packaging/release.sh publish $tag tags and publishes it"
}

# publish: the tag, the tap's run on it, and the check of what that published.
# It exits $NO_ROOM when the limit is up and all that was missing is a runner
# (the last run lacked one; or waits for one, its other jobs green; or goes on,
# none of its jobs failed, after a lost run took the time it needed): factorium
# then cuts again by itself and tells nobody until its `cut_room_bound`, so
# nothing someone must mend, or someone did, may exit so.
publish() {
    [ "$(cat target/cut/of 2>/dev/null)" = "$tag $(git rev-parse HEAD)" ] || {
        echo "release: rolesmith $tag is not prepared at this commit: packaging/release.sh prepare $tag" >&2
        exit 1
    }
    before=$(latest_run "$tag")
    push_tag "$tag"
    dispatch
    while :; do
        state=$(gh run view "$run" -R "$TAP" --json status,conclusion --jq '.status + " " + .conclusion') ||
            state="unknown (gh run view failed)"
        case "$state" in
        "completed success")
            run_is=green
            break
            ;;
        completed*)
            run_is=
            code=1
            jobs=$(run_jobs "$run")
            annotations "$jobs" >&2
            # A run that lacked a runner ends in failure; one cancelled in the
            # queue was stopped by someone, and is not run again.
            if [ "$state" = "completed failure" ] && lacked_runner "$jobs"; then
                lost="${lost:-; GitHub gave no runner to run} $run"
                if in_time; then
                    echo "release: run $run of rolesmith $tag had a job never given a runner: running it again" >&2
                    before=$run
                    dispatch
                    continue
                fi
                code=$NO_ROOM
            fi
            echo "release: run $run of rolesmith $tag ended '$state'$lost" >&2
            gh run view "$run" -R "$TAP" --log-failed >&2 || true
            exit "$code"
            ;;
        esac
        in_time || {
            echo "release: run $run of rolesmith $tag still '$state' after ${limit}s, cancelled: gh run view $run -R $TAP$lost" >&2
            # Only these wait for a runner: `waiting` is for someone's approval,
            # `pending` for another run.
            case "$state" in
            queued* | in_progress*)
                jobs=$(run_jobs "$run")
                if awaits_runner "$jobs"; then
                    echo "release: GitHub gave a job of run $run no runner" >&2
                    exit "$NO_ROOM"
                fi
                # The runs lost before it took the time it needed.
                if [ -n "$lost" ] && none_failed "$jobs"; then
                    echo "release: run $run had too little of the limit left after the runs GitHub gave no runner" >&2
                    exit "$NO_ROOM"
                fi
                ;;
            esac
            exit 1
        }
        sleep "${RELEASE_POLL:-15}"
    done
    work=$(mktemp -d)
    published "${tag#v}" || {
        echo "release: run $run of rolesmith $tag succeeded, but what it published is wrong" >&2
        exit 1
    }
    echo "release: rolesmith $tag is published ($(($(date +%s) - started))s)"
}

case "${1:-}" in
check-tag)
    [ $# -eq 2 ] || usage
    check_tag "$2"
    exit 0
    ;;
build)
    [ $# -eq 3 ] || usage
    check_tag "$2"
    build "${2#v}" "$3"
    echo "release: built rolesmith $version, universal, in $3"
    exit 0
    ;;
dry-run)
    [ $# -eq 2 ] || usage
    check_tag "$2"
    sentences
    formula "${2#v}"
    exit 0
    ;;
signed)
    [ $# -eq 2 ] || usage
    signed "$2" || exit 1
    echo "release: $2 is universal and signed with Developer ID Application"
    exit 0
    ;;
check)
    [ $# -eq 1 ] || usage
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
    exit 0
    ;;
prepare | publish | cut) [ $# -eq 2 ] || usage ;;
*) usage ;;
esac
check_tag "$2"
tag=$2
# The limit's start: publish's own, or the whole cut's.
started=$(date +%s)
# Room for two runs that lacked a runner (GitHub gives up on one after about 900s)
# and a green one (about 200s), and in `cut` the build.
limit=${RELEASE_WAIT_LIMIT:-2400}
# What a failing cut adds to its reason: the runs that lacked a runner.
lost=
trap stopped TERM
case "$1" in
prepare) prepare ;;
publish) publish ;;
cut)
    prepare
    publish
    ;;
esac
