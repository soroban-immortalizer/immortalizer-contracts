#![cfg(test)]

use super::*;
use soroban_sdk::{
    testutils::{Address as _, Ledger},
    token::{Client as TokenClient, StellarAssetClient},
    Address, Env,
};

fn create_token<'a>(
    env: &Env,
    admin: &Address,
) -> (Address, StellarAssetClient<'a>, TokenClient<'a>) {
    let sac = env.register_stellar_asset_contract_v2(admin.clone());
    let addr = sac.address();
    (
        addr.clone(),
        StellarAssetClient::new(env, &addr),
        TokenClient::new(env, &addr),
    )
}

#[test]
fn test_yield_funded_forever_endowment_preserves_principal() {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().with_mut(|l| l.sequence_number = 100_000);

    let contract_id = env.register(ForeverEndowmentContract, ());
    let client = ForeverEndowmentContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    let sponsor = Address::generate(&env);
    let yield_source = Address::generate(&env);
    let keeper = Address::generate(&env);
    let target = Address::generate(&env);

    client.initialize(&admin);
    client.set_keeper(&keeper, &true);

    let (token_addr, token_sac, token_client) = create_token(&env, &admin);
    token_sac.mint(&sponsor, &10_000);
    token_sac.mint(&yield_source, &500);

    client.create_endowment(
        &sponsor,
        &target,
        &token_addr,
        &10_000,
        &50_000,
        &500_000,
        &50,
        &1_000,
        &false,
    );
    assert_eq!(client.get_total_endowments(), 1);
    assert_eq!(client.get_active_endowments(), 1);

    // Harvest 120 tokens of yield
    client.harvest_yield(&yield_source, &target, &120);

    // Advance past cooldown (1000 ledgers)
    env.ledger().with_mut(|l| l.sequence_number = 101_000);

    // Keeper claims bump bounty -> paid from yield, principal stays 10,000
    let payout = client.claim_bump_bounty(&target, &keeper, &false, &601_000);
    assert_eq!(payout, 50);
    assert_eq!(token_client.balance(&keeper), 50);

    let stored = client.get_endowment(&target).unwrap();
    assert_eq!(stored.principal, 10_000);
    assert_eq!(stored.accrued_yield, 70);
    assert_eq!(stored.total_bumps, 1);
}

#[test]
#[should_panic(expected = "Error(Contract, #5)")]
fn test_cooldown_prevents_spam_bounties() {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().with_mut(|l| l.sequence_number = 100_000);

    let contract_id = env.register(ForeverEndowmentContract, ());
    let client = ForeverEndowmentContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    let sponsor = Address::generate(&env);
    let yield_source = Address::generate(&env);
    let keeper = Address::generate(&env);
    let target = Address::generate(&env);

    client.initialize(&admin);
    client.set_keeper(&keeper, &true);

    let (token_addr, token_sac, _) = create_token(&env, &admin);
    token_sac.mint(&sponsor, &5_000);
    token_sac.mint(&yield_source, &500);

    client.create_endowment(
        &sponsor,
        &target,
        &token_addr,
        &5_000,
        &50_000,
        &500_000,
        &50,
        &1_000,
        &false,
    );
    client.harvest_yield(&yield_source, &target, &500);

    env.ledger().with_mut(|l| l.sequence_number = 101_000);
    client.claim_bump_bounty(&target, &keeper, &false, &601_000);
    // Second claim only 10 ledgers later (cooldown is 1000) -> panic #5
    env.ledger().with_mut(|l| l.sequence_number = 101_010);
    client.claim_bump_bounty(&target, &keeper, &false, &601_010);
}

