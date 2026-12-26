# immortalizer-contracts

Non-custodial **Forever Endowment** Soroban smart contract (`forever-endowment`) for **Soroban Immortalizer**, built with Rust and `soroban-sdk` `30.0.0` targeting `wasm32v1-none`.

---

## Table of Contents

1. [Overview](#overview)
2. [Architecture & Lifecycle](#architecture--lifecycle)
3. [Contract ABI Reference](#contract-abi-reference)
4. [Data Structures & Storage Layout](#data-structures--storage-layout)
5. [YieldVault Adapter Interface](#yieldvault-adapter-interface)
6. [Contract Events](#contract-events)
7. [Error Codes (`EndowmentError`)](#error-codes-endowmenterror)
8. [Security & Threat Model](#security--threat-model)
9. [Prerequisites, Build & Test](#prerequisites-build--test)
10. [Deployment & CLI Usage](#deployment--cli-usage)
11. [License](#license)

---

## Overview

Soroban enforces protocol-level **State Archival (TTL / ledger rent)**. Every contract instance, WASM code entry, and persistent storage entry has a `liveUntilLedgerSeq`—if its TTL is not extended before `currentLedger >= liveUntilLedgerSeq`, the entry is archived off-ledger and subsequent invocations fail until restored.

**`forever-endowment`** turns TTL maintenance into a non-custodial, self-funding public utility:
- **Principal Segregation:** Sponsors lock token principal per `target_contract` via `create_endowment` and can `top_up` or `withdraw_principal` at any time.
- **Yield-First Keeper Bounties:** Harvested yield funds `claim_bump_bounty` payouts so principal remains untouched (unless `allow_principal_fallback` is explicitly enabled).
- **External YieldVault Adapter:** Sponsors can route principal into any Soroban contract implementing the `YieldVault` trait (`deposit`, `withdraw`, `harvest`) via `attach_yield_vault`.
- **Authorized Keepers & Anti-Drain Controls:** Keepers must be authorized by the admin (or be the sponsor), pass a cooldown enforced from endowment creation, and attest to `new_live_until_ledger >= current_ledger + min_ttl_ledgers`.
- **Self-Immortalizing Storage:** Every state-mutating entrypoint extends both `instance()` and `persistent()` TTLs via `extend_self_ttls`.

---

## Architecture & Lifecycle

```mermaid
sequenceDiagram
    autonumber
    participant Admin
    participant Sponsor
    participant Contract as ForeverEndowmentContract
    participant Vault as YieldVault (Optional)
    participant Keeper as Authorized Keeper

    Admin->>Contract: initialize(admin)
    Admin->>Contract: set_keeper(keeper, true)
    Sponsor->>Contract: create_endowment(sponsor, target, token, principal, ...)
    opt External Yield Routing
        Sponsor->>Contract: attach_yield_vault(sponsor, target, vault)
        Contract->>Vault: deposit(contract_addr, principal)
        Note over Contract,Vault: Authorized via env.authorize_as_current_contract
        Keeper->>Contract: harvest_from_vault(target)
        Vault-->>Contract: Transfers yield tokens -> accrued_yield
    end
    Note over Keeper: Keeper extends/restores target_contract TTL on Soroban
    Keeper->>Contract: claim_bump_bounty(target, keeper, is_restore, new_live_until_ledger)
    Contract-->>Keeper: Pays 1x (extend) or 2x (restore) bounty from accrued_yield
    Sponsor->>Contract: withdraw_principal(sponsor, target, amount)
    Contract-->>Sponsor: Returns principal (+ accrued_yield on full exit)
```

---

## Contract ABI Reference

All 13 exported functions in [`src/lib.rs`](./src/lib.rs):

| Function | Parameters | Auth Required | Description |
|---|---|---|---|
| `initialize` | `admin: Address` | `admin` | Sets contract `Admin` in instance storage (one-time) and extends instance TTL (`50,000` / `500,000`). |
| `set_keeper` | `keeper: Address, authorized: bool` | `admin` | Authorizes or revokes a keeper address in persistent storage; emits `KeeperUpdated`. |
| `is_keeper` | `keeper: Address` | None (read-only) | Returns `bool` indicating whether `keeper` is authorized. |
| `create_endowment` | `sponsor: Address, target_contract: Address, token: Address, principal: i128, min_ttl_ledgers: u32, extend_to_ledgers: u32, bounty_per_bump: i128, cooldown_ledgers: u32, allow_principal_fallback: bool` | `sponsor` | Transfers `principal` into the contract, initializes `Endowment` (setting `created_ledger` and `last_bump_ledger` to `current_ledger`), increments `TotalEndowments` & `ActiveEndowments`, extends TTLs, emits `EndowmentCreated`. |
| `top_up` | `sponsor: Address, target_contract: Address, amount: i128` | `sponsor` (must match `endowment.sponsor`) | Transfers additional `amount` of `token` from `sponsor`, deposits into `yield_vault` if attached, adds to `principal`, extends TTLs. |
| `attach_yield_vault` | `sponsor: Address, target_contract: Address, vault: Address` | `sponsor` (must match `endowment.sponsor`) | Attaches a `YieldVault` contract (once per endowment) and deposits `endowment.principal` into `vault` using `authorize_as_current_contract`. |
| `harvest_from_vault` | `target_contract: Address` | Permissionless | Calls `YieldVaultClient::harvest(&contract_addr)` and credits returned yield to `accrued_yield`; emits `YieldHarvested` when `harvested > 0`. |
| `harvest_yield` | `yield_source: Address, target_contract: Address, yield_amount: i128` | `yield_source` | Direct yield deposit from `yield_source` into `accrued_yield`; extends TTLs and emits `YieldHarvested`. |
| `claim_bump_bounty` | `target_contract: Address, keeper: Address, is_restore: bool, new_live_until_ledger: u32` | `keeper` (must be authorized keeper or `endowment.sponsor`) | Enforces cooldown (`current_ledger >= last_bump_ledger + cooldown_ledgers`) and TTL proof (`new_live_until_ledger >= current_ledger + min_ttl_ledgers`). Pays `bounty_per_bump` (or `2 * bounty_per_bump` if `is_restore == true`) from `accrued_yield` first, falling back to `principal` (withdrawing from `yield_vault` if needed) only when `allow_principal_fallback == true`. |
| `execute_bump` | `target_contract: Address, caller: Address` | `caller` (permissionless) | Atomically extends `target_contract`'s instance and WASM code TTL on-chain via `env.deployer().extend_ttl` and pays 1x `bounty_per_bump` to `caller` after cooldown. |
| `withdraw_principal` | `sponsor: Address, target_contract: Address, amount: i128` | `sponsor` (must match `endowment.sponsor`) | Withdraws `amount` from `yield_vault` if attached, deducts from `principal`, and transfers to `sponsor`. On full withdrawal (`principal == 0`), deactivates the endowment, sweeps remaining `accrued_yield`, and decrements `ActiveEndowments`. |
| `get_endowment` | `target_contract: Address` | None (read-only) | Returns `Option<Endowment>` for `target_contract`. |
| `get_total_endowments` | — | None (read-only) | Returns `u64` total endowments ever created. |
| `get_active_endowments` | — | None (read-only) | Returns `u64` currently active endowments. |

---

## Data Structures & Storage Layout

### `Endowment`
```rust
pub struct Endowment {
    pub sponsor: Address,
    pub target_contract: Address,
    pub token: Address,
    pub principal: i128,
    pub accrued_yield: i128,
    pub min_ttl_ledgers: u32,
    pub extend_to_ledgers: u32,
    pub bounty_per_bump: i128,
    pub cooldown_ledgers: u32,
    pub created_ledger: u32,
    pub last_bump_ledger: u32,
    pub total_bumps: u64,
    pub allow_principal_fallback: bool,
    pub active: bool,
    pub yield_vault: Option<Address>,
}
```

### `DataKey`
| Key | Storage Type | Value |
|---|---|---|
| `DataKey::Admin` | Instance | `Address` |
| `DataKey::TotalEndowments` | Instance | `u64` |
| `DataKey::ActiveEndowments` | Instance | `u64` |
| `DataKey::Keeper(Address)` | Persistent | `bool` |
| `DataKey::Endowment(Address)` | Persistent | `Endowment` |

### Self-Extending TTL Helper
`extend_self_ttls(env, key, threshold, extend_to)` extends **both** `env.storage().instance()` and `env.storage().persistent()` for `key` on `create_endowment`, `top_up`, `attach_yield_vault`, `harvest_from_vault`, `harvest_yield`, `claim_bump_bounty`, and partial `withdraw_principal`.

---

## YieldVault Adapter Interface

External yield protocols (or wrapper adapters) integrate by implementing the `YieldVault` trait:

```rust
#[soroban_sdk::contractclient(name = "YieldVaultClient")]
pub trait YieldVault {
    fn deposit(env: Env, from: Address, amount: i128);
    fn withdraw(env: Env, to: Address, amount: i128) -> i128;
    fn harvest(env: Env, to: Address) -> i128;
}
```

When `attach_yield_vault` or `top_up` calls `vault.deposit(&contract_addr, &amount)`, `ForeverEndowmentContract` calls `env.authorize_as_current_contract(...)` for the sub-invocation `token.transfer(contract_addr, vault, amount)` so the vault can pull tokens securely without extra approvals.

---

### Reference `TreasuryYieldVault` Crate
A deployable reference implementation of the `YieldVault` trait is included at [`yield-vault/`](./yield-vault/src/lib.rs) (`treasury-yield-vault`), supporting `initialize`, `deposit`, `withdraw`, `fund_yield`, `harvest`, and `get_vault_state`. Run its tests with:
```bash
cd yield-vault && cargo test
```

## Contract Events

| Event | Topic(s) | Fields |
|---|---|---|
| `EndowmentCreated` | `target_contract` | `sponsor: Address, principal: i128` |
| `YieldHarvested` | `target_contract` | `yield_amount: i128, new_accrued_yield: i128` |
| `BountyClaimed` | `target_contract` | `keeper: Address, payout: i128, is_restore: bool, new_live_until_ledger: u32` |
| `KeeperUpdated` | `keeper` | `authorized: bool` |
| `PrincipalWithdrawn` | `target_contract` | `sponsor: Address, amount: i128` |

---

## Error Codes (`EndowmentError`)

| Code | Variant | Cause |
|---|---|---|
| `1` | `InvalidConfig` | Non-positive principal/amount/bounty, `min_ttl_ledgers == 0`, `extend_to_ledgers <= min_ttl_ledgers`, or vault already/not attached. |
| `2` | `EndowmentNotFound` | No endowment exists for `target_contract`. |
| `3` | `EndowmentInactive` | Endowment has been closed via full withdrawal. |
| `4` | `InsufficientFunds` | `accrued_yield` (and `principal` if fallback enabled) is below `payout`, or withdrawal exceeds `principal`. |
| `5` | `CooldownActive` | `current_ledger < last_bump_ledger + cooldown_ledgers`. |
| `6` | `Unauthorized` | Caller is not `endowment.sponsor`. |
| `7` | `AlreadyExists` | An active endowment already exists for `target_contract`. |
| `8` | `AlreadyInitialized` | `initialize` called more than once. |
| `9` | `NotInitialized` | `set_keeper` called before `initialize`. |
| `10` | `Overflow` | Checked arithmetic overflow on ledger or token amounts. |
| `11` | `UnauthorizedKeeper` | `claim_bump_bounty` caller is neither an authorized keeper nor the sponsor. |
| `12` | `InvalidProof` | `new_live_until_ledger < current_ledger + min_ttl_ledgers`. |

---

## Security & Threat Model

1. **Keeper Whitelisting:** Prevents arbitrary addresses from claiming bounties (`UnauthorizedKeeper #11`).
2. **Creation-Time Cooldown Anchor:** `last_bump_ledger` initializes to `current_ledger` on `create_endowment`, closing the 0-ledger immediate drain vector.
3. **Minimum Extended TTL Attestation:** Keepers must pass `new_live_until_ledger >= current_ledger + min_ttl_ledgers` (`InvalidProof #12`).
4. **Sponsor-Only Principal Control:** Only `endowment.sponsor` can `top_up`, `attach_yield_vault`, or `withdraw_principal` (`Unauthorized #6`).
5. **Overflow Protection:** All principal, yield, payout, and ledger additions/multiplications use `checked_add` / `checked_mul` (`Overflow #10`).

---

## Prerequisites, Build & Test

### Prerequisites
- **Rust** `1.84+` with `wasm32v1-none` target (`rustup target add wasm32v1-none`)
- **Stellar CLI** `30.0.0+`

### Run Unit Tests (11 tests)
```bash
cargo test
```
Tests in [`src/test.rs`](./src/test.rs) cover:
- Yield-funded bounty preservation of principal
- Cooldown enforcement after creation & after prior bumps
- 2x restore bounty with principal fallback
- Clean full withdrawal & `ActiveEndowments` tracking
- Rejection of unauthorized keepers, invalid TTL proofs, and non-sponsor `top_up`/`withdraw_principal`
- End-to-end `MockYieldVault` deposit, `harvest_from_vault`, bounty claim, and full principal + yield exit

### Build Optimized WASM
```bash
stellar contract build
# Output: target/wasm32v1-none/release/forever_endowment.wasm
```

---

## Deployment & CLI Usage

Use [`scripts/deploy.sh`](./scripts/deploy.sh) to build, deploy, initialize, and optionally authorize a keeper:

```bash
NETWORK=testnet \
STELLAR_ACCOUNT=<YOUR_STELLAR_CLI_KEY> \
KEEPER_ADDRESS=<G_KEEPER_PUBLIC_KEY> \
./scripts/deploy.sh
```

Environment variables supported by `scripts/deploy.sh`:
- `NETWORK`: `testnet` (default) or `mainnet`
- `STELLAR_ACCOUNT`: Stellar CLI identity name (default `default`)
- `ADMIN_ADDRESS`: Optional explicit admin `G...` address (defaults to `stellar keys address $STELLAR_ACCOUNT`)
- `KEEPER_ADDRESS`: Optional keeper `G...` address to authorize via `set_keeper`

The script prints the `export ENDOWMENT_CONTRACT_ID_<NETWORK>=C...` line to pass directly to `immortalizer-radar`.

---

## Live Testnet Deployment

| Field | Value |
|---|---|
| **Network** | Stellar Testnet (`Test SDF Network ; September 2015`) |
| **Contract ID** | `CBGOIMG7CSLOZS2GGQDUKSHUJH7U6JG3KT4SSGNDTYAOTLHIE4VB5YG7` |
| **Admin / Initial Keeper** | `GBPBD6JYO234NRIMHQBEY4QXM5ROCVCYCRZTFSOEKXBD23KQBAB3BXX5` |
| **WASM Hash** | `17ce6e7fe2d4b5161c31517609554381de1a33cbfa92b40e29593d115a6aab2a` |
| **Explorer** | [Stellar Expert (Testnet)](https://stellar.expert/explorer/testnet/contract/CBGOIMG7CSLOZS2GGQDUKSHUJH7U6JG3KT4SSGNDTYAOTLHIE4VB5YG7) |

---

## License

Licensed under the [MIT License](./LICENSE).
