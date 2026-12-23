//! Early Serum-backed AMM v4 initializations require transaction context.
//! Never admit a two-byte instruction on its own or infer a pool from a swap.
use crate::{
    decode,
    solana::{
        block_view::InstructionView,
        pb::sf::solana::r#type::v1::{ConfirmedTransaction, TokenBalance, TransactionStatusMeta},
    },
    Candidate, InstructionPosition as Position, Protocol, Token,
};
use common::invocation::{InvocationOutcome, Trace};
use solana_program::{pubkey::Pubkey, sysvar::rent};
use std::collections::BTreeMap;
use substreams_solana_idls::{
    raydium::amm::v4::{
        historical::{self, Initialize, Layout, Setup, AUTHORITY},
        PROGRAM_ID,
    },
    serum,
    spl::token,
};

// Bounds of the reviewed mainnet captures, not program upgrade dates.
const SLOTS: std::ops::RangeInclusive<u64> = 70_693_307..=109_400_429;
const AMM: Pubkey = Pubkey::new_from_array(PROGRAM_ID);
const SYSTEM: Pubkey = Pubkey::new_from_array([0; 32]);
const TOKEN: Pubkey = Pubkey::new_from_array(token::PROGRAM_ID);
const SERUM: Pubkey = Pubkey::new_from_array(serum::PROGRAM_ID);

pub(super) fn is_historical(ix: &InstructionView<'_>) -> bool {
    ix.program_id().0.as_slice() == PROGRAM_ID && historical::is_initialize(ix.data())
}

fn keys(ix: &InstructionView<'_>) -> Option<Vec<Pubkey>> {
    ix.accounts()
        .iter()
        .map(|a| Some(Pubkey::new_from_array(a.0.as_slice().try_into().ok()?)))
        .collect()
}

fn call(ix: &InstructionView<'_>, program: Pubkey, accounts: &[Pubkey]) -> bool {
    ix.program_id().0.as_slice() == program.as_ref() && ix.accounts().iter().map(|k| k.0.as_slice()).eq(accounts.iter().map(|k| k.as_ref()))
}

fn amount(ix: &InstructionView<'_>, action: u8, accounts: &[Pubkey]) -> Option<u64> {
    let value = u64::from_le_bytes(ix.data().strip_prefix(&[action])?.try_into().ok()?);
    (value > 0 && call(ix, TOKEN, accounts)).then_some(value)
}

struct Balances<'a> {
    meta: &'a TransactionStatusMeta,
    indexes: BTreeMap<Pubkey, usize>,
}

impl Balances<'_> {
    fn spl(&self, account: Pubkey, mint: Pubkey) -> Option<(u8, u64, u64)> {
        let index = *self.indexes.get(&account)?;
        let read = |balances: &[TokenBalance]| {
            let mut matches = balances.iter().filter(|b| b.account_index as usize == index);
            let row = matches.next()?;
            // Historical balances omit owners and token programs. The actual
            // SPL instructions establish the program, not an inferred owner.
            if matches.next().is_some() || row.mint != mint.to_string() || (!row.program_id.is_empty() && row.program_id != TOKEN.to_string()) {
                return None;
            }
            let amount = row.ui_token_amount.as_option()?;
            Some((u8::try_from(amount.decimals).ok()?, amount.amount.parse::<u64>().ok()?))
        };
        let (decimals, pre) = read(&self.meta.pre_token_balances)?;
        let (after, post) = read(&self.meta.post_token_balances)?;
        (decimals == after).then_some((decimals, pre, post))
    }

    // Direct system transfer, allocation and assignment under the initializer.
    fn allocated(&self, group: &[&InstructionView<'_>], payer: Pubkey, key: Pubkey, space: u64, owner: Pubkey) -> Option<()> {
        let [transfer, allocate, assign] = group else { return None };
        let index = *self.indexes.get(&key)?;
        let funding = u64::from_le_bytes(transfer.data().strip_prefix(&2u32.to_le_bytes())?.try_into().ok()?);
        (funding > 0
            && *self.meta.pre_balances.get(index)? == 0
            && *self.meta.post_balances.get(index)? == funding
            && call(transfer, SYSTEM, &[payer, key])
            && call(allocate, SYSTEM, &[key])
            && allocate.data().strip_prefix(&8u32.to_le_bytes())? == space.to_le_bytes()
            && call(assign, SYSTEM, &[key])
            && assign.data().strip_prefix(&1u32.to_le_bytes())? == owner.as_ref())
        .then_some(())
    }

    fn verify_amounts(&self, init: &Initialize, minted: u64, sent: u64, first: bool, logs: &[&str]) -> Option<()> {
        let (decimals, before, after) = self.spl(init.lp_destination, init.lp_mint)?;
        let (da, coin_before, coin) = self.spl(init.vaults[0], init.mints[0])?;
        let (db, pc_before, pc_after) = self.spl(init.vaults[1], init.mints[1])?;
        let pc = pc_after.checked_add(sent)?;
        if (first && (coin_before, pc_before) != (coin, pc))
            || before != 0
            || after != minted
            || minted != coin
            || pc == 0
            || self.spl(init.temporary_lp, init.lp_mint)? != (decimals, 0, 0)
        {
            return None;
        }
        let banner = match init.layout {
            Layout::Signed { parameters: [a, b, c, d, e] } => {
                if !logs.contains(&format!("Program log: token_coin_amount {coin}, token_pc_amount {pc}").as_str())
                    || !logs.contains(&format!("Program log: mint_coin_decimals {da}, mint_pc_decimals {db}").as_str())
                {
                    return None;
                }
                format!("Program log: process_initialize:254, 10, 1, {a}, 0, {b}, {c}, {d}, {e}")
            }
            _ => {
                let prefix = format!("Program log: init_coin_amount {coin}, init_pc_amount {pc}, coin_decimals:{da}, pc_decimals {db}, sys_pc_lot_size:");
                if logs.iter().filter_map(|l| l.strip_prefix(&prefix)).filter(|s| s.parse::<u64>().is_ok()).count() != 1 {
                    return None;
                }
                "Program log: process_initialize:InitializeInstruction { nonce: 254 }".to_owned()
            }
        };
        (logs.iter().filter(|line| **line == banner).count() == 1).then_some(())
    }
}