#[test]
fn test_restore_bounty_and_principal_fallback() {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().with_mut(|l| l.sequence_number = 200_000);

    let contract_id = env.register(ForeverEndowmentContract, ());
    let client = ForeverEndowmentContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    let sponsor = Address::generate(&env);
    let keeper = Address::generate(&env);
    let target = Address::generate(&env);

    client.initialize(&admin);
    client.set_keeper(&keeper, &true);

    let (token_addr, token_sac, token_client) = create_token(&env, &admin);
    token_sac.mint(&sponsor, &1_000);

    // allow_principal_fallback = true, bounty = 40 -> restore pays 80
    client.create_endowment(
        &sponsor,
        &target,
        &token_addr,
        &1_000,
        &20_000,
        &200_000,
        &40,
        &500,
        &true,
    );

    env.ledger().with_mut(|l| l.sequence_number = 200_500);
    let payout = client.claim_bump_bounty(&target, &keeper, &true, &400_500);
    assert_eq!(payout, 80);
    assert_eq!(token_client.balance(&keeper), 80);

    let stored = client.get_endowment(&target).unwrap();
    assert_eq!(stored.principal, 920);
}

#[test]
fn test_withdraw_principal_exits_cleanly() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(ForeverEndowmentContract, ());
    let client = ForeverEndowmentContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    let sponsor = Address::generate(&env);
    let target = Address::generate(&env);

    let (token_addr, token_sac, token_client) = create_token(&env, &admin);
    token_sac.mint(&sponsor, &2_000);

    client.create_endowment(
        &sponsor,
        &target,
        &token_addr,
        &2_000,
        &20_000,
        &200_000,
        &25,
        &500,
        &false,
    );
    client.withdraw_principal(&sponsor, &target, &2_000);

    assert_eq!(token_client.balance(&sponsor), 2_000);
    let stored = client.get_endowment(&target).unwrap();
    assert!(!stored.active);
}

#[test]
#[should_panic(expected = "Error(Contract, #11)")]
fn test_unauthorized_keeper_rejected() {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().with_mut(|l| l.sequence_number = 100_000);

    let contract_id = env.register(ForeverEndowmentContract, ());
    let client = ForeverEndowmentContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    let sponsor = Address::generate(&env);
    let rogue_keeper = Address::generate(&env);
    let target = Address::generate(&env);

    client.initialize(&admin);
    let (token_addr, token_sac, _) = create_token(&env, &admin);
    token_sac.mint(&sponsor, &1_000);

    client.create_endowment(
        &sponsor,
        &target,
        &token_addr,
        &1_000,
        &20_000,
        &200_000,
        &40,
        &500,
        &true,
    );

    env.ledger().with_mut(|l| l.sequence_number = 100_500);
    client.claim_bump_bounty(&target, &rogue_keeper, &false, &300_500);
}

#[test]
#[should_panic(expected = "Error(Contract, #5)")]
fn test_immediate_bounty_claim_after_creation_rejected_by_cooldown() {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().with_mut(|l| l.sequence_number = 100_000);

    let contract_id = env.register(ForeverEndowmentContract, ());
    let client = ForeverEndowmentContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    let sponsor = Address::generate(&env);
    let keeper = Address::generate(&env);
    let target = Address::generate(&env);

    client.initialize(&admin);
    client.set_keeper(&keeper, &true);

    let (token_addr, token_sac, _) = create_token(&env, &admin);
    token_sac.mint(&sponsor, &1_000);

    client.create_endowment(
        &sponsor,
        &target,
        &token_addr,
        &1_000,
        &20_000,
        &200_000,
        &40,
        &500,
        &true,
    );
    // Attempt immediate claim at creation ledger -> Error #5 (CooldownActive)
    client.claim_bump_bounty(&target, &keeper, &false, &300_000);
}

#[test]
#[should_panic(expected = "Error(Contract, #12)")]
fn test_invalid_ttl_proof_rejected() {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().with_mut(|l| l.sequence_number = 100_000);

    let contract_id = env.register(ForeverEndowmentContract, ());
    let client = ForeverEndowmentContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    let sponsor = Address::generate(&env);
    let keeper = Address::generate(&env);
    let target = Address::generate(&env);

    client.initialize(&admin);
    client.set_keeper(&keeper, &true);

    let (token_addr, token_sac, _) = create_token(&env, &admin);
    token_sac.mint(&sponsor, &1_000);

    client.create_endowment(
        &sponsor,
        &target,
        &token_addr,
        &1_000,
        &20_000,
        &200_000,
        &40,
        &500,
        &true,
    );

    env.ledger().with_mut(|l| l.sequence_number = 100_500);
    // new_live_until_ledger (110_000) < current_ledger (100_500) + min_ttl_ledgers (20_000)
    client.claim_bump_bounty(&target, &keeper, &false, &110_000);
}

