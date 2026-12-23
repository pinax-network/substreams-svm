//! Retain only the indicated zero-based transaction from each finalized mainnet
//! Firehose block and clear block rewards. Use deterministic protobuf encoding
//! and gzip with mtime zero. Verify the uncompressed selection before projection.
use buffa::Message;
use dex_pools::{
    decode_pool_initialization, project,
    solana::{base58, pb::sf::solana::r#type::v1 as pb},
    Block, EvidencePosition, InstructionPosition, Protocol,
};
use flate2::read::GzDecoder;
use sha2::{Digest, Sha256};
use std::io::Read;
use substreams_solana_idls::{meteora::dlmm, raydium::clmm::v3 as clmm};

struct Capture {
    bytes: &'static [u8],
    slot: u64,
    protocol: Protocol,
    outer: u32,
    event: u32,
    pool: &'static str,
    digest: &'static str,
}
macro_rules! capture {
    ($slot:literal, $protocol:ident, $outer:literal, $event:literal, $pool:literal, $digest:literal $(,)?) => {
        Capture {
            bytes: include_bytes!(concat!("fixtures/clmm-dlmm/", stringify!($slot), ".pb.gz")),
            slot: $slot,
            protocol: Protocol::$protocol,
            outer: $outer,
            event: $event,
            pool: $pool,
            digest: $digest,
        }
    };
}

const CAPTURES: &[Capture] = &[
    // Original transaction 2334, source SHA-256 324b93002b068ac13e4146fb73dc38b79eb1355ba55a4d52203d6c84b4f1f4be
    capture!(
        146355288,
        RaydiumClmm,
        1,
        18,
        "61R1ndXxvsWXXkWSyNkCxnzwd3zUNB8Q2ibmkiLPC8ht",
        "576133d3662119f0006cd3be5df23df2504e5fc077ff9638744453c66bb87975"
    ),
    // Original transaction 282, source SHA-256 69b9071d75f77d65782463e5014917172fb9e976da3b62b2d401f00e2c90402d
    capture!(
        177229097,
        RaydiumClmm,
        3,
        22,
        "6kT4MhDqKrkWikaGpFCvYsk45BUKXEe2gTpNGAR1YcjS",
        "694f9cda859577358e85bc40aa0ff304d9a660f2e3924f78d67afe7c48344cd3"
    ),
    // Original transaction 1103, source SHA-256 e798d7cd75dbff5ff2ea046bc58cd48429d589666b3b9aee480e5faf57870c24
    capture!(
        203633983,
        RaydiumClmm,
        3,
        22,
        "7j4Bq7SkbKEDJ9LjoDVFLbjpDaDxQNZKs8x2CvgcZRAY",
        "c6659e072b33d99e0aa9be690f8ffe0bccbb67017ec67c4cdda68543331ac202"
    ),
    // Original transaction 99, source SHA-256 eef4bde9a33786c0aa8d303c9b98f9ea9a9a6c694bb9003607329bdf3af8ca66
    capture!(
        232597581,
        MeteoraDlmm,
        0,
        6,
        "FoSDw2L5DmTuQTFe55gWPDXf88euaxAEKFre74CnvQbX",
        "6db40bc4bcafe2acf266b877cd61c5c5c9f67e811fe1eec93e72322ecf8cffa9"
    ),
    // Original transaction 79, source SHA-256 0ff3a353c555e389d8dd0b25561b2e803dbd25c1c350fc78b093298194bf52a6
    capture!(
        243109987,
        MeteoraDlmm,
        0,
        6,
        "Er1deXuhTvpj4eTMTYVaSxsiLLBg6Q7a8g3oCGh8NwZL",
        "3440ccd9e324fc46d031c26034ef365f050d81c93ca66327144443a88016529e"
    ),
    // Original transaction 419, source SHA-256 47e64561fcb00c28016117acfa9a84bc35d71003ed26e2adeea7e46fa13c6933
    capture!(
        290776031,
        MeteoraDlmm,
        1,
        6,
        "Cbo6UrvL81rWjcc9dBpQazNctGLuFKS1RGXs13VY2KUz",
        "89b604194cdb1229b28018a6cac97c3e8965348ff7d3c7fa86a3adbb87681802"
    ),
    // Original transaction 1130, source SHA-256 0c184081aa26ca65d619f8977bbce5ef085a676443582d1fe3f1ff031f7d9780
    capture!(
        367137547,
        MeteoraDlmm,
        3,
        9,
        "CoqYNCGKpiGgLJJ6DntdbcvKmqTZBrxdvQDrxDCfb9GH",
        "d363637647e2ef584f24a78b135940d9fe374066a432d7648c219423109fe3e6"
    ),
    // Original transaction 545, source SHA-256 cc4ee861171df119d17316b114caf1dc75dd6b05d100319918ae74c1b50e6895
    capture!(
        419469243,
        MeteoraDlmm,
        3,
        9,
        "CGYxcqLiJEoYapZrU7uVGBGfEE15pXDV4mB9AQ8Fsuff",
        "1c6aae143ee3fbbe5a6e2c03f9715db64206a675b49ddafa9595924b7b519511"
    ),
    // Original transaction 199, source SHA-256 9430f13dc41de31ea91d14fab71dbfb2a489be2b167b7601d197187f0cdc84f8
    capture!(
        481693285,
        MeteoraDlmm,
        5,
        6,
        "Eutda8tC1ZYGtVFof8PUSVHg7EUXDFaFZHUDHaidwCYp",
        "a534dccbe13500505ce5ce79dfa89aa9f5b76ff04795d297c245b343d8cb25f9"
    ),
];

impl Capture {
    fn block(&self) -> Block {
        let mut bytes = Vec::new();
        GzDecoder::new(self.bytes).read_to_end(&mut bytes).unwrap();
        assert_eq!(format!("{:x}", Sha256::digest(&bytes)), self.digest);
        let b = Block::decode_from_slice(&bytes).unwrap();
        assert_eq!(b.slot, self.slot);
        assert_eq!(b.transactions.len(), 1);
        b
    }
    fn children<'a>(&self, b: &'a mut Block) -> &'a mut [pb::InnerInstruction] {
        &mut meta(b).inner_instructions.iter_mut().find(|g| g.index == self.outer).unwrap().instructions
    }
    fn reject(&self, why: &str, mutate: impl FnOnce(&mut Block)) {
        let mut b = self.block();
        mutate(&mut b);
        assert!(project(&b).unwrap().pools.is_empty(), "{} accepted {why}", self.slot);
    }
}
fn meta(b: &mut Block) -> &mut pb::TransactionStatusMeta {
    b.transactions[0].meta.as_option_mut().unwrap()
}

