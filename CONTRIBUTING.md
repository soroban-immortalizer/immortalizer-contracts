# Contributing to `immortalizer-contracts`

Thank you for contributing to **Soroban Immortalizer**! This repository is open to external contributors, including **Drips Wave** and **Stellar Development Foundation (SDF)** ecosystem builders.

---

## Prerequisites

- **Rust** `1.84+` (`rustup target add wasm32v1-none`)
- **Stellar CLI** `30.0.0+`
- `rustfmt` and `clippy` (`rustup component add rustfmt clippy`)

## Local Development Workflow

```bash
# Format & lint
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings

# Run all unit tests
cargo test

# Build optimized Soroban WASM
stellar contract build
```

## High-Value Contribution Areas

- **Protocol Yield Vault Adapters:** Implement concrete `YieldVault` adapters for Stellar DeFi protocols (e.g., Blend, Aquarius, yXLM).
- **Property & Fuzz Testing:** Expand `src/test.rs` with fuzz/invariant tests covering multi-keeper races, partial withdrawals, and ledger boundary overflows.
- **Gas & Footprint Optimization:** Profile WASM size and Soroban CPU/read-write instruction budgets.
- **Deployment & Verification Tooling:** Extend `scripts/deploy.sh` with multi-sig admin support and contract verification.

## Pull Request Guidelines

1. Use **Conventional Commits** (`feat:`, `fix:`, `test:`, `docs:`, `ci:`, `chore:`).
2. Keep PRs focused on a single issue or feature.
3. Ensure `cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, and `stellar contract build` all pass locally.
4. Update `README.md` if you add or modify any exported contract entrypoint, event, or error code.
