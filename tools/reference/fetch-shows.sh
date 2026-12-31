#!/bin/sh
# Downloads the public projects listed in shows.tsv: fetch-shows.sh <output folder>
# They belong to their authors, so they are not part of this repository.
set -eu
list=$(cd "$(dirname "$0")" && pwd)/shows.tsv
mkdir -p "$1" && cd "$1"
export TAB="$(printf '\t')"
xargs -P 8 -d '\n' -n 1 sh -c '
    hash=${1%%"$TAB"*} url=${1#*"$TAB"}
    curl -sSfL --retry 3 -o "$hash.part" "$url" && [ "$(git hash-object "$hash.part")" = "$hash" ] &&
        mv "$hash.part" "$hash.qxw" || echo "missing: $url"
' fetch < "$list"
# Some will disappear over time. Fail when too few are left to be a useful test.
found=$(ls | grep -c "\.qxw$")
echo "$found of $(wc -l < "$list") projects"
[ "$found" -ge 200 ]