#[test]
#[should_panic(expected = "Error(Contract, #6)")]
fn test_non_sponsor_top_up_rejected() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(ForeverEndowmentContract, ());
    let client = ForeverEndowmentContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    let sponsor = Address::generate(&env);
    let attacker = Address::generate(&env);
    let target = Address::generate(&env);

    let (token_addr, token_sac, _) = create_token(&env, &admin);
    token_sac.mint(&sponsor, &1_000);
    token_sac.mint(&attacker, &500);

    client.create_endowment(
        &sponsor,
        &target,
        &token_addr,
        &1_000,
        &20_000,
        &200_000,
        &40,
        &500,
        &false,
    );
    client.top_up(&attacker, &target, &500);
}

#[test]
#[should_panic(expected = "Error(Contract, #6)")]
fn test_non_sponsor_withdraw_rejected() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(ForeverEndowmentContract, ());
    let client = ForeverEndowmentContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    let sponsor = Address::generate(&env);
    let attacker = Address::generate(&env);
    let target = Address::generate(&env);

    let (token_addr, token_sac, _) = create_token(&env, &admin);
    token_sac.mint(&sponsor, &1_000);

    client.create_endowment(
        &sponsor,
        &target,
        &token_addr,
        &1_000,
        &20_000,
        &200_000,
        &40,
        &500,
        &false,
    );
    client.withdraw_principal(&attacker, &target, &500);
}

#[contracttype]
#[derive(Clone)]
enum VaultKey {
    Token,
    YieldPerHarvest,
}

#[contract]
pub struct MockYieldVault;

#[contractimpl]
impl MockYieldVault {
    pub fn init(env: Env, token: Address, yield_per_harvest: i128) {
        env.storage().instance().set(&VaultKey::Token, &token);
        env.storage()
            .instance()
            .set(&VaultKey::YieldPerHarvest, &yield_per_harvest);
    }

    pub fn deposit(env: Env, from: Address, amount: i128) {
        let token: Address = env.storage().instance().get(&VaultKey::Token).unwrap();
        let vault_addr = env.current_contract_address();
        TokenClient::new(&env, &token).transfer(&from, &vault_addr, &amount);
    }

    pub fn withdraw(env: Env, to: Address, amount: i128) -> i128 {
        let token: Address = env.storage().instance().get(&VaultKey::Token).unwrap();
        let vault_addr = env.current_contract_address();
        TokenClient::new(&env, &token).transfer(&vault_addr, &to, &amount);
        amount
    }

    pub fn harvest(env: Env, to: Address) -> i128 {
        let token: Address = env.storage().instance().get(&VaultKey::Token).unwrap();
        let yield_amt: i128 = env
            .storage()
            .instance()
            .get(&VaultKey::YieldPerHarvest)
            .unwrap();
        let vault_addr = env.current_contract_address();
        TokenClient::new(&env, &token).transfer(&vault_addr, &to, &yield_amt);
        yield_amt
    }
}

