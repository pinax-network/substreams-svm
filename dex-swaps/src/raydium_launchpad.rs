use proto::pb::dex::swaps::v1 as pb;
use substreams_solana::block_view::InstructionView;
use substreams_solana_idls::{
    raydium::launchpad::{self, accounts, anchor_cpi_event as events, instructions},
    spl::{token, token_2022},
};

pub(crate) struct PendingTrade {
    payer: Vec<u8>,
    pool_state: Vec<u8>,
    base_token_mint: Vec<u8>,
    quote_token_mint: Vec<u8>,
}

struct Request {
    is_buy: bool,
    exact_in: bool,
    amount: u64,
    limit: u64,
    share_fee_rate: u64,
    base_program: [u8; 32],
    quote_program: [u8; 32],
    event_authority: [u8; 32],
    program: [u8; 32],
}

struct TradeEvent {
    amount_in: u64,
    amount_out: u64,
    is_buy: bool,
    pool_state: [u8; 32],
    exact_in: Option<bool>,
    share_fee: u64,
    capped_buy: bool,
    balanced: bool,
}

pub(crate) fn handle_instruction(pending_trade: &mut Option<PendingTrade>, instruction: &InstructionView) -> Option<pb::Swap> {
    if instruction.program_id().0 != &launchpad::PROGRAM_ID {
        return None;
    }
    if let Some((trade, _)) = decode_trade_instruction(instruction) {
        *pending_trade = Some(trade);
        return None;
    }

    let event = decode_trade_event(instruction)?;
    Some(trade_row(pending_trade.take()?, event, instruction.stack_height()))
}

fn trade_row(trade: PendingTrade, event: TradeEvent, stack_height: u32) -> pb::Swap {
    let (input_mint, output_mint) = if event.is_buy {
        (trade.quote_token_mint, trade.base_token_mint)
    } else {
        (trade.base_token_mint, trade.quote_token_mint)
    };
    pb::Swap {
        protocol: pb::Protocol::RaydiumLaunchpad.into(),
        program_id: launchpad::PROGRAM_ID.to_vec(),
        stack_height,
        amm: launchpad::PROGRAM_ID.to_vec(),
        amm_pool: trade.pool_state,
        user: trade.payer,
        input_mint,
        input_amount: event.amount_in,
        output_mint,
        output_amount: event.amount_out,
    }
}

pub(crate) fn extract_pool(ix: &InstructionView) -> Option<Vec<u8>> {
    if ix.program_id().0 != &launchpad::PROGRAM_ID {
        return None;
    }
    decode_trade_instruction(ix).map(|(trade, _)| trade.pool_state)
}

/// The native trace supplies the successful direct parent. Rebuild the entire
/// swap from that invocation, never from the legacy transaction-wide pending slot.
pub(crate) fn matches_context(parent: &InstructionView, event_ix: &InstructionView, row: &pb::Swap) -> bool {
    if parent.program_id().0 != &launchpad::PROGRAM_ID || event_ix.program_id().0 != &launchpad::PROGRAM_ID {
        return false;
    }
    let Some((trade, request)) = decode_trade_instruction(parent) else {
        return false;
    };
    let Some(event) = decode_trade_event(event_ix) else { return false };
    // The shared reader accepts bare events too. Require both Anchor and event
    // discriminators on a verified self-CPI.
    let payload_len = if event.exact_in.is_some() {
        events::TRADE_EVENT_LEN_V1
    } else {
        events::TRADE_EVENT_LEN_V2
    };
    if event_ix.data().len() != 16 + payload_len
        || request.program != launchpad::PROGRAM_ID
        || !matches!(event_ix.accounts().as_slice(), [key] if key.0.as_slice() == request.event_authority)
        || trade.pool_state != event.pool_state
        || trade.base_token_mint == trade.quote_token_mint
        || !matches!(request.base_program, token::PROGRAM_ID | token_2022::PROGRAM_ID)
        || !matches!(request.quote_program, token::PROGRAM_ID | token_2022::PROGRAM_ID)
        || request.is_buy != event.is_buy
        || event.exact_in.is_some_and(|exact| exact != request.exact_in)
        || (request.share_fee_rate == 0 && event.share_fee != 0)
        || !event.balanced
        || event.amount_in == 0
        || event.amount_out == 0
        || request.amount == 0
    {
        return false;
    }

    // Token-2022 fees can reduce input credited to the curve or increase
    // output debited from it. These are curve amounts, not wallet settlement.
    // A final buy may also consume less input when the curve reaches migration.
    let exact_program = if request.is_buy == request.exact_in {
        request.quote_program
    } else {
        request.base_program
    };
    let transfer_fee_possible = exact_program == token_2022::PROGRAM_ID;
    let within_limits = if request.exact_in {
        event.amount_out >= request.limit
            && (event.amount_in == request.amount || (event.amount_in < request.amount && (transfer_fee_possible || event.capped_buy)))
    } else {
        event.amount_in <= request.limit && (event.amount_out == request.amount || (event.amount_out > request.amount && transfer_fee_possible))
    };
    within_limits && trade_row(trade, event, event_ix.stack_height()) == *row
}

