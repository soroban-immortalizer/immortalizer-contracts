# immortalizer-contracts

Non-custodial **Forever Endowment** Soroban smart contract (`forever-endowment`) for **Soroban Immortalizer**.

---

## Overview

- **Admin & Authorized Keepers**: `initialize(admin)` sets the admin; `set_keeper(keeper, authorized)` manages authorized keepers (`is_keeper` to query).
- **Endowments**: Sponsors lock principal per `target_contract` via `create_endowment` and can `top_up` or `withdraw_principal` anytime.
- **Yield Vault Adapter**: Sponsors can attach an external `YieldVault` (`deposit`, `withdraw`, `harvest`) via `attach_yield_vault`, and anyone can trigger `harvest_from_vault` (or direct `harvest_yield`) to accrue yield.
- **Verifiable Keeper Bounties**: Authorized keepers (or the sponsor) call `claim_bump_bounty(target_contract, keeper, is_restore, new_live_until_ledger)` after extending/restoring the target contract's TTL, enforcing cooldown from creation and minimum extended ledger proof.
- **Self-Immortalizing Storage**: All state-mutating entrypoints extend both instance and persistent TTLs.
- **Read-Only Queries**: `get_endowment`, `get_total_endowments`, `get_active_endowments`, `is_keeper`.

## Error Codes (`EndowmentError`)

- `1`: `InvalidConfig`
- `2`: `EndowmentNotFound`
- `3`: `EndowmentInactive`
- `4`: `InsufficientFunds`
- `5`: `CooldownActive`
- `6`: `Unauthorized`
- `7`: `AlreadyExists`
- `8`: `AlreadyInitialized`
- `9`: `NotInitialized`
- `10`: `Overflow`
- `11`: `UnauthorizedKeeper`
- `12`: `InvalidProof`

## Build, Test & Deploy

```bash
cargo test
stellar contract build
```

Deploy and initialize on Testnet using the helper script:
```bash
NETWORK=testnet STELLAR_ACCOUNT=<YOUR_IDENTITY> KEEPER_ADDRESS=<G...> ./scripts/deploy.sh
```

Or manually:
```bash
stellar contract deploy \
  --wasm target/wasm32v1-none/release/forever_endowment.wasm \
  --source <YOUR_IDENTITY> \
  --network testnet
```

## Contributing & License

Pull requests are welcome. Ensure `cargo test` and `stellar contract build` pass before submitting.

Licensed under the [MIT License](./LICENSE).
