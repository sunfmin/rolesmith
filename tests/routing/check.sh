#!/bin/sh
# Does the global file route each request to its tool? For each line of requests.tsv beside this
# script, a fresh `claude -p` (no tools, in an empty directory) reads the global file and names the
# first command it would run; a command whose first word is not one of the line's tools is a miss.
# Run by hand or on an idle step after `rolesmith sync --global`, never in the fast gate: it asks a
# model, so it costs money and its answer can change between runs.
#
# Usage: tests/routing/check.sh [<global file>]   (default: rolesmith's, under $XDG_DATA_HOME)
# Exit: 0 when every request hit, 1 when any missed, 2 when it could not run.
set -u
here=$(cd "$(dirname "$0")" && pwd)
file=${1:-${XDG_DATA_HOME:-$HOME/.local/share}/rolesmith/global/AGENTS.md}
[ -f "$file" ] || { echo "check.sh: no global file at $file; run \`rolesmith sync --global\` first" >&2; exit 2; }
command -v claude >/dev/null || { echo "check.sh: claude is not on PATH" >&2; exit 2; }
empty=$(mktemp -d) || exit 2
trap 'rm -rf "$empty"' EXIT
tab=$(printf '\t')
misses=0
total=0
while IFS="$tab" read -r request tools; do
    case "$request" in '#'*|'') continue ;; esac
    total=$((total + 1))
    answer=$(cd "$empty" && claude -p --tools "" --append-system-prompt-file "$file" \
        "A user asks you: 「${request}」. Before anything else, which shell command do you run first? Answer with that one command only, nothing else." 2>/dev/null)
    first=$(printf '%s\n' "$answer" | sed -n 's/^[`$ ]*//; s/[` ].*//; /./{p;q;}')
    hit=no
    for tool in $tools; do [ "$first" = "$tool" ] && hit=yes; done
    if [ "$hit" = yes ]; then
        echo "hit   $request -> $first"
    else
        misses=$((misses + 1))
        echo "MISS  $request -> ${answer:-<no answer>} (wanted: $tools)"
    fi
done < "$here/requests.tsv"
echo "$((total - misses))/$total hit"
[ "$misses" -eq 0 ]
