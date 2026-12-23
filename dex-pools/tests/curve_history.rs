//! Selected public transactions. See fixtures/curve-history/README.md for the
//! original positions, digests and extraction procedure.
use base64::{engine::general_purpose::STANDARD, Engine};
use buffa::Message;
use dex_pools::{
    project,
    solana::{base58, pb::sf::solana::r#type::v1::InnerInstruction},
    Block, EvidencePosition, InstructionPosition, Protocol, Token, NATIVE_SOL_MINT,
};
use flate2::read::GzDecoder;
use sha2::{Digest, Sha256};
use std::io::Read;
use substreams_solana_idls::{
    pumpfun::bonding_curve,
    spl::{token, token_2022},
};

struct Sample {
    bytes: &'static [u8],
    sha256: &'static str,
    slot: u64,
    signature: &'static str,
    instruction: u32,
    log: usize,
    accounts: usize,
    suffix: usize,
    tail: usize,
    curve: &'static str,
    mint: &'static str,
    vault: &'static str,
}

const SAMPLES: [Sample; 5] = [
    Sample {
        bytes: include_bytes!("fixtures/curve-history/legacy-12.pb.gz"),
        sha256: "8c922708f48c2b504863fa3022f007a45c29106a3f1664bee1f2e5cbe2e3109c",
        slot: 253858627,
        signature: "51ShW3SU86FkW1a8Vj2MTPJ1E1TqbCzD4jo7eweX1HdNdZpQTLiJJqJpqDSHtAZtYf5LsENTfCvZpXXUL227jDqd",
        instruction: 1,
        log: 53,
        accounts: 12,
        suffix: 0,
        tail: 96,
        curve: "DWtBwZd5uPSkePsrtv5XmgX1BcxALbSRtGsfM5gKhnsn",
        mint: "HTemGoQK3merJKd3nFanRW2c3kprk3PgsxC3jCzwv2Wx",
        vault: "9xnRPtGbeUCTkzQxrAVgAX4CZUKfNK17woTB1thFhyYx",
    },
    Sample {
        bytes: include_bytes!("fixtures/curve-history/legacy-14.pb.gz"),
        sha256: "1a63b5cbb716636e73820c2f9a2c3900bccf41697d638243d8db568f0b5ec534",
        slot: 267032258,
        signature: "217VLBoeKKuUkZ6DFHArvxV4LZns8DW4cn9mfPmCSWyP2JD7diWETuPpSMzNZxLKX73GxcZKBXS9VXFVzpp9YUUd",
        instruction: 3,
        log: 60,
        accounts: 14,
        suffix: 0,
        tail: 96,
        curve: "F5Ro1hRgAPQ5zds3iEbakpsv2LCTKWVYX9uDTVBoFUng",
        mint: "3rtTQVAnmDpRJAb8vhVHoFm7PQSnnhaN8cxzEMz8gFxd",
        vault: "DpnJLsi86SMPKTZmHg3NW286WkuLhfdvnh2BicPaEWBe",
    },
    Sample {
        bytes: include_bytes!("fixtures/curve-history/v2-33-202.pb.gz"),
        sha256: "c8216934e0d997cb835dfe068e8568e4d48a76fcb01b4bcab88caf75e20e1933",
        slot: 400286918,
        signature: "5bEw2RWJHUFd9FEDgX3kKjLAC9uPBnF3ytddDyCZDBSUy4iRRZvxStgwvedrnJ8Q7RYVeoyGLi6yodyCYyM7iA9g",
        instruction: 2,
        log: 56,
        accounts: 16,
        suffix: 33,
        tail: 202,
        curve: "Fj6wNxcQbWu2LmyBpDRL3X7daZ5TuxG9SiMXHMpBxjVG",
        mint: "C3LA3hEkPs4N1JsqmnyC5NLYn7rJwdbRun9ZaTS5pump",
        vault: "H55Si8dbnqcWq4vQFMVDDaQKVpCauL2A6UXcxirthN7V",
    },
    Sample {
        bytes: include_bytes!("fixtures/curve-history/v2-33-252.pb.gz"),
        sha256: "9ea4d0b976b3907787f2c29ac7d8ac688c1d99766994f2564293a598dea161f4",
        slot: 472338811,
        signature: "477LjpWLZrkq3JKC1espHJ362Yeqfbn65VdqBq3CxMHVts6Emvm5dzFXaXcsJXZkWcJpygTKBKen57avpeaUvWGt",
        instruction: 1,
        log: 54,
        accounts: 16,
        suffix: 33,
        tail: 252,
        curve: "4iYJfeEpGxTCu2LmVbAdW6f9uReYu7Z7cUpEvrYoj4tY",
        mint: "BPR8fRLRwS21tc1U3dQZqmqkWQUEiDKBT2KVGSdK6UkZ",
        vault: "GDWqjUbmq9SoU8CBsTgCyffWmANPUxsG4FJqqixcoViu",
    },
    Sample {
        bytes: include_bytes!("fixtures/curve-history/v2-35-252.pb.gz"),
        sha256: "b6604ecd2803560074233aa9cd172b3317f107867fc0c5c4b6f72f40c8462bd1",
        slot: 482934359,
        signature: "5PVN5JeHGqT1LEvmtuF2YBCeHDGxp64nTTMhYK7xDfjuvXvmSGgt9DdwQS2kzNnnxDJgLgnm6f5THnXVZ2TzQatt",
        instruction: 2,
        log: 56,
        accounts: 16,
        suffix: 35,
        tail: 252,
        curve: "3XuHisxMWkgnK2LgArT1phq1C8Vjj29VdeZkvT8sFARB",
        mint: "2tfqLJJXQVQxrd74WjWN5mseyYVE6tGr3Zes7LWfpump",
        vault: "BCAFNPKw9HB9v4zrxqzKRmkrmVVm27eWS4UU39dNQb7m",
    },
];

impl Sample {
    fn block(&self) -> Block {
        let mut bytes = Vec::new();
        GzDecoder::new(self.bytes).read_to_end(&mut bytes).unwrap();
        assert_eq!(format!("{:x}", Sha256::digest(&bytes)), self.sha256);
        let block = Block::decode_from_slice(&bytes).unwrap();
        assert_eq!(block.slot, self.slot);
        assert_eq!(block.transactions.len(), 1);
        let tx = &block.transactions[0];
        assert_eq!(base58::encode(tx.hash()), self.signature);
        assert!(tx.is_successful());
        assert!(common::invocation::prove(tx).is_some(), "slot {}", self.slot);
        let init = &tx.transaction.message.instructions[self.instruction as usize];
        assert_eq!(init.accounts.len(), self.accounts);
        let log = self.event(&block);
        assert_eq!(after_metadata(&init.data).len(), self.suffix);
        assert_eq!(after_metadata(&log).len(), self.tail);
        block
    }

    fn event(&self, block: &Block) -> Vec<u8> {
        let line = &block.transactions[0].meta.log_messages[self.log];
        STANDARD.decode(line.strip_prefix("Program data: ").unwrap()).unwrap()
    }

    fn inner<'a>(&self, block: &'a mut Block) -> &'a mut [InnerInstruction] {
        let meta = block.transactions[0].meta.as_option_mut().unwrap();
        let group = meta.inner_instructions.iter_mut().find(|g| g.index == self.instruction).unwrap();
        &mut group.instructions
    }

    fn reject(&self, block: &Block, reason: &str) {
        assert!(project(block).unwrap().pools.is_empty(), "slot {} accepted {reason}", self.slot);
    }
}