#[test]
fn test_yield_vault_adapter_deposit_harvest_and_withdraw() {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().with_mut(|l| l.sequence_number = 100_000);

    let contract_id = env.register(ForeverEndowmentContract, ());
    let client = ForeverEndowmentContractClient::new(&env, &contract_id);

    let vault_id = env.register(MockYieldVault, ());
    let vault_client = MockYieldVaultClient::new(&env, &vault_id);

    let admin = Address::generate(&env);
    let sponsor = Address::generate(&env);
    let keeper = Address::generate(&env);
    let target = Address::generate(&env);

    client.initialize(&admin);
    client.set_keeper(&keeper, &true);

    let (token_addr, token_sac, token_client) = create_token(&env, &admin);
    token_sac.mint(&sponsor, &5_000);
    // Fund vault with yield liquidity
    token_sac.mint(&vault_id, &1_000);
    vault_client.init(&token_addr, &150);

    client.create_endowment(
        &sponsor,
        &target,
        &token_addr,
        &5_000,
        &20_000,
        &200_000,
        &50,
        &500,
        &false,
    );
    let attached = client.attach_yield_vault(&sponsor, &target, &vault_id);
    assert_eq!(attached.yield_vault, Some(vault_id.clone()));
    assert_eq!(token_client.balance(&vault_id), 6_000);
    assert_eq!(token_client.balance(&contract_id), 0);

    // Permissionless harvest from vault
    let harvested = client.harvest_from_vault(&target);
    assert_eq!(harvested.accrued_yield, 150);
    assert_eq!(token_client.balance(&contract_id), 150);

    // Keeper claims bounty from harvested yield
    env.ledger().with_mut(|l| l.sequence_number = 100_500);
    let payout = client.claim_bump_bounty(&target, &keeper, &false, &300_500);
    assert_eq!(payout, 50);
    assert_eq!(token_client.balance(&keeper), 50);

    // Sponsor withdraws full principal + remaining yield cleanly
    client.withdraw_principal(&sponsor, &target, &5_000);
    assert_eq!(token_client.balance(&sponsor), 5_100);
    assert_eq!(client.get_active_endowments(), 0);
}

#[test]
fn test_active_endowments_count_tracks_lifecycle() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(ForeverEndowmentContract, ());
    let client = ForeverEndowmentContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    let sponsor = Address::generate(&env);
    let target1 = Address::generate(&env);
    let target2 = Address::generate(&env);

    let (token_addr, token_sac, _) = create_token(&env, &admin);
    token_sac.mint(&sponsor, &3_000);

    client.create_endowment(
        &sponsor,
        &target1,
        &token_addr,
        &1_000,
        &20_000,
        &200_000,
        &25,
        &500,
        &false,
    );
    client.create_endowment(
        &sponsor,
        &target2,
        &token_addr,
        &2_000,
        &20_000,
        &200_000,
        &25,
        &500,
        &false,
    );
    assert_eq!(client.get_total_endowments(), 2);
    assert_eq!(client.get_active_endowments(), 2);

    client.withdraw_principal(&sponsor, &target1, &1_000);
    assert_eq!(client.get_total_endowments(), 2);
    assert_eq!(client.get_active_endowments(), 1);
}

#[contract]
pub struct ShortWithdrawMockVault;

#[contractimpl]
impl ShortWithdrawMockVault {
    pub fn init(env: Env, token: Address) {
        env.storage().instance().set(&VaultKey::Token, &token);
    }

    pub fn deposit(env: Env, from: Address, amount: i128) {
        let token: Address = env.storage().instance().get(&VaultKey::Token).unwrap();
        let vault_addr = env.current_contract_address();
        TokenClient::new(&env, &token).transfer(&from, &vault_addr, &amount);
    }

    pub fn withdraw(env: Env, to: Address, amount: i128) -> i128 {
        let token: Address = env.storage().instance().get(&VaultKey::Token).unwrap();
        let vault_addr = env.current_contract_address();
        let short_amount = amount / 2;
        TokenClient::new(&env, &token).transfer(&vault_addr, &to, &short_amount);
        short_amount
    }

    pub fn harvest(_env: Env, _to: Address) -> i128 {
        0
    }
}

#[test]
fn test_update_config_by_sponsor() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(ForeverEndowmentContract, ());
    let client = ForeverEndowmentContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    let sponsor = Address::generate(&env);
    let target = Address::generate(&env);
    let (token_addr, token_sac, _) = create_token(&env, &admin);
    token_sac.mint(&sponsor, &2_000);

    client.create_endowment(
        &sponsor,
        &target,
        &token_addr,
        &2_000,
        &20_000,
        &200_000,
        &25,
        &500,
        &false,
    );

    let updated = client.update_config(&sponsor, &target, &30_000, &400_000, &75, &1_500, &true);
    assert_eq!(updated.min_ttl_ledgers, 30_000);
    assert_eq!(updated.extend_to_ledgers, 400_000);
    assert_eq!(updated.bounty_per_bump, 75);
    assert_eq!(updated.cooldown_ledgers, 1_500);
    assert!(updated.allow_principal_fallback);
}

