//! Early Whirlpool initializations that did not emit PoolInitialized.
//! Keep this path separate from the raw/event APIs. It needs the original
//! committed transaction, direct children and token balance metadata.
use crate::{
    decode,
    solana::{
        block_view::InstructionView,
        pb::sf::solana::r#type::v1::{ConfirmedTransaction, TransactionStatusMeta},
    },
    Candidate, InstructionPosition, Protocol, Token,
};
use common::invocation::{InvocationOutcome, Trace};
use solana_program::{pubkey::Pubkey, sysvar::rent};
use std::collections::BTreeMap;
use substreams_solana_idls::{
    orca::whirlpool::{
        accounts,
        instructions::{self, WhirlpoolInstruction},
        PROGRAM_ID,
    },
    spl::{token, token_2022},
};

// Last verified eventless creation in the historical corpus. This is a
// coverage limit, not a claim about an on-chain program upgrade slot.
const LAST_EVENTLESS_SLOT: u64 = 321_937_329;
const SYSTEM: Pubkey = Pubkey::new_from_array([0; 32]);
const WHIRLPOOL: Pubkey = Pubkey::new_from_array(PROGRAM_ID);

struct Init {
    pool: Pubkey,
    funder: Pubkey,
    mints: [Pubkey; 2],
    vaults: [Pubkey; 2],
    programs: [Pubkey; 2],
    banner: &'static str,
}

fn address(seeds: &[&[u8]]) -> Option<Pubkey> {
    Pubkey::try_find_program_address(seeds, &WHIRLPOOL).map(|p| p.0)
}

fn parse(ix: &InstructionView<'_>) -> Option<Init> {
    let (init, config, tier, spacing, price, bump) = match instructions::unpack(ix.data()).ok()? {
        WhirlpoolInstruction::InitializePool(i) if ix.accounts().len() == 11 => {
            let a = accounts::get_initialize_pool_accounts(ix).ok()?;
            if a.system_program != SYSTEM || a.rent != rent::ID || a.token_program.to_bytes() != token::PROGRAM_ID {
                return None;
            }
            (
                Init {
                    pool: a.whirlpool,
                    funder: a.funder,
                    mints: [a.token_mint_a, a.token_mint_b],
                    vaults: [a.token_vault_a, a.token_vault_b],
                    programs: [a.token_program; 2],
                    banner: "Program log: Instruction: InitializePool",
                },
                a.whirlpools_config,
                a.fee_tier,
                i.tick_spacing,
                i.initial_sqrt_price,
                Some(i.bumps.whirlpool_bump),
            )
        }
        WhirlpoolInstruction::InitializePoolV2(i) if ix.accounts().len() == 14 => {
            let a = accounts::get_initialize_pool_v2_accounts(ix).ok()?;
            if a.system_program != SYSTEM
                || a.rent != rent::ID
                || address(&[b"token_badge", a.whirlpools_config.as_ref(), a.token_mint_a.as_ref()])? != a.token_badge_a
                || address(&[b"token_badge", a.whirlpools_config.as_ref(), a.token_mint_b.as_ref()])? != a.token_badge_b
            {
                return None;
            }
            (
                Init {
                    pool: a.whirlpool,
                    funder: a.funder,
                    mints: [a.token_mint_a, a.token_mint_b],
                    vaults: [a.token_vault_a, a.token_vault_b],
                    programs: [a.token_program_a, a.token_program_b],
                    banner: "Program log: Instruction: InitializePoolV2",
                },
                a.whirlpools_config,
                a.fee_tier,
                i.tick_spacing,
                i.initial_sqrt_price,
                None,
            )
        }
        _ => return None,
    };
    if price == 0 || spacing == 0 || init.mints[0] >= init.mints[1] {
        return None;
    }
    let seed = spacing.to_le_bytes();
    let (pool, expected_bump) = Pubkey::try_find_program_address(
        &[b"whirlpool", config.as_ref(), init.mints[0].as_ref(), init.mints[1].as_ref(), &seed],
        &WHIRLPOOL,
    )?;
    if pool != init.pool || bump.is_some_and(|b| b != expected_bump) || tier != address(&[b"fee_tier", config.as_ref(), &seed])? {
        return None;
    }
    Some(init)
}

fn keys_match(ix: &InstructionView<'_>, expected: &[Pubkey]) -> bool {
    ix.accounts().iter().map(|key| key.0.as_slice()).eq(expected.iter().map(|key| key.as_ref()))
}

fn allocation(ix: &InstructionView<'_>, payer: Pubkey, key: Pubkey, owner: Pubkey, index: usize, meta: &TransactionStatusMeta) -> Option<u64> {
    let bytes = ix.data().as_slice();
    // Direct System CreateAccount. Corroborate funding and account ownership
    // independently from the pool arguments and SPL balances.
    if ix.program_id().0.as_slice() != SYSTEM.as_ref()
        || !keys_match(ix, &[payer, key])
        || bytes.len() != 52
        || bytes[..4] != [0; 4]
        || bytes[20..] != owner.to_bytes()
        || *meta.pre_balances.get(index)? != 0
        || *meta.post_balances.get(index)? == 0
        || bytes[4..12] != meta.post_balances[index].to_le_bytes()
    {
        return None;
    }
    Some(u64::from_le_bytes(bytes[12..20].try_into().ok()?))
}

