//! Early AMM v4 creations selected from finalized mainnet Firehose blocks.
//! For each slot, verify the complete source SHA-256 below, retain the stated
//! zero-based transaction unchanged and clear block rewards. Serialize the
//! selected block deterministically and gzip with mtime zero. The digest field
//! checks uncompressed selected bytes. The transaction index is now zero.
use buffa::Message;
use dex_pools::{
    decode_pool_initialization, project,
    solana::{base58, pb::sf::solana::r#type::v1 as pb},
    Block, EvidencePosition, InstructionPosition, Protocol,
};
use flate2::read::GzDecoder;
use sha2::{Digest, Sha256};
use std::io::Read;
use substreams_solana_idls::{raydium::amm::v4, spl::token};

struct Capture {
    bytes: &'static [u8],
    digest: &'static str,
    slot: u64,
    signature: &'static str,
    outer: u32,
    pool: &'static str,
    tokens: [(&'static str, &'static str); 2],
}

const CAPTURES: [Capture; 8] = [
    // Transaction 191, source block SHA-256 682daf3dc45412100e42d24818134e447eae972cef7a350bd28866ed452ebd28
    Capture {
        bytes: include_bytes!("fixtures/raydium-amm-v4/70693307.pb.gz"),
        digest: "ffb0954a13e1f1484c5ecb57eab880bbfc2acad6be79fda209f149b8b1efd17b",
        slot: 70693307,
        signature: "2w7mH2ZjBdArC4x1Lej2yx8DPZLxvBQmcxqMAQWyQJq1k22D8Jaxuj1RqGoQNr1o6ppkhWDx4m5wMNYMEHYtbghU",
        outer: 0,
        pool: "DVa7Qmb5ct9RCpaU7UTpSaf3GVMYz17vNVU67XpdCRut",
        tokens: [
            ("4k3Dyjzvzp8eMZWUXbBCjEvwSkkk59S5iCNLY3QrkX6R", "3wqhzSB9avepM9xMteiZnbJw75zmTBDVmPFLTQAGcSMN"),
            ("Es9vMFrzaCERmJfrF4H2FYD4KCoNkY11McCe8BenwNYB", "5GtSbKJEPaoumrDzNj4kGkgZtfDyUceKaHrPziazALC1"),
        ],
    },
    // Transaction 101, source block SHA-256 ebfba93fbca6106427ad59fb2bfe6eaa0719ef2daa4d7da31cbe1c6e677252f7
    Capture {
        bytes: include_bytes!("fixtures/raydium-amm-v4/71432309.pb.gz"),
        digest: "fe1b13fa4da894a59008aff5c933f7871f4f50d1582b915199c458d54ed64391",
        slot: 71432309,
        signature: "2ZeavCDc5PGPXeV3u9cxwBurLNLQHMPrF4PFzKPPqty76ZKoSRDycafKNULWfuVrwXj6rnuxU824hfXqUWcaENBY",
        outer: 0,
        pool: "58oQChx4yWmvKdwLLZzBi4ChoCc2fqCUWBkwMihLYQo2",
        tokens: [
            ("So11111111111111111111111111111111111111112", "DQyrAcCrDXQ7NeoqGgDCZwBvWDcYmFCjSb9JtteuvPpz"),
            ("EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v", "HLmqeL62xR1QoZ1HKKbXRrdN1p3phKpxRMb2VVopvBBz"),
        ],
    },
    // Transaction 666, source block SHA-256 95c35a6c7cad3ebe878b8ac3fdd96e4516e605f371b0175698fb8ee9271cc8c7
    Capture {
        bytes: include_bytes!("fixtures/raydium-amm-v4/79231878.pb.gz"),
        digest: "32425c275a94fc0edc0fd1b2fe2f1eb0a12f779db2956a8ba1152b2d97a7379e",
        slot: 79231878,
        signature: "4B2zs3VBKdd3VHSBrz2eFn7jTxaZfuoJ8nDWs3V5qVtsuemgpPqprkFUHGHXc7FhmaC59MJR7THrPGez5YT4nRsY",
        outer: 2,
        pool: "6UmmUiYoBjSrhakAobJw8BvkmJtDVxaeBtbt7rxWo1mg",
        tokens: [
            ("4k3Dyjzvzp8eMZWUXbBCjEvwSkkk59S5iCNLY3QrkX6R", "FdmKUE4UMiJYFK5ogCngHzShuVKrFXBamPWcewDr31th"),
            ("EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v", "Eqrhxd7bDUCH3MepKmdVkgwazXRzY6iHhEoBpY7yAohk"),
        ],
    },
    // Transaction 590, source block SHA-256 8229c75ba0522c2d244f7978f640ca52e9e2cab496ef0fd762478ae2fe41edfa
    Capture {
        bytes: include_bytes!("fixtures/raydium-amm-v4/87532753.pb.gz"),
        digest: "e12f807dc797823efea3ca25509b38e9d53af7f59a6aee6f70f54998c1695c95",
        slot: 87532753,
        signature: "2a3HRLWy7RbobT87jzVXpdkthmBUXGyoGXLJGPWusdmj5kYEvRu9w33iie81o48ZR8gKc2aMWwmvydrmNb9y4cEs",
        outer: 2,
        pool: "39CSkprgyD5gGgqCpecNxX14ghHr2tVtYFv9kDqUNTZx",
        tokens: [
            ("4wjPQJ6PrkC4dHhYghwJzGBVP78DkBzA2U3kHoFNBuhj", "2ErUeW6sB5MQGZK9CJjsgDMvZphoKnjUggzEUUF4QR1b"),
            ("Es9vMFrzaCERmJfrF4H2FYD4KCoNkY11McCe8BenwNYB", "CtvW3D4U9NWj5tVDVuTBRFSEoWnVDJwjvSqmq7zfrJWy"),
        ],
    },
    // Transaction 1091, source block SHA-256 98412a9d00ef4e72098c5cafaf70a4088655533876f7fb3f71a90f8ff0d82487
    Capture {
        bytes: include_bytes!("fixtures/raydium-amm-v4/88955232.pb.gz"),
        digest: "0b4552478d76d46c5b6974a42686dd4891c816705dead2e3e63a6888c1c0c4f6",
        slot: 88955232,
        signature: "4wzDZ7WZN8Rt66vhjKQqmf8r4EzRM5ffJf4vBh6evtswtgPbuHa5hjEojkzGgcUPyYUthGbJxtjtT8JgFonrdtRQ",
        outer: 0,
        pool: "AVs9TA4nWDzfPJE9gGVNJMVhcQy3V9PGazuz33BfG2RA",
        tokens: [
            ("4k3Dyjzvzp8eMZWUXbBCjEvwSkkk59S5iCNLY3QrkX6R", "Em6rHi68trYgBFyJ5261A2nhwuQWfLcirgzZZYoRcrkX"),
            ("So11111111111111111111111111111111111111112", "3mEFzHsJyu2Cpjrz6zPmTzP7uoLFj9SbbecGVzzkL1mJ"),
        ],
    },
    // Transaction 678, source block SHA-256 9f0653d993961ef85e178c66fc624c6c41f022145633f3bcd609ad1c1d66e027
    Capture {
        bytes: include_bytes!("fixtures/raydium-amm-v4/93219340.pb.gz"),
        digest: "f61a05b74759ab961614c2c91601d74c76b053a7abb9ea3eeaf78dbed99be795",
        slot: 93219340,
        signature: "2Zf4p6usYivNskhMTqh86S7eYzJMQ6PCAXH39geErvMcd5FduPPi84jdwPT6ymFuajqCXGSovZqk3tkE5JtLh2wJ",
        outer: 2,
        pool: "23PB9WZkCcg49efwthNHTiYryFw8hN53WcorNmHPDcGm",
        tokens: [
            ("A1C9Shy732BThWvHAN936f33N7Wm1HbFvxb2zDSoBx8F", "9BS8bGCzWrPWkA3hemawswcbhHF6pKtTfkrAQXteYbiH"),
            ("Es9vMFrzaCERmJfrF4H2FYD4KCoNkY11McCe8BenwNYB", "CjTYtn3f7iwWXPT2GoVdCX2XQ164yehA7bnBaxYj429h"),
        ],
    },
    // Transaction 228, source block SHA-256 635aed560bbf7cd31f501353f043ba1a95e4b98993de4afd23764d5571a79987
    Capture {
        bytes: include_bytes!("fixtures/raydium-amm-v4/93270888.pb.gz"),
        digest: "c5cf3e05b1cfeb39fc86b6c488674a4f28e809a4dee9baa524dac93510a6a14a",
        slot: 93270888,
        signature: "23vVtHg3qst33GXWUz5wyKc5RXC6sdCv4KGtcR5T3i3e4DBS1AYjY6CH8AThi3HopY2kGjFaTETXvGAkvmSUYPZ6",
        outer: 5,
        pool: "J99gtLGqEeg2KNCFe7Q1XSc2RLrAP3DXSyEXZzJUnxya",
        tokens: [
            ("Bqd2ujCTEzpKzfjb1FHL7FKrdM6n1rZSnRecJK57EoKz", "6tCdtW9wZ8VCuLV9FYehnY8LrjwyQTz1TAoGowsxPRqs"),
            ("So11111111111111111111111111111111111111112", "5UGfT5VDGqZTUzPmNqif7c3vbxT1SQAaB7SgaYTNj5CD"),
        ],
    },
    // Transaction 68, source block SHA-256 30e4b7a6bf2a0793083f7300752c193e98c5cb1f5c4ff8b45a3a15680e812828
    Capture {
        bytes: include_bytes!("fixtures/raydium-amm-v4/94523338.pb.gz"),
        digest: "7ea69db5e81367703af868e627025497dd9762f7f781a96edd6d255b39f6b7fa",
        slot: 94523338,
        signature: "5TYqikPcGpqWxsXn7pGTwX3wnyYc3PTfwB5UssaLC4fCcVNbBQcgQJKMfzuoQYyL4LP584yskEtMZsc4n9ojvwQJ",
        outer: 0,
        pool: "2bnZ1edbvK3CK3LTNZ5jH9anvXYCmzPR4W2HQ6Ngsv5K",
        tokens: [
            ("ATLASXmbPQxBUYbxPsV97usA3fPQYEqzQBUHgiFCUsXx", "FpFV46UVvRtcrRvYtKYgJpJtP1tZkvssjhrLUfoj8Cvo"),
            ("EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v", "GzwX68f1ZF4dKnAJ58RdET8sPvvnYktbDEHmjoGw7Umk"),
        ],
    },
];

impl Capture {
    fn block(&self) -> Block {
        let mut bytes = Vec::new();
        GzDecoder::new(self.bytes).read_to_end(&mut bytes).unwrap();
        assert_eq!(format!("{:x}", Sha256::digest(&bytes)), self.digest);
        let block = Block::decode_from_slice(&bytes).unwrap();
        assert_eq!(block.slot, self.slot);
        assert_eq!(block.transactions.len(), 1);
        assert_eq!(base58::encode(block.transactions[0].hash()), self.signature);
        block
    }

    fn initializer<'a>(&self, block: &'a mut Block) -> &'a mut pb::CompiledInstruction {
        let msg = block.transactions[0].transaction.as_option_mut().unwrap().message.as_option_mut().unwrap();
        &mut msg.instructions[self.outer as usize]
    }

    fn reject(&self, reason: &str, mutation: impl FnOnce(&mut Block)) {
        let mut block = self.block();
        mutation(&mut block);
        assert!(project(&block).unwrap().pools.is_empty(), "slot {} accepted {reason}", self.slot);
    }
}