fn decode_trade_instruction(ix: &InstructionView) -> Option<(PendingTrade, Request)> {
    use instructions::RaydiumLaunchpadInstruction::*;
    macro_rules! trade {
        ($getter:ident, $buy:expr, $exact:expr, $amount:expr, $limit:expr, $rate:expr) => {{
            let a = accounts::$getter(ix).ok()?;
            Some((
                PendingTrade {
                    payer: a.payer.to_bytes().to_vec(),
                    pool_state: a.pool_state.to_bytes().to_vec(),
                    base_token_mint: a.base_token_mint.to_bytes().to_vec(),
                    quote_token_mint: a.quote_token_mint.to_bytes().to_vec(),
                },
                Request {
                    is_buy: $buy,
                    exact_in: $exact,
                    amount: $amount,
                    limit: $limit,
                    share_fee_rate: $rate,
                    base_program: a.base_token_program.to_bytes(),
                    quote_program: a.quote_token_program.to_bytes(),
                    event_authority: a.event_authority.to_bytes(),
                    program: a.program.to_bytes(),
                },
            ))
        }};
    }
    match instructions::unpack(ix.data()).ok()? {
        BuyExactIn(a) => trade!(get_buy_exact_in_accounts, true, true, a.amount_in, a.minimum_amount_out, a.share_fee_rate),
        BuyExactOut(a) => trade!(get_buy_exact_out_accounts, true, false, a.amount_out, a.maximum_amount_in, a.share_fee_rate),
        SellExactIn(a) => trade!(get_sell_exact_in_accounts, false, true, a.amount_in, a.minimum_amount_out, a.share_fee_rate),
        SellExactOut(a) => trade!(get_sell_exact_out_accounts, false, false, a.amount_out, a.maximum_amount_in, a.share_fee_rate),
        _ => None,
    }
}

fn decode_trade_event(ix: &InstructionView) -> Option<TradeEvent> {
    use events::RaydiumLaunchpadAnchorCpiEvent::*;
    macro_rules! trade {
        ($e:ident, $creator_fee:expr, $exact:expr) => {{
            let is_buy = $e.trade_direction == events::TradeDirection::Buy;
            // real_base tracks base sold. All trading fees are denominated
            // in quote. Widen before summing so malformed fees cannot wrap.
            let fees = $e.protocol_fee as u128 + $e.platform_fee as u128 + $creator_fee as u128 + $e.share_fee as u128;
            let balanced = if is_buy {
                $e.real_base_after.checked_sub($e.real_base_before) == Some($e.amount_out)
                    && $e
                        .real_quote_after
                        .checked_sub($e.real_quote_before)
                        .is_some_and(|net| net as u128 + fees == $e.amount_in as u128)
            } else {
                $e.real_base_before.checked_sub($e.real_base_after) == Some($e.amount_in)
                    && $e
                        .real_quote_before
                        .checked_sub($e.real_quote_after)
                        .is_some_and(|gross| gross as u128 == $e.amount_out as u128 + fees)
            };
            Some(TradeEvent {
                amount_in: $e.amount_in,
                amount_out: $e.amount_out,
                is_buy,
                pool_state: $e.pool_state.to_bytes(),
                exact_in: $exact,
                share_fee: $e.share_fee,
                capped_buy: is_buy && $e.pool_status == events::PoolStatus::Migrate && $e.real_base_after == $e.total_base_sell,
                balanced,
            })
        }};
    }
    match events::unpack(ix.data()).ok()? {
        TradeEventV1(e) => trade!(e, e.creator_fee, Some(e.exact_in)),
        TradeEventV2(e) => trade!(e, 0, None),
        _ => None,
    }
}

#[cfg(test)]
#[path = "raydium_launchpad_tests.rs"]
mod tests;