fn after_metadata(data: &[u8]) -> &[u8] {
    let mut remaining = &data[8..];
    for _ in 0..3 {
        let size = u32::from_le_bytes(remaining[..4].try_into().unwrap()) as usize;
        remaining = &remaining[4 + size..];
    }
    remaining
}

#[test]
fn historical_curve_creations_use_the_original_log_and_ordered_assets() {
    for sample in SAMPLES {
        let block = sample.block();
        if sample.suffix == 35 {
            sample.reject(&block, "unverified 35-byte V2 suffix");
            continue;
        }

        let projection = project(&block).unwrap();
        assert_eq!(projection.pools.len(), 1, "slot {}", sample.slot);
        let pool = &projection.pools[0];
        assert_eq!(pool.protocol, Protocol::PumpfunBondingCurve);
        assert_eq!(pool.program_id, bonding_curve::PROGRAM_ID);
        assert_eq!(base58::encode(pool.address), sample.curve);
        assert_eq!(pool.creation.slot, sample.slot);
        assert_eq!(pool.creation.blockhash, block.blockhash);
        assert_eq!(pool.creation.transaction_index, 0);
        assert_eq!(base58::encode(pool.creation.signature), sample.signature);
        assert_eq!(
            pool.creation.instruction,
            InstructionPosition {
                instruction_index: sample.instruction,
                inner_instruction_index: None
            }
        );
        assert_eq!(pool.creation.evidence, EvidencePosition::Log { log_index: sample.log as u32 });
        assert_eq!(pool.tokens.len(), 2);
        assert_eq!(base58::encode(pool.tokens[0].mint), sample.mint);
        assert_eq!(base58::encode(pool.tokens[0].vault.unwrap()), sample.vault);
        let program = if sample.accounts == 16 { token_2022::PROGRAM_ID } else { token::PROGRAM_ID };
        assert_eq!(pool.tokens[0].token_program, Some(program));
        assert!(!pool.tokens[0].is_native);
        assert_eq!(
            pool.tokens[1],
            Token {
                mint: NATIVE_SOL_MINT,
                decimals: Some(9),
                vault: None,
                token_program: None,
                is_native: true
            }
        );
    }
}