fn meta(b: &mut Block) -> &mut pb::TransactionStatusMeta {
    b.transactions[0].meta.as_option_mut().unwrap()
}

#[test]
fn signed_paired_and_inline_creations_preserve_provenance_and_coin_pc_order() {
    for c in &CAPTURES {
        let b = c.block();
        let projection = project(&b).unwrap();
        let [p] = projection.pools.as_slice() else {
            panic!("slot {} has {} pools", c.slot, projection.pools.len())
        };
        assert_eq!(p.protocol, Protocol::RaydiumAmmV4);
        assert_eq!(p.program_id, v4::PROGRAM_ID);
        assert_eq!(base58::encode(p.address), c.pool);
        assert_eq!(p.creation.slot, c.slot);
        assert_eq!(p.creation.transaction_index, 0);
        assert_eq!(p.creation.blockhash, b.blockhash);
        assert_eq!(base58::encode(p.creation.signature), c.signature);
        assert_eq!(
            p.creation.instruction,
            InstructionPosition {
                instruction_index: c.outer,
                inner_instruction_index: None
            }
        );
        assert_eq!(p.creation.evidence, EvidencePosition::Initialization);
        assert_eq!(p.tokens.len(), 2);
        for (t, (mint, vault)) in p.tokens.iter().zip(c.tokens) {
            assert_eq!(base58::encode(t.mint), mint);
            assert_eq!(base58::encode(t.vault.unwrap()), vault);
            assert_eq!(t.token_program, Some(token::PROGRAM_ID));
            assert_eq!(t.decimals, None);
            assert!(!t.is_native);
        }
        // A short prefix alone must never be a raw creation candidate.
        let msg = &b.transactions[0].transaction.message;
        let ix = &msg.instructions[c.outer as usize];
        let accounts: Vec<_> = ix.accounts.iter().map(|i| msg.account_keys[*i as usize].as_slice()).collect();
        assert!(decode_pool_initialization(&v4::PROGRAM_ID, &ix.data, &accounts).is_none());
    }
}

