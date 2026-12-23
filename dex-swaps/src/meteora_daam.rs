use std::collections::VecDeque;

use proto::pb::dex::swaps::v1 as pb;
use substreams_solana::block_view::InstructionView;
use substreams_solana_idls::meteora::daam;

pub(crate) struct PendingSwap {
    stack_height: u32,
    user: Vec<u8>,
    pool: Vec<u8>,
    token_a_mint: Vec<u8>,
    token_b_mint: Vec<u8>,
}

struct SwapEvent {
    amount_in: u64,
    output_amount: u64,
    trade_direction: u8,
}

/// Hold pending swaps as a FIFO queue. See `meteora_dlmm` for the rationale —
/// same hazard applies: a stale `Option<PendingSwap>` could be overwritten by
/// a second swap instruction before the first's anchor-CPI event landed.
pub(crate) fn handle_instruction(pending: &mut VecDeque<PendingSwap>, instruction: &InstructionView) -> Option<pb::Swap> {
    let program_id = instruction.program_id().0;
    if program_id != &daam::PROGRAM_ID {
        return None;
    }

    if let Some(swap) = decode_swap_instruction(instruction) {
        pending.push_back(swap);
        return None;
    }

    let event = decode_swap_event(instruction)?;
    let swap = pending.pop_front()?;
    let (input_mint, output_mint) = if event.trade_direction == 0 {
        (swap.token_a_mint.clone(), swap.token_b_mint.clone())
    } else {
        (swap.token_b_mint.clone(), swap.token_a_mint.clone())
    };

    Some(pb::Swap {
        protocol: pb::Protocol::MeteoraDaam.into(),
        program_id: daam::PROGRAM_ID.to_vec(),
        stack_height: swap.stack_height,
        amm: daam::PROGRAM_ID.to_vec(),
        amm_pool: swap.pool,
        user: swap.user,
        input_mint,
        input_amount: event.amount_in,
        output_mint,
        output_amount: event.output_amount,
    })
}

pub(crate) fn extract_pool(ix: &InstructionView) -> Option<Vec<u8>> {
    decode_swap_instruction(ix).map(|s| s.pool)
}

fn decode_swap_instruction(ix: &InstructionView) -> Option<PendingSwap> {
    let program_id = ix.program_id().0;
    if program_id != &daam::PROGRAM_ID {
        return None;
    }

    match daam::instructions::unpack(ix.data()) {
        Ok(daam::instructions::MeteoraDammInstruction::Swap(_)) | Ok(daam::instructions::MeteoraDammInstruction::Swap2(_)) => {
            // `swap` and `swap2` share the same 14-account list per the
            // canonical cp_amm IDL; only the args struct (dynamic-fee /
            // referral params) differs. Same anchor-CPI `EvtSwap` emit.
            let accounts = daam::accounts::get_swap_accounts(ix).ok()?;
            Some(PendingSwap {
                stack_height: ix.stack_height(),
                user: accounts.payer.to_bytes().to_vec(),
                pool: accounts.pool.to_bytes().to_vec(),
                token_a_mint: accounts.token_a_mint.to_bytes().to_vec(),
                token_b_mint: accounts.token_b_mint.to_bytes().to_vec(),
            })
        }
        _ => None,
    }
}

fn decode_swap_event(ix: &InstructionView) -> Option<SwapEvent> {
    match daam::anchor_cpi_event::unpack(ix.data()) {
        Ok(daam::anchor_cpi_event::MeteoraDammAnchorCpiEvent::EvtSwap(event)) => Some(SwapEvent {
            amount_in: event.actual_amount_in,
            output_amount: event.swap_result.output_amount,
            trade_direction: event.trade_direction,
        }),
        // Since the cp-amm upgrade on 2025-12-26 both `swap` and `swap2`
        // emit `EvtSwap2` instead of `EvtSwap`. `included_transfer_fee_amount_in`
        // mirrors what the user paid (pre-pool fees) and is the analogue of
        // the legacy `actual_amount_in`.
        Ok(daam::anchor_cpi_event::MeteoraDammAnchorCpiEvent::EvtSwap2(event)) => Some(SwapEvent {
            amount_in: event.included_transfer_fee_amount_in,
            output_amount: event.swap_result.output_amount,
            trade_direction: event.trade_direction,
        }),
        _ => None,
    }
}

// The shared IDL also accepts bare payloads. Only the self-CPI form is
// evidence of a swap emitted by the program.
const ANCHOR_EVENT_CPI: [u8; 8] = [0xe4, 0x45, 0xa5, 0x2e, 0x51, 0xcb, 0x9a, 0x1d];

