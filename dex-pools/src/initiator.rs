//! The signed account in an admitted initializer's venue-specific role.
//! No fee payer, owner, funding account or arbitrary signer fallback.
use crate::{
    solana::{block_view::InstructionView, pb::sf::solana::r#type::v1::ConfirmedTransaction},
    Candidate, EvidencePosition, Protocol,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use solana_program::pubkey::Pubkey;
use substreams_solana_idls::{
    byreal::clmm as byreal,
    meteora::daam,
    pancakeswap,
    pumpfun::{amm, bonding_curve as curve},
    raydium::{amm::v4 as amm_v4, clmm::v3 as clmm, cpmm, launchpad},
};

/// Called only for the proved, successful outer initializer. CPI account
/// privileges cannot be inferred from the transaction signer list.
pub(super) fn signed_role(tx: &ConfirmedTransaction, ix: &InstructionView<'_>, candidate: &Candidate, evidence: EvidencePosition) -> Option<[u8; 32]> {
    let key = match candidate.protocol {
        // The independently matched CreatePoolEvent also names this creator.
        Protocol::PumpfunAmm => amm::accounts::get_create_pool_accounts(ix).ok()?.creator,
        Protocol::PumpfunBondingCurve => pump_user(tx, ix, evidence)?,
        Protocol::RaydiumClmm => raydium_clmm(ix, evidence)?,
        Protocol::RaydiumCpmm => raydium_cpmm(ix)?,
        Protocol::RaydiumAmmV4 if !crate::raydium_amm_v4::is_historical(ix) => match *ix.data().first()? {
            amm_v4::instructions::INITIALIZE => amm_v4::accounts::get_initialize_accounts(ix).ok()?.user_wallet,
            amm_v4::instructions::INITIALIZE2 => amm_v4::accounts::get_initialize2_accounts(ix).ok()?.user_wallet,
            _ => return None,
        },
        Protocol::RaydiumLaunchpad => {
            use launchpad::instructions::RaydiumLaunchpadInstruction::*;
            match launchpad::instructions::unpack(ix.data()).ok()? {
                Initialize(_) => launchpad::accounts::get_initialize_accounts(ix).ok()?.creator,
                InitializeV2(_) => launchpad::accounts::get_initialize_v2_accounts(ix).ok()?.creator,
                InitializeWithToken2022(_) => launchpad::accounts::get_initialize_with_token_2022_accounts(ix).ok()?.creator,
                _ => return None,
            }
        }
        Protocol::MeteoraDaam => {
            use daam::instructions::MeteoraDammInstruction::*;
            match daam::instructions::unpack(ix.data()).ok()? {
                InitializeCustomizablePool(_) => daam::accounts::get_initialize_customizable_pool_accounts(ix).ok()?.creator,
                InitializePool(_) => daam::accounts::get_initialize_pool_accounts(ix).ok()?.creator,
                InitializePoolWithDynamicConfig(_) => daam::accounts::get_initialize_pool_with_dynamic_config_accounts(ix).ok()?.creator,
                _ => return None,
            }
        }
        Protocol::Byreal => byreal::accounts::get_create_pool_accounts(ix).ok()?.pool_creator,
        Protocol::Pancakeswap => pancakeswap::accounts::get_create_pool_accounts(ix).ok()?.pool_creator,
        _ => return None,
    }
    .to_bytes();
    if key == [0; 32]
        || key == candidate.address
        || key == candidate.program_id
        || candidate.tokens.iter().any(|token| token.mint == key || token.vault == Some(key))
    {
        return None;
    }
    let transaction = tx.transaction.as_option()?;
    let message = transaction.message.as_option()?;
    let n = message.header.as_option()?.num_required_signatures as usize;
    let index = message.account_keys.get(..n)?.iter().position(|k| k == &key)?;
    let signature = transaction.signatures.get(index)?;
    (transaction.signatures.len() == n && signature.len() == 64 && signature.iter().any(|&byte| byte != 0)).then_some(key)
}

fn raydium_cpmm(ix: &InstructionView<'_>) -> Option<Pubkey> {
    use cpmm::instructions::RaydiumCpmmInstruction::*;
    if crate::raydium_cpmm_v2::recognizes(ix) {
        return Some(cpmm::accounts::get_initialize_v2_accounts(ix).ok()?.creator);
    }
    match cpmm::instructions::unpack(ix.data()).ok()? {
        Initialize(_) => Some(cpmm::accounts::get_initialize_accounts(ix).ok()?.creator),
        InitializeWithPermission(_) => Some(cpmm::accounts::get_initialize_with_permission_accounts(ix).ok()?.creator),
        _ => None,
    }
}

fn raydium_clmm(ix: &InstructionView<'_>, evidence: EvidencePosition) -> Option<Pubkey> {
    use clmm::instructions::RaydiumClmmInstruction::*;
    if matches!(evidence, EvidencePosition::Log { .. }) {
        let keys = ix
            .accounts()
            .iter()
            .map(|key| Pubkey::try_from(key.0.as_slice()).ok())
            .collect::<Option<Vec<_>>>()?;
        return Some(clmm::historical::create_pool(ix.data(), &keys)?.pool_creator);
    }
    match clmm::instructions::unpack(ix.data()).ok()? {
        CreatePool(_) => Some(clmm::accounts::get_create_pool_accounts(ix).ok()?.pool_creator),
        CreateCustomizablePool(_) => Some(clmm::accounts::get_create_customizable_pool_accounts(ix).ok()?.pool_creator),
        CreateCustomizablePoolV2(_) => Some(clmm::accounts::get_create_customizable_pool_v2_accounts(ix).ok()?.pool_creator),
        CreatePermissionedPool(_) => Some(clmm::accounts::get_create_permissioned_pool_accounts(ix).ok()?.pool_creator),
        _ => None,
    }
}

// Pump's creation user signs the instruction. Its coin creator argument
// can designate a different principal and does not identify the caller.
fn pump_user(tx: &ConfirmedTransaction, ix: &InstructionView<'_>, evidence: EvidencePosition) -> Option<Pubkey> {
    use curve::instructions::PumpFunInstruction::*;
    if let EvidencePosition::Log { log_index } = evidence {
        let data = tx.meta.as_option()?.log_messages.get(log_index as usize)?.strip_prefix("Program data: ")?;
        let log = STANDARD.decode(data).ok()?;
        let accounts = ix.accounts();
        let keys: Vec<_> = accounts.iter().map(|a| a.0.as_slice()).collect();
        return Some(Pubkey::new_from_array(curve::historical::match_create(ix.data(), &log, &keys)?.user));
    }
    match curve::instructions::unpack(ix.data()).ok()? {
        Create(_) => Some(curve::accounts::get_create_accounts(ix).ok()?.user),
        CreateV2(_) => Some(curve::accounts::get_create_v2_accounts(ix).ok()?.user),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use crate::{project, Block};
    use buffa::Message;
    use flate2::read::GzDecoder;
    use std::io::Read;

    fn capture(bytes: &[u8]) -> Block {
        let mut raw = Vec::new();
        GzDecoder::new(bytes).read_to_end(&mut raw).unwrap();
        Block::decode_from_slice(&raw).unwrap()
    }

    #[test]
    fn exact_signed_creation_roles_only() {
        for (bytes, outer, index) in [
            (include_bytes!("../tests/fixtures/curve-history/legacy-12.pb.gz").as_slice(), 1, 7),
            (include_bytes!("../tests/fixtures/curve-history/v2-33-202.pb.gz").as_slice(), 2, 5),
            (include_bytes!("../tests/fixtures/clmm-dlmm/146355288.pb.gz").as_slice(), 1, 0),
        ] {
            let block = capture(bytes);
            let msg = &block.transactions[0].transaction.message;
            let account = msg.instructions[outer].accounts[index] as usize;
            assert!(account < msg.header.num_required_signatures as usize);
            let expected: [u8; 32] = msg.account_keys[account].as_slice().try_into().unwrap();
            assert_eq!(project(&block).unwrap().pools[0].creation.initiator, Some(expected));
        }
        // The DLMM initializer names a funder. It proves no creator identity.
        let block = capture(include_bytes!("../tests/fixtures/clmm-dlmm/232597581.pb.gz"));
        assert_eq!(project(&block).unwrap().pools[0].creation.initiator, None);
    }
}
