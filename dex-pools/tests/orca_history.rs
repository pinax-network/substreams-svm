//! Historical Whirlpool initializations without a PoolInitialized event.
//! See fixtures/orca-history/README.md for source positions and digests.
use buffa::Message;
use dex_pools::{
    project,
    solana::{base58, pb::sf::solana::r#type::v1 as pb},
    Block, EvidencePosition, InstructionPosition, Protocol,
};
use flate2::read::GzDecoder;
use sha2::{Digest, Sha256};
use std::io::Read;
use substreams_solana_idls::{
    orca::whirlpool,
    spl::{token, token_2022},
};

struct Capture {
    bytes: &'static [u8],
    digest: &'static str,
    slot: u64,
    signature: &'static str,
    position: InstructionPosition,
    address: &'static str,
    tokens: [(&'static str, &'static str, u8, [u8; 32]); 2],
}

const CAPTURES: [Capture; 3] = [
    Capture {
        bytes: include_bytes!("fixtures/orca-history/v1-128298539.pb.gz"),
        digest: "308ab88f8ef12a239f9a75b0baea9397bc40ee34b702e5ede76af14b1b76b80c",
        slot: 128298539,
        signature: "54c7YEPozEBj2nL85iab1sntP9XNtXf62WD3N44vSHkb6BPyNPkgpMpyqzX5Qn9pKxzQZTcKpPKwDQuAZUTzhzYn",
        position: InstructionPosition {
            instruction_index: 0,
            inner_instruction_index: None,
        },
        address: "AiMZS5U3JMvpdvsr1KeaMiS354Z1DeSg5XjA4yYRxtFf",
        tokens: [
            (
                "mSoLzYCxHdYgdzU16g5QSh3i5K3z3KZK7ytfqcJm7So",
                "7BgpVo7LDk5MJ29K7p5xbbRASgZ1Q2PhkkHQnKUbZvfj",
                9,
                token::PROGRAM_ID,
            ),
            (
                "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v",
                "42mjJXBiccoctt7oDv3RhXqP8Y7mLZ9SNjv6f4ywCi7p",
                6,
                token::PROGRAM_ID,
            ),
        ],
    },
    Capture {
        bytes: include_bytes!("fixtures/orca-history/v2-268556215.pb.gz"),
        digest: "17ebd7a690909b4e941a7e5e8e489dd6e73c6e0101ace892fac08b458c0b0065",
        slot: 268556215,
        signature: "5mHYqzH2pcqeR5oJvDAARWrfA8mXbaEZ5eBzavNRzcLTfMzBxXGsUUrt8dYfgGvXseJ6yWYX3ScJfK9LrK5WLjXD",
        position: InstructionPosition {
            instruction_index: 0,
            inner_instruction_index: None,
        },
        address: "9tXiuRRw7kbejLhZXtxDxYs2REe43uH2e7k1kocgdM9B",
        tokens: [
            (
                "2b1kV6DkPAnxd5ixfnxCpjxmKwqjjaYmCZfHsFu24GXo",
                "EeF6oBy6AQiBJoRx5xiRNxa6cmpQE3ayVagj28QFZuyg",
                6,
                token_2022::PROGRAM_ID,
            ),
            (
                "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v",
                "MvB8poDgpDPbRgx8MXeb7EPEsawGuiBTqpkpM9exeLi",
                6,
                token::PROGRAM_ID,
            ),
        ],
    },
    Capture {
        bytes: include_bytes!("fixtures/orca-history/v2-nested-312187251.pb.gz"),
        digest: "13a5e3891c3c7c98c3db210ae0c2574a59d76b2486b96b888875bf4894b8e3e9",
        slot: 312187251,
        signature: "2MLSxGjEkTDhSjqvegKyQ5n7dCs8rMKiTrBzjzvK7n7WSAWsapbnProhodbeV78Y4K5kwoTkarffWMcmcKbMzovY",
        position: InstructionPosition {
            instruction_index: 2,
            inner_instruction_index: Some(2),
        },
        address: "BSddxwYW73as8852ZTHRH13pbZEmZ96NBjayc5mSVtkZ",
        tokens: [
            (
                "So11111111111111111111111111111111111111112",
                "F4CAXDT5v7F7XpqPqKqPbBpj2uuncGHXsXg9xD3CCejA",
                9,
                token::PROGRAM_ID,
            ),
            (
                "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v",
                "BHqCWgG33QpPb17ryW5Hbfc4oP18UFcZ1GQdB5aAqu48",
                6,
                token::PROGRAM_ID,
            ),
        ],
    },
];

fn capture(compressed: &[u8], digest: &str) -> Block {
    let mut bytes = Vec::new();
    GzDecoder::new(compressed).read_to_end(&mut bytes).unwrap();
    assert_eq!(format!("{:x}", Sha256::digest(&bytes)), digest);
    let block = Block::decode_from_slice(&bytes).unwrap();
    assert_eq!(block.transactions.len(), 1);
    let tx = &block.transactions[0];
    assert!(tx.is_successful());
    assert_eq!(tx.transaction.signatures.len(), 3);
    assert_eq!(tx.meta.inner_instructions.len(), 1);
    assert!(tx.meta.log_messages.iter().all(|s| !s.starts_with("Program data:")));
    assert!(common::invocation::prove_pool_creation(tx).is_some());
    block
}

fn meta(block: &mut Block) -> &mut pb::TransactionStatusMeta {
    block.transactions[0].meta.as_option_mut().unwrap()
}

impl Capture {
    fn block(&self) -> Block {
        let block = capture(self.bytes, self.digest);
        assert_eq!(block.slot, self.slot);
        assert_eq!(base58::encode(block.transactions[0].hash()), self.signature);
        block
    }

    fn initializer<'a>(&self, block: &'a mut Block) -> (&'a mut Vec<u8>, &'a mut Vec<u8>) {
        if let Some(inner) = self.position.inner_instruction_index {
            let ix = &mut meta(block).inner_instructions[0].instructions[inner as usize];
            (&mut ix.accounts, &mut ix.data)
        } else {
            let message = block.transactions[0].transaction.as_option_mut().unwrap().message.as_option_mut().unwrap();
            let ix = &mut message.instructions[self.position.instruction_index as usize];
            (&mut ix.accounts, &mut ix.data)
        }
    }

    // System CreateAccount for pool, then CreateAccount + token initialization
    // for each vault. The proxy's sibling calls fall outside these five.
    fn children<'a>(&self, block: &'a mut Block) -> &'a mut [pb::InnerInstruction] {
        let start = self.position.inner_instruction_index.map_or(0, |i| i as usize + 1);
        &mut meta(block).inner_instructions[0].instructions[start..start + 5]
    }

    fn reject(&self, mutate: impl FnOnce(&mut Block), reason: &str) {
        let mut block = self.block();
        mutate(&mut block);
        assert!(project(&block).unwrap().pools.is_empty(), "slot {} accepted {reason}", self.slot);
    }
}