/// Native annotation already proved the successful immediate parent and event.
/// Check their accounts and arguments independently of the legacy FIFO so a
/// stale row from a sibling swap cannot acquire the current parent's context.
pub(crate) fn matches_context(parent: &InstructionView, event_ix: &InstructionView, row: &pb::Swap) -> bool {
    use daam::{anchor_cpi_event::MeteoraDammAnchorCpiEvent as Event, instructions::MeteoraDammInstruction as Ix};
    use substreams_solana_idls::spl::{token, token_2022};

    if parent.program_id().0 != &daam::PROGRAM_ID || event_ix.program_id().0 != &daam::PROGRAM_ID || !event_ix.data().starts_with(&ANCHOR_EVENT_CPI) {
        return false;
    }
    let Ok(accounts) = daam::accounts::get_swap_accounts(parent) else {
        return false;
    };
    if accounts.program.to_bytes() != daam::PROGRAM_ID
        || !matches!(event_ix.accounts().as_slice(), [key] if key.0.as_slice() == accounts.event_authority.to_bytes())
        || accounts.token_a_mint == accounts.token_b_mint
        || accounts.token_a_vault == accounts.token_b_vault
        || accounts.input_token_account == accounts.output_token_account
        || ![accounts.token_a_program, accounts.token_b_program]
            .iter()
            .all(|key| matches!(key.to_bytes(), token::PROGRAM_ID | token_2022::PROGRAM_ID))
    {
        return false;
    }

    let Ok(instruction) = daam::instructions::unpack(parent.data()) else {
        return false;
    };
    let Ok(event) = daam::anchor_cpi_event::unpack(event_ix.data()) else {
        return false;
    };
    let (pool, direction, has_referral, amount_in, amount_out) = match event {
        Event::EvtSwap(e) => {
            let Ix::Swap(ix) = instruction else { return false };
            if ix.params != e.params || e.actual_amount_in != e.params.amount_in || e.swap_result.output_amount < e.params.minimum_amount_out {
                return false;
            }
            (e.pool, e.trade_direction, e.has_referral, e.actual_amount_in, e.swap_result.output_amount)
        }
        Event::EvtSwap2(e) => {
            // Both entry points now emit EvtSwap2. The original instruction
            // is equivalent to swap2 in exact-input mode.
            let params = match instruction {
                Ix::Swap(ix) => daam::instructions::SwapParameters2 {
                    amount_0: ix.params.amount_in,
                    amount_1: ix.params.minimum_amount_out,
                    swap_mode: 0,
                },
                Ix::Swap2(ix) => ix.params,
                _ => return false,
            };
            let paid = e.included_transfer_fee_amount_in;
            let received = e.excluded_transfer_fee_amount_out;
            let within_limits = match params.swap_mode {
                0 => paid == params.amount_0 && received >= params.amount_1, // exact input
                1 => paid <= params.amount_0 && received >= params.amount_1, // partial fill
                2 => received == params.amount_0 && paid <= params.amount_1, // exact output
                _ => false,
            };
            let (input_program, output_program) = match e.trade_direction {
                0 => (accounts.token_a_program, accounts.token_b_program),
                1 => (accounts.token_b_program, accounts.token_a_program),
                _ => return false,
            };
            // Only Token-2022 can charge a transfer fee. Pool fees reduce
            // the amount available for the swap after the incoming transfer.
            let credited = e.swap_result.included_fee_input_amount;
            if e.swap_result.excluded_fee_input_amount > credited
                || credited > paid
                || (credited != paid && input_program.to_bytes() != token_2022::PROGRAM_ID)
                || (received != e.swap_result.output_amount && output_program.to_bytes() != token_2022::PROGRAM_ID)
            {
                return false;
            }
            // Slippage uses the wallet's net receipt. Preserve the adapter's
            // reserve output even when Token-2022 takes a transfer fee.
            if e.params != params
                || !within_limits
                || e.included_transfer_fee_amount_out != e.swap_result.output_amount
                || received > e.swap_result.output_amount
            {
                return false;
            }
            (e.pool, e.trade_direction, e.has_referral, paid, e.swap_result.output_amount)
        }
        _ => return false,
    };
    let (input, output) = match direction {
        0 => (accounts.token_a_mint, accounts.token_b_mint),
        1 => (accounts.token_b_mint, accounts.token_a_mint),
        _ => return false,
    };
    pool == accounts.pool
        && has_referral == accounts.referral_token_account.is_some_and(|key| key.to_bytes() != daam::PROGRAM_ID)
        && row.protocol == pb::Protocol::MeteoraDaam
        && row.program_id == daam::PROGRAM_ID
        && row.amm == daam::PROGRAM_ID
        && row.stack_height == parent.stack_height()
        && row.amm_pool == accounts.pool.to_bytes()
        && row.user == accounts.payer.to_bytes()
        && row.input_mint == input.to_bytes()
        && row.output_mint == output.to_bytes()
        && row.input_amount == amount_in
        && row.output_amount == amount_out
}