#[test]
fn exact_event_and_vault_provenance_in_signed_transactions() {
    for c in CAPTURES {
        let b = c.block();
        let projection = project(&b).unwrap();
        let [p] = projection.pools.as_slice() else {
            panic!("slot {} returned {} pools", c.slot, projection.pools.len())
        };
        let tx = &b.transactions[0];
        assert_eq!(p.protocol, c.protocol);
        assert_eq!(base58::encode(p.address), c.pool);
        assert_eq!(p.creation.signature.as_slice(), tx.hash());
        assert_eq!(p.creation.blockhash, b.blockhash);
        let position = InstructionPosition {
            instruction_index: c.outer,
            inner_instruction_index: None,
        };
        assert_eq!(p.creation.instruction, position);
        if c.protocol == Protocol::RaydiumClmm {
            assert_eq!(p.program_id, clmm::PROGRAM_ID);
            assert_eq!(p.creation.evidence, EvidencePosition::Log { log_index: c.event });
        } else {
            assert_eq!(p.program_id, dlmm::PROGRAM_ID);
            assert_eq!(
                p.creation.evidence,
                EvidencePosition::Instruction(InstructionPosition {
                    inner_instruction_index: Some(c.event),
                    ..position
                })
            );
        }
        let msg = &tx.transaction.message;
        let ix = &msg.instructions[c.outer as usize];
        let accounts: Vec<_> = ix.accounts.iter().map(|i| msg.account_keys[*i as usize].as_slice()).collect();
        assert!(decode_pool_initialization(&p.program_id, &ix.data, &accounts).is_none());
        let first = if c.protocol == Protocol::RaydiumClmm || ix.data.starts_with(&dlmm::instructions::INITIALIZE_PERMISSION_LB_PAIR) {
            3
        } else {
            2
        };
        assert_eq!(p.tokens.len(), 2);
        for (i, t) in p.tokens.iter().enumerate() {
            assert_eq!(t.mint.as_slice(), accounts[first + i]);
            assert_eq!(t.vault.unwrap().as_slice(), accounts[first + i + 2]);
            let opening = tx
                .meta
                .post_token_balances
                .iter()
                .find(|z| z.account_index == ix.accounts[first + i + 2] as u32)
                .unwrap();
            assert_eq!(base58::encode(t.token_program.unwrap()), opening.program_id);
            assert_eq!(t.decimals.unwrap() as u32, opening.ui_token_amount.decimals);
            assert!(!t.is_native);
        }
    }
}

