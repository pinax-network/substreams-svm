mod common;

use common::{b58, decode_block, view_block, BLOCK_350000026};
use spl_transfers::model::{AddressTableLookup, Block, InnerInstructions, Instruction, Message, MessageHeader, Meta, TokenBalance, Transaction};
use spl_transfers::{project, project_with_accounts, AccountBasis, AccountOperation, Coverage, Position, Pubkey, TOKEN_2022_PROGRAM_ID, TOKEN_PROGRAM_ID};

const OWNER: Pubkey = [5; 32];
const MINT: Pubkey = [3; 32];
const INIT: Instruction = token(&[1], &[2, 3, 5, 8]);
const SEND: Instruction = token(&[3, 1, 0, 0, 0, 0, 0, 0, 0], &[2, 4, 6]);
const CHECKED: Instruction = token(&[12, 1, 0, 0, 0, 0, 0, 0, 0, 6], &[2, 3, 4, 6]);
const CLOSE: Instruction = token(&[9], &[2, 0, 5]);

const fn token<'a>(data: &'a [u8], accounts: &'a [u8]) -> Instruction<'a> {
    Instruction {
        program_id_index: 1,
        accounts,
        data,
        stack_height: None,
    }
}

fn block<'a>(program: &'a Pubkey, instructions: Vec<Instruction<'a>>) -> Block<'a> {
    let message = Message {
        header: Some(MessageHeader {
            num_required_signatures: 1,
            ..Default::default()
        }),
        account_keys: vec![&[0; 32], program, &[2; 32], &MINT, &[4; 32], &OWNER, &[6; 32], &[7; 32], &[8; 32]],
        instructions,
        ..Default::default()
    };
    Block {
        slot: 10,
        parent_slot: 9,
        blockhash: "11111111111111111111111111111111",
        previous_blockhash: "11111111111111111111111111111111",
        transactions: vec![Transaction {
            signatures: vec![&[9; 64]],
            message: Some(message),
            meta: Some(Meta::default()),
        }],
        ..Default::default()
    }
}

fn outer(instruction_index: u32) -> Position {
    Position {
        instruction_index,
        inner_instruction_index: None,
    }
}

// Unless a test explicitly models failure or missing logs, simulate exact
// successful invocation evidence. The caller proves the trace independently.
fn resolved(block: &Block) -> Vec<AccountOperation> {
    project_with_accounts(block, Coverage::ALL, |_, _| Some(true)).unwrap().operations
}

#[test]
fn ephemeral_owner_and_mint_for_all_three_initializers_and_both_programs() {
    let init2 = [&[16][..], &OWNER].concat();
    let init3 = [&[18][..], &OWNER].concat();
    for program in [&TOKEN_PROGRAM_ID, &TOKEN_2022_PROGRAM_ID] {
        for init in [INIT, token(&init2, &[2, 3, 8]), token(&init3, &[2, 3])] {
            let block = block(program, vec![init, SEND, CLOSE]);
            let legacy = project(&block, Coverage::ALL).unwrap().operations.remove(0);
            assert_eq!((legacy.source_owner, legacy.mint), (None, None));

            let row = resolved(&block).remove(0);
            assert_eq!((row.operation.authority, row.operation.mint), ([6; 32], None));
            assert_eq!((row.operation.source_owner, row.destination), (Some(OWNER), None));
            let source = row.source.unwrap();
            assert_eq!((source.owner, source.mint), (OWNER, MINT));
            assert_eq!(
                source.basis,
                AccountBasis::Initialization {
                    position: outer(0),
                    close: Some(outer(2))
                }
            );
        }
    }
}

#[test]
fn multiple_cycles_and_snapshot_boundaries_survive_account_reuse() {
    let mint = b58(MINT);
    let owner = b58(OWNER);
    let other_mint = b58([7; 32]);
    let other_owner = b58([8; 32]);
    let reopen = token(&[1], &[2, 7, 8, 5]);
    let mut block = block(&TOKEN_PROGRAM_ID, vec![SEND, CLOSE, INIT, SEND, CLOSE, reopen, SEND]);
    let meta = block.transactions[0].meta.as_mut().unwrap();
    meta.pre_token_balances.push(TokenBalance {
        account_index: 2,
        mint: &mint,
        owner: &owner,
        ..Default::default()
    });
    meta.post_token_balances.push(TokenBalance {
        account_index: 2,
        mint: &other_mint,
        owner: &other_owner,
        ..Default::default()
    });

    let rows = resolved(&block);
    let first = rows[0].source.unwrap();
    let middle = rows[1].source.unwrap();
    let last = rows[2].source.unwrap();
    assert_eq!((first.owner, first.mint, first.basis), (OWNER, MINT, AccountBasis::Snapshot));
    assert_eq!(
        middle.basis,
        AccountBasis::Initialization {
            position: outer(2),
            close: Some(outer(4))
        }
    );
    assert_eq!((last.owner, last.mint), ([8; 32], [7; 32]));
    assert_eq!(
        last.basis,
        AccountBasis::Initialization {
            position: outer(5),
            close: None
        }
    );
    assert_eq!(rows[2].operation.source_owner, Some([8; 32]));
}

