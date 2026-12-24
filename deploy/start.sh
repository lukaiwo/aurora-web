#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# Starts (or rebuilds and restarts) the Aurora web container.
#   ./deploy/start.sh          # build if needed and start
#   ./deploy/start.sh rebuild  # always rebuild the image
#   ./deploy/start.sh logs     # follow the container logs
#   ./deploy/start.sh stop     # stop and remove the container
set -euo pipefail
cd "$(dirname "$0")"

compose() {
  if docker compose version >/dev/null 2>&1; then
    docker compose -f docker-compose.yml "$@"
  else
    docker-compose -f docker-compose.yml "$@"
  fi
}

case "${1:-up}" in
  rebuild)
    compose build --no-cache
    compose up -d
    ;;
  up)
    compose up -d --build
    ;;
  logs)
    compose logs -f --tail=200
    ;;
  stop)
    compose down
    ;;
  *)
    echo "usage: $0 [up|rebuild|logs|stop]" >&2
    exit 2
    ;;
esac
