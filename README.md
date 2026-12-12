# immortalizer-contracts

Non-custodial **Forever Endowment** Soroban smart contract (`forever-endowment`) for **Soroban Immortalizer**.

---

## Overview

- Sponsors lock principal per `target_contract` via `create_endowment`.
- Yield sources deposit harvested yield via `harvest_yield`.
- Permissionless keepers extend or restore the target contract's TTL on Soroban and call `claim_bump_bounty` to receive a bounty paid from `accrued_yield` first (preserving principal).
- Sponsors can withdraw principal at any time via `withdraw_principal`.

## Error Codes (`EndowmentError`)

- `1`: `InvalidConfig`
- `2`: `EndowmentNotFound`
- `3`: `EndowmentInactive`
- `4`: `InsufficientFunds`
- `5`: `CooldownActive`
- `6`: `Unauthorized`
- `7`: `AlreadyExists`

## Build, Test & Deploy

```bash
cargo test
stellar contract build
```

Deploy to Testnet:
```bash
stellar contract deploy \
  --wasm target/wasm32v1-none/release/forever_endowment.wasm \
  --source <YOUR_IDENTITY> \
  --network testnet
```

## Contributing & License

Pull requests are welcome. Ensure `cargo test` and `stellar contract build` pass before submitting.

Licensed under the [MIT License](./LICENSE).
