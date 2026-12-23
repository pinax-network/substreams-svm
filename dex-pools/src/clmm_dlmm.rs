//! Earlier CLMM and DLMM initializations require corroborating creation events.
//! Only run after ordinary typed decoding has missed. A swap or a bare event
//! cannot establish any of these pool identities.
use crate::{
    decode,
    solana::{
        block_view::InstructionView,
        pb::sf::solana::r#type::v1::{ConfirmedTransaction, TransactionStatusMeta},
    },
    vault::{allocation, keys_match, Vault},
    Candidate, EvidencePosition, InstructionPosition as Position, Protocol, Token,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use common::invocation::{InvocationOutcome, Trace};
use solana_program::pubkey::Pubkey;
use std::collections::BTreeMap;
use substreams_solana_idls::{
    meteora::dlmm,
    raydium::clmm::v3 as clmm,
    spl::{token, token_2022},
};

const CLMM: Pubkey = Pubkey::new_from_array(clmm::PROGRAM_ID);
const DLMM: Pubkey = Pubkey::new_from_array(dlmm::PROGRAM_ID);
const SPL: Pubkey = Pubkey::new_from_array(token::PROGRAM_ID);
const EXT: Pubkey = Pubkey::new_from_array(token_2022::PROGRAM_ID);

struct Context<'a> {
    meta: &'a TransactionStatusMeta,
    keys: BTreeMap<Pubkey, usize>,
    signed: usize,
    writable_signers: usize,
    writable_end: usize,
    payer: Pubkey,
}

impl<'a> Context<'a> {
    fn new(tx: &'a ConfirmedTransaction) -> Option<Self> {
        let meta = tx.meta.as_option()?;
        let transaction = tx.transaction.as_option()?;
        let message = transaction.message.as_option()?;
        let header = message.header.as_option()?;
        let signed = header.num_required_signatures as usize;
        let n = message.account_keys.len();
        // The reviewed legacy layouts use static keys, including all signers.
        if message.versioned
            || !message.address_table_lookups.is_empty()
            || !meta.loaded_writable_addresses.is_empty()
            || !meta.loaded_readonly_addresses.is_empty()
            || message.recent_blockhash.len() != 32
            || signed == 0
            || signed > n
            || n > 256
            || header.num_readonly_signed_accounts as usize >= signed
            || transaction.signatures.len() != signed
            || transaction
                .signatures
                .iter()
                .enumerate()
                .any(|(i, s)| s.len() != 64 || s.as_slice() == [0; 64] || transaction.signatures[..i].contains(s))
            || meta.pre_balances.len() != n
            || meta.post_balances.len() != n
        {
            return None;
        }
        let mut keys = BTreeMap::new();
        for (i, key) in message.account_keys.iter().enumerate() {
            if keys.insert(Pubkey::new_from_array(key.as_slice().try_into().ok()?), i).is_some() {
                return None;
            }
        }
        let writable_end = n.checked_sub(header.num_readonly_unsigned_accounts as usize)?;
        let payer = Pubkey::new_from_array(message.account_keys.first()?.as_slice().try_into().ok()?);
        Some(Self {
            meta,
            keys,
            signed,
            writable_signers: signed - header.num_readonly_signed_accounts as usize,
            writable_end,
            payer,
        })
    }

    fn created(&self, ix: &InstructionView<'_>, key: Pubkey, owner: Pubkey, sizes: &[u64]) -> Option<usize> {
        let i = *self.keys.get(&key)?;
        if !(self.signed..self.writable_end).contains(&i) {
            return None;
        }
        let space = allocation(ix, self.payer, key, owner, i, self.meta)?;
        sizes.contains(&space).then_some(i)
    }

    fn token(&self, vault: Vault, create: &InstructionView<'_>, init: &InstructionView<'_>) -> Option<Token> {
        let sizes: &[u64] = if vault.program == SPL {
            &[165]
        } else if vault.program == EXT {
            &[182, 191]
        } else {
            return None;
        };
        let i = self.created(create, vault.vault, vault.program, sizes)?;
        vault.opening(i, init, self.meta, false)
    }
}