#[test]
fn no_identity_before_init_after_close_or_in_another_transaction() {
    let mut first = block(&TOKEN_PROGRAM_ID, vec![SEND, INIT, SEND, CLOSE, SEND]);
    first.transactions.extend(block(&TOKEN_PROGRAM_ID, vec![SEND]).transactions);
    let rows = resolved(&first);
    assert_eq!(
        rows.iter().map(|r| r.operation.source_owner).collect::<Vec<_>>(),
        vec![None, Some(OWNER), None, None]
    );
    assert_eq!(rows[3].operation.transaction_index, 1);
}

#[test]
fn failed_or_unknown_invocations_never_support_attribution() {
    let destination_owner = b58([8; 32]);
    let mint = b58(MINT);
    let mut block = block(&TOKEN_PROGRAM_ID, vec![INIT, CHECKED, CLOSE]);
    block.transactions[0].meta.as_mut().unwrap().pre_token_balances.push(TokenBalance {
        account_index: 4,
        mint: &mint,
        owner: &destination_owner,
        ..Default::default()
    });
    for outcome in [None, Some(false)] {
        for withheld in 0..=2 {
            let projection = project_with_accounts(&block, Coverage::ALL, |_, p| if p == outer(withheld) { outcome } else { Some(true) }).unwrap();
            let row = &projection.operations[0];
            assert_eq!((row.source, row.operation.source_owner), (None, None));
            if withheld == 1 {
                assert_eq!(row.succeeded, outcome);
                assert_eq!((row.destination, row.operation.destination_owner), (None, None));
            } else {
                assert_eq!(row.succeeded, Some(true));
                assert_eq!(row.destination.unwrap().basis, AccountBasis::Snapshot);
            }
        }
    }
}

#[test]
fn ambiguous_lifetimes_and_contradictions_withhold_identity() {
    let change_authority = token(&[6, 2, 0], &[2, 5]);
    for instructions in [
        vec![INIT, SEND, change_authority],
        vec![INIT, SEND, INIT],
        vec![INIT, SEND, CLOSE, CLOSE],
        vec![token(&[18, 23], &[2, 3]), SEND],
        vec![token(&[1], &[2, 7, 5, 8]), CHECKED],
        vec![INIT, SEND, token(&[9], &[2])],
    ] {
        assert_eq!(resolved(&block(&TOKEN_PROGRAM_ID, instructions))[0].source, None);
    }
    let mint = b58(MINT);
    let owner = b58(OWNER);
    let other = b58([8; 32]);
    let balance = TokenBalance {
        account_index: 2,
        mint: &mint,
        owner: &owner,
        ..Default::default()
    };
    for conflicting in [
        TokenBalance { owner: &other, ..balance },
        TokenBalance { mint: &other, ..balance },
        TokenBalance {
            program_id: "TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb",
            ..balance
        },
    ] {
        let mut block = block(&TOKEN_PROGRAM_ID, vec![SEND]);
        let meta = block.transactions[0].meta.as_mut().unwrap();
        meta.pre_token_balances.push(balance);
        meta.post_token_balances.push(conflicting);
        assert_eq!(resolved(&block)[0].source, None);
    }
}

#[test]
fn unchecked_mint_conflict_withholds_both_identities() {
    let block = block(&TOKEN_PROGRAM_ID, vec![INIT, token(&[1], &[4, 7, 5, 8]), SEND]);
    let row = resolved(&block).remove(0);
    assert_eq!((row.source, row.destination), (None, None));
}

#[test]
fn inner_lifecycle_evidence_is_considered_even_for_outer_only_projection() {
    let wrapper = Instruction {
        program_id_index: 0,
        ..Instruction::default()
    };
    let mut block = block(&TOKEN_PROGRAM_ID, vec![wrapper, CHECKED, wrapper]);
    let meta = block.transactions[0].meta.as_mut().unwrap();
    for (index, ix) in [(2, CLOSE), (0, INIT)] {
        meta.inner_instructions.push(InnerInstructions {
            index,
            instructions: vec![Instruction { stack_height: Some(2), ..ix }],
        });
    }
    let rows = project_with_accounts(&block, Coverage::TRANSFER_CHECKED, |_, _| Some(true)).unwrap().operations;
    let inner = |index| Position {
        inner_instruction_index: Some(0),
        ..outer(index)
    };
    assert_eq!(
        rows[0].source.unwrap().basis,
        AccountBasis::Initialization {
            position: inner(0),
            close: Some(inner(2))
        }
    );
}