#[test]
fn committed_whirlpool_initializers_without_events_preserve_provenance_and_vault_order() {
    for sample in &CAPTURES {
        let block = sample.block();
        let projection = project(&block).unwrap();
        assert_eq!(projection.pools.len(), 1, "slot {}", sample.slot);
        let pool = &projection.pools[0];
        assert_eq!(pool.protocol, Protocol::OrcaWhirlpool);
        assert_eq!(pool.program_id, whirlpool::PROGRAM_ID);
        assert_eq!(base58::encode(pool.address), sample.address);
        assert_eq!(pool.creation.slot, sample.slot);
        assert_eq!(pool.creation.blockhash, block.blockhash);
        assert_eq!(pool.creation.transaction_index, 0);
        assert_eq!(base58::encode(pool.creation.signature), sample.signature);
        assert_eq!(pool.creation.instruction, sample.position);
        assert_eq!(pool.creation.evidence, EvidencePosition::Initialization);
        assert_eq!(pool.tokens.len(), 2);
        for (asset, (mint, vault, decimals, program)) in pool.tokens.iter().zip(sample.tokens) {
            assert_eq!(base58::encode(asset.mint), mint);
            assert_eq!(base58::encode(asset.vault.unwrap()), vault);
            assert_eq!(asset.decimals, Some(decimals));
            assert_eq!(asset.token_program, Some(program));
            assert!(!asset.is_native);
        }
    }
}

#[test]
fn real_conflicting_fee_tier_is_excluded_even_with_a_successful_trace() {
    let block = capture(
        include_bytes!("fixtures/orca-history/v1-tier-conflict-222646620.pb.gz"),
        "0bac6c7e65dbb0556ddd655cc23ecba82a59907fb769f1e5b6d2b8cde426646d",
    );
    let ix = block.transactions[0].walk_instructions().next().unwrap();
    let accounts = whirlpool::accounts::get_initialize_pool_accounts(&ix).unwrap();
    let whirlpool::instructions::WhirlpoolInstruction::InitializePool(init) = whirlpool::instructions::unpack(ix.data()).unwrap() else {
        panic!("expected V1")
    };
    assert_eq!(init.tick_spacing, 2);
    let program = solana_program::pubkey::Pubkey::new_from_array(whirlpool::PROGRAM_ID);
    let (tier, _) = solana_program::pubkey::Pubkey::find_program_address(&[b"fee_tier", accounts.whirlpools_config.as_ref(), &8u16.to_le_bytes()], &program);
    assert_eq!(accounts.fee_tier, tier);
    assert!(project(&block).unwrap().pools.is_empty());
}