fn raydium(
    ctx: &Context<'_>,
    ix: &InstructionView<'_>,
    trace: &Trace,
    instructions: &BTreeMap<Position, InstructionView<'_>>,
    pos: Position,
    children: &[&InstructionView<'_>],
) -> Option<(Candidate, EvidencePosition)> {
    let [pool, create_a, init_a, create_b, init_b] = children else { return None };
    let keys = ix
        .accounts()
        .iter()
        .map(|k| Some(Pubkey::new_from_array(k.0.as_slice().try_into().ok()?)))
        .collect::<Option<Vec<_>>>()?;
    let init = clmm::historical::create_pool(ix.data(), &keys)?;
    let observation = Position {
        instruction_index: pos.instruction_index.checked_sub(1)?,
        inner_instruction_index: None,
    };
    let oracle_index = *ctx.keys.get(&init.observation_state)?;
    if init.pool_creator != ctx.payer
        || oracle_index >= ctx.writable_signers
        || !trace.evidence.get(&observation).is_some_and(|e| e.outcome == InvocationOutcome::Succeeded)
        || allocation(instructions.get(&observation)?, ctx.payer, init.observation_state, CLMM, oracle_index, ctx.meta)? != 52_121
        || init_a.data().first() != init_b.data().first()
    {
        return None;
    }
    ctx.created(pool, init.pool_state, CLMM, &[1544])?;

    // Only this invocation's single PoolCreatedEvent can corroborate the
    // ordered mints, price and vaults. A nested program can log arbitrary data.
    let mut logs = ctx.meta.log_messages.iter().enumerate().filter_map(|(i, line)| {
        if trace.emitters[i] != Some(pos) {
            return None;
        }
        Some((i, line.strip_prefix("Program data: ")?))
    });
    let (index, encoded) = logs.next()?;
    if logs.next().is_some() || encoded.len() != 256 {
        return None;
    }
    let event = STANDARD.decode(encoded).ok()?;
    let clmm::events::RaydiumClmmEvent::PoolCreatedEvent(event) = clmm::events::unpack(&event).ok()? else {
        return None;
    };
    if !init.matches_event(&event) {
        return None;
    }
    let vault = |mint, vault| Vault {
        pool: init.pool_state,
        mint,
        vault,
        program: init.token_program,
    };
    let a = ctx.token(vault(init.token_mint_0, init.token_vault_0), create_a, init_a)?;
    let b = ctx.token(vault(init.token_mint_1, init.token_vault_1), create_b, init_b)?;
    let candidate = decode::validate(Candidate {
        protocol: Protocol::RaydiumClmm,
        program_id: clmm::PROGRAM_ID,
        address: init.pool_state.to_bytes(),
        tokens: vec![a, b],
    })?;
    Some((candidate, EvidencePosition::Log { log_index: index as u32 }))
}

fn meteora(ctx: &Context<'_>, ix: &InstructionView<'_>, pos: Position, children: &[&InstructionView<'_>]) -> Option<(Candidate, EvidencePosition)> {
    let (event, setup) = children.split_last()?;
    let init = dlmm::historical::decode(ix, event)?;
    if init.funder != ctx.payer
        || init
            .base
            .is_some_and(|base| base == ctx.payer || ctx.keys.get(&base).is_none_or(|i| *i >= ctx.signed))
    {
        return None;
    }
    // The extended reserve has size and immutable-owner CPIs before its
    // InitializeAccount3. Do not skip intervening or unexplained operations.
    let (pool, oracle, create_a, init_a, create_b, init_b) = match setup {
        [pool, x, ix, y, iy, oracle] if init.token_program_x == SPL && init.token_program_y == SPL => (pool, oracle, x, ix, y, iy),
        [pool, oracle, size_x, x, immutable, ix, size_y, y, iy] if init.token_program_x == EXT && init.token_program_y == SPL => {
            let call = |ix: &InstructionView<'_>, program: Pubkey, key: Pubkey, data: &[u8]| {
                ix.program_id().0.as_slice() == program.as_ref() && keys_match(ix, &[key]) && ix.data().as_slice() == data
            };
            use token_2022::instructions::{GET_ACCOUNT_DATA_SIZE, INITIALIZE_IMMUTABLE_OWNER};
            if !call(size_x, EXT, init.token_mint_x, &[GET_ACCOUNT_DATA_SIZE, 7, 0])
                || !call(immutable, EXT, init.reserve_x, &[INITIALIZE_IMMUTABLE_OWNER])
                || !call(size_y, SPL, init.token_mint_y, &[GET_ACCOUNT_DATA_SIZE])
            {
                return None;
            }
            (pool, oracle, x, ix, y, iy)
        }
        _ => return None,
    };
    ctx.created(pool, init.lb_pair, DLMM, &[904])?;
    ctx.created(oracle, init.oracle, DLMM, &[3232])?;
    if [init_a, init_b]
        .iter()
        .any(|v| v.data().first() != Some(&token::instructions::INITIALIZE_ACCOUNT3))
    {
        return None;
    }
    let vault = |mint, vault, program| Vault {
        pool: init.lb_pair,
        mint,
        vault,
        program,
    };
    let a = ctx.token(vault(init.token_mint_x, init.reserve_x, init.token_program_x), create_a, init_a)?;
    let b = ctx.token(vault(init.token_mint_y, init.reserve_y, init.token_program_y), create_b, init_b)?;
    let candidate = decode::validate(Candidate {
        protocol: Protocol::MeteoraDlmm,
        program_id: dlmm::PROGRAM_ID,
        address: init.lb_pair.to_bytes(),
        tokens: vec![a, b],
    })?;
    let evidence = Position {
        inner_instruction_index: Some(setup.len() as u32),
        ..pos
    };
    Some((candidate, EvidencePosition::Instruction(evidence)))
}

pub(super) fn creation(
    tx: &ConfirmedTransaction,
    trace: &Trace,
    instructions: &BTreeMap<Position, InstructionView<'_>>,
    pos: Position,
) -> Option<(Candidate, EvidencePosition)> {
    if pos.inner_instruction_index.is_some() {
        return None;
    }
    let ix = instructions.get(&pos)?;
    let program = ix.program_id();
    let clmm = program.0.as_slice() == clmm::PROGRAM_ID;
    if !clmm && program.0.as_slice() != dlmm::PROGRAM_ID {
        return None;
    }
    let selector: [u8; 8] = ix.data().get(..8)?.try_into().ok()?;
    use dlmm::instructions::{INITIALIZE_CUSTOMIZABLE_PERMISSIONLESS_LB_PAIR2, INITIALIZE_LB_PAIR, INITIALIZE_PERMISSION_LB_PAIR};
    let banner = match (clmm, selector) {
        (true, clmm::instructions::CREATE_POOL) => "CreatePool",
        (false, INITIALIZE_LB_PAIR) => "InitializeLbPair",
        (false, INITIALIZE_PERMISSION_LB_PAIR) => "InitializePermissionLbPair",
        (false, INITIALIZE_CUSTOMIZABLE_PERMISSIONLESS_LB_PAIR2) => "InitializeCustomizablePermissionlessLbPair2",
        _ => return None,
    };
    let outer = tx
        .transaction
        .as_option()?
        .message
        .as_option()?
        .instructions
        .get(pos.instruction_index as usize)?;
    if ix.data().len() > 93 || outer.accounts.len() > 17 {
        return None;
    }
    let ctx = Context::new(tx)?;
    let mut labels = ctx.meta.log_messages.iter().enumerate().filter_map(|(i, l)| {
        if trace.emitters[i] != Some(pos) {
            return None;
        }
        l.strip_prefix("Program log: Instruction: ")
    });
    if labels.next() != Some(banner) || labels.next().is_some() {
        return None;
    }
    let end = Position {
        inner_instruction_index: Some(u32::MAX),
        ..pos
    };
    let mut children = Vec::new();
    for (p, child) in instructions.range(pos..=end).skip(1) {
        let e = trace.evidence.get(p)?;
        if e.parent != Some(pos)
            || e.outcome != InvocationOutcome::Succeeded
            || p.inner_instruction_index != Some(children.len() as u32)
            || children.len() >= 10
        {
            return None;
        }
        children.push(child);
    }
    if clmm {
        raydium(&ctx, ix, trace, instructions, pos, &children)
    } else {
        meteora(&ctx, ix, pos, &children)
    }
}
