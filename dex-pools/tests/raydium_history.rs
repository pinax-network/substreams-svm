//! Unmodified historical Firehose transaction, selected as documented in
//! fixtures/raydium-history/README.md.
use buffa::Message;
use dex_pools::{project, solana::base58, Block, EvidencePosition, InstructionPosition, Protocol};
use flate2::read::GzDecoder;
use sha2::{Digest, Sha256};
use std::io::Read;
use substreams_solana_idls::{raydium::amm::v4, spl::token};

const SIGNATURE: &str = "5978CUotXSC8p3AUwuRYuMq6eCvERcutouz4yQToSJDtyhFvbGNL9aRT1mC7hTGYZfnaRb21axEJmJJk6N1hcR9b";

fn fixture() -> Block {
    let compressed = include_bytes!("fixtures/raydium-history/amm-v4-192670341.pb.gz");
    let mut bytes = Vec::new();
    GzDecoder::new(&compressed[..]).read_to_end(&mut bytes).unwrap();
    assert_eq!(
        format!("{:x}", Sha256::digest(&bytes)),
        "2b47c03c1c4b91afdee377628d46bb34831008bd49874c5b5a994d8d8fc37aaa"
    );
    let block = Block::decode_from_slice(&bytes).unwrap();
    assert_eq!(block.slot, 192670341);
    assert_eq!(block.blockhash, "6PWy3cAza52rDdVXALTZ6pfjk3HN7fCd3JRV6QFGfnAh");
    assert_eq!(block.transactions.len(), 1);
    let tx = &block.transactions[0];
    assert_eq!(base58::encode(tx.hash()), SIGNATURE);
    assert!(tx.is_successful());
    assert_eq!(tx.meta.log_messages.len(), 119);
    assert_eq!(tx.meta.inner_instructions.len(), 1);
    let group = &tx.meta.inner_instructions[0];
    assert_eq!(group.index, 4);
    assert_eq!(group.instructions.len(), 37);
    assert!(group.instructions.iter().all(|ix| ix.stack_height.is_none()));
    block
}

#[test]
fn historical_amm_v4_matches_a_control_with_explicit_heights() {
    let block = fixture();
    // Ordinary swap and transfer proofs must keep requiring supplied heights.
    assert!(common::invocation::prove(&block.transactions[0]).is_none());
    let mut control = block.clone();
    let meta = control.transactions[0].meta.as_option_mut().unwrap();
    for (i, ix) in meta.inner_instructions[0].instructions.iter_mut().enumerate() {
        ix.stack_height = Some(if (30..=33).contains(&i) { 3 } else { 2 });
    }
    let recorded = common::invocation::prove(&control.transactions[0]).unwrap();
    let aligned = common::invocation::prove_pool_creation(&block.transactions[0]).unwrap();
    assert_eq!(aligned.evidence.len(), 43);
    assert_eq!(aligned.evidence, recorded.evidence);
    assert_eq!(aligned.emitters, recorded.emitters);
    let expected = project(&control).unwrap();
    assert_eq!(expected.pools.len(), 1);
    let recovered = project(&block).unwrap();
    assert_eq!(recovered, expected);
    let pool = &recovered.pools[0];
    assert_eq!(pool.protocol, Protocol::RaydiumAmmV4);
    assert_eq!(pool.program_id, v4::PROGRAM_ID);
    assert_eq!(base58::encode(pool.address), "B7DVswJuQk7UQmPPnjpL7WS2Vym9srAHh1WGu3kPu5QS");
    assert_eq!(pool.creation.slot, block.slot);
    assert_eq!(pool.creation.blockhash, block.blockhash);
    assert_eq!(pool.creation.transaction_index, 0);
    assert_eq!(base58::encode(pool.creation.signature), SIGNATURE);
    assert_eq!(
        pool.creation.instruction,
        InstructionPosition {
            instruction_index: 4,
            inner_instruction_index: None
        }
    );
    assert_eq!(pool.creation.evidence, EvidencePosition::Initialization);
    assert_eq!(pool.tokens.len(), 2);
    for (asset, (mint, vault)) in pool.tokens.iter().zip([
        ("8yJ15ee2AUQmwbWPxXLTTeBTzyMGn4MtSRKMqVHw1J1G", "GCA6YEzYiFdTCc2JThfydyxEiH7198B3jR9vCEbRBApP"),
        ("So11111111111111111111111111111111111111112", "3LhbwmsDbK1bU2ND8nV9N1K35W59shpW1UUdnG8MRCPd"),
    ]) {
        assert_eq!(base58::encode(asset.mint), mint);
        assert_eq!(base58::encode(asset.vault.unwrap()), vault);
        assert_eq!(asset.token_program, Some(token::PROGRAM_ID));
        assert!(!asset.is_native);
    }
}

#[test]
fn recovery_requires_complete_consistent_logs_and_uniformly_absent_heights() {
    let original = fixture();
    let reject = |block: &Block, reason: &str| assert!(project(block).unwrap().pools.is_empty(), "accepted {reason}");
    let mut partial = original.clone();
    partial.transactions[0].meta.as_option_mut().unwrap().inner_instructions[0].instructions[0].stack_height = Some(2);
    reject(&partial, "one correct height among missing heights");

    let mut mismatched = original.clone();
    let program = mismatched.transactions[0].transaction.message.instructions[4].program_id_index;
    mismatched.transactions[0].meta.as_option_mut().unwrap().inner_instructions[0].instructions[0].program_id_index = program;
    reject(&mismatched, "different inner program");

    let mut depth = original.clone();
    let log = &mut depth.transactions[0].meta.as_option_mut().unwrap().log_messages[81];
    assert!(log.ends_with("invoke [3]"));
    *log = log.replace("invoke [3]", "invoke [2]");
    reject(&depth, "inconsistent nesting depth");

    let mut caught = original.clone();
    let log = &mut caught.transactions[0].meta.as_option_mut().unwrap().log_messages[13];
    assert!(log.ends_with(" success"));
    *log = log.replace(" success", " failed: custom program error: 0x1");
    reject(&caught, "failed CPI inside a successful transaction");

    let mut marker = original.clone();
    marker.transactions[0].meta.as_option_mut().unwrap().log_messages.push("Log truncated".into());
    reject(&marker, "truncation marker after balanced logs");

    let mut incomplete = original;
    incomplete.transactions[0].meta.as_option_mut().unwrap().log_messages.pop();
    reject(&incomplete, "missing final success after the initializer returned");
}
