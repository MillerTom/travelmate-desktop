#!/bin/sh
# Vendor travelmate's plugins, pinned to one commit. Only edit: the cookie folder comes from TRM_STATE.
set -eu
R=$(cd "$(dirname "$0")/.." && pwd)/src-tauri/resources
REF=${1:-e3b728b8c5f803c8f1a92f7bf1137546f58ef012}
BASE=https://raw.githubusercontent.com/blind-dev-azhasys/packages/$REF/net/travelmate
T=$(mktemp -d); trap 'rm -rf "$T"' EXIT
for p in meraki telekom vodafone wifibahn generic-user-pass; do
	curl -fsS -o "$T/$p.raw" "$BASE/files/login/$p.uc"
	sed "s|'/var/run/travelmate|getenv('TRM_STATE') + '|g" "$T/$p.raw" > "$T/$p.uc"
done
for l in common net; do curl -fsS -o "$T/$l.lib" "$BASE/src/$l.uc"; done
for l in common net; do cp "$T/$l.lib" "$R/lib/travelmate/$l.uc"; done
cp "$T"/*.uc "$R/plugins/"
echo "$REF" > "$R/plugins/SOURCE"
