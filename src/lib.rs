#![no_std]

use soroban_sdk::{
    auth::{ContractContext, InvokerContractAuthEntry, SubContractInvocation},
    contract, contracterror, contractevent, contractimpl, contracttype, token, vec, Address, Env,
    IntoVal, Symbol,
};

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum EndowmentError {
    InvalidConfig = 1,
    EndowmentNotFound = 2,
    EndowmentInactive = 3,
    InsufficientFunds = 4,
    CooldownActive = 5,
    Unauthorized = 6,
    AlreadyExists = 7,
    AlreadyInitialized = 8,
    NotInitialized = 9,
    Overflow = 10,
    UnauthorizedKeeper = 11,
    InvalidProof = 12,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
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

#[contracttype]
#[derive(Clone)]
pub enum DataKey {
    Admin,
    Keeper(Address),
    Endowment(Address), // target_contract -> Endowment
    TotalEndowments,
    ActiveEndowments,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EndowmentCreated {
    #[topic]
    pub target_contract: Address,
    pub sponsor: Address,
    pub principal: i128,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct YieldHarvested {
    #[topic]
    pub target_contract: Address,
    pub yield_amount: i128,
    pub new_accrued_yield: i128,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BountyClaimed {
    #[topic]
    pub target_contract: Address,
    pub keeper: Address,
    pub payout: i128,
    pub is_restore: bool,
    pub new_live_until_ledger: u32,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KeeperUpdated {
    #[topic]
    pub keeper: Address,
    pub authorized: bool,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PrincipalWithdrawn {
    #[topic]
    pub target_contract: Address,
    pub sponsor: Address,
    pub amount: i128,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EndowmentConfigUpdated {
    #[topic]
    pub target_contract: Address,
    pub sponsor: Address,
    pub min_ttl_ledgers: u32,
    pub extend_to_ledgers: u32,
    pub bounty_per_bump: i128,
    pub cooldown_ledgers: u32,
    pub allow_principal_fallback: bool,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct YieldVaultDetached {
    #[topic]
    pub target_contract: Address,
    pub sponsor: Address,
    pub vault: Address,
    pub principal_returned: i128,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AdminTransferred {
    #[topic]
    pub previous_admin: Address,
    pub new_admin: Address,
}

const ADMIN_TTL_THRESHOLD: u32 = 50_000;
const ADMIN_TTL_EXTEND_TO: u32 = 500_000;

#[soroban_sdk::contractclient(name = "YieldVaultClient")]
pub trait YieldVault {
    fn deposit(env: Env, from: Address, amount: i128);
    fn withdraw(env: Env, to: Address, amount: i128) -> i128;
    fn harvest(env: Env, to: Address) -> i128;
}

fn extend_self_ttls(env: &Env, key: &DataKey, threshold: u32, extend_to: u32) {
    env.storage().instance().extend_ttl(threshold, extend_to);
    env.storage()
        .persistent()
        .extend_ttl(key, threshold, extend_to);
}

fn authorize_vault_transfer(
    env: &Env,
    token_addr: &Address,
    from: &Address,
    vault: &Address,
    amount: i128,
) {
    env.authorize_as_current_contract(vec![
        env,
        InvokerContractAuthEntry::Contract(SubContractInvocation {
            context: ContractContext {
                contract: token_addr.clone(),
                fn_name: Symbol::new(env, "transfer"),
                args: (from.clone(), vault.clone(), amount).into_val(env),
            },
            sub_invocations: vec![env],
        }),
    ]);
}

fn payout_bounty(
    env: &Env,
    key: &DataKey,
    target_contract: Address,
    keeper: Address,
    is_restore: bool,
    new_live_until_ledger: u32,
    current_ledger: u32,
    endowment: &mut Endowment,
) -> Result<i128, EndowmentError> {
    let payout = if is_restore {
        endowment
            .bounty_per_bump
            .checked_mul(2)
            .ok_or(EndowmentError::Overflow)?
    } else {
        endowment.bounty_per_bump
    };

    if endowment.accrued_yield >= payout {
        endowment.accrued_yield -= payout;
    } else if endowment.allow_principal_fallback {
        let total_available = endowment
            .accrued_yield
            .checked_add(endowment.principal)
            .ok_or(EndowmentError::Overflow)?;
        if total_available < payout {
            return Err(EndowmentError::InsufficientFunds);
        }
        let remainder = payout - endowment.accrued_yield;
        endowment.accrued_yield = 0;
        endowment.principal -= remainder;
        if remainder > 0 {
            if let Some(vault) = endowment.yield_vault.clone() {
                let contract_addr = env.current_contract_address();
                let withdrawn =
                    YieldVaultClient::new(env, &vault).withdraw(&contract_addr, &remainder);
                if withdrawn < remainder {
                    return Err(EndowmentError::InsufficientFunds);
                }
            }
        }
    } else {
        return Err(EndowmentError::InsufficientFunds);
    }

    endowment.last_bump_ledger = current_ledger;
    endowment.total_bumps = endowment
        .total_bumps
        .checked_add(1)
        .ok_or(EndowmentError::Overflow)?;

    let contract_addr = env.current_contract_address();
    token::Client::new(env, &endowment.token).transfer(&contract_addr, &keeper, &payout);

    env.storage().persistent().set(key, endowment);
    extend_self_ttls(
        env,
        key,
        endowment.min_ttl_ledgers,
        endowment.extend_to_ledgers,
    );

    BountyClaimed {
        target_contract,
        keeper,
        payout,
        is_restore,
        new_live_until_ledger,
    }
    .publish(env);

    Ok(payout)
}

#[contract]
pub struct ForeverEndowmentContract;

#[contractimpl]
impl ForeverEndowmentContract {
    /// Initialize the contract admin who can authorize keepers.
    pub fn initialize(env: Env, admin: Address) -> Result<(), EndowmentError> {
        admin.require_auth();
        if env.storage().instance().has(&DataKey::Admin) {
            return Err(EndowmentError::AlreadyInitialized);
        }
        env.storage().instance().set(&DataKey::Admin, &admin);
        env.storage()
            .instance()
            .extend_ttl(ADMIN_TTL_THRESHOLD, ADMIN_TTL_EXTEND_TO);
        Ok(())
    }

    /// Authorize or revoke a keeper address. Admin-only.
    pub fn set_keeper(env: Env, keeper: Address, authorized: bool) -> Result<(), EndowmentError> {
        let admin: Address = env
            .storage()
            .instance()
            .get(&DataKey::Admin)
            .ok_or(EndowmentError::NotInitialized)?;
        admin.require_auth();

        let key = DataKey::Keeper(keeper.clone());
        if authorized {
            env.storage().persistent().set(&key, &true);
            env.storage()
                .persistent()
                .extend_ttl(&key, ADMIN_TTL_THRESHOLD, ADMIN_TTL_EXTEND_TO);
        } else {
            env.storage().persistent().remove(&key);
        }

        env.storage()
            .instance()
            .extend_ttl(ADMIN_TTL_THRESHOLD, ADMIN_TTL_EXTEND_TO);

        KeeperUpdated { keeper, authorized }.publish(&env);
        Ok(())
    }

    /// Check if an address is an authorized keeper.
    pub fn is_keeper(env: Env, keeper: Address) -> bool {
        env.storage()
            .persistent()
            .get(&DataKey::Keeper(keeper))
            .unwrap_or(false)
    }

    /// Return the current admin address if initialized.
    pub fn get_admin(env: Env) -> Option<Address> {
        env.storage().instance().get(&DataKey::Admin)
    }

    /// Rotate the contract admin address. Current admin-only.
    pub fn transfer_admin(env: Env, new_admin: Address) -> Result<(), EndowmentError> {
        let admin: Address = env
            .storage()
            .instance()
            .get(&DataKey::Admin)
            .ok_or(EndowmentError::NotInitialized)?;
        admin.require_auth();

        env.storage().instance().set(&DataKey::Admin, &new_admin);
        env.storage()
            .instance()
            .extend_ttl(ADMIN_TTL_THRESHOLD, ADMIN_TTL_EXTEND_TO);

        AdminTransferred {
            previous_admin: admin,
            new_admin,
        }
        .publish(&env);

        Ok(())
    }

    /// Attach a non-custodial Forever Endowment to a Soroban target_contract.
    /// Principal stays segregated per target_contract and can be withdrawn anytime by `sponsor`.
    #[allow(clippy::too_many_arguments)]
    pub fn create_endowment(
        env: Env,
        sponsor: Address,
        target_contract: Address,
        token: Address,
        principal: i128,
        min_ttl_ledgers: u32,
        extend_to_ledgers: u32,
        bounty_per_bump: i128,
        cooldown_ledgers: u32,
        allow_principal_fallback: bool,
    ) -> Result<Endowment, EndowmentError> {
        sponsor.require_auth();

        if principal <= 0
            || bounty_per_bump <= 0
            || min_ttl_ledgers == 0
            || extend_to_ledgers <= min_ttl_ledgers
        {
            return Err(EndowmentError::InvalidConfig);
        }

        let key = DataKey::Endowment(target_contract.clone());
        if let Some(existing) = env.storage().persistent().get::<DataKey, Endowment>(&key) {
            if existing.active {
                return Err(EndowmentError::AlreadyExists);
            }
        }

        let contract_addr = env.current_contract_address();
        token::Client::new(&env, &token).transfer(&sponsor, &contract_addr, &principal);

        let current_ledger = env.ledger().sequence();
        let endowment = Endowment {
            sponsor: sponsor.clone(),
            target_contract: target_contract.clone(),
            token,
            principal,
            accrued_yield: 0,
            min_ttl_ledgers,
            extend_to_ledgers,
            bounty_per_bump,
            cooldown_ledgers,
            created_ledger: current_ledger,
            last_bump_ledger: current_ledger,
            total_bumps: 0,
            allow_principal_fallback,
            active: true,
            yield_vault: None,
        };

        env.storage().persistent().set(&key, &endowment);
        extend_self_ttls(&env, &key, min_ttl_ledgers, extend_to_ledgers);

        let count: u64 = env
            .storage()
            .instance()
            .get(&DataKey::TotalEndowments)
            .unwrap_or(0);
        let next_count = count.checked_add(1).ok_or(EndowmentError::Overflow)?;
        env.storage()
            .instance()
            .set(&DataKey::TotalEndowments, &next_count);

        let active_count: u64 = env
            .storage()
            .instance()
            .get(&DataKey::ActiveEndowments)
            .unwrap_or(0);
        let next_active = active_count
            .checked_add(1)
            .ok_or(EndowmentError::Overflow)?;
        env.storage()
            .instance()
            .set(&DataKey::ActiveEndowments, &next_active);

        EndowmentCreated {
            target_contract,
            sponsor,
            principal,
        }
        .publish(&env);

        Ok(endowment)
    }

    /// Sponsor adds more principal to an active endowment.
    pub fn top_up(
        env: Env,
        sponsor: Address,
        target_contract: Address,
        amount: i128,
    ) -> Result<Endowment, EndowmentError> {
        sponsor.require_auth();
        if amount <= 0 {
            return Err(EndowmentError::InvalidConfig);
        }

        let key = DataKey::Endowment(target_contract.clone());
        let mut endowment: Endowment = env
            .storage()
            .persistent()
            .get(&key)
            .ok_or(EndowmentError::EndowmentNotFound)?;

        if endowment.sponsor != sponsor {
            return Err(EndowmentError::Unauthorized);
        }
        if !endowment.active {
            return Err(EndowmentError::EndowmentInactive);
        }

        let contract_addr = env.current_contract_address();
        token::Client::new(&env, &endowment.token).transfer(&sponsor, &contract_addr, &amount);

        if let Some(vault) = endowment.yield_vault.clone() {
            authorize_vault_transfer(&env, &endowment.token, &contract_addr, &vault, amount);
            YieldVaultClient::new(&env, &vault).deposit(&contract_addr, &amount);
        }

        endowment.principal = endowment
            .principal
            .checked_add(amount)
            .ok_or(EndowmentError::Overflow)?;
        env.storage().persistent().set(&key, &endowment);
        extend_self_ttls(
            &env,
            &key,
            endowment.min_ttl_ledgers,
            endowment.extend_to_ledgers,
        );

        Ok(endowment)
    }

    /// Attach an external YieldVault adapter and deposit the endowment's principal into it.
    pub fn attach_yield_vault(
        env: Env,
        sponsor: Address,
        target_contract: Address,
        vault: Address,
    ) -> Result<Endowment, EndowmentError> {
        sponsor.require_auth();

        let key = DataKey::Endowment(target_contract.clone());
        let mut endowment: Endowment = env
            .storage()
            .persistent()
            .get(&key)
            .ok_or(EndowmentError::EndowmentNotFound)?;

        if endowment.sponsor != sponsor {
            return Err(EndowmentError::Unauthorized);
        }
        if !endowment.active {
            return Err(EndowmentError::EndowmentInactive);
        }
        if endowment.yield_vault.is_some() {
            return Err(EndowmentError::InvalidConfig);
        }

        let contract_addr = env.current_contract_address();
        authorize_vault_transfer(
            &env,
            &endowment.token,
            &contract_addr,
            &vault,
            endowment.principal,
        );
        YieldVaultClient::new(&env, &vault).deposit(&contract_addr, &endowment.principal);

        endowment.yield_vault = Some(vault);
        env.storage().persistent().set(&key, &endowment);
        extend_self_ttls(
            &env,
            &key,
            endowment.min_ttl_ledgers,
            endowment.extend_to_ledgers,
        );

        Ok(endowment)
    }

    /// Sponsor updates TTL thresholds, bounty, cooldown, or principal fallback policy on an active endowment.
    #[allow(clippy::too_many_arguments)]
    pub fn update_config(
        env: Env,
        sponsor: Address,
        target_contract: Address,
        min_ttl_ledgers: u32,
        extend_to_ledgers: u32,
        bounty_per_bump: i128,
        cooldown_ledgers: u32,
        allow_principal_fallback: bool,
    ) -> Result<Endowment, EndowmentError> {
        sponsor.require_auth();

        if bounty_per_bump <= 0 || min_ttl_ledgers == 0 || extend_to_ledgers <= min_ttl_ledgers {
            return Err(EndowmentError::InvalidConfig);
        }

        let key = DataKey::Endowment(target_contract.clone());
        let mut endowment: Endowment = env
            .storage()
            .persistent()
            .get(&key)
            .ok_or(EndowmentError::EndowmentNotFound)?;

        if endowment.sponsor != sponsor {
            return Err(EndowmentError::Unauthorized);
        }
        if !endowment.active {
            return Err(EndowmentError::EndowmentInactive);
        }

        endowment.min_ttl_ledgers = min_ttl_ledgers;
        endowment.extend_to_ledgers = extend_to_ledgers;
        endowment.bounty_per_bump = bounty_per_bump;
        endowment.cooldown_ledgers = cooldown_ledgers;
        endowment.allow_principal_fallback = allow_principal_fallback;

        env.storage().persistent().set(&key, &endowment);
        extend_self_ttls(&env, &key, min_ttl_ledgers, extend_to_ledgers);

        EndowmentConfigUpdated {
            target_contract,
            sponsor,
            min_ttl_ledgers,
            extend_to_ledgers,
            bounty_per_bump,
            cooldown_ledgers,
            allow_principal_fallback,
        }
        .publish(&env);

        Ok(endowment)
    }

    /// Detach an external YieldVault adapter and return the full principal to this contract.
    pub fn detach_yield_vault(
        env: Env,
        sponsor: Address,
        target_contract: Address,
    ) -> Result<Endowment, EndowmentError> {
        sponsor.require_auth();

        let key = DataKey::Endowment(target_contract.clone());
        let mut endowment: Endowment = env
            .storage()
            .persistent()
            .get(&key)
            .ok_or(EndowmentError::EndowmentNotFound)?;

        if endowment.sponsor != sponsor {
            return Err(EndowmentError::Unauthorized);
        }
        if !endowment.active {
            return Err(EndowmentError::EndowmentInactive);
        }

        let vault = endowment
            .yield_vault
            .clone()
            .ok_or(EndowmentError::InvalidConfig)?;
        let contract_addr = env.current_contract_address();
        let withdrawn =
            YieldVaultClient::new(&env, &vault).withdraw(&contract_addr, &endowment.principal);
        if withdrawn < endowment.principal {
            return Err(EndowmentError::InsufficientFunds);
        }

        endowment.yield_vault = None;
        env.storage().persistent().set(&key, &endowment);
        extend_self_ttls(
            &env,
            &key,
            endowment.min_ttl_ledgers,
            endowment.extend_to_ledgers,
        );

        YieldVaultDetached {
            target_contract,
            sponsor,
            vault,
            principal_returned: withdrawn,
        }
        .publish(&env);

        Ok(endowment)
    }

    /// Permissionlessly harvest yield from the attached YieldVault adapter into `accrued_yield`.
    pub fn harvest_from_vault(
        env: Env,
        target_contract: Address,
    ) -> Result<Endowment, EndowmentError> {
        let key = DataKey::Endowment(target_contract.clone());
        let mut endowment: Endowment = env
            .storage()
            .persistent()
            .get(&key)
            .ok_or(EndowmentError::EndowmentNotFound)?;

        if !endowment.active {
            return Err(EndowmentError::EndowmentInactive);
        }

        let vault = endowment
            .yield_vault
            .clone()
            .ok_or(EndowmentError::InvalidConfig)?;

        let contract_addr = env.current_contract_address();
        let harvested = YieldVaultClient::new(&env, &vault).harvest(&contract_addr);
        if harvested > 0 {
            endowment.accrued_yield = endowment
                .accrued_yield
                .checked_add(harvested)
                .ok_or(EndowmentError::Overflow)?;
        }

        env.storage().persistent().set(&key, &endowment);
        extend_self_ttls(
            &env,
            &key,
            endowment.min_ttl_ledgers,
            endowment.extend_to_ledgers,
        );

        if harvested > 0 {
            YieldHarvested {
                target_contract,
                yield_amount: harvested,
                new_accrued_yield: endowment.accrued_yield,
            }
            .publish(&env);
        }

        Ok(endowment)
    }

    /// Deposit harvested yield into an endowment so keepers are paid from yield without touching principal.
    pub fn harvest_yield(
        env: Env,
        yield_source: Address,
        target_contract: Address,
        yield_amount: i128,
    ) -> Result<Endowment, EndowmentError> {
        yield_source.require_auth();
        if yield_amount <= 0 {
            return Err(EndowmentError::InvalidConfig);
        }

        let key = DataKey::Endowment(target_contract.clone());
        let mut endowment: Endowment = env
            .storage()
            .persistent()
            .get(&key)
            .ok_or(EndowmentError::EndowmentNotFound)?;

        if !endowment.active {
            return Err(EndowmentError::EndowmentInactive);
        }

        let contract_addr = env.current_contract_address();
        token::Client::new(&env, &endowment.token).transfer(
            &yield_source,
            &contract_addr,
            &yield_amount,
        );

        endowment.accrued_yield = endowment
            .accrued_yield
            .checked_add(yield_amount)
            .ok_or(EndowmentError::Overflow)?;
        env.storage().persistent().set(&key, &endowment);
        extend_self_ttls(
            &env,
            &key,
            endowment.min_ttl_ledgers,
            endowment.extend_to_ledgers,
        );

        YieldHarvested {
            target_contract,
            yield_amount,
            new_accrued_yield: endowment.accrued_yield,
        }
        .publish(&env);

        Ok(endowment)
    }

    /// Authorized keeper or sponsor bounty claim after extending/restoring `target_contract` TTL.
    /// Pays from `accrued_yield` first; falls back to `principal` only if `allow_principal_fallback` is true.
    /// Restore operations (`is_restore = true`) pay 2x bounty to compensate higher restoration gas.
    pub fn claim_bump_bounty(
        env: Env,
        target_contract: Address,
        keeper: Address,
        is_restore: bool,
        new_live_until_ledger: u32,
    ) -> Result<i128, EndowmentError> {
        keeper.require_auth();

        let key = DataKey::Endowment(target_contract.clone());
        let mut endowment: Endowment = env
            .storage()
            .persistent()
            .get(&key)
            .ok_or(EndowmentError::EndowmentNotFound)?;

        if !endowment.active {
            return Err(EndowmentError::EndowmentInactive);
        }

        if !Self::is_keeper(env.clone(), keeper.clone()) && keeper != endowment.sponsor {
            return Err(EndowmentError::UnauthorizedKeeper);
        }

        let current_ledger = env.ledger().sequence();
        let next_allowed = endowment
            .last_bump_ledger
            .checked_add(endowment.cooldown_ledgers)
            .ok_or(EndowmentError::Overflow)?;
        if current_ledger < next_allowed {
            return Err(EndowmentError::CooldownActive);
        }

        let min_required = current_ledger
            .checked_add(endowment.min_ttl_ledgers)
            .ok_or(EndowmentError::Overflow)?;
        if new_live_until_ledger < min_required {
            return Err(EndowmentError::InvalidProof);
        }

        payout_bounty(
            &env,
            &key,
            target_contract,
            keeper,
            is_restore,
            new_live_until_ledger,
            current_ledger,
            &mut endowment,
        )
    }

    /// Permissionless, trustless TTL bump and bounty claim.
    /// Any caller can invoke this after cooldown: the contract atomically extends
    /// `target_contract`'s instance and WASM code TTL on-chain via `env.deployer().extend_ttl`
    /// before paying the 1x bounty from `accrued_yield` (or `principal` if fallback enabled).
    pub fn execute_bump(
        env: Env,
        target_contract: Address,
        caller: Address,
    ) -> Result<i128, EndowmentError> {
        caller.require_auth();

        let key = DataKey::Endowment(target_contract.clone());
        let mut endowment: Endowment = env
            .storage()
            .persistent()
            .get(&key)
            .ok_or(EndowmentError::EndowmentNotFound)?;

        if !endowment.active {
            return Err(EndowmentError::EndowmentInactive);
        }

        let current_ledger = env.ledger().sequence();
        let next_allowed = endowment
            .last_bump_ledger
            .checked_add(endowment.cooldown_ledgers)
            .ok_or(EndowmentError::Overflow)?;
        if current_ledger < next_allowed {
            return Err(EndowmentError::CooldownActive);
        }

        env.deployer().extend_ttl(
            target_contract.clone(),
            endowment.min_ttl_ledgers,
            endowment.extend_to_ledgers,
        );

        let new_live_until_ledger = current_ledger.saturating_add(endowment.extend_to_ledgers);
        payout_bounty(
            &env,
            &key,
            target_contract,
            caller,
            false,
            new_live_until_ledger,
            current_ledger,
            &mut endowment,
        )
    }

    /// Sponsor-only withdrawal of principal (plus any remaining yield when withdrawing full principal).
    pub fn withdraw_principal(
        env: Env,
        sponsor: Address,
        target_contract: Address,
        amount: i128,
    ) -> Result<(), EndowmentError> {
        sponsor.require_auth();
        if amount <= 0 {
            return Err(EndowmentError::InvalidConfig);
        }

        let key = DataKey::Endowment(target_contract.clone());
        let mut endowment: Endowment = env
            .storage()
            .persistent()
            .get(&key)
            .ok_or(EndowmentError::EndowmentNotFound)?;

        if endowment.sponsor != sponsor {
            return Err(EndowmentError::Unauthorized);
        }
        if !endowment.active {
            return Err(EndowmentError::EndowmentInactive);
        }
        if amount > endowment.principal {
            return Err(EndowmentError::InsufficientFunds);
        }

        let contract_addr = env.current_contract_address();
        if let Some(vault) = endowment.yield_vault.clone() {
            let withdrawn = YieldVaultClient::new(&env, &vault).withdraw(&contract_addr, &amount);
            if withdrawn < amount {
                return Err(EndowmentError::InsufficientFunds);
            }
        }

        endowment.principal -= amount;
        let mut transfer_out = amount;
        if endowment.principal == 0 {
            endowment.active = false;
            transfer_out = transfer_out
                .checked_add(endowment.accrued_yield)
                .ok_or(EndowmentError::Overflow)?;
            endowment.accrued_yield = 0;

            let active_count: u64 = env
                .storage()
                .instance()
                .get(&DataKey::ActiveEndowments)
                .unwrap_or(0);
            env.storage()
                .instance()
                .set(&DataKey::ActiveEndowments, &active_count.saturating_sub(1));
        }

        token::Client::new(&env, &endowment.token).transfer(
            &contract_addr,
            &sponsor,
            &transfer_out,
        );

        env.storage().persistent().set(&key, &endowment);
        if endowment.active {
            extend_self_ttls(
                &env,
                &key,
                endowment.min_ttl_ledgers,
                endowment.extend_to_ledgers,
            );
        }

        PrincipalWithdrawn {
            target_contract,
            sponsor,
            amount: transfer_out,
        }
        .publish(&env);

        Ok(())
    }

    pub fn get_endowment(env: Env, target_contract: Address) -> Option<Endowment> {
        env.storage()
            .persistent()
            .get(&DataKey::Endowment(target_contract))
    }

    pub fn get_total_endowments(env: Env) -> u64 {
        env.storage()
            .instance()
            .get(&DataKey::TotalEndowments)
            .unwrap_or(0)
    }

    pub fn get_active_endowments(env: Env) -> u64 {
        env.storage()
            .instance()
            .get(&DataKey::ActiveEndowments)
            .unwrap_or(0)
    }
}

#[cfg(test)]
mod test;
