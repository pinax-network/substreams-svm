//! Direct CPMM InitializeV2. The constructor names the accounts, but a
//! durable identity must also agree with the actual vault deposits.
use crate::{
    decode,
    solana::{
        block_view::InstructionView,
        pb::sf::solana::r#type::v1::{ConfirmedTransaction, TransactionStatusMeta},
    },
    vault::{allocation, keys_match},
    Candidate, InstructionPosition as Position, Protocol, Token,
};
use common::invocation::{InvocationOutcome, Trace};
use solana_program::pubkey::Pubkey;
use std::collections::BTreeMap;
use substreams_solana_idls::{
    raydium::cpmm::{self, accounts::InitializeV2Accounts, instructions::InitializeV2Instruction},
    spl::token::{
        self,
        instructions::{self as spl, TokenInstruction},
    },
};

const CPMM: Pubkey = Pubkey::new_from_array(cpmm::PROGRAM_ID);
const SPL: Pubkey = Pubkey::new_from_array(token::PROGRAM_ID);

pub(super) fn recognizes(ix: &InstructionView<'_>) -> bool {
    ix.program_id().0.as_slice() == cpmm::PROGRAM_ID && ix.data().starts_with(&cpmm::instructions::INITIALIZE_V2)
}

fn layout(ix: &InstructionView<'_>) -> Option<(InitializeV2Instruction, InitializeV2Accounts)> {
    let init = cpmm::instructions::unpack_initialize_v2(ix.data()).ok()?;
    if init.init_amount_0 == 0 || init.init_amount_1 == 0 || ix.accounts().len() != 19 {
        return None;
    }
    let a = cpmm::accounts::get_initialize_v2_accounts(ix).ok()?;
    (a.token_0_program == SPL && a.token_1_program == SPL && a.is_canonical()).then_some((init, a))
}

fn candidate(a: &InitializeV2Accounts, decimals: [Option<u8>; 2]) -> Option<Candidate> {
    let token = |mint: Pubkey, vault: Pubkey, decimals| Token {
        mint: mint.to_bytes(),
        is_native: false,
        vault: Some(vault.to_bytes()),
        decimals,
        token_program: Some(token::PROGRAM_ID),
    };
    decode::validate(Candidate {
        address: a.pool_state.to_bytes(),
        protocol: Protocol::RaydiumCpmm,
        program_id: cpmm::PROGRAM_ID,
        tokens: vec![
            token(a.token_0_mint, a.token_0_vault, decimals[0]),
            token(a.token_1_mint, a.token_1_vault, decimals[1]),
        ],
    })
}

pub(super) fn unverified(ix: &InstructionView<'_>) -> Option<Candidate> {
    candidate(&layout(ix)?.1, [None, None])
}

fn opening(meta: &TransactionStatusMeta, index: usize, mint: Pubkey, owner: Pubkey, amount: u64) -> Option<u8> {
    if meta.pre_token_balances.iter().any(|b| b.account_index as usize == index) {
        return None;
    }
    let mut post = meta.post_token_balances.iter().filter(|b| b.account_index as usize == index);
    let b = post.next()?;
    let value = b.ui_token_amount.as_option()?;
    if post.next().is_some()
        || b.program_id != SPL.to_string()
        || b.mint != mint.to_string()
        || b.owner != owner.to_string()
        || value.amount != amount.to_string()
    {
        return None;
    }
    u8::try_from(value.decimals).ok()
}

