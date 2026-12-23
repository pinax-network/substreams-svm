use super::{at, block_with, key, project_rows, pubkey, Call, OTHER_PROGRAM};
use crate::{pb, ProjectedSwap};
use substreams_solana_idls::{
    meteora::daam::{anchor_cpi_event as event, instructions as ix, PROGRAM_ID},
    spl::{token, token_2022},
};

fn swap_event(mode: u8, direction: u8) -> event::EvtSwap2 {
    let (amount_0, amount_1) = match mode {
        2 => (89, 105),
        1 => (110, 88),
        _ => (100, 88),
    };
    event::EvtSwap2 {
        pool: pubkey(1),
        trade_direction: direction,
        collect_fee_mode: 0,
        has_referral: false,
        params: ix::SwapParameters2 {
            amount_0,
            amount_1,
            swap_mode: mode,
        },
        swap_result: event::SwapResult2 {
            included_fee_input_amount: 100,
            excluded_fee_input_amount: 98,
            amount_left: 0,
            output_amount: 90,
            next_sqrt_price: 1,
            claiming_fee: 2,
            protocol_fee: 0,
            compounding_fee: 0,
            referral_fee: 0,
        },
        included_transfer_fee_amount_in: 100,
        included_transfer_fee_amount_out: 90,
        excluded_transfer_fee_amount_out: 89,
        current_timestamp: 0,
        reserve_a_amount: 1000,
        reserve_b_amount: 1000,
    }
}

fn swap(e: event::EvtSwap2) -> Call {
    let mut accounts: Vec<_> = (0..14).map(key).collect();
    accounts[0] = key(90);
    accounts[9] = token::PROGRAM_ID;
    accounts[10] = token_2022::PROGRAM_ID;
    if e.trade_direction == 1 {
        accounts.swap(9, 10);
    }
    accounts[11] = PROGRAM_ID; // Anchor placeholder for no referral
    accounts[13] = PROGRAM_ID;
    let mut data = ix::SWAP2.to_vec();
    data.extend(borsh::to_vec(&e.params).unwrap());
    let mut payload = vec![228, 69, 165, 46, 81, 203, 154, 29];
    payload.extend(event::EVTSWAP2);
    payload.extend(borsh::to_vec(&e).unwrap());
    Call::new(PROGRAM_ID, accounts, data).child(Call::new(PROGRAM_ID, vec![key(12)], payload))
}

fn project_one(call: Call) -> ProjectedSwap {
    let mut rows = project_rows(&block_with(vec![call]));
    assert_eq!(rows.len(), 1);
    let row = rows.pop().unwrap();
    assert_eq!(row.swap.protocol, pb::Protocol::MeteoraDaam);
    row
}

#[test]
fn verifies_both_directions_and_all_swap_modes_without_changing_reserve_output() {
    for mode in 0..=2 {
        for (direction, input, output) in [(0, 6, 7), (1, 7, 6)] {
            let trade = swap(swap_event(mode, direction));
            let row = project_one(Call::new(OTHER_PROGRAM, vec![], vec![]).child(trade));
            assert_eq!(row.verified_context, Some(at(0, Some(0))));
            assert_eq!(row.swap.input_mint, key(input));
            assert_eq!(row.swap.output_mint, key(output));
            assert_eq!((row.swap.input_amount, row.swap.output_amount), (100, 90));
        }
    }
}

#[test]
fn original_entrypoint_emits_legacy_or_upgraded_event() {
    let params = ix::SwapParameters {
        amount_in: 100,
        minimum_amount_out: 88,
    };
    let original = || {
        let mut trade = swap(swap_event(0, 1));
        trade.data = ix::SWAP.to_vec();
        trade.data.extend(borsh::to_vec(&params).unwrap());
        trade
    };
    assert_eq!(project_one(original()).verified_context, Some(at(0, None)));
    let mut trade = original();

    let legacy = event::EvtSwap {
        pool: pubkey(1),
        trade_direction: 1,
        has_referral: false,
        params,
        swap_result: ix::SwapResult {
            output_amount: 90,
            next_sqrt_price: 1,
            lp_fee: 2,
            protocol_fee: 0,
            partner_fee: 0,
            referral_fee: 0,
        },
        actual_amount_in: 100,
        current_timestamp: 0,
    };
    let payload = &mut trade.children[0].data;
    payload.truncate(8);
    payload.extend(event::EVTSWAP);
    payload.extend(borsh::to_vec(&legacy).unwrap());
    assert_eq!(project_one(trade).verified_context, Some(at(0, None)));
}

