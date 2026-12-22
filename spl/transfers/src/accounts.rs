//! Optional transaction-local account identity resolution. Invocation evidence
//! comes from the caller's trace of the same complete transaction.

use crate::model::{Block, Instruction, TokenBalance, Transaction};
use crate::project::ordered_instructions;
use crate::validate::decode_key;
use crate::{project, Clock, Coverage, Keys, Operation, Position, ProjectError, Projection, Pubkey, TokenProgram};
use std::collections::BTreeMap;

/// Evidence for the identity of a token account at one operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountBasis {
    /// Compatible transaction balance observations for this account lifetime.
    Snapshot,
    /// A successful InitializeAccount, InitializeAccount2 or InitializeAccount3.
    Initialization {
        position: Position,
        /// Subsequent successful CloseAccount in this transaction, when present.
        close: Option<Position>,
    },
}

/// Token-account owner and mint. The owner may itself be a program address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AccountIdentity {
    pub owner: Pubkey,
    pub mint: Pubkey,
    pub basis: AccountBasis,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountOperation {
    /// Original instruction fields. The two owner fields reflect only the
    /// identities admitted here. An unchecked transfer's instruction mint
    /// remains absent, even if the account identities provide it.
    pub operation: Operation,
    /// Invocation outcome including all ancestors. None means unknown.
    pub succeeded: Option<bool>,
    /// None for a mint or when identity is unproven.
    pub source: Option<AccountIdentity>,
    /// None for a burn or when identity is unproven.
    pub destination: Option<AccountIdentity>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountProjection {
    pub clock: Clock,
    /// Same candidate positions and order as [`project`], including unproven CPIs.
    pub operations: Vec<AccountOperation>,
}

/// Resolve owners and mints at instruction positions within a complete block.
///
/// Supply a lookup by original transaction index and instruction position.
/// Only return `Some(true)` for a proven successful invocation whose ancestors
/// all succeeded. Use `Some(false)` for a caught failure and `None` for
/// incomplete, ambiguous or truncated traces. Transaction success alone is insufficient.
/// See the README for integration with `common::invocation::prove`.
///
/// All lifecycle instructions participate, even outside the requested coverage.
/// A missing or contradictory identity stays absent. No state crosses a
/// transaction boundary. The original [`project`] and its wire output are unchanged.
pub fn project_with_accounts(
    block: &Block,
    coverage: Coverage,
    mut outcome: impl FnMut(u32, Position) -> Option<bool>,
) -> Result<AccountProjection, ProjectError> {
    let Projection { clock, operations } = project(block, coverage)?;
    let mut resolved = Vec::with_capacity(operations.len());
    let mut operations = operations.into_iter().peekable();
    while let Some(first) = operations.peek() {
        let index = first.transaction_index;
        let mut status = |position| outcome(index, position);
        let accounts = index_accounts(&block.transactions[index as usize], &mut status);
        while let Some(mut operation) = operations.next_if(|op| op.transaction_index == index) {
            let position = Position {
                instruction_index: operation.instruction_index,
                inner_instruction_index: operation.inner_instruction_index,
            };
            let succeeded = status(position);
            let lookup = |address: Pubkey| {
                if succeeded != Some(true) {
                    return None;
                }
                accounts.get(&address)?.as_ref()?.resolve(position, operation.program, operation.mint)
            };
            let mut source = operation.source.and_then(lookup);
            let mut destination = operation.destination.and_then(lookup);
            if matches!((source, destination), (Some(a), Some(b)) if a.mint != b.mint) {
                source = None;
                destination = None;
            }
            operation.source_owner = source.map(|identity| identity.owner);
            operation.destination_owner = destination.map(|identity| identity.owner);
            resolved.push(AccountOperation {
                operation,
                succeeded,
                source,
                destination,
            });
        }
    }
    Ok(AccountProjection { clock, operations: resolved })
}

// A closed account may be initialized again with a different owner, mint or
// token program, including under another outer instruction in the same tx.
#[derive(Default)]
struct Life {
    start: Option<Position>,
    end: Option<Position>,
    owner: Option<Pubkey>,
    mint: Option<Pubkey>,
    program: Option<TokenProgram>,
}

fn merge<T: Eq>(field: &mut Option<T>, value: T) -> Option<()> {
    if field.as_ref().is_some_and(|v| *v != value) {
        return None;
    }
    *field = Some(value);
    Some(())
}

#[derive(Default)]
struct Account {
    lives: Vec<Life>,
}

impl Account {
    // Before the first observed boundary a pre-existing account is possible.
    // A closed lifetime can never be reopened by a balance observation.
    fn active(&mut self) -> Option<&mut Life> {
        if self.lives.is_empty() {
            self.lives.push(Life::default());
        }
        self.lives.last_mut().filter(|life| life.end.is_none())
    }

    fn snapshot(&mut self, balance: &TokenBalance) -> Option<()> {
        let life = self.active()?;
        if !balance.owner.is_empty() {
            merge(&mut life.owner, decode_key(balance.owner)?)?;
        }
        if !balance.mint.is_empty() {
            merge(&mut life.mint, decode_key(balance.mint)?)?;
        }
        if !balance.program_id.is_empty() {
            merge(&mut life.program, TokenProgram::from_program_id(&decode_key(balance.program_id)?)?)?;
        }
        Some(())
    }

    fn boundary(&mut self, keys: Keys, ix: &Instruction, program: TokenProgram, position: Position) -> Option<()> {
        let key = |i: usize| -> Option<Pubkey> { keys.get(*ix.accounts.get(i)? as usize)?.try_into().ok() };
        // SPL and Token-2022 SetAuthority(6) with AuthorityType::CloseAccount(3)
        // changes only the close authority. Require the canonical option payload.
        // The new close authority is never evidence of the account owner.
        let owner = match ix.data {
            [6, 3, 0] if ix.accounts.len() >= 2 => return merge(&mut self.active()?.program, program),
            [6, 3, 1, authority @ ..] if ix.accounts.len() >= 2 && authority.len() == 32 => {
                return merge(&mut self.active()?.program, program);
            }
            [1] if ix.accounts.len() >= 4 => key(2)?,
            [16, owner @ ..] if ix.accounts.len() >= 3 => owner.try_into().ok()?,
            [18, owner @ ..] if ix.accounts.len() >= 2 => owner.try_into().ok()?,
            [9] if ix.accounts.len() >= 3 => {
                let life = self.active()?;
                merge(&mut life.program, program)?;
                life.end = Some(position);
                return Some(());
            }
            _ => return None,
        };
        if self.lives.last().is_some_and(|life| life.end.is_none()) {
            return None;
        }
        self.lives.push(Life {
            start: Some(position),
            end: None,
            owner: Some(owner),
            mint: Some(key(1)?),
            program: Some(program),
        });
        Some(())
    }

    fn resolve(&self, position: Position, program: TokenProgram, expected_mint: Option<Pubkey>) -> Option<AccountIdentity> {
        let count = self.lives.partition_point(|life| life.start < Some(position));
        let life = self.lives.get(count.checked_sub(1)?)?;
        if life.end.is_some_and(|end| end <= position)
            || life.program.is_some_and(|p| p != program)
            || expected_mint.is_some_and(|mint| life.mint != Some(mint))
        {
            return None;
        }
        Some(AccountIdentity {
            owner: life.owner?,
            mint: life.mint?,
            basis: match life.start {
                Some(position) => AccountBasis::Initialization { position, close: life.end },
                None => AccountBasis::Snapshot,
            },
        })
    }
}

// A None entry is quarantined for this transaction. A later event or post
// balance must never turn a contradiction back into a valid observation.
type Accounts = BTreeMap<Pubkey, Option<Account>>;

fn observe(accounts: &mut Accounts, address: Pubkey, apply: impl FnOnce(&mut Account) -> Option<()>) {
    let entry = accounts.entry(address).or_insert_with(|| Some(Account::default()));
    if entry.as_mut().and_then(apply).is_none() {
        *entry = None;
    }
}

fn balances(accounts: &mut Accounts, keys: Keys, rows: &[TokenBalance]) {
    for row in rows {
        if let Some(address) = keys.get(row.account_index as usize).and_then(|key| Pubkey::try_from(key).ok()) {
            observe(accounts, address, |account| account.snapshot(row));
        }
    }
}

fn index_accounts(tx: &Transaction, status: &mut impl FnMut(Position) -> Option<bool>) -> Accounts {
    let mut accounts = Accounts::new();
    let (Some(message), Some(meta)) = (&tx.message, &tx.meta) else {
        return accounts;
    };
    let keys = Keys::new(message, meta);
    balances(&mut accounts, keys, &meta.pre_token_balances);
    for (ix, position) in ordered_instructions(message, meta) {
        if !matches!(ix.data.first(), Some(1 | 6 | 9 | 16 | 18)) {
            continue;
        }
        let Some(program) = keys.get(ix.program_id_index as usize).and_then(TokenProgram::from_program_id) else {
            continue;
        };
        let Some(address) = ix
            .accounts
            .first()
            .and_then(|i| keys.get(*i as usize))
            .and_then(|key| Pubkey::try_from(key).ok())
        else {
            continue;
        };
        observe(&mut accounts, address, |account| {
            (status(position) == Some(true)).then_some(())?;
            account.boundary(keys, ix, program, position)
        });
    }
    balances(&mut accounts, keys, &meta.post_token_balances);
    accounts
}