#[test]
fn historical_curve_creations_require_their_own_event_and_complete_trace() {
    for sample in SAMPLES.iter().filter(|s| s.suffix != 35) {
        let mut block = sample.block();
        let line = block.transactions[0].meta.as_option_mut().unwrap().log_messages.remove(sample.log);
        sample.reject(&block, "missing creation log");
        block.transactions[0]
            .meta
            .as_option_mut()
            .unwrap()
            .log_messages
            .insert(sample.log, line.clone());
        block.transactions[0].meta.as_option_mut().unwrap().log_messages.insert(sample.log, line);
        sample.reject(&block, "duplicate creation log");
        block.transactions[0].meta.as_option_mut().unwrap().log_messages.remove(sample.log);
        block.transactions[0].meta.as_option_mut().unwrap().log_messages.push("Log truncated".into());
        sample.reject(&block, "truncated trace");

        for offset in [0, 32, 64] {
            let mut block = sample.block();
            let mut event = sample.event(&block);
            // Mutate mint, curve or user in every copy of the event together.
            // Matching the log with the self-CPI alone cannot detect this.
            let start = event.len() - sample.tail;
            event[start + offset] ^= 1;
            let meta = block.transactions[0].meta.as_option_mut().unwrap();
            meta.log_messages[sample.log] = format!("Program data: {}", STANDARD.encode(&event));
            if sample.accounts != 12 {
                sample.inner(&mut block)[14].data[8..].copy_from_slice(&event);
            }
            sample.reject(&block, "event inconsistent with initializer accounts");
        }
    }
}

