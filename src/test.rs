#![cfg(test)]

use super::*;
use soroban_sdk::{
    testutils::{Address as _, Ledger},
    token::{Client as TokenClient, StellarAssetClient},
    Address, Env,
};

fn create_token<'a>(env: &Env, admin: &Address) -> (Address, StellarAssetClient<'a>, TokenClient<'a>) {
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

    // Harvest 120 tokens of yield
    client.harvest_yield(&yield_source, &target, &120);

    // Keeper claims bump bounty -> paid from yield, principal stays 10,000
    let payout = client.claim_bump_bounty(&target, &keeper, &false);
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

    let (token_addr, token_sac, _) = create_token(&env, &admin);
    token_sac.mint(&sponsor, &5_000);
    token_sac.mint(&yield_source, &500);

    client.create_endowment(&sponsor, &target, &token_addr, &5_000, &50_000, &500_000, &50, &1_000, &false);
    client.harvest_yield(&yield_source, &target, &500);

    client.claim_bump_bounty(&target, &keeper, &false);
    // Second claim only 10 ledgers later (cooldown is 1000) -> panic #5
    env.ledger().with_mut(|l| l.sequence_number = 100_010);
    client.claim_bump_bounty(&target, &keeper, &false);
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

    let (token_addr, token_sac, token_client) = create_token(&env, &admin);
    token_sac.mint(&sponsor, &1_000);

    // allow_principal_fallback = true, bounty = 40 -> restore pays 80
    client.create_endowment(&sponsor, &target, &token_addr, &1_000, &20_000, &200_000, &40, &500, &true);

    let payout = client.claim_bump_bounty(&target, &keeper, &true);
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

    client.create_endowment(&sponsor, &target, &token_addr, &2_000, &20_000, &200_000, &25, &500, &false);
    client.withdraw_principal(&sponsor, &target, &2_000);

    assert_eq!(token_client.balance(&sponsor), 2_000);
    let stored = client.get_endowment(&target).unwrap();
    assert!(!stored.active);
}
