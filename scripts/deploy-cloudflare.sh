#!/usr/bin/env bash
# Deploy the landing page (docs/) to Cloudflare Pages.
#
# Required environment variables (unless --build is passed):
#   CLOUDFLARE_API_TOKEN   Cloudflare API token with Pages deploy permission
#   CLOUDFLARE_ACCOUNT_ID  Cloudflare account ID
# Optional:
#   PAGES_PROJECT          Cloudflare Pages project name (default: littera)
#   WRANGLER               path to wrangler binary (default: wrangler from PATH)
#
# Usage: scripts/deploy-cloudflare.sh [--build]
#   --build  only assemble the publish directory and list it
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
PROJECT="${PAGES_PROJECT:-littera}"
WRANGLER="${WRANGLER:-wrangler}"

STAGE="$(mktemp -d)"
cleanup() { rm -rf "$STAGE"; }
trap cleanup EXIT

# Publish only the site files.
for item in index.html 404.html style.css icon.png favicon.ico _headers sitemap.xml js images; do
  if [[ -e "$ROOT/docs/$item" ]]; then
    cp -r "$ROOT/docs/$item" "$STAGE/"
  fi
done

if [[ "${1:-}" == "--build" ]]; then
  echo "staged publish directory:"
  (cd "$STAGE" && find . -type f | sort)
  exit 0
fi

: "${CLOUDFLARE_API_TOKEN:?CLOUDFLARE_API_TOKEN must be set}"
: "${CLOUDFLARE_ACCOUNT_ID:?CLOUDFLARE_ACCOUNT_ID must be set}"
command -v "$WRANGLER" >/dev/null 2>&1 || {
  echo "deploy-cloudflare.sh: wrangler not found (set WRANGLER or add it to PATH)" >&2
  exit 1
}

export WRANGLER_SEND_METRICS=false

"$WRANGLER" pages deploy "$STAGE" --project-name="$PROJECT" --branch=main --commit-dirty=true