impl Init {
    fn token(&self, side: usize, index: usize, create: &InstructionView<'_>, initialize: &InstructionView<'_>, meta: &TransactionStatusMeta) -> Option<Token> {
        let (vault, mint, program) = (self.vaults[side], self.mints[side], self.programs[side]);
        let space = allocation(create, self.funder, vault, program, index, meta)?;
        if !matches!((program.to_bytes(), space), (token::PROGRAM_ID, 165) | (token_2022::PROGRAM_ID, 165 | 183))
            || initialize.program_id().0.as_slice() != program.as_ref()
        {
            return None;
        }
        let data = initialize.data().as_slice();
        let original = data == [token::instructions::INITIALIZE_ACCOUNT];
        if original {
            if program.to_bytes() != token::PROGRAM_ID || !keys_match(initialize, &[vault, mint, self.pool, rent::ID]) {
                return None;
            }
        } else if data.strip_prefix(&[token::instructions::INITIALIZE_ACCOUNT3]) != Some(self.pool.as_ref()) || !keys_match(initialize, &[vault, mint]) {
            return None;
        }

        if meta.pre_token_balances.iter().any(|balance| balance.account_index as usize == index) {
            return None;
        }
        let mut post = meta.post_token_balances.iter().filter(|balance| balance.account_index as usize == index);
        let balance = post.next()?;
        let amount = balance.ui_token_amount.as_option()?;
        // Early SPL metadata omitted program_id. Both the allocation owner and
        // the direct InitializeAccount must still prove the token program.
        if post.next().is_some()
            || amount.amount != "0"
            || balance.mint != mint.to_string()
            || balance.owner != self.pool.to_string()
            || !(balance.program_id == program.to_string() || (original && balance.program_id.is_empty()))
        {
            return None;
        }
        Some(Token {
            is_native: false,
            mint: mint.to_bytes(),
            vault: Some(vault.to_bytes()),
            token_program: Some(program.to_bytes()),
            decimals: Some(u8::try_from(amount.decimals).ok()?),
        })
    }
}

pub(super) fn creation(
    slot: u64,
    tx: &ConfirmedTransaction,
    trace: &Trace,
    instructions: &BTreeMap<InstructionPosition, InstructionView<'_>>,
    pos: InstructionPosition,
) -> Option<Candidate> {
    let ix = instructions.get(&pos)?;
    if slot == 0 || slot > LAST_EVENTLESS_SLOT || !matches!(ix.data().len(), 26 | 27) {
        return None;
    }
    let init = parse(ix)?;
    let meta = tx.meta.as_option()?;
    // Never use balance evidence to rescue an undecodable or conflicting event.
    if meta.log_messages.iter().any(|line| line.starts_with("Program data:")) || trace.evidence.values().any(|e| e.outcome != InvocationOutcome::Succeeded) {
        return None;
    }
    let mut banners = meta
        .log_messages
        .iter()
        .enumerate()
        .filter(|(i, line)| trace.emitters[*i] == Some(pos) && line.starts_with("Program log: Instruction: "));
    if banners.next()?.1 != init.banner || banners.next().is_some() {
        return None;
    }

    let tx = tx.transaction.as_option()?;
    let message = tx.message.as_option()?;
    let header = message.header.as_option()?;
    let writable_signers = header.num_required_signatures.checked_sub(header.num_readonly_signed_accounts)? as usize;
    let keys: Vec<_> = message
        .account_keys
        .iter()
        .chain(&meta.loaded_writable_addresses)
        .chain(&meta.loaded_readonly_addresses)
        .collect();
    let index = |key: Pubkey| {
        let mut indexes = keys.iter().enumerate().filter(|(_, k)| k.as_slice() == key.as_ref());
        let first = indexes.next()?.0;
        indexes.next().is_none().then_some(first)
    };
    for key in [init.funder, init.vaults[0], init.vaults[1]] {
        let i = index(key)?;
        if i >= writable_signers || tx.signatures.get(i)?.as_slice() == [0; 64] {
            return None;
        }
    }
    let mut children = instructions
        .iter()
        .filter_map(|(p, ix)| (trace.evidence.get(p)?.parent == Some(pos)).then_some(ix));
    let (pool, create_a, init_a, create_b, init_b) = (children.next()?, children.next()?, children.next()?, children.next()?, children.next()?);
    if children.next().is_some() || allocation(pool, init.funder, init.pool, WHIRLPOOL, index(init.pool)?, meta)? != 653 {
        return None;
    }
    let a = init.token(0, index(init.vaults[0])?, create_a, init_a, meta)?;
    let b = init.token(1, index(init.vaults[1])?, create_b, init_b, meta)?;
    decode::validate(Candidate {
        protocol: Protocol::OrcaWhirlpool,
        address: init.pool.to_bytes(),
        program_id: PROGRAM_ID,
        tokens: vec![a, b],
    })
}