#[test]
fn reject_ambiguous_payload_missing_lp_or_vault_evidence_and_incomplete_logs() {
    for c in &CAPTURES {
        c.reject("outside reviewed range", |b| b.slot = 109_400_430);
        c.reject("changed nonce", |b| c.initializer(b).data[1] ^= 1);
        c.reject("trailing byte", |b| c.initializer(b).data.push(0));
        c.reject("wrong mint order", |b| {
            let ix = c.initializer(b);
            let offset = if ix.accounts.len() == 14 { 5 } else { 7 };
            ix.accounts.swap(offset, offset + 1);
        });
        c.reject("missing pre-balances", |b| meta(b).pre_token_balances.clear());
        c.reject("conflicting post-balance", |b| {
            let ix = c.initializer(b);
            let vault = ix.accounts[if ix.accounts.len() == 14 { 7 } else { 9 }];

            let balances = &mut meta(b).post_token_balances;
            let row = balances.iter_mut().find(|row| row.account_index == u32::from(vault)).unwrap();
            row.mint = c.tokens[1].0.to_owned();
        });
        c.reject("wrong LP issuance", |b| {
            meta(b).inner_instructions[0].instructions.last_mut().unwrap().data[1] ^= 1
        });
        c.reject("truncated trace", |b| meta(b).log_messages.push("Log truncated".into()));
        c.reject("lost creation banner", |b| {
            let line = meta(b)
                .log_messages
                .iter_mut()
                .find(|s| s.starts_with("Program log: process_initialize:"))
                .unwrap();
            *line = "Program log: no initializer".into();
        });
    }
}

