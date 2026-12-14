# Security Policy

## Scope

This security policy applies to the `forever-endowment` Soroban smart contract in `src/lib.rs` and deployment scripts in `scripts/`.

## Reporting a Vulnerability

**Do not open a public GitHub issue for security vulnerabilities.**

Instead, please report vulnerabilities privately by emailing the maintainers or opening a private GitHub Security Advisory on this repository with:
- A clear description of the vulnerability and affected entrypoint(s).
- A minimal reproduction (ideally a failing `cargo test` case).
- Potential impact (e.g., fund drain, unauthorized keeper access, TTL denial-of-service).

We aim to acknowledge reports within **48 hours** and provide a remediation timeline within **5 business days**.

## Security Guarantees & Threat Model

- **Keeper Authorization:** `claim_bump_bounty` requires `keeper.require_auth()` and checks `is_keeper(keeper)` or `keeper == sponsor`.
- **Cooldown Enforcement:** `last_bump_ledger` is initialized at `create_endowment` to prevent 0-ledger immediate drains.
- **TTL Proof Check:** `new_live_until_ledger >= current_ledger + min_ttl_ledgers` is enforced on bounty claims.
- **Principal Segregation:** Principal is tracked per `target_contract` and withdrawable only by `endowment.sponsor`.