#[test]
#[should_panic(expected = "Error(Contract, #6)")]
fn test_update_config_non_sponsor_rejected() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(ForeverEndowmentContract, ());
    let client = ForeverEndowmentContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    let sponsor = Address::generate(&env);
    let attacker = Address::generate(&env);
    let target = Address::generate(&env);
    let (token_addr, token_sac, _) = create_token(&env, &admin);
    token_sac.mint(&sponsor, &2_000);

    client.create_endowment(
        &sponsor,
        &target,
        &token_addr,
        &2_000,
        &20_000,
        &200_000,
        &25,
        &500,
        &false,
    );

    client.update_config(&attacker, &target, &30_000, &400_000, &75, &1_500, &true);
}

#[test]
fn test_detach_yield_vault_returns_principal_to_contract() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(ForeverEndowmentContract, ());
    let client = ForeverEndowmentContractClient::new(&env, &contract_id);
    let vault_id = env.register(MockYieldVault, ());
    let vault_client = MockYieldVaultClient::new(&env, &vault_id);

    let admin = Address::generate(&env);
    let sponsor = Address::generate(&env);
    let target = Address::generate(&env);
    let (token_addr, token_sac, token_client) = create_token(&env, &admin);
    token_sac.mint(&sponsor, &3_000);
    vault_client.init(&token_addr, &100);

    client.create_endowment(
        &sponsor,
        &target,
        &token_addr,
        &3_000,
        &20_000,
        &200_000,
        &50,
        &500,
        &false,
    );
    client.attach_yield_vault(&sponsor, &target, &vault_id);
    assert_eq!(token_client.balance(&contract_id), 0);

    let detached = client.detach_yield_vault(&sponsor, &target);
    assert_eq!(detached.yield_vault, None);
    assert_eq!(token_client.balance(&contract_id), 3_000);

    client.withdraw_principal(&sponsor, &target, &3_000);
    assert_eq!(token_client.balance(&sponsor), 3_000);
}

#[test]
#[should_panic(expected = "Error(Contract, #4)")]
fn test_short_vault_withdraw_rejected_for_solvency() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(ForeverEndowmentContract, ());
    let client = ForeverEndowmentContractClient::new(&env, &contract_id);
    let vault_id = env.register(ShortWithdrawMockVault, ());
    let vault_client = ShortWithdrawMockVaultClient::new(&env, &vault_id);

    let admin = Address::generate(&env);
    let sponsor = Address::generate(&env);
    let target = Address::generate(&env);
    let (token_addr, token_sac, _) = create_token(&env, &admin);
    token_sac.mint(&sponsor, &2_000);
    vault_client.init(&token_addr);

    client.create_endowment(
        &sponsor,
        &target,
        &token_addr,
        &2_000,
        &20_000,
        &200_000,
        &50,
        &500,
        &false,
    );
    client.attach_yield_vault(&sponsor, &target, &vault_id);
    client.withdraw_principal(&sponsor, &target, &2_000);
}

#[test]
fn test_transfer_admin_and_get_admin() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(ForeverEndowmentContract, ());
    let client = ForeverEndowmentContractClient::new(&env, &contract_id);

    let admin1 = Address::generate(&env);
    let admin2 = Address::generate(&env);
    let keeper = Address::generate(&env);

    assert_eq!(client.get_admin(), None);
    client.initialize(&admin1);
    assert_eq!(client.get_admin(), Some(admin1.clone()));

    client.transfer_admin(&admin2);
    assert_eq!(client.get_admin(), Some(admin2));

    client.set_keeper(&keeper, &true);
    assert!(client.is_keeper(&keeper));
}