#[test]
fn historical_initializer_requires_exact_arguments_mints_programs_and_fee_tier() {
    for sample in &CAPTURES {
        sample.reject(|b| sample.initializer(b).1.push(0), "trailing instruction byte");
        sample.reject(
            |b| {
                let (accounts, data) = sample.initializer(b);
                if accounts.len() == 11 {
                    data[8] ^= 1;
                } else {
                    accounts.swap(3, 4);
                }
            },
            "wrong V1 pool bump or V2 token badges",
        );
        sample.reject(
            |b| {
                let (_, data) = sample.initializer(b);
                let price = data.len() - 16;
                data[price..].fill(0);
            },
            "zero initial sqrt price",
        );
        sample.reject(|b| sample.initializer(b).0.swap(1, 2), "incorrect mint order");
        sample.reject(
            |b| {
                let (accounts, _) = sample.initializer(b);
                let tier = if accounts.len() == 11 { 7 } else { 9 };
                accounts[tier] = accounts[0];
            },
            "wrong fee tier",
        );
        sample.reject(
            |b| {
                let (accounts, _) = sample.initializer(b);
                let program = if accounts.len() == 11 { 8 } else { 10 };
                accounts[program] = accounts[0];
            },
            "wrong token program",
        );
    }
}

#[test]
fn historical_initializer_requires_fresh_program_owned_pool_and_matching_vaults() {
    for sample in &CAPTURES {
        sample.reject(
            |b| b.transactions[0].transaction.as_option_mut().unwrap().signatures[1].fill(0),
            "empty vault signature",
        );
        sample.reject(|b| sample.children(b)[0].data[20] ^= 1, "wrong pool owner");
        sample.reject(|b| sample.children(b)[0].data[4] ^= 1, "inconsistent funding");
        sample.reject(|b| sample.children(b)[0].data[12] ^= 1, "wrong pool allocation size");
        sample.reject(|b| sample.children(b)[1].data[20] ^= 1, "wrong vault owner");
        sample.reject(
            |b| {
                let init = &mut sample.children(b)[2];
                if init.data == [1] {
                    // Original SPL InitializeAccount carries authority in accounts.
                    init.accounts[2] = init.accounts[1];
                } else {
                    // InitializeAccount3 carries it after the discriminator.
                    assert_eq!(init.data[0], 18);
                    init.data[1] ^= 1;
                }
            },
            "incorrect vault authority",
        );
        sample.reject(
            |b| {
                let m = meta(b);
                m.pre_token_balances.push(m.post_token_balances[0].clone());
            },
            "pre-existing vault balance",
        );
        sample.reject(
            |b| meta(b).post_token_balances[0].owner = sample.tokens[0].0.to_owned(),
            "wrong vault balance owner",
        );
        sample.reject(
            |b| meta(b).post_token_balances[0].mint = sample.tokens[1].0.to_owned(),
            "wrong vault balance mint",
        );
    }
}

#[test]
fn historical_fallback_never_repairs_a_conflicting_event_or_partial_trace() {
    for sample in &CAPTURES {
        sample.reject(
            |b| {
                let logs = &mut meta(b).log_messages;
                let index = logs.iter().position(|s| s.starts_with("Program log: Instruction: InitializePool")).unwrap();
                logs.insert(index + 1, "Program data: YWJj".into());
            },
            "unexpected program data in the initializer",
        );
        sample.reject(|b| meta(b).log_messages.push("Log truncated".into()), "truncated log");
        sample.reject(|b| b.slot = 483_244_600, "missing event on a recent block");
        sample.reject(
            |b| {
                let first = &mut sample.children(b)[0];
                first.stack_height = if first.stack_height.is_none() { Some(2) } else { None };
            },
            "partially recorded stack heights",
        );
    }
    let early = CAPTURES[0].block();
    let meta = &early.transactions[0].meta;
    assert!(meta.inner_instructions[0].instructions.iter().all(|ix| ix.stack_height.is_none()));
    assert!(meta.post_token_balances.iter().all(|balance| balance.program_id.is_empty()));
}
