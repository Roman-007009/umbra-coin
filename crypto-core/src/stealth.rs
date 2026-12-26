//!
//!

use curve25519_dalek::{
    constants,
    edwards::{CompressedEdwardsY, EdwardsPoint},
    Scalar,
};
use rand::RngCore;

use crate::hash::hash32;

const HS_TAG: &[u8] = b"OBSD/stealth/Hs/v1:";
const HP_TAG: &[u8] = b"OBSD/stealth/Hp/v1:";
const VT_TAG: &[u8] = b"OBSD/stealth/vt/v1:";

fn generator() -> EdwardsPoint {
    constants::ED25519_BASEPOINT_POINT
}

fn tagged(tag: &[u8], data: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(tag.len() + data.len());
    v.extend_from_slice(tag);
    v.extend_from_slice(data);
    v
}

fn hash_to_scalar(data: &[u8]) -> Scalar {
    Scalar::from_bytes_mod_order(hash32(data))
}

fn hash_to_point(data: &[u8]) -> EdwardsPoint {
    &generator() * &hash_to_scalar(data)
}

fn decompress(bytes: &[u8; 32]) -> Option<EdwardsPoint> {
    CompressedEdwardsY(*bytes).decompress()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PublicAddress {
    /// `A = a·G` (view public).
    pub view: [u8; 32],
    /// `B = b·G` (spend public).
    pub spend: [u8; 32],
}

#[derive(Clone, Copy)]
pub struct PrivateAddress {
    view: Scalar,
    spend: Scalar,
}

impl core::fmt::Debug for PrivateAddress {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("PrivateAddress(<секреты скрыты>)")
    }
}

impl PrivateAddress {
    pub fn generate(rng: &mut impl RngCore) -> Self {
        let mut seed = [0u8; 64];
        rng.fill_bytes(&mut seed);
        Self::from_seed(&seed)
    }

    /// view = Hs(seed[0..32]), spend = Hs(seed[32..64]).
    pub fn from_seed(seed: &[u8; 64]) -> Self {
        let view = hash_to_scalar(&tagged(HS_TAG, &seed[..32]));
        let spend = hash_to_scalar(&tagged(HS_TAG, &seed[32..]));
        Self { view, spend }
    }

    pub fn public(&self) -> PublicAddress {
        PublicAddress {
            view: (&generator() * &self.view).compress().to_bytes(),
            spend: (&generator() * &self.spend).compress().to_bytes(),
        }
    }

    pub fn view_secret(&self) -> Scalar {
        self.view
    }

    pub fn spend_secret(&self) -> Scalar {
        self.spend
    }

    pub fn to_secret_bytes(&self) -> [u8; 64] {
        let mut out = [0u8; 64];
        out[..32].copy_from_slice(&self.view.to_bytes());
        out[32..].copy_from_slice(&self.spend.to_bytes());
        out
    }

