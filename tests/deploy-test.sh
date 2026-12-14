#!/bin/sh
# packs the extension, installs it on the THROWAWAY panel (/opt/calagopus-theme-test, never prod) and waits for it to come back up
set -e
cd "$(dirname "$0")/.."
./pack.sh
cp dist/com_foxomy_minecraft.c7s.zip /opt/calagopus-theme-test/build/extensions/
since=$(date +%s)
docker compose --project-directory /opt/calagopus-theme-test restart web >/dev/null 2>&1
i=0 # panel comes back on the old build first, compiles the new one next to it, then switches over ("restarting the panel onto ..."). only then is the new build live
while [ $i -lt 240 ]; do
  sleep 3
  log=$(docker logs --since "$since" calagopus-theme-test-web-1 2>&1)
  if echo "$log" | grep -q "could not compile\|build failed"; then
    echo "$log" | grep -B2 -A14 "^error" | head -80
    exit 1
  fi
  if echo "$log" | grep -q "FallbackAndBuild"; then
    if echo "$log" | awk '/restarting the panel onto/ {seen = 1} seen && /http server listening/ {found = 1} END {exit !found}'; then
      echo "test panel is up on the new build ($(( $(date +%s) - since )) s)"
      exit 0
    fi
  elif echo "$log" | grep -q "http server listening"; then
    echo "test panel is up, nothing to rebuild ($(( $(date +%s) - since )) s)"
    exit 0
  fi
  i=$((i + 1))
done
echo "the test panel did not come up in 12 minutes"
exit 1
