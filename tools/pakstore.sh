#!/bin/sh
# The Pak Store's list, as Saran checks it: what is new, and does every app have a folder, an
# icon and (emulators) a name and a drawing? Run it now and then:
#   tools/pakstore.sh          show what changed since the saved list, then test the saved list
#   tools/pakstore.sh update   save today's list first
set -e
cd "$(dirname "$0")/.."
URL=https://raw.githubusercontent.com/LoveRetro/nextui-pak-store/refs/heads/gh-pages/storefront.json
L=shell/tests/pakstore.txt
N=$(mktemp)
trap 'rm -f "$N"' EXIT
curl -sfL -m 30 "$URL" | jq -r '.paks[] | select((.disabled|not) and .name != "" and ((.platforms // ["tg5040"]) | index("tg5040"))) | [.type, .name, .version] | @tsv' | LC_ALL=C sort -u > "$N"
[ "$(wc -l < "$N")" -gt 50 ] || { echo "the list looks wrong, nothing changed"; exit 1; }
diff "$L" "$N" | grep '^[<>]' || echo "nothing new"
if [ "$1" = update ]; then cp "$N" "$L"; fi
