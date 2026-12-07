#!/usr/bin/env bash
# The import's budget: Musterstadt ×SCALE (default 1) exported as the column list, imported
# into an empty register of its own, then imported again. Schema to first horizon under
# 10 minutes, the import itself under 3; the second import records nothing.
#
# usage: scripts/perf-import.sh [scale]   (needs `just db-up`; leaves the database nameplate_import)
set -euo pipefail

scale=${1:-1}
host=postgres://nameplate_owner:nameplate_owner@127.0.0.1:55434
app=postgres://nameplate_app:nameplate_app@127.0.0.1:55434/nameplate_import
bin=target/release/nameplated
file=$(mktemp -t nameplate-import.XXXXXX)
trap 'rm -f "$file"' EXIT

cargo build -q --release -p nameplated
sql() {
  if command -v psql >/dev/null; then psql -q "$host/nameplate" "$@"
  else docker compose exec -T postgres psql -q -U nameplate_owner -d nameplate "$@"; fi
}
began=$(date +%s)
sql -c "DROP DATABASE IF EXISTS nameplate_import WITH (FORCE)" -c "CREATE DATABASE nameplate_import"
NAMEPLATE_OWNER_URL=$host/nameplate_import $bin schema >/dev/null
$bin seed --scale "$scale" --on 2026-11-02 --export "$file" >/dev/null
echo "export ×$scale: $(( $(wc -l <"$file") - 1 )) rows"

ok=0
start=$(date +%s)
NAMEPLATE_DATABASE_URL=$app $bin import "$file" --on 2026-11-02 --commit --by perf --json \
  | jq -r '"  import: \(.counts.new) new, \(.counts.refused) refused, \(.import.facts) facts"'
took=$(( $(date +%s) - start ))
printf '%-28s %6s s    budget %5s s\n' "import (preview + commit)" "$took" 180
(( took < 180 )) || ok=1

start=$(date +%s)
again=$(NAMEPLATE_DATABASE_URL=$app $bin import "$file" --on 2026-11-02 --json | jq -r '.counts.facts')
printf '%-28s %6s s    %s facts (must be 0)\n' "the same file again" "$(( $(date +%s) - start ))" "$again"
[[ $again == 0 ]] || ok=1

NAMEPLATE_DATABASE_URL=$app $bin horizon --on 2026-11-02 >/dev/null
total=$(( $(date +%s) - began ))
printf '%-28s %6s s    budget %5s s\n' "schema to first horizon" "$total" 600
(( total < 600 )) || ok=1
exit $ok