#[test]
fn zero_output_with_no_minimum_remains_an_observed_execution() {
    let mut e = swap_event(0, 0);
    e.params.amount_1 = 0;
    e.swap_result.output_amount = 0;
    e.included_transfer_fee_amount_out = 0;
    e.excluded_transfer_fee_amount_out = 0;
    let row = project_one(swap(e));
    assert_eq!(row.verified_context, Some(at(0, None)));
    assert_eq!(row.swap.output_amount, 0);
}

#[test]
fn rejects_stale_fifo_and_failed_ancestors() {
    for index in [1, 6, 7, 8] {
        let mut stale = swap(swap_event(0, 0));
        stale.children.clear();
        stale.accounts[index] = key(50);
        stale.failure = Some("caught");
        let calls = Call::new(OTHER_PROGRAM, vec![], vec![]).child(stale).child(swap(swap_event(0, 0)));
        assert_eq!(project_one(calls).verified_context, None);
    }

    let mut parent = swap(swap_event(0, 0));
    parent.failure = Some("caught");
    let root = Call::new(OTHER_PROGRAM, vec![], vec![]).child(parent);
    assert_eq!(project_one(root).verified_context, None);
}

#[test]
fn rejects_mismatched_accounts_bare_payload_and_disagreeing_arguments() {
    let valid = || swap(swap_event(0, 0));
    for index in [1, 9, 10, 11, 12, 13] {
        let mut trade = valid();
        trade.accounts[index] = key(50);
        assert_eq!(project_one(trade).verified_context, None);
    }
    let mut bare = valid();
    bare.children[0].data.drain(..8);
    assert_eq!(project_one(bare).verified_context, None);
    let mut wrong_args = valid();
    wrong_args.data[16] -= 1;
    assert_eq!(project_one(wrong_args).verified_context, None);
}

#[test]
fn rejects_unknown_directions_modes_and_violated_wallet_limits() {
    let mut short = swap_event(0, 0);
    short.excluded_transfer_fee_amount_out = 87;
    let mut over = swap_event(2, 0);
    over.included_transfer_fee_amount_in = 106;
    let mut inconsistent = swap_event(1, 0);
    inconsistent.included_transfer_fee_amount_out = 91;
    for e in [short, over, inconsistent, swap_event(3, 0), swap_event(0, 2)] {
        assert_eq!(project_one(swap(e)).verified_context, None);
    }
}

#[test]
fn transfer_fees_require_token_2022_on_the_affected_side() {
    for direction in [0, 1] {
        let mut classic = swap(swap_event(0, direction));
        classic.accounts[10 - direction as usize] = token::PROGRAM_ID;
        assert_eq!(project_one(classic).verified_context, None);

        let mut event = swap_event(0, direction);
        event.swap_result.included_fee_input_amount = 99;
        event.swap_result.excluded_fee_input_amount = 97;
        let mut fee = swap(event.clone());
        assert_eq!(project_one(swap(event.clone())).verified_context, None);
        fee.accounts[9 + direction as usize] = token_2022::PROGRAM_ID;
        assert_eq!(project_one(fee).verified_context, Some(at(0, None)));

        event.swap_result.included_fee_input_amount = 101;
        let mut inflated = swap(event.clone());
        inflated.accounts[9 + direction as usize] = token_2022::PROGRAM_ID;
        assert_eq!(project_one(inflated).verified_context, None);
        event.swap_result.included_fee_input_amount = 100;
        event.swap_result.excluded_fee_input_amount = 101;
        assert_eq!(project_one(swap(event)).verified_context, None);
    }
}