fn associated(market: Pubkey, seed: &[u8]) -> Option<Pubkey> {
    Pubkey::try_find_program_address(&[AMM.as_ref(), market.as_ref(), seed], &AMM).map(|p| p.0)
}

fn verify_setup(init: &Initialize, setup: &Setup, calls: &[&InstructionView<'_>], balances: &Balances<'_>) -> Option<u64> {
    let [new, transfer, cancel] = calls else { return None };
    let [coin, pc] = setup.market_vaults;
    let mut order = vec![
        init.market,
        init.orders,
        setup.request_queue,
        setup.event_queue,
        setup.bids,
        setup.asks,
        init.vaults[1],
        AUTHORITY,
        coin,
        pc,
        TOKEN,
        rent::ID,
    ];
    order.extend(setup.discount);
    if !call(new, SERUM, &order) || !call(cancel, SERUM, &[init.market, setup.bids, setup.asks, init.orders, AUTHORITY, setup.event_queue]) {
        return None;
    }
    let sent = amount(transfer, token::instructions::TRANSFER, &[init.vaults[1], pc, AUTHORITY])?;
    let (decimals, before, after) = balances.spl(pc, init.mints[1])?;
    (historical::setup_bid(new.data(), cancel.data())? == sent
        && after.checked_sub(before)? == sent
        && decimals == balances.spl(init.vaults[1], init.mints[1])?.0)
        .then_some(sent)
}

fn check_funding(init: &Initialize, balances: &Balances<'_>, calls: &[&InstructionView<'_>], target: Pubkey, payer: Pubkey, logs: &[&str]) -> Option<()> {
    if associated(init.market, b"amm_associated_seed")? != init.pool {
        return None;
    }
    balances.allocated(calls.get(..3)?, payer, init.pool, 752, AMM)?;
    if matches!(init.layout, Layout::Paired { .. }) && calls.len() == 4 {
        // First PDA pools predate the separate vault and LP derivations.
        let prefix = format!("Program log: process_initialize: associated_address:{}, bump_seed:", init.pool);
        return logs.iter().any(|line| line.starts_with(&prefix)).then_some(());
    }
    let inline = matches!(init.layout, Layout::Inline { .. });
    if calls.len() != 7 + usize::from(inline) {
        return None;
    }
    balances.allocated(&calls[3..6], payer, init.orders, 3228, SERUM)?;
    for (key, seed) in [
        (init.vaults[0], "coin_vault"),
        (init.vaults[1], "pc_vault"),
        (init.lp_mint, "lp_mint"),
        (init.withdraw_queue, "withdraw"),
        (init.orders, "open_order"),
        (init.temporary_lp, "temp_lp_token"),
        (target, "target"),
    ] {
        if associated(init.market, format!("{seed}_associated_seed").as_bytes())? != key {
            return None;
        }
    }
    if inline && (!call(calls[6], SERUM, &[init.orders, AUTHORITY, init.market, rent::ID]) || !historical::is_open_orders(calls[6].data())) {
        return None;
    }
    Some(())
}