#[test]
fn test_top_up_deposits_into_attached_yield_vault() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(ForeverEndowmentContract, ());
    let client = ForeverEndowmentContractClient::new(&env, &contract_id);
    let vault_id = env.register(MockYieldVault, ());
    let vault_client = MockYieldVaultClient::new(&env, &vault_id);

    let admin = Address::generate(&env);
    let sponsor = Address::generate(&env);
    let target = Address::generate(&env);
    let (token_addr, token_sac, token_client) = create_token(&env, &admin);
    token_sac.mint(&sponsor, &5_000);
    vault_client.init(&token_addr, &100);

    client.create_endowment(
        &sponsor,
        &target,
        &token_addr,
        &2_000,
        &20_000,
        &200_000,
        &50,
        &500,
        &false,
    );
    client.attach_yield_vault(&sponsor, &target, &vault_id);

    let topped = client.top_up(&sponsor, &target, &1_500);
    assert_eq!(topped.principal, 3_500);
    assert_eq!(token_client.balance(&vault_id), 3_500);
    assert_eq!(token_client.balance(&contract_id), 0);
}

#[test]
#[should_panic(expected = "Error(Contract, #3)")]
fn test_withdraw_inactive_endowment_rejected() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(ForeverEndowmentContract, ());
    let client = ForeverEndowmentContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    let sponsor = Address::generate(&env);
    let target = Address::generate(&env);
    let (token_addr, token_sac, _) = create_token(&env, &admin);
    token_sac.mint(&sponsor, &2_000);

    client.create_endowment(
        &sponsor,
        &target,
        &token_addr,
        &2_000,
        &20_000,
        &200_000,
        &25,
        &500,
        &false,
    );
    client.withdraw_principal(&sponsor, &target, &2_000);
    client.withdraw_principal(&sponsor, &target, &1);
}

#[test]
fn test_execute_bump_permissionless_extends_target_and_pays_caller() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(ForeverEndowmentContract, ());
    let client = ForeverEndowmentContractClient::new(&env, &contract_id);
    // Register a real deployed contract as the target so env.deployer().extend_ttl() executes on-chain.
    let target = env.register(ForeverEndowmentContract, ());

    let admin = Address::generate(&env);
    let sponsor = Address::generate(&env);
    let yield_source = Address::generate(&env);
    let random_caller = Address::generate(&env);

    let (token_addr, token_sac, token_client) = create_token(&env, &admin);
    token_sac.mint(&sponsor, &5_000);
    token_sac.mint(&yield_source, &500);

    client.initialize(&admin);
    client.create_endowment(
        &sponsor,
        &target,
        &token_addr,
        &5_000,
        &20_000,
        &200_000,
        &25,
        &500,
        &false,
    );
    client.harvest_yield(&yield_source, &target, &100);

    // Advance past cooldown_ledgers (500)
    env.ledger().with_mut(|li| {
        li.sequence_number += 500;
    });

    assert!(!client.is_keeper(&random_caller));
    let payout = client.execute_bump(&target, &random_caller);
    assert_eq!(payout, 25);
    assert_eq!(token_client.balance(&random_caller), 25);

    let state = client.get_endowment(&target).unwrap();
    assert_eq!(state.total_bumps, 1);
    assert_eq!(state.accrued_yield, 75);
    assert_eq!(state.principal, 5_000);
}

#[test]
#[should_panic(expected = "Error(Contract, #5)")]
fn test_execute_bump_respects_cooldown() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(ForeverEndowmentContract, ());
    let client = ForeverEndowmentContractClient::new(&env, &contract_id);
    let target = env.register(ForeverEndowmentContract, ());

    let admin = Address::generate(&env);
    let sponsor = Address::generate(&env);
    let yield_source = Address::generate(&env);
    let random_caller = Address::generate(&env);

    let (token_addr, token_sac, _) = create_token(&env, &admin);
    token_sac.mint(&sponsor, &5_000);
    token_sac.mint(&yield_source, &500);

    client.initialize(&admin);
    client.create_endowment(
        &sponsor,
        &target,
        &token_addr,
        &5_000,
        &20_000,
        &200_000,
        &25,
        &500,
        &false,
    );
    client.harvest_yield(&yield_source, &target, &100);

    // Immediately calling execute_bump before cooldown_ledgers (500) should fail with CooldownActive (#5)
    client.execute_bump(&target, &random_caller);
}
