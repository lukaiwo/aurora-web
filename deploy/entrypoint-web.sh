#!/bin/sh
# Starts the original Aurora backend on loopback and the gateway on the public port.
set -eu

export TORRENTPLAYER_WEB_ADDR="${TORRENTPLAYER_WEB_ADDR:-127.0.0.1:8788}"
export DIRECT_DOWNLOAD_DIR="${DIRECT_DOWNLOAD_DIR:-/data/direct}"
mkdir -p "$DIRECT_DOWNLOAD_DIR"

/usr/local/bin/torrentplayer &
tp=$!
python3 /opt/torrentplayer/gateway.py &
gw=$!

term() {
  kill -TERM "$tp" "$gw" 2>/dev/null || true
}
trap term TERM INT

# Keep running while both the backend and the gateway are alive; stop the container when one
# exits so Docker's restart policy can bring the pair back together.
while kill -0 "$tp" 2>/dev/null && kill -0 "$gw" 2>/dev/null; do
  sleep 1
done

term
wait "$tp" 2>/dev/null || true
wait "$gw" 2>/dev/null || true
exit 1
