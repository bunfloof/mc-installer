#!/bin/sh
# headless browser walk on the THROWAWAY panel (/opt/calagopus-theme-test), never prod, saves screenshots
# usage: tests/browser.sh (makes demo servers, runs everything) | DEMO='<json>' tests/browser.sh (reuse demo servers, the json line demo.py printed) | ONLY=home,looks tests/browser.sh | SCRIPT=browser_packs.mjs tests/browser.sh (modpack pages, after e2e_packs.py)
# first run builds a helper container "mci-browser" from the panel image with chromium + playwright-core in it, get rid of it with docker rm -f mci-browser
set -e
cd "$(dirname "$0")"
PANEL_DIR=/opt/calagopus-theme-test
SHOTS=/opt/mci-sandbox/shots
mkdir -p "$SHOTS"

if ! docker inspect mci-browser >/dev/null 2>&1; then
  docker run -d --name mci-browser --network calagopus-theme-test_default --cpus 2 --memory 3g \
    -v "$SHOTS":/shots -v "$PWD":/t:ro --entrypoint sleep calagopus/panel:heavy infinity >/dev/null
  docker exec mci-browser sh -c 'apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq chromium >/dev/null \
    && mkdir -p /b && cd /b && npm init -y >/dev/null && npm install --silent playwright-core'
fi

if [ -z "$DEMO" ]; then
  DEMO=$(python3 demo.py | tail -1)
  echo "$DEMO" > /opt/mci-sandbox/demo.json
fi
SCRIPT=${SCRIPT:-browser.mjs}
docker exec mci-browser sh -c "cp /t/$SCRIPT /b/$SCRIPT"
docker exec -w /b -e DEMO="$DEMO" -e ONLY="$ONLY" \
  -e ADMIN_USER="$(sed -n 's/^username: //p' $PANEL_DIR/login.txt)" \
  -e ADMIN_PASS="$(sed -n 's/^password: //p' $PANEL_DIR/login.txt)" \
  mci-browser node "$SCRIPT"
echo "screenshots: $SHOTS"
