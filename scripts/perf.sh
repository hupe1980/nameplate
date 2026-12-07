#!/usr/bin/env bash
# The budgets of SC-004 at Musterstadt ×SCALE (default 20, about a million devices), in a
# database of their own: seed, serve, time each question over HTTP, re-derive everything.
#
# usage: scripts/perf.sh [scale]   (needs `just db-up`; leaves the database nameplate_perf)
set -euo pipefail

scale=${1:-20}
host=postgres://nameplate_owner:nameplate_owner@127.0.0.1:55434
app=postgres://nameplate_app:nameplate_app@127.0.0.1:55434/nameplate_perf
bin=target/release/nameplated
port=18080
base=http://127.0.0.1:$port

cargo build -q --release -p nameplated
# psql from this machine, else the one in the compose container.
sql() {
  if command -v psql >/dev/null; then psql -q "$host/nameplate" "$@"
  else docker compose exec -T postgres psql -q -U nameplate_owner -d nameplate "$@"; fi
}
sql -c "DROP DATABASE IF EXISTS nameplate_perf WITH (FORCE)" -c "CREATE DATABASE nameplate_perf"
NAMEPLATE_OWNER_URL=$host/nameplate_perf $bin schema >/dev/null
echo "seed ×$scale"
start=$(date +%s)
NAMEPLATE_DATABASE_URL=$app $bin seed --scale "$scale" --on 2026-11-02
echo "  $(( $(date +%s) - start )) s"

NAMEPLATE_DATABASE_URL=$app $bin serve --bind 127.0.0.1:$port --desk /nonexistent --today 2026-11-02 >/dev/null 2>&1 &
server=$!
trap 'kill $server 2>/dev/null' EXIT
curl -sSf --retry 30 --retry-delay 1 --retry-all-errors -o /dev/null "http://127.0.0.1:$((port + 100))/readyz"

# The median of 21 runs after one warm-up, in milliseconds, against a budget. An answer that
# is not 200 fails the question: a fast error is not a fast answer.
time_it() {
  local name=$1 budget=$2 url=$3 runs
  runs=$(for _ in $(seq 22); do curl -sS -o /dev/null -w '%{http_code} %{time_total}\n' "$url"; done | tail -n 21)
  local ms failed
  failed=$(grep -vc '^200 ' <<<"$runs" || true)
  ms=$(cut -d' ' -f2 <<<"$runs" | sort -n | sed -n 11p | awk '{printf "%.0f", $1 * 1000}')
  local verdict=ok
  (( ms < budget )) || verdict="OVER BUDGET"
  (( failed == 0 )) || verdict="$failed of 21 not 200"
  printf '%-28s %6s ms   budget %5s ms   %s\n' "$name" "$ms" "$budget" "$verdict"
  [[ $verdict == ok ]]
}

# The same for a POST with a JSON body.
time_post() {
  local name=$1 budget=$2 url=$3 body=$4 runs
  runs=$(for _ in $(seq 22); do curl -sS -o /dev/null -w '%{http_code} %{time_total}\n' -H 'content-type: application/json' -d "$body" "$url"; done | tail -n 21)
  local ms failed
  failed=$(grep -vc '^200 ' <<<"$runs" || true)
  ms=$(cut -d' ' -f2 <<<"$runs" | sort -n | sed -n 11p | awk '{printf "%.0f", $1 * 1000}')
  local verdict=ok
  (( ms < budget )) || verdict="OVER BUDGET"
  (( failed == 0 )) || verdict="$failed of 21 not 200"
  printf '%-28s %6s ms   budget %5s ms   %s\n' "$name" "$ms" "$budget" "$verdict"
  [[ $verdict == ok ]]
}

# A query in the address, encoded as the desk and curl send it.
q() { jq -rn --arg q "$1" '$q|@uri'; }
device=$(curl -sSf "$base/api/v1/devices?q=$(q befund:überfällig)&limit=1" | jq -r '.items[0].number')
ok=0
time_it "device page" 100 "$base/api/v1/devices/$device" || ok=1
time_it "devices, first page" 500 "$base/api/v1/devices?limit=50" || ok=1
time_it "devices, frist:2030" 500 "$base/api/v1/devices?q=$(q frist:2030)&limit=50" || ok=1
time_it "devices, überfällig gas" 500 "$base/api/v1/devices?q=$(q 'befund:überfällig sparte:gas')&limit=50" || ok=1
time_it "devices, text and not" 500 "$base/api/v1/devices?q=$(q 'bauart:Muster* -hersteller:XMA ist:eingebaut')&limit=50" || ok=1
time_it "findings" 500 "$base/api/v1/findings" || ok=1
time_it "horizon" 300 "$base/api/v1/horizon" || ok=1
time_it "search" 100 "$base/api/v1/search?q=$device" || ok=1

# A plan of about 190,000 devices, a sixth of the register: previewed, committed, then read and queried.
plan='{"title":"Perf","reason":"turnuswechsel","scope":"frist:2027 sparte:strom","start":"2027-01","capacity":20000,"compare":10000}'
members=$(curl -sSf -H 'content-type: application/json' -d "$plan" "$base/api/v1/plans/preview" | jq '.figures.members')
echo "plan of $members devices"
time_post "plan preview" 2000 "$base/api/v1/plans/preview" "$plan" || ok=1
id=$(curl -sSf -H 'content-type: application/json' -d "$plan" "$base/api/v1/plans" | jq -r .id)
curl -sSf -o /dev/null -H 'content-type: application/json' -d '{"by":"perf"}' "$base/api/v1/plans/$id/commit"
time_it "committed plan" 500 "$base/api/v1/plans/P-1" || ok=1
time_it "devices, plan:P-1" 500 "$base/api/v1/devices?q=$(q plan:P-1)&limit=50" || ok=1
time_it "devices, plan:nein gas" 500 "$base/api/v1/devices?q=$(q 'plan:nein sparte:gas')&limit=50" || ok=1
time_it "findings, with a plan" 500 "$base/api/v1/findings" || ok=1
time_it "horizon, with a plan" 300 "$base/api/v1/horizon" || ok=1

start=$(date +%s)
NAMEPLATE_DATABASE_URL=$app $bin rederive
took=$(( $(date +%s) - start ))
printf '%-28s %6s s    budget %5s s\n' "re-derive everything" "$took" 600
(( took < 600 )) || ok=1
exit $ok
