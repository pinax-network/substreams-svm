//! Original slot 481480850, tx 215. Source block SHA-256
//! 14deab98513301d41ad4cf21fd8cdfa450335fe89ee233c1d0ec6b43f73d42d9.
//! Keep only this transaction, clear block rewards, then encode deterministically.
use buffa::Message;
use dex_pools::{
    decode_pool_initialization, project,
    solana::{base58, pb::sf::solana::r#type::v1 as pb},
    Block, EvidencePosition, InstructionPosition, Protocol,
};
use flate2::read::GzDecoder;
use sha2::{Digest, Sha256};
use std::io::Read;
use substreams_solana_idls::raydium::cpmm;

fn block() -> Block {
    let mut bytes = Vec::new();
    GzDecoder::new(include_bytes!("fixtures/raydium-cpmm-v2-481480850.pb.gz").as_slice())
        .read_to_end(&mut bytes)
        .unwrap();
    assert_eq!(
        format!("{:x}", Sha256::digest(&bytes)),
        "5e7de810d0013bae12ee44e80a823c496f1e2b001116ea88012144ae71221427"
    );
    Block::decode_from_slice(&bytes).unwrap()
}

#[test]
fn direct_v2_constructor_with_loaded_keys_and_checked_deposits() {
    let block = block();
    assert_eq!(block.slot, 481480850);
    let tx = &block.transactions[0];
    let ix = &tx.transaction.message.instructions[5];
    let keys: Vec<_> = tx
        .transaction
        .message
        .account_keys
        .iter()
        .chain(&tx.meta.loaded_writable_addresses)
        .chain(&tx.meta.loaded_readonly_addresses)
        .collect();
    let accounts: Vec<_> = ix.accounts.iter().map(|i| keys[*i as usize].as_slice()).collect();
    let raw = decode_pool_initialization(&cpmm::PROGRAM_ID, &ix.data, &accounts).unwrap();
    assert!(raw.tokens.iter().all(|t| t.decimals.is_none()));
    assert!(decode_pool_initialization(&cpmm::PROGRAM_ID, &ix.data, &accounts[..18]).is_none());
    let mut extra = accounts.clone();
    extra.push(accounts[0]);
    assert!(decode_pool_initialization(&cpmm::PROGRAM_ID, &ix.data, &extra).is_none());
    let pools = project(&block).unwrap().pools;
    assert_eq!(pools.len(), 1);
    let p = &pools[0];
    assert_eq!(p.address, raw.address);
    assert_eq!(p.program_id, cpmm::PROGRAM_ID);
    assert_eq!(p.protocol, Protocol::RaydiumCpmm);
    assert_eq!(base58::encode(p.address), "F1r3oqnaeTEAqgRrsyyZEnhexf8nQWtQhyhKwgdMpHNe");
    assert_eq!(
        p.creation.instruction,
        InstructionPosition {
            instruction_index: 5,
            inner_instruction_index: None
        }
    );
    assert_eq!(p.creation.evidence, EvidencePosition::Initialization);
    assert_eq!(p.creation.signature.as_slice(), tx.hash());
    assert_eq!(base58::encode(p.creation.initiator.unwrap()), "H2ZjeK4s2F2nsNLzHrMSQqD8CLbXNV4JBzdkp8WEim5T");
    assert_eq!(p.tokens.len(), 2);
    for (i, t) in p.tokens.iter().enumerate() {
        assert_eq!(t.mint, accounts[4 + i]);
        assert_eq!(t.vault.unwrap(), accounts[10 + i]);
        assert_eq!(t.decimals, Some([9, 6][i]));
        assert!(!t.is_native);
    }
}

fn reject(change: impl FnOnce(&mut pb::Message, &mut pb::TransactionStatusMeta)) {
    let mut b = block();
    let tx = &mut b.transactions[0];
    change(
        tx.transaction.as_option_mut().unwrap().message.as_option_mut().unwrap(),
        tx.meta.as_option_mut().unwrap(),
    );
    assert!(project(&b).unwrap().pools.is_empty());
}

#[test]
fn incomplete_or_contradictory_v2_evidence_never_falls_back() {
    reject(|m, _| m.instructions[5].data[8] ^= 1);
    reject(|m, _| m.instructions[5].data.push(0));
    reject(|m, _| m.instructions[5].accounts.swap(4, 5));
    reject(|m, _| m.instructions[5].accounts.swap(10, 11));
    reject(|m, _| m.instructions[5].accounts[0] = 3);
    reject(|_, m| m.log_messages.push("Log truncated".into()));
    reject(|_, m| *m.log_messages.iter_mut().find(|s| s.ends_with("Instruction: InitializeV2")).unwrap() = "Program log: Instruction: Initialize".into());
    reject(|_, m| m.post_token_balances.iter_mut().find(|b| b.account_index == 4).unwrap().owner.clear());
    reject(|_, m| {
        m.post_token_balances
            .iter_mut()
            .find(|b| b.account_index == 5)
            .unwrap()
            .ui_token_amount
            .as_option_mut()
            .unwrap()
            .amount = "1".into()
    });
    reject(|_, m| m.post_balances[4] += 1);
    for i in [0, 1, 2, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17] {
        reject(|_, m| {
            let children = &mut m.inner_instructions.iter_mut().find(|g| g.index == 5).unwrap().instructions;
            children[i].data[0] ^= 1;
        });
    }
}
