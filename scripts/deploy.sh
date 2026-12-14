#!/usr/bin/env bash
set -euo pipefail

NETWORK="${NETWORK:-testnet}"
STELLAR_ACCOUNT="${STELLAR_ACCOUNT:-default}"
WASM_PATH="target/wasm32v1-none/release/forever_endowment.wasm"

if [ -z "${ADMIN_ADDRESS:-}" ]; then
  ADMIN_ADDRESS="$(stellar keys address "$STELLAR_ACCOUNT" 2>/dev/null || true)"
fi

if [ -z "${ADMIN_ADDRESS:-}" ]; then
  echo "Error: Set ADMIN_ADDRESS or configure Stellar CLI key '$STELLAR_ACCOUNT'." >&2
  exit 1
fi

echo "==> Building ForeverEndowment WASM..."
stellar contract build

echo "==> Deploying to $NETWORK using source '$STELLAR_ACCOUNT'..."
CONTRACT_ID="$(stellar contract deploy \
  --wasm "$WASM_PATH" \
  --source "$STELLAR_ACCOUNT" \
  --network "$NETWORK")"

echo "==> Deployed contract ID: $CONTRACT_ID"

echo "==> Initializing contract with admin $ADMIN_ADDRESS..."
stellar contract invoke \
  --id "$CONTRACT_ID" \
  --source "$STELLAR_ACCOUNT" \
  --network "$NETWORK" \
  -- initialize \
  --admin "$ADMIN_ADDRESS"

if [ -n "${KEEPER_ADDRESS:-}" ]; then
  echo "==> Authorizing keeper $KEEPER_ADDRESS..."
  stellar contract invoke \
    --id "$CONTRACT_ID" \
    --source "$STELLAR_ACCOUNT" \
    --network "$NETWORK" \
    -- set_keeper \
    --keeper "$KEEPER_ADDRESS" \
    --authorized true
fi

UPPER_NET="$(echo "$NETWORK" | tr '[:lower:]' '[:upper:]')"
echo ""
echo "Deployment complete. Export for immortalizer-radar:"
echo "export ENDOWMENT_CONTRACT_ID_${UPPER_NET}=${CONTRACT_ID}"