#[test]
fn reject_incomplete_or_contradictory_creation_evidence() {
    for c in CAPTURES {
        c.reject("zero signature", |b| {
            b.transactions[0].transaction.as_option_mut().unwrap().signatures[0].fill(0)
        });
        c.reject("short blockhash", |b| {
            b.transactions[0]
                .transaction
                .as_option_mut()
                .unwrap()
                .message
                .as_option_mut()
                .unwrap()
                .recent_blockhash
                .truncate(3);
        });
        if c.block().transactions[0].transaction.signatures.len() == 2 {
            c.reject("duplicated signer", |b| {
                let sig = &mut b.transactions[0].transaction.as_option_mut().unwrap().signatures;
                sig[1] = sig[0].clone();
            });
        }
        c.reject("truncated", |b| meta(b).log_messages.push("Log truncated".into()));
        c.reject("wrong pool owner", |b| c.children(b)[0].data[20] ^= 1);
        c.reject("pool already funded", |b| {
            let i = c.children(b)[0].accounts[1];
            meta(b).pre_balances[i as usize] = 1;
        });
        c.reject("wrong vault mint", |b| {
            let z = meta(b).post_token_balances.iter_mut().find(|v| v.owner == c.pool).unwrap();
            z.mint = c.pool.into();
        });
        c.reject("nonzero opening balance", |b| {
            let z = meta(b).post_token_balances.iter_mut().find(|v| v.owner == c.pool).unwrap();
            z.ui_token_amount.as_option_mut().unwrap().amount = "1".into();
        });
        if c.protocol == Protocol::RaydiumClmm {
            c.reject("read-only observation signer", |b| {
                b.transactions[0]
                    .transaction
                    .as_option_mut()
                    .unwrap()
                    .message
                    .as_option_mut()
                    .unwrap()
                    .header
                    .as_option_mut()
                    .unwrap()
                    .num_readonly_signed_accounts = 1;
            });
            c.reject("duplicate log", |b| {
                let logs = &mut meta(b).log_messages;
                logs.insert(c.event as usize, logs[c.event as usize].clone());
            });
            c.reject("unrelated emitter", |b| {
                let logs = &mut meta(b).log_messages;
                let payload = logs.remove(c.event as usize);
                let i = logs.iter().position(|l| l.ends_with("invoke [2]")).unwrap();
                logs.insert(i + 1, payload);
            });
            c.reject("wrong observation space", |b| {
                b.transactions[0]
                    .transaction
                    .as_option_mut()
                    .unwrap()
                    .message
                    .as_option_mut()
                    .unwrap()
                    .instructions[c.outer as usize - 1]
                    .data[12] ^= 1
            });
            c.reject("wrong vault authority", |b| {
                let ix = &mut c.children(b)[2];
                if ix.data.len() == 1 {
                    ix.accounts[2] = 0
                } else {
                    ix.data[1] ^= 1
                }
            });
        } else {
            c.reject("wrong event pool", |b| c.children(b)[c.event as usize].data[16] ^= 1);
            c.reject("wrong event authority", |b| c.children(b)[c.event as usize].accounts[0] = 0);
            c.reject("unexpected event depth", |b| c.children(b)[c.event as usize].stack_height = Some(3));
            c.reject("unexpected suffix", |b| {
                b.transactions[0]
                    .transaction
                    .as_option_mut()
                    .unwrap()
                    .message
                    .as_option_mut()
                    .unwrap()
                    .instructions[c.outer as usize]
                    .data
                    .push(1)
            });
            if c.event == 9 {
                c.reject("missing immutable owner", |b| c.children(b)[4].data[0] = 0);
            }
        }
    }
}
