use super::*;
use crate::{project, InstructionPosition, InvocationOutcome, ProjectedSwap};
use events::{PoolStatus, TradeDirection, TradeEventV1, TradeEventV2};
use instructions::{BUY_EXACT_IN, BUY_EXACT_OUT, SELL_EXACT_IN, SELL_EXACT_OUT};
use solana_program::pubkey::Pubkey;
use substreams_solana::{base58, pb::sf::solana::r#type::v1 as source};

fn event(buy: bool, exact_in: bool) -> TradeEventV1 {
    TradeEventV1 {
        pool_state: Pubkey::new_from_array([5; 32]),
        total_base_sell: 500,
        virtual_base: 1000,
        virtual_quote: 1000,
        real_base_before: 200,
        real_quote_before: 200,
        real_base_after: if buy { 230 } else { 100 },
        real_quote_after: if buy { 294 } else { 164 },
        amount_in: 100,
        amount_out: 30,
        protocol_fee: 1,
        platform_fee: 2,
        creator_fee: 3,
        share_fee: 0,
        trade_direction: if buy { TradeDirection::Buy } else { TradeDirection::Sell },
        pool_status: PoolStatus::Fund,
        exact_in,
    }
}

// Router -> Launchpad trade -> Anchor self-CPI. Both mint programs default to
// SPL Token. Index 12 can be substituted to model a Token-2022 leg.
fn block(selector: [u8; 8], amount: u64, limit: u64, event: &impl borsh::BorshSerialize) -> source::Block {
    let mut keys = (1..=11).map(|b| vec![b; 32]).collect::<Vec<_>>();
    keys.extend([token::PROGRAM_ID, token_2022::PROGRAM_ID, [14; 32], launchpad::PROGRAM_ID, [16; 32]].map(|key| key.to_vec()));
    let router = base58::encode(&keys[15]);
    let program = base58::encode(launchpad::PROGRAM_ID);
    let mut accounts: Vec<_> = (0..15).collect();
    accounts[12] = 11;
    let mut data = selector.to_vec();
    data.extend(borsh::to_vec(&(amount, limit, 0u64)).unwrap());
    let trade = source::InnerInstruction {
        program_id_index: 14,
        accounts,
        data,
        stack_height: Some(2),
    };
    let mut data = vec![0xe4, 0x45, 0xa5, 0x2e, 0x51, 0xcb, 0x9a, 0x1d];
    data.extend(events::TRADE_EVENT);
    data.extend(borsh::to_vec(event).unwrap());
    let cpi = source::InnerInstruction {
        program_id_index: 14,
        accounts: vec![13],
        data,
        stack_height: Some(3),
    };
    let tx = source::ConfirmedTransaction {
        transaction: source::Transaction {
            signatures: vec![vec![7; 64]],
            message: source::Message {
                header: source::MessageHeader {
                    num_required_signatures: 1,
                    ..Default::default()
                }
                .into(),
                account_keys: keys,
                recent_blockhash: vec![0; 32],
                instructions: vec![source::CompiledInstruction {
                    program_id_index: 15,
                    accounts: (0..15).collect(),
                    data: vec![],
                }],
                ..Default::default()
            }
            .into(),
        }
        .into(),
        meta: source::TransactionStatusMeta {
            inner_instructions: vec![source::InnerInstructions {
                index: 0,
                instructions: vec![trade, cpi],
            }],
            log_messages: vec![
                format!("Program {router} invoke [1]"),
                format!("Program {program} invoke [2]"),
                format!("Program {program} invoke [3]"),
                format!("Program {program} success"),
                format!("Program {program} success"),
                format!("Program {router} success"),
            ],
            ..Default::default()
        }
        .into(),
    };
    source::Block {
        slot: 1,
        blockhash: base58::encode([1; 32]),
        previous_blockhash: base58::encode([2; 32]),
        transactions: vec![tx],
        ..Default::default()
    }
}

fn meta(b: &mut source::Block) -> &mut source::TransactionStatusMeta {
    b.transactions[0].meta.as_option_mut().unwrap()
}

fn row(block: &source::Block) -> ProjectedSwap {
    let mut projection = project(block).unwrap();
    let swaps = &mut projection.transactions[0].swaps;
    assert_eq!(swaps.len(), 1);
    swaps.pop().unwrap()
}

#[test]
fn proves_all_four_sides_and_event_amounts() {
    for (selector, buy, exact) in [
        (BUY_EXACT_IN, true, true),
        (BUY_EXACT_OUT, true, false),
        (SELL_EXACT_IN, false, true),
        (SELL_EXACT_OUT, false, false),
    ] {
        let (amount, limit) = if exact { (100, 29) } else { (30, 101) };
        let r = row(&block(selector, amount, limit, &event(buy, exact)));
        assert_eq!(
            r.verified_context,
            Some(InstructionPosition {
                instruction_index: 0,
                inner_instruction_index: Some(0)
            })
        );
        assert_eq!(r.invocation.unwrap().inner_instruction_index, Some(1));
        assert_eq!((r.swap.input_amount, r.swap.output_amount), (100, 30));
        assert_eq!(r.swap.input_mint, [if buy { 11 } else { 10 }; 32]);
        assert_eq!(r.swap.output_mint, [if buy { 10 } else { 11 }; 32]);
        assert_eq!(r.swap.user, [1; 32]);
        assert_eq!(r.swap.amm_pool, [5; 32]);
    }
}

#[test]
fn v2_has_no_creator_fee_or_exact_in_field() {
    let e = TradeEventV2 {
        pool_state: Pubkey::new_from_array([5; 32]),
        total_base_sell: 500,
        virtual_base: 1000,
        virtual_quote: 1000,
        real_base_before: 200,
        real_quote_before: 200,
        real_base_after: 230,
        real_quote_after: 294,
        amount_in: 100,
        amount_out: 30,
        protocol_fee: 1,
        platform_fee: 5,
        share_fee: 0,
        trade_direction: TradeDirection::Buy,
        pool_status: PoolStatus::Fund,
    };
    assert!(row(&block(BUY_EXACT_OUT, 30, 100, &e)).verified_context.is_some());
    assert!(row(&block(BUY_EXACT_OUT, 30, 99, &e)).verified_context.is_none());
}

#[test]
fn rejects_unrelated_accounts_bare_events_wrong_side_limits_and_unbalanced_fees() {
    let e = event(true, true);
    for (selector, amount, limit) in [
        (SELL_EXACT_IN, 100, 30),
        (BUY_EXACT_OUT, 30, 100),
        (BUY_EXACT_IN, 100, 31),
        (BUY_EXACT_IN, 101, 30),
    ] {
        assert!(row(&block(selector, amount, limit, &e)).verified_context.is_none());
    }
    for (index, account, other) in [(0, 4, 5), (0, 9, 10), (0, 11, 6), (0, 14, 13), (1, 0, 2)] {
        let mut b = block(BUY_EXACT_IN, 100, 30, &e);
        meta(&mut b).inner_instructions[0].instructions[index].accounts[account] = other;
        assert!(row(&b).verified_context.is_none());
    }
    let mut b = block(BUY_EXACT_IN, 100, 30, &e);
    meta(&mut b).inner_instructions[0].instructions[1].data.drain(..8);
    assert!(row(&b).verified_context.is_none());
    for invalid in [
        TradeEventV1 {
            real_base_after: 231,
            ..e.clone()
        },
        TradeEventV1 {
            real_quote_after: 295,
            ..e.clone()
        },
        TradeEventV1 {
            creator_fee: u64::MAX,
            ..e.clone()
        },
        TradeEventV1 {
            creator_fee: 2,
            share_fee: 1,
            ..e.clone()
        },
    ] {
        assert!(row(&block(BUY_EXACT_IN, 100, 30, &invalid)).verified_context.is_none());
    }
}

#[test]
fn bounds_token_2022_fees_on_the_exact_leg_and_partial_final_buys() {
    for (selector, amount, limit, buy, exact) in [(SELL_EXACT_IN, 101, 30, false, true), (BUY_EXACT_OUT, 29, 100, true, false)] {
        let mut b = block(selector, amount, limit, &event(buy, exact));
        meta(&mut b).inner_instructions[0].instructions[0].accounts[12] = 12;
        assert!(row(&b).verified_context.is_none());
        meta(&mut b).inner_instructions[0].instructions[0].accounts[11] = 12;
        assert!(row(&b).verified_context.is_some());
        let mut wrong = block(selector, if exact { 99 } else { 31 }, limit, &event(buy, exact));
        meta(&mut wrong).inner_instructions[0].instructions[0].accounts[11] = 12;
        assert!(row(&wrong).verified_context.is_none());
    }
    let mut e = TradeEventV1 {
        pool_status: PoolStatus::Migrate,
        ..event(true, true)
    };
    assert!(row(&block(BUY_EXACT_IN, 101, 30, &e)).verified_context.is_none());
    e.total_base_sell = e.real_base_after;
    assert!(row(&block(BUY_EXACT_IN, 101, 30, &e)).verified_context.is_some());
}

#[test]
fn never_verifies_successful_siblings_or_failed_ancestors() {
    let program = base58::encode(launchpad::PROGRAM_ID);
    let mut b = block(BUY_EXACT_IN, 100, 30, &event(true, true));
    meta(&mut b).inner_instructions[0].instructions[1].stack_height = Some(2);
    meta(&mut b).log_messages[2] = format!("Program {program} success");
    meta(&mut b).log_messages[3] = format!("Program {program} invoke [2]");
    let sibling = row(&b);
    assert_eq!(sibling.invocation_outcome, InvocationOutcome::Succeeded);
    assert!(sibling.verified_context.is_none());
    let mut b = block(BUY_EXACT_IN, 100, 30, &event(true, true));
    meta(&mut b).log_messages[4] = format!("Program {program} failed: custom program error: 0x1");
    let failed = row(&b);
    assert_eq!(failed.invocation_outcome, InvocationOutcome::Failed);
    assert!(failed.verified_context.is_none());
}

#[test]
fn rejects_stale_payer_mints_and_amounts_even_with_the_same_pool() {
    let b = block(BUY_EXACT_IN, 100, 30, &event(true, true));
    let mut calls = b.transactions[0].walk_instructions().skip(1);
    let parent = calls.next().unwrap();
    let cpi = calls.next().unwrap();
    let original = row(&b).swap;
    assert!(matches_context(&parent, &cpi, &original));
    for stale in [
        pb::Swap {
            user: vec![44; 32],
            ..original.clone()
        },
        pb::Swap {
            input_mint: vec![55; 32],
            ..original.clone()
        },
        pb::Swap {
            output_mint: vec![66; 32],
            ..original.clone()
        },
        pb::Swap { output_amount: 29, ..original },
    ] {
        assert!(!matches_context(&parent, &cpi, &stale));
    }
}