    pub fn from_secret_bytes(bytes: &[u8; 64]) -> Option<Self> {
        let view_bytes: [u8; 32] = bytes[..32].try_into().unwrap();
        let spend_bytes: [u8; 32] = bytes[32..].try_into().unwrap();
        let view = Scalar::from_canonical_bytes(view_bytes).into_option()?;
        let spend = Scalar::from_canonical_bytes(spend_bytes).into_option()?;
        Some(Self { view, spend })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StealthOutput {
    pub stealth_public: [u8; 32],
    pub view_tag: u8,
    pub r_public: [u8; 32],
}

pub fn create_stealth(addr: &PublicAddress, rng: &mut impl RngCore) -> Option<StealthOutput> {
    let a = decompress(&addr.view)?;
    let b = decompress(&addr.spend)?;

    let mut rbytes = [0u8; 32];
    rng.fill_bytes(&mut rbytes);
    let r = hash_to_scalar(&rbytes);

    let big_r = &generator() * &r; // R
    let shared = &a * &r; // r·A

    let shared_bytes = shared.compress().to_bytes();
    let p = &hash_to_point(&tagged(HS_TAG, &shared_bytes)) + &b; // Hs(shared)·G + B
    let view_tag = hash32(&tagged(VT_TAG, &shared_bytes))[0];

    Some(StealthOutput {
        stealth_public: p.compress().to_bytes(),
        view_tag,
        r_public: big_r.compress().to_bytes(),
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScanHit {
    pub stealth_public: [u8; 32],
    pub one_time_private: Scalar,
}

pub fn scan_output(
    view_tag: u8,
    expected_tag: u8,
    view_secret: &Scalar,
    spend_secret: &Scalar,
    stealth_public: &[u8; 32],
    r_public: &[u8; 32],
) -> Option<ScanHit> {
    if view_tag != expected_tag {
        return None;
    }
    let big_r = decompress(r_public)?;
    let shared = &big_r * view_secret; // a·R == r·A

    let shared_bytes = shared.compress().to_bytes();
    let hs = hash_to_scalar(&tagged(HS_TAG, &shared_bytes));
    let p = &hash_to_point(&tagged(HS_TAG, &shared_bytes));

    let expected = p + &(&generator() * spend_secret);
    let target = decompress(stealth_public)?;
    if expected.compress().to_bytes() != target.compress().to_bytes() {
        return None;
    }

    Some(ScanHit {
        stealth_public: *stealth_public,
        one_time_private: hs + *spend_secret, // x = Hs(shared) + b
    })
}

pub fn key_image(one_time_private: &Scalar, stealth_public: &[u8; 32]) -> Option<[u8; 32]> {
    let p = decompress(stealth_public)?;
    let hp = hash_to_point(&tagged(HP_TAG, &p.compress().to_bytes()));
    Some((&hp * one_time_private).compress().to_bytes())
}

pub fn expected_view_tag(view_secret: &Scalar, r_public: &[u8; 32]) -> Option<u8> {
    let big_r = decompress(r_public)?;
    let shared = &big_r * view_secret;
    let shared_bytes = shared.compress().to_bytes();
    Some(hash32(&tagged(VT_TAG, &shared_bytes))[0])
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::rngs::OsRng;

    fn pair(rng: &mut impl RngCore) -> (PrivateAddress, PublicAddress) {
        let priv_addr = PrivateAddress::generate(rng);
        let pub_addr = priv_addr.public();
        (priv_addr, pub_addr)
    }

    #[test]
    fn wrong_view_tag_rejects_output_without_ec_math() {
        let mut rng = OsRng;
        let (_, recv_pub) = pair(&mut rng);
        let out = create_stealth(&recv_pub, &mut rng).unwrap();

        let bogus_tag = out.view_tag ^ 0xFF;
        let hit = scan_output(
            bogus_tag,
            out.view_tag,
            &Scalar::ONE,
            &Scalar::ONE,
            &out.stealth_public,
            &out.r_public,
        );
        assert!(hit.is_none());
    }

    #[test]
    fn recipient_finds_output_with_correct_tag() {
        let mut rng = OsRng;
        let (recv, recv_pub) = pair(&mut rng);
        let out = create_stealth(&recv_pub, &mut rng).unwrap();

        let big_r = decompress(&out.r_public).unwrap();
        let shared = &big_r * &recv.view_secret();
        let expected_tag = hash32(&tagged(VT_TAG, &shared.compress().to_bytes()))[0];

        let hit = scan_output(
            out.view_tag,
            expected_tag,
            &recv.view_secret(),
            &recv.spend_secret(),
            &out.stealth_public,
            &out.r_public,
        )
        .expect("получатель должен найти свой выход");

        let xg = (&generator() * &hit.one_time_private).compress().to_bytes();
        assert_eq!(xg, out.stealth_public);
    }

    #[test]
    fn different_r_gives_different_addresses() {
        let mut rng = OsRng;
        let (_, recv_pub) = pair(&mut rng);
        let o1 = create_stealth(&recv_pub, &mut rng).unwrap();
        let o2 = create_stealth(&recv_pub, &mut rng).unwrap();
        assert_ne!(o1.stealth_public, o2.stealth_public);
    }

    #[test]
    fn wrong_view_key_finds_nothing() {
        let mut rng = OsRng;
        let (recv, recv_pub) = pair(&mut rng);
        let (other, _) = pair(&mut rng);
        let out = create_stealth(&recv_pub, &mut rng).unwrap();

        let big_r = decompress(&out.r_public).unwrap();
        let shared_wrong = &big_r * &other.view_secret();
        let wrong_tag = hash32(&tagged(VT_TAG, &shared_wrong.compress().to_bytes()))[0];

        let hit = scan_output(
            out.view_tag,
            wrong_tag,
            &other.view_secret(),
            &recv.spend_secret(),
            &out.stealth_public,
            &out.r_public,
        );
        assert!(hit.is_none());
    }

    #[test]
    fn key_image_is_deterministic_and_unique() {
        let mut rng = OsRng;
        let (recv, recv_pub) = pair(&mut rng);
        let out1 = create_stealth(&recv_pub, &mut rng).unwrap();
        let out2 = create_stealth(&recv_pub, &mut rng).unwrap();

        let big_r = decompress(&out1.r_public).unwrap();
        let shared = &big_r * &recv.view_secret();
        let hs = hash_to_scalar(&tagged(HS_TAG, &shared.compress().to_bytes()));
        let x = hs + recv.spend_secret();

        let ki1 = key_image(&x, &out1.stealth_public).unwrap();
        let ki1_again = key_image(&x, &out1.stealth_public).unwrap();
        let ki2 = key_image(&x, &out2.stealth_public).unwrap();

        assert_eq!(ki1, ki1_again, "KI детерминирован");
        assert_ne!(ki1, ki2, "разные выходы → разные KI");
    }

    #[test]
    fn invalid_public_point_rejected() {
        let mut bad = None;
        for i in 0u8..=255 {
            let mut bytes = [0u8; 32];
            bytes[0] = i;
            if decompress(&bytes).is_none() {
                bad = Some(bytes);
                break;
            }
        }
        let bad = bad.expect("должно найтись невалидное кодирование");
        assert!(decompress(&bad).is_none());
        assert!(key_image(&Scalar::ONE, &bad).is_none());
    }
}