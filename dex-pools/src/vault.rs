//! Direct account creation and opening SPL token evidence for historical pools.
use crate::{
    solana::{block_view::InstructionView, pb::sf::solana::r#type::v1::TransactionStatusMeta},
    Token,
};
use solana_program::{pubkey::Pubkey, sysvar::rent};
use substreams_solana_idls::spl::token;

const SYSTEM: Pubkey = Pubkey::new_from_array([0; 32]);

pub(super) fn keys_match(ix: &InstructionView<'_>, expected: &[Pubkey]) -> bool {
    ix.accounts().iter().map(|key| key.0.as_slice()).eq(expected.iter().map(|key| key.as_ref()))
}

pub(super) fn allocation(ix: &InstructionView<'_>, payer: Pubkey, key: Pubkey, owner: Pubkey, index: usize, meta: &TransactionStatusMeta) -> Option<u64> {
    let bytes = ix.data().as_slice();
    // Direct System CreateAccount. Corroborate funding and account ownership
    // independently from the pool arguments and SPL balances.
    if ix.program_id().0.as_slice() != SYSTEM.as_ref()
        || !keys_match(ix, &[payer, key])
        || bytes.len() != 52
        || bytes[..4] != [0; 4]
        || bytes[20..] != owner.to_bytes()
        || *meta.pre_balances.get(index)? != 0
        || *meta.post_balances.get(index)? == 0
        || bytes[4..12] != meta.post_balances[index].to_le_bytes()
    {
        return None;
    }
    Some(u64::from_le_bytes(bytes[12..20].try_into().ok()?))
}

pub(super) struct Vault {
    pub pool: Pubkey,
    pub mint: Pubkey,
    pub vault: Pubkey,
    pub program: Pubkey,
}

impl Vault {
    // The caller must prove the corresponding direct allocation and account size.
    pub fn opening(&self, index: usize, initialize: &InstructionView<'_>, meta: &TransactionStatusMeta, allow_missing_program: bool) -> Option<Token> {
        let (mint, vault, program) = (self.mint, self.vault, self.program);
        if initialize.program_id().0.as_slice() != program.as_ref() {
            return None;
        }
        let data = initialize.data().as_slice();
        let original = data == [token::instructions::INITIALIZE_ACCOUNT];
        if original {
            if program.to_bytes() != token::PROGRAM_ID || !keys_match(initialize, &[vault, mint, self.pool, rent::ID]) {
                return None;
            }
        } else if data.strip_prefix(&[token::instructions::INITIALIZE_ACCOUNT3]) != Some(self.pool.as_ref()) || !keys_match(initialize, &[vault, mint]) {
            return None;
        }

        if meta.pre_token_balances.iter().any(|balance| balance.account_index as usize == index) {
            return None;
        }
        let mut post = meta.post_token_balances.iter().filter(|balance| balance.account_index as usize == index);
        let balance = post.next()?;
        let amount = balance.ui_token_amount.as_option()?;
        // Early SPL metadata omitted program_id. Both the allocation owner and
        // the direct InitializeAccount must still prove the token program.
        if post.next().is_some()
            || amount.amount != "0"
            || balance.mint != mint.to_string()
            || balance.owner != self.pool.to_string()
            || !(balance.program_id == program.to_string() || (allow_missing_program && original && balance.program_id.is_empty()))
        {
            return None;
        }
        Some(Token {
            is_native: false,
            mint: mint.to_bytes(),
            vault: Some(vault.to_bytes()),
            token_program: Some(program.to_bytes()),
            decimals: Some(u8::try_from(amount.decimals).ok()?),
        })
    }
}
