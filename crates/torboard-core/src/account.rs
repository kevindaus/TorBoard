use crate::{AccountId, Error, Result};
use bip39::{Language, Mnemonic};
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};

pub struct Account(SigningKey);

impl Account {
    /// Makes an account and the 12-word recovery phrase that restores it.
    pub fn create() -> (Self, String) {
        let mut entropy = [0u8; 16];
        getrandom::fill(&mut entropy).expect("the operating system provides randomness");
        let phrase = Mnemonic::from_entropy(&entropy).expect("16 bytes make 12 words");
        (Self::from_mnemonic(&phrase), phrase.to_string())
    }

    pub fn recover(phrase: &str) -> Result<Self> {
        let words = phrase.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
        let phrase = Mnemonic::parse_in(Language::English, words).map_err(|_| Error::Phrase)?;
        Ok(Self::from_mnemonic(&phrase))
    }

    fn from_mnemonic(phrase: &Mnemonic) -> Self {
        let seed = phrase.to_seed("");
        Self(SigningKey::from_bytes(seed[..32].try_into().expect("32 bytes")))
    }

    pub fn from_secret(secret: &[u8; 32]) -> Self {
        Self(SigningKey::from_bytes(secret))
    }

    pub fn secret(&self) -> [u8; 32] {
        self.0.to_bytes()
    }

    pub fn id(&self) -> AccountId {
        AccountId(self.0.verifying_key().to_bytes())
    }

    pub fn sign(&self, message: &[u8; 32]) -> String {
        hex::encode(self.0.sign(message).to_bytes())
    }
}

pub fn verify(author: &AccountId, message: &[u8; 32], signature: &str) -> Result<()> {
    let mut bytes = [0u8; 64];
    hex::decode_to_slice(signature, &mut bytes).map_err(|_| Error::Signature)?;
    VerifyingKey::from_bytes(&author.0)
        .and_then(|key| key.verify_strict(message, &Signature::from_bytes(&bytes)))
        .map_err(|_| Error::Signature)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phrase_restores_the_same_account() {
        let (account, phrase) = Account::create();
        assert_eq!(phrase.split(' ').count(), 12);
        let typed = format!("  {}\n", phrase.to_uppercase().replace(' ', "   "));
        assert_eq!(Account::recover(&typed).unwrap().id(), account.id());
        assert!(Account::recover("abandon ability able").is_err());
    }
}