pub(super) fn creation(tx: &ConfirmedTransaction, trace: &Trace, instructions: &BTreeMap<Position, InstructionView<'_>>, pos: Position) -> Option<Candidate> {
    if pos.inner_instruction_index.is_some() {
        return None;
    }
    let (init, a) = layout(instructions.get(&pos)?)?;
    let meta = tx.meta.as_option()?;
    let transaction = tx.transaction.as_option()?;
    let msg = transaction.message.as_option()?;
    let header = msg.header.as_option()?;
    let signed = header.num_required_signatures as usize;
    let writable_signers = signed.checked_sub(header.num_readonly_signed_accounts as usize)?;
    let writable_end = msg.account_keys.len().checked_sub(header.num_readonly_unsigned_accounts as usize)?;
    let accounts = &msg.instructions.get(pos.instruction_index as usize)?.accounts;
    let accounts: &[u8; 19] = accounts.as_slice().try_into().ok()?;
    let index = |i: usize| accounts[i] as usize;
    let writable =
        |i| (signed..writable_end).contains(&i) || (msg.account_keys.len()..msg.account_keys.len() + meta.loaded_writable_addresses.len()).contains(&i);
    if index(0) >= writable_signers
        || transaction.signatures.len() != signed
        || transaction.signatures.get(index(0))?.len() != 64
        || transaction.signatures[index(0)].as_slice() == [0; 64]
        || ![3, 6, 7, 8, 9, 10, 11, 12, 13].iter().all(|&i| writable(index(i)))
    {
        return None;
    }
    let mut banners = meta.log_messages.iter().enumerate().filter_map(|(i, line)| {
        (trace.emitters[i] == Some(pos))
            .then(|| line.strip_prefix("Program log: Instruction: "))
            .flatten()
    });
    if banners.next() != Some("InitializeV2") || banners.next().is_some() {
        return None;
    }

    // Only direct children may prove the allocations and transfers. An
    // associated-token call has its own descendants, which cannot substitute.
    let end = Position {
        inner_instruction_index: Some(u32::MAX),
        ..pos
    };
    let mut calls = Vec::new();
    for (p, child) in instructions.range(pos..=end).skip(1) {
        let proof = trace.evidence.get(p)?;
        if proof.outcome != InvocationOutcome::Succeeded {
            return None;
        }
        if proof.parent == Some(pos) {
            calls.push(child);
        }
    }
    let [lp, lp_init, ata, oracle, create0, init0, create1, init1, pool, send0, send1, mint, fee @ ..] = calls.as_slice() else {
        return None;
    };
    if allocation(pool, a.creator, a.pool_state, CPMM, index(3), meta)? != 637
        || allocation(oracle, a.creator, a.observation_state, CPMM, index(13), meta)? != 4075
        || allocation(lp, a.creator, a.lp_mint, SPL, index(6), meta)? != 82
        || lp_init.program_id().0.as_slice() != token::PROGRAM_ID
        || !keys_match(lp_init, &[a.lp_mint])
        || lp_init.data().len() != 35
        || !lp_init.data().starts_with(&[spl::INITIALIZE_MINT2, 9])
        || lp_init.data()[2..34] != a.authority.to_bytes()
        || lp_init.data()[34] != 0
        || ata.program_id().0.as_slice() != a.associated_token_program.as_ref()
        || ata.data().as_slice() != [0]
        || !keys_match(ata, &[a.creator, a.creator_lp_token, a.creator, a.lp_mint, a.system_program, SPL])
        || mint.program_id().0.as_slice() != token::PROGRAM_ID
        || !keys_match(mint, &[a.lp_mint, a.creator_lp_token, a.authority])
        || mint.data().len() != 9
    {
        return None;
    }
    let TokenInstruction::MintTo { amount } = spl::unpack(mint.data()).ok()? else {
        return None;
    };
    if amount == 0 || opening(meta, index(9), a.lp_mint, a.creator, amount)? != 9 {
        return None;
    }
    if !fee.is_empty() {
        let [pay, sync] = fee else {
            return None;
        };
        if pay.program_id().0.as_slice() != a.system_program.as_ref()
            || !keys_match(pay, &[a.creator, a.create_pool_fee])
            || pay.data().len() != 12
            || !pay.data().starts_with(&2u32.to_le_bytes())
            || sync.program_id().0.as_slice() != token::PROGRAM_ID
            || !keys_match(sync, &[a.create_pool_fee])
            || sync.data().as_slice() != [spl::SYNC_NATIVE]
        {
            return None;
        }
    }
    let mut decimals = [None, None];
    for (i, (source, mint, vault, amount, create, open, transfer)) in [
        (a.creator_token_0, a.token_0_mint, a.token_0_vault, init.init_amount_0, *create0, *init0, *send0),
        (a.creator_token_1, a.token_1_mint, a.token_1_vault, init.init_amount_1, *create1, *init1, *send1),
    ]
    .into_iter()
    .enumerate()
    {
        let j = index(10 + i);
        // A funded wrapped SOL vault's final lamports include its deposit.
        if meta.pre_balances.get(j)? != &0
            || *meta.post_balances.get(j)? == 0
            || create.program_id().0.as_slice() != a.system_program.as_ref()
            || !keys_match(create, &[a.creator, vault])
            || create.data().len() != 52
            || create.data()[..4] != [0; 4]
            || create.data()[12..20] != 165u64.to_le_bytes()
            || create.data()[20..] != token::PROGRAM_ID
            || open.program_id().0.as_slice() != token::PROGRAM_ID
            || !keys_match(open, &[vault, mint])
            || open.data().strip_prefix(&[spl::INITIALIZE_ACCOUNT3]) != Some(a.authority.as_ref())
            || transfer.program_id().0.as_slice() != token::PROGRAM_ID
            || !keys_match(transfer, &[source, mint, vault, a.creator])
            || transfer.data().len() != 10
        {
            return None;
        }
        let rent = u64::from_le_bytes(create.data()[4..12].try_into().ok()?);
        let deposited_lamports = if mint.to_bytes() == crate::NATIVE_SOL_MINT { amount } else { 0 };
        if rent == 0 || meta.post_balances[j] != rent.checked_add(deposited_lamports)? {
            return None;
        }
        let d = opening(meta, j, mint, a.authority, amount)?;
        if spl::unpack(transfer.data()).ok()? != (TokenInstruction::TransferChecked { amount, decimals: d }) {
            return None;
        }
        decimals[i] = Some(d);
    }
    candidate(&a, decimals)
}
