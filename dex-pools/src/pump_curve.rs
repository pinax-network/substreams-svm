//! Historical Pump.fun creates whose short argument lists are ambiguous in
//! isolation. Only the block projector can prove these from committed calls.
use crate::{
    decode, initialization,
    solana::{block_view::InstructionView, pb::sf::solana::r#type::v1::ConfirmedTransaction},
    Candidate, InstructionPosition,
};
use common::invocation::{InvocationOutcome, Trace};
use std::collections::BTreeMap;
use substreams_solana_idls::pumpfun::bonding_curve::{historical, PROGRAM_ID};

const EVENT_CPI: [u8; 8] = [0xe4, 0x45, 0xa5, 0x2e, 0x51, 0xcb, 0x9a, 0x1d];

pub(super) fn from_log(
    tx: &ConfirmedTransaction,
    trace: &Trace,
    instructions: &BTreeMap<InstructionPosition, InstructionView<'_>>,
    position: InstructionPosition,
    log: &[u8],
) -> Option<Candidate> {
    let init = instructions.get(&position)?;
    if position.inner_instruction_index.is_some() || init.program_id().0.as_slice() != PROGRAM_ID || init.data().len() > 2048 {
        return None;
    }
    let accounts = init.accounts();
    let keys: Vec<_> = accounts.iter().map(|a| a.0.as_slice()).collect();
    let creation = historical::match_create(init.data(), log, &keys)?;
    let message = tx.transaction.as_option()?.message.as_option()?;
    let signers = message.account_keys.get(..message.header.as_option()?.num_required_signatures as usize)?;
    if ![creation.user, creation.mint].iter().all(|key| signers.iter().any(|s| s == key)) {
        return None;
    }
    // Require direct, successful System and ATA instructions for this curve
    // and vault. An unrelated creation elsewhere in the transaction is inert.
    let mut allocated = false;
    let mut vault_created = false;
    let mut event = false;
    for (pos, ix) in instructions
        .range(position..)
        .skip(1)
        .take_while(|(pos, _)| pos.instruction_index == position.instruction_index)
    {
        let evidence = trace.evidence.get(pos)?;
        let program = ix.program_id().0.as_slice();
        if evidence.parent != Some(position) || evidence.outcome != InvocationOutcome::Succeeded {
            if program == PROGRAM_ID {
                return None;
            }
            continue;
        }
        let data = ix.data().as_slice();
        if program == PROGRAM_ID {
            if event || data.strip_prefix(&EVENT_CPI) != Some(log) || !accounts_match(ix, &[historical::EVENT_AUTHORITY]) {
                return None;
            }
            event = true;
        } else if program == [0; 32] && data.len() == 52 && data[..4] == [0; 4] && accounts_match(ix, &[creation.user, creation.curve]) {
            if allocated
                || data[4..12] == [0; 8]
                || data[20..] != PROGRAM_ID
                || !creation.accepts_curve_space(u64::from_le_bytes(data[12..20].try_into().ok()?))
            {
                return None;
            }
            allocated = true;
        } else if program == historical::ASSOCIATED_TOKEN_PROGRAM
            && data == [0]
            && accounts_match(
                ix,
                &[creation.user, creation.vault, creation.curve, creation.mint, [0; 32], creation.token_program],
            )
        {
            if vault_created {
                return None;
            }
            vault_created = true;
        }
    }
    if !allocated || !vault_created || event != creation.requires_event_cpi {
        return None;
    }
    decode::validate(initialization::historical_curve(creation))
}

fn accounts_match(ix: &InstructionView<'_>, expected: &[[u8; 32]]) -> bool {
    ix.accounts().iter().map(|a| a.0.as_slice()).eq(expected.iter().map(|k| k.as_slice()))
}