#[test]
fn historical_curve_self_cpi_must_confirm_the_event() {
    for sample in SAMPLES.iter().filter(|s| s.accounts != 12 && s.suffix != 35) {
        let mut block = sample.block();
        let event = sample.event(&block);
        let data = &mut sample.inner(&mut block)[14].data;
        assert_eq!(data[8..], event);
        *data.last_mut().unwrap() ^= 1;
        sample.reject(&block, "mismatched creation self-CPI");

        // Keep the runtime trace intact but remove the event discriminator.
        let mut block = sample.block();
        sample.inner(&mut block)[14].data[8] ^= 1;
        sample.reject(&block, "missing creation self-CPI");

        let mut block = sample.block();
        let mint = block.transactions[0].transaction.message.instructions[sample.instruction as usize].accounts[0];
        sample.inner(&mut block)[14].accounts[0] = mint;
        sample.reject(&block, "incorrect self-CPI authority");
    }
}

#[test]
fn historical_reader_distinguishes_legacy_v2_and_ambiguous_suffixes() {
    for sample in SAMPLES {
        let block = sample.block();
        let tx = &block.transactions[0];
        let position = InstructionPosition {
            instruction_index: sample.instruction,
            inner_instruction_index: None,
        };
        let (_, ix) = common::invocation::instruction_positions(tx)
            .into_iter()
            .zip(tx.walk_instructions())
            .find(|(p, _)| *p == position)
            .unwrap();
        let accounts = ix.accounts();
        let keys: Vec<_> = accounts.iter().map(|account| account.0.as_slice()).collect();
        let log = sample.event(&block);
        let creation = bonding_curve::historical::match_create(ix.data(), &log, &keys);
        if sample.suffix == 35 {
            assert!(creation.is_none());
            continue;
        }
        let creation = creation.unwrap();
        assert_eq!(base58::encode(creation.curve), sample.curve);
        assert_eq!(base58::encode(creation.mint), sample.mint);
        assert_eq!(base58::encode(creation.vault), sample.vault);
        assert_eq!(creation.requires_event_cpi, sample.accounts > 12);
        for size in [49, 81, 83, 125, 166, 206] {
            let expected = matches!((sample.tail, size), (96, 49) | (202, 83) | (252, 166 | 206));
            assert_eq!(creation.accepts_curve_space(size), expected, "slot {}, size {size}", sample.slot);
        }
        if sample.suffix == 33 {
            let mut changed = ix.data().to_vec();
            *changed.last_mut().unwrap() = 1;
            assert!(bonding_curve::historical::match_create(&changed, &log, &keys).is_none());
            for offset in [96, 168, 200, 201, 202, 234, 250, 251].into_iter().filter(|n| *n < sample.tail) {
                let mut changed = log.clone();
                changed[log.len() - sample.tail + offset] ^= 1;
                assert!(
                    bonding_curve::historical::match_create(ix.data(), &changed, &keys).is_none(),
                    "slot {}, offset {offset}",
                    sample.slot
                );
            }
        }
    }
}

#[test]
fn historical_curve_requires_matching_system_allocation_and_associated_vault() {
    for sample in SAMPLES.iter().filter(|s| s.suffix != 35) {
        // The direct System CreateAccount precedes the associated token call.
        let allocation = if sample.accounts == 16 { 3 } else { 2 };
        for (offset, reason) in [(12, "wrong curve size"), (20, "wrong curve owner")] {
            let mut block = sample.block();
            let data = &mut sample.inner(&mut block)[allocation].data;
            assert_eq!(data.len(), 52);
            assert_eq!(data[20..], bonding_curve::PROGRAM_ID);
            data[offset] ^= 1;
            sample.reject(&block, reason);
        }

        let mut block = sample.block();
        let ata = &mut sample.inner(&mut block)[allocation + 1];
        assert_eq!(ata.data, [0]);
        assert_eq!(ata.accounts.len(), 6);
        ata.accounts.swap(1, 2);
        sample.reject(&block, "swapped associated vault and curve");

        // The historical instruction was Create. Require its exact discriminator.
        let mut block = sample.block();
        sample.inner(&mut block)[allocation + 1].data[0] = 1;
        sample.reject(&block, "unconfirmed associated account creation");
    }
}
