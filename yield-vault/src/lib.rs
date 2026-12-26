#![no_std]

use soroban_sdk::{
    contract, contracterror, contractevent, contractimpl, contracttype, token, Address, Env,
};

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum VaultError {
    AlreadyInitialized = 1,
    NotInitialized = 2,
    InvalidAmount = 3,
    Unauthorized = 4,
    InsufficientPrincipal = 5,
    Overflow = 6,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VaultState {
    pub admin: Address,
    pub token: Address,
    pub endowment_contract: Address,
    pub principal_deposited: i128,
    pub yield_reserve: i128,
    pub total_harvested: i128,
}

#[contracttype]
#[derive(Clone)]
pub enum VaultKey {
    State,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VaultDeposited {
    #[topic]
    pub from: Address,
    pub amount: i128,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VaultWithdrawn {
    #[topic]
    pub to: Address,
    pub amount: i128,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VaultYieldFunded {
    #[topic]
    pub funder: Address,
    pub amount: i128,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VaultYieldHarvested {
    #[topic]
    pub to: Address,
    pub amount: i128,
}

const VAULT_TTL_THRESHOLD: u32 = 50_000;
const VAULT_TTL_EXTEND_TO: u32 = 500_000;

fn load_state(env: &Env) -> Result<VaultState, VaultError> {
    env.storage()
        .instance()
        .get(&VaultKey::State)
        .ok_or(VaultError::NotInitialized)
}

fn save_state(env: &Env, state: &VaultState) {
    env.storage().instance().set(&VaultKey::State, state);
    env.storage()
        .instance()
        .extend_ttl(VAULT_TTL_THRESHOLD, VAULT_TTL_EXTEND_TO);
}

#[contract]
pub struct TreasuryYieldVault;

#[contractimpl]
impl TreasuryYieldVault {
    /// Initialize the yield vault for a specific token and ForeverEndowmentContract.
    pub fn initialize(
        env: Env,
        admin: Address,
        token: Address,
        endowment_contract: Address,
    ) -> Result<(), VaultError> {
        admin.require_auth();
        if env.storage().instance().has(&VaultKey::State) {
            return Err(VaultError::AlreadyInitialized);
        }

        let state = VaultState {
            admin,
            token,
            endowment_contract,
            principal_deposited: 0,
            yield_reserve: 0,
            total_harvested: 0,
        };
        save_state(&env, &state);
        Ok(())
    }

    /// Deposit principal from `from` (typically ForeverEndowmentContract).
    pub fn deposit(env: Env, from: Address, amount: i128) -> Result<(), VaultError> {
        from.require_auth();
        if amount <= 0 {
            return Err(VaultError::InvalidAmount);
        }

        let mut state = load_state(&env)?;
        if from != state.endowment_contract {
            return Err(VaultError::Unauthorized);
        }

        let contract_addr = env.current_contract_address();
        token::Client::new(&env, &state.token).transfer(&from, &contract_addr, &amount);

        state.principal_deposited = state
            .principal_deposited
            .checked_add(amount)
            .ok_or(VaultError::Overflow)?;
        save_state(&env, &state);

        VaultDeposited { from, amount }.publish(&env);
        Ok(())
    }

    /// Withdraw principal back to `to` (only callable by the configured endowment contract).
    pub fn withdraw(env: Env, to: Address, amount: i128) -> Result<i128, VaultError> {
        if amount <= 0 {
            return Err(VaultError::InvalidAmount);
        }

        let mut state = load_state(&env)?;
        state.endowment_contract.require_auth();
        if to != state.endowment_contract {
            return Err(VaultError::Unauthorized);
        }
        if state.principal_deposited < amount {
            return Err(VaultError::InsufficientPrincipal);
        }

        let contract_addr = env.current_contract_address();
        token::Client::new(&env, &state.token).transfer(&contract_addr, &to, &amount);

        state.principal_deposited -= amount;
        save_state(&env, &state);

        VaultWithdrawn { to, amount }.publish(&env);
        Ok(amount)
    }

    /// Fund the vault's yield reserve (e.g., from a protocol treasury or reward distributor).
    pub fn fund_yield(env: Env, funder: Address, amount: i128) -> Result<(), VaultError> {
        funder.require_auth();
        if amount <= 0 {
            return Err(VaultError::InvalidAmount);
        }

        let mut state = load_state(&env)?;
        let contract_addr = env.current_contract_address();
        token::Client::new(&env, &state.token).transfer(&funder, &contract_addr, &amount);

        state.yield_reserve = state
            .yield_reserve
            .checked_add(amount)
            .ok_or(VaultError::Overflow)?;
        save_state(&env, &state);

        VaultYieldFunded { funder, amount }.publish(&env);
        Ok(())
    }

    /// Harvest all accrued yield into `to` (must be the configured endowment contract).
    pub fn harvest(env: Env, to: Address) -> Result<i128, VaultError> {
        let mut state = load_state(&env)?;
        if to != state.endowment_contract {
            return Err(VaultError::Unauthorized);
        }

        let harvested = state.yield_reserve;
        if harvested > 0 {
            let contract_addr = env.current_contract_address();
            token::Client::new(&env, &state.token).transfer(&contract_addr, &to, &harvested);
            state.yield_reserve = 0;
            state.total_harvested = state
                .total_harvested
                .checked_add(harvested)
                .ok_or(VaultError::Overflow)?;
            VaultYieldHarvested {
                to,
                amount: harvested,
            }
            .publish(&env);
        }

        save_state(&env, &state);
        Ok(harvested)
    }

    /// Read current vault state.
    pub fn get_vault_state(env: Env) -> Result<VaultState, VaultError> {
        load_state(&env)
    }
}

#[cfg(test)]
mod test;