#[test]
fn reject_missing_signature_mismatched_serum_setup_or_unproven_pda_allocation() {
    for c in &CAPTURES[..2] {
        c.reject("absent pool co-signature", |b| {
            b.transactions[0].transaction.as_option_mut().unwrap().signatures[1].fill(0)
        });
    }
    for c in &CAPTURES[..5] {
        c.reject("wrong paired market", |b| {
            let msg = b.transactions[0].transaction.as_option_mut().unwrap().message.as_option_mut().unwrap();
            msg.instructions[c.outer as usize + 1].accounts.swap(7, 9);
        });
        c.reject("inconsistent Serum order amount", |b| {
            meta(b).inner_instructions[1].instructions[0].data[25] ^= 1
        });
        c.reject("wrong PC transfer", |b| meta(b).inner_instructions[1].instructions[1].data[1] ^= 1);
    }
    for c in &CAPTURES[2..] {
        c.reject("wrong AMM allocation size", |b| meta(b).inner_instructions[0].instructions[1].data[4] ^= 1);
        c.reject("wrong AMM owner", |b| meta(b).inner_instructions[0].instructions[2].data[4] ^= 1);
    }
    for c in &CAPTURES[5..] {
        c.reject("wrong Serum InitOpenOrders", |b| meta(b).inner_instructions[0].instructions[6].data[1] ^= 1);
    }
}