#[test]
fn inner_transfers_resolve_loaded_accounts_and_obey_invocation_evidence() {
    let outer = Instruction {
        program_id_index: 0,
        ..Instruction::default()
    };
    let mut block = block(&TOKEN_2022_PROGRAM_ID, vec![outer]);
    let transaction = &mut block.transactions[0];
    let message = transaction.message.as_mut().unwrap();
    let meta = transaction.meta.as_mut().unwrap();
    // Keep payer and token program static. Load source and destination
    // writable, then the mint and owner readonly.
    message.account_keys.truncate(2);
    message.address_table_lookups.push(AddressTableLookup {
        account_key: &[10; 32],
        writable_indexes: &[1, 2],
        readonly_indexes: &[3, 4],
    });
    meta.loaded_writable_addresses = vec![&[2; 32], &[4; 32]];
    meta.loaded_readonly_addresses = vec![&MINT, &OWNER];
    let init = [&[18][..], &OWNER].concat();
    let inner = |ix| Instruction { stack_height: Some(2), ..ix };
    meta.inner_instructions.push(InnerInstructions {
        index: 0,
        instructions: vec![inner(token(&init, &[2, 4])), inner(token(CHECKED.data, &[2, 4, 3, 5])), inner(CLOSE)],
    });
    let inner_position = |index| Position {
        instruction_index: 0,
        inner_instruction_index: Some(index),
    };
    let row = resolved(&block).remove(0);
    assert_eq!(row.operation.source, Some([2; 32]));
    let source = row.source.unwrap();
    assert_eq!((source.owner, source.mint), (OWNER, MINT));
    assert_eq!(
        source.basis,
        AccountBasis::Initialization {
            position: inner_position(0),
            close: Some(inner_position(2))
        }
    );
    let failed = project_with_accounts(&block, Coverage::ALL, |tx, p| {
        assert_eq!(tx, 0);
        Some(p != inner_position(0))
    })
    .unwrap();
    assert_eq!(failed.operations[0].source, None);
}

#[test]
fn foreign_program_cannot_seed_a_token_account() {
    let mut block = block(&TOKEN_PROGRAM_ID, vec![Instruction { program_id_index: 7, ..INIT }, SEND]);
    assert_eq!(resolved(&block)[0].source, None);
    block.transactions[0].message.as_mut().unwrap().account_keys[7] = &TOKEN_2022_PROGRAM_ID;
    assert_eq!(resolved(&block)[0].source, None);
}

#[test]
fn temporary_usdc_account_in_complete_mainnet_fixture() {
    let block = decode_block(BLOCK_350000026);
    let view = view_block(&block);
    let legacy = project(&view, Coverage::TRANSFER_CHECKED).unwrap();
    let result = project_with_accounts(&view, Coverage::TRANSFER_CHECKED, |tx, _| (tx == 1282).then_some(true)).unwrap();
    assert_eq!(legacy.clock, result.clock);
    assert_eq!(legacy.operations.len(), result.operations.len());
    assert_eq!((legacy.operations[1].destination_owner, legacy.operations[2].source_owner), (None, None));
    let temporary = result.operations[1].destination.unwrap();
    assert_eq!(result.operations[2].source, Some(temporary));
    assert_eq!(b58(temporary.mint), "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v");
    assert_eq!(b58(temporary.owner), "A1mKZnLTGg42X8QhZkHEpicZtg7dknGKWn8MkN5UHL3s");
    assert!(matches!(temporary.basis, AccountBasis::Initialization { close: Some(_), .. }));
}

#[test]
fn changing_close_authority_never_changes_owner() {
    let set = [&[6, 3, 1][..], &[7u8; 32]].concat();
    let change_owner = [&[6, 2, 1][..], &[7u8; 32]].concat();
    for program in [&TOKEN_PROGRAM_ID, &TOKEN_2022_PROGRAM_ID] {
        for data in [&set[..], &[6, 3, 0]] {
            let tx = block(program, vec![INIT, token(data, &[2, 5]), CHECKED, CLOSE]);
            assert_eq!(resolved(&tx)[0].source.unwrap().owner, OWNER);
            for outcome in [None, Some(false)] {
                let result = project_with_accounts(&tx, Coverage::ALL, |_, pos| if pos == outer(1) { outcome } else { Some(true) }).unwrap();
                assert_eq!(result.operations[0].source, None);
            }
        }
        for data in [&set[..34], &[6, 3, 0, 0], &[6, 3, 2], &change_owner, &[6, 2, 0]] {
            let tx = block(program, vec![INIT, token(data, &[2, 5]), CHECKED]);
            assert_eq!(resolved(&tx)[0].source, None);
        }
        let short = block(program, vec![INIT, token(&set, &[2]), CHECKED]);
        assert_eq!(resolved(&short)[0].source, None);
    }
}
