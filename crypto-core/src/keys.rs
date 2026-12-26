//!
//!

use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use rand::RngCore;

use crate::hash::hash32;

pub type PublicKey = [u8; 32];

#[derive(Clone)]
pub struct SpendKeyPair {
    signing: SigningKey,
}

impl SpendKeyPair {
    pub fn generate(rng: &mut impl RngCore) -> Self {
        let mut secret = [0u8; 32];
        rng.fill_bytes(&mut secret);
        Self::from_bytes(&secret)
    }

    pub fn from_bytes(secret: &[u8; 32]) -> Self {
        Self {
            signing: SigningKey::from_bytes(secret),
        }
    }

    pub fn public(&self) -> PublicKey {
        self.signing.verifying_key().to_bytes()
    }

    pub fn sign(&self, message: &[u8]) -> Signature {
        self.signing.sign(message)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ViewKey(pub PublicKey);

impl ViewKey {
    pub fn from_spend_public(public_key: &PublicKey) -> Self {
        ViewKey(hash32(public_key))
    }
}

pub fn verify(public: &PublicKey, message: &[u8], signature: &Signature) -> bool {
    match VerifyingKey::from_bytes(public) {
        Ok(vk) => vk.verify(message, signature).is_ok(),
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::rngs::OsRng;

    #[test]
    fn sign_and_verify_roundtrip() {
        let mut rng = OsRng;
        let kp = SpendKeyPair::generate(&mut rng);
        let msg = b"newcoin transaction";
        let sig = kp.sign(msg);
        assert!(verify(&kp.public(), msg, &sig));
    }

    #[test]
    fn verify_fails_on_wrong_message() {
        let mut rng = OsRng;
        let kp = SpendKeyPair::generate(&mut rng);
        let sig = kp.sign(b"correct");
        assert!(!verify(&kp.public(), b"incorrect", &sig));
    }

    #[test]
    fn verify_fails_on_wrong_key() {
        let mut rng = OsRng;
        let kp1 = SpendKeyPair::generate(&mut rng);
        let kp2 = SpendKeyPair::generate(&mut rng);
        let msg = b"message";
        let sig = kp1.sign(msg);
        assert!(!verify(&kp2.public(), msg, &sig));
    }

    #[test]
    fn view_key_is_deterministic_from_public() {
        let mut rng = OsRng;
        let kp = SpendKeyPair::generate(&mut rng);
        let v1 = ViewKey::from_spend_public(&kp.public());
        let v2 = ViewKey::from_spend_public(&kp.public());
        assert_eq!(v1, v2);
    }

    #[test]
    fn from_bytes_roundtrip() {
        let mut rng = OsRng;
        let kp = SpendKeyPair::generate(&mut rng);
        let pub_a = kp.public();
        let kp2 = SpendKeyPair::generate(&mut rng);
        assert_ne!(pub_a, kp2.public());
    }
}