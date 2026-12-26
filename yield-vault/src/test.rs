use super::*;
use soroban_sdk::{
    testutils::Address as _,
    token::{Client as TokenClient, StellarAssetClient},
    Address, Env,
};

fn create_token<'a>(
    env: &'a Env,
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
fn test_vault_deposit_fund_yield_harvest_and_withdraw() {
    let env = Env::default();
    env.mock_all_auths();

    let vault_id = env.register(TreasuryYieldVault, ());
    let client = TreasuryYieldVaultClient::new(&env, &vault_id);

    let admin = Address::generate(&env);
    let endowment_contract = Address::generate(&env);
    let funder = Address::generate(&env);
    let (token_addr, token_sac, token_client) = create_token(&env, &admin);

    token_sac.mint(&endowment_contract, &10_000);
    token_sac.mint(&funder, &1_000);

    client.initialize(&admin, &token_addr, &endowment_contract);
    client.deposit(&endowment_contract, &10_000);
    client.fund_yield(&funder, &450);

    let harvested = client.harvest(&endowment_contract);
    assert_eq!(harvested, 450);
    assert_eq!(token_client.balance(&endowment_contract), 450);

    let withdrawn = client.withdraw(&endowment_contract, &4_000);
    assert_eq!(withdrawn, 4_000);
    assert_eq!(token_client.balance(&endowment_contract), 4_450);
    assert_eq!(token_client.balance(&vault_id), 6_000);

    let state = client.get_vault_state();
    assert_eq!(state.principal_deposited, 6_000);
    assert_eq!(state.yield_reserve, 0);
    assert_eq!(state.total_harvested, 450);
}

#[test]
#[should_panic(expected = "Error(Contract, #4)")]
fn test_vault_rejects_unauthorized_withdraw_destination() {
    let env = Env::default();
    env.mock_all_auths();

    let vault_id = env.register(TreasuryYieldVault, ());
    let client = TreasuryYieldVaultClient::new(&env, &vault_id);

    let admin = Address::generate(&env);
    let endowment_contract = Address::generate(&env);
    let attacker = Address::generate(&env);
    let (token_addr, token_sac, _) = create_token(&env, &admin);
    token_sac.mint(&endowment_contract, &2_000);

    client.initialize(&admin, &token_addr, &endowment_contract);
    client.deposit(&endowment_contract, &2_000);
    client.withdraw(&attacker, &1_000);
}
