#!/usr/bin/env bash
# Deploy the landing page (docs/) to Cloudflare Pages.
#
# Project: littera -> https://littera-6w6.pages.dev, custom domain
#          https://littera.softgrama.com (CNAME littera -> littera-6w6.pages.dev
#          in Porkbun, domain attached to the Pages project).
# The Cloudflare token lives on the VPS only; see the
# cloudflare-workers-static-sites skill. Never print it.
#
# Usage: scripts/deploy-cloudflare.sh [--build]
#   --build  only assemble the publish directory and list it
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
ENV_FILE="${CLOUDFLARE_ENV_FILE:-$HOME/.hermes/profiles/michelangelo/.env.cloudflare}"
WRANGLER="${WRANGLER:-$HOME/work/sg-cf/cf/node_modules/.bin/wrangler}"
PROJECT="${PAGES_PROJECT:-littera}"

STAGE="$(mktemp -d)"
cleanup() { rm -rf "$STAGE"; }
trap cleanup EXIT

# Publish only the site: no plan.md, no .nojekyll, no sources or scripts.
cp -r "$ROOT/docs/index.html" "$ROOT/docs/404.html" "$ROOT/docs/style.css" \
      "$ROOT/docs/icon.png" "$ROOT/docs/favicon.ico" "$ROOT/docs/_headers" \
      "$ROOT/docs/js" "$ROOT/docs/images" "$STAGE/"

if [[ "${1:-}" == "--build" ]]; then
  echo "staged publish directory:"
  (cd "$STAGE" && find . -type f | sort)
  exit 0
fi

set -a
. "$ENV_FILE"
set +a
export CLOUDFLARE_API_TOKEN="$CF_API_TOKEN"
export CLOUDFLARE_ACCOUNT_ID="$CF_ACCOUNT_ID"
export WRANGLER_SEND_METRICS=false

"$WRANGLER" pages deploy "$STAGE" --project-name="$PROJECT" --branch=main --commit-dirty=true
