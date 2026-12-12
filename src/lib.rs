#![no_std]

use soroban_sdk::{
    contract, contracterror, contractevent, contractimpl, contracttype, token, Address, Env,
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
    pub last_bump_ledger: u32,
    pub total_bumps: u64,
    pub allow_principal_fallback: bool,
    pub active: bool,
}

#[contracttype]
#[derive(Clone)]
pub enum DataKey {
    Endowment(Address), // target_contract -> Endowment
    TotalEndowments,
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
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PrincipalWithdrawn {
    #[topic]
    pub target_contract: Address,
    pub sponsor: Address,
    pub amount: i128,
}

#[contract]
pub struct ForeverEndowmentContract;

#[contractimpl]
impl ForeverEndowmentContract {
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
            last_bump_ledger: 0,
            total_bumps: 0,
            allow_principal_fallback,
            active: true,
        };

        env.storage().persistent().set(&key, &endowment);
        env.storage()
            .persistent()
            .extend_ttl(&key, min_ttl_ledgers, extend_to_ledgers);

        let count: u64 = env
            .storage()
            .instance()
            .get(&DataKey::TotalEndowments)
            .unwrap_or(0);
        env.storage()
            .instance()
            .set(&DataKey::TotalEndowments, &(count + 1));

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

        if !endowment.active {
            return Err(EndowmentError::EndowmentInactive);
        }

        let contract_addr = env.current_contract_address();
        token::Client::new(&env, &endowment.token).transfer(&sponsor, &contract_addr, &amount);

        endowment.principal += amount;
        env.storage().persistent().set(&key, &endowment);
        env.storage().persistent().extend_ttl(
            &key,
            endowment.min_ttl_ledgers,
            endowment.extend_to_ledgers,
        );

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

        endowment.accrued_yield += yield_amount;
        env.storage().persistent().set(&key, &endowment);

        YieldHarvested {
            target_contract,
            yield_amount,
            new_accrued_yield: endowment.accrued_yield,
        }
        .publish(&env);

        Ok(endowment)
    }

    /// Permissionless keeper bounty claim after extending/restoring `target_contract` TTL.
    /// Pays from `accrued_yield` first; falls back to `principal` only if `allow_principal_fallback` is true.
    /// Restore operations (`is_restore = true`) pay 2x bounty to compensate higher restoration gas.
    pub fn claim_bump_bounty(
        env: Env,
        target_contract: Address,
        keeper: Address,
        is_restore: bool,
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

        let current_ledger = env.ledger().sequence();
        if endowment.last_bump_ledger > 0
            && current_ledger < endowment.last_bump_ledger + endowment.cooldown_ledgers
        {
            return Err(EndowmentError::CooldownActive);
        }

        let payout = if is_restore {
            endowment.bounty_per_bump * 2
        } else {
            endowment.bounty_per_bump
        };

        if endowment.accrued_yield >= payout {
            endowment.accrued_yield -= payout;
        } else if endowment.allow_principal_fallback {
            let total_available = endowment.accrued_yield + endowment.principal;
            if total_available < payout {
                return Err(EndowmentError::InsufficientFunds);
            }
            let remainder = payout - endowment.accrued_yield;
            endowment.accrued_yield = 0;
            endowment.principal -= remainder;
        } else {
            return Err(EndowmentError::InsufficientFunds);
        }

        endowment.last_bump_ledger = current_ledger;
        endowment.total_bumps += 1;

        let contract_addr = env.current_contract_address();
        token::Client::new(&env, &endowment.token).transfer(&contract_addr, &keeper, &payout);

        env.storage().persistent().set(&key, &endowment);
        env.storage().persistent().extend_ttl(
            &key,
            endowment.min_ttl_ledgers,
            endowment.extend_to_ledgers,
        );

        BountyClaimed {
            target_contract,
            keeper,
            payout,
            is_restore,
        }
        .publish(&env);

        Ok(payout)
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
        if amount > endowment.principal {
            return Err(EndowmentError::InsufficientFunds);
        }

        endowment.principal -= amount;
        let mut transfer_out = amount;
        if endowment.principal == 0 {
            endowment.active = false;
            transfer_out += endowment.accrued_yield;
            endowment.accrued_yield = 0;
        }

        let contract_addr = env.current_contract_address();
        token::Client::new(&env, &endowment.token).transfer(&contract_addr, &sponsor, &transfer_out);

        env.storage().persistent().set(&key, &endowment);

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
}

#[cfg(test)]
mod test;