pub(super) fn creation(
    slot: u64,
    tx: &ConfirmedTransaction,
    trace: &Trace,
    instructions: &BTreeMap<Position, InstructionView<'_>>,
    pos: Position,
) -> Option<Candidate> {
    if !SLOTS.contains(&slot) || pos.inner_instruction_index.is_some() || pos.instruction_index > 5 {
        return None;
    }
    let ix = instructions.get(&pos)?;
    let init = historical::initialize(ix.data(), &keys(ix)?)?;
    let meta = tx.meta.as_option()?;
    let tx = tx.transaction.as_option()?;
    let message = tx.message.as_option()?;
    let header = message.header.as_option()?;
    let signed = matches!(init.layout, Layout::Signed { .. });
    let paired = !matches!(init.layout, Layout::Inline { .. });
    let first = pos.instruction_index as usize;
    let count = message.account_keys.len();
    if message.versioned
        || !message.address_table_lookups.is_empty()
        || !meta.loaded_readonly_addresses.is_empty()
        || !meta.loaded_writable_addresses.is_empty()
        || count > 64
        || meta.pre_balances.len() != count
        || meta.post_balances.len() != count
        || header.num_readonly_signed_accounts != 0
        || !matches!(tx.signatures.len(), 1..=2)
        || tx.signatures.len() != header.num_required_signatures as usize
        || tx.signatures.iter().any(|sig| sig.as_slice() == [0; 64])
        || message.instructions.len() != first + 1 + usize::from(paired)
        || meta.inner_instructions.len() != 1 + usize::from(paired)
        || trace.evidence.values().any(|e| e.outcome != InvocationOutcome::Succeeded)
    {
        return None;
    }
    let indexes = message
        .account_keys
        .iter()
        .enumerate()
        .map(|(n, k)| Some((Pubkey::new_from_array(k.as_slice().try_into().ok()?), n)))
        .collect::<Option<BTreeMap<_, _>>>()?;
    let balances = Balances { meta, indexes };
    let writable = count.checked_sub(header.num_readonly_unsigned_accounts as usize)?;
    if balances.indexes.len() != count
        || [init.pool, init.lp_mint, init.lp_destination]
            .iter()
            .any(|k| balances.indexes.get(k).is_none_or(|i| *i >= writable))
    {
        return None;
    }
    if signed
        && (first != 0
            || tx.signatures.len() != 2
            || balances.indexes.get(&init.pool) != Some(&1)
            || *meta.pre_balances.get(1)? == 0
            || meta.pre_balances[1] != meta.post_balances[1])
    {
        return None;
    }
    let next = Position {
        instruction_index: pos.instruction_index + 1,
        inner_instruction_index: None,
    };
    let mut calls = Vec::new();
    let mut setup_calls = Vec::new();
    for (p, i) in instructions {
        if p.instruction_index < pos.instruction_index {
            let program = i.program_id();
            if p.inner_instruction_index.is_some() || (program.0.as_slice() != TOKEN.as_ref() && program.0.as_slice() != SYSTEM.as_ref()) {
                return None;
            }
        } else if let Some(inner) = p.inner_instruction_index {
            let parent = trace.evidence.get(p)?.parent?;
            if p.instruction_index == pos.instruction_index && parent == pos {
                calls.push(i);
            } else if p.instruction_index == next.instruction_index
                && parent
                    == (Position {
                        inner_instruction_index: (inner == 1).then_some(0),
                        ..next
                    })
            {
                setup_calls.push(i);
            } else {
                return None;
            }
        }
    }
    let logs: Vec<_> = meta
        .log_messages
        .iter()
        .zip(&trace.emitters)
        .filter_map(|(l, e)| (*e == Some(pos)).then_some(l.as_str()))
        .collect();
    let minted = amount(calls.last()?, token::instructions::MINT_TO, &[init.lp_mint, init.lp_destination, AUTHORITY])?;
    let (target, discount, sent) = if let Layout::Inline { target, discount, .. } = init.layout {
        (target, discount, 0)
    } else {
        let follow = instructions.get(&next)?;
        if follow.program_id().0.as_slice() != PROGRAM_ID {
            return None;
        }
        let setup = init.setup(follow.data(), &keys(follow)?)?;
        let banner = format!(
            "Program log: process_initialize2: account_len:{}{}",
            follow.accounts().len(),
            if signed { ", 254" } else { "" }
        );
        if !meta.log_messages.iter().zip(&trace.emitters).any(|(l, e)| *e == Some(next) && *l == banner) || (signed && calls.len() != 1) {
            return None;
        }
        (setup.target, setup.discount, verify_setup(&init, &setup, &setup_calls, &balances)?)
    };
    if let Layout::Paired { payer } | Layout::Inline { payer, .. } = init.layout {
        if balances.indexes.get(&payer) != Some(&0) {
            return None;
        }
        check_funding(&init, &balances, &calls, target, payer, &logs)?;
    }
    if let Some(discount) = discount {
        if balances.spl(discount, historical::MSRM)? != (0, 1, 1) {
            return None;
        }
    }
    balances.verify_amounts(&init, minted, sent, first == 0, &logs)?;
    decode::validate(Candidate {
        protocol: Protocol::RaydiumAmmV4,
        address: init.pool.to_bytes(),
        program_id: PROGRAM_ID,
        tokens: init
            .mints
            .into_iter()
            .zip(init.vaults)
            .map(|(mint, vault)| Token {
                is_native: false,
                mint: mint.to_bytes(),
                vault: Some(vault.to_bytes()),
                decimals: None,
                token_program: Some(token::PROGRAM_ID),
            })
            .collect(),
    })
}
