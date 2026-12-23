//! **X25519, by the known answers of RFC 7748.**
//!
//! Through `boringtun::x25519`, the types the handshake uses. These passed on
//! x25519-dalek 2.0.1 (curve25519-dalek 4.1.3) before the move to x25519-dalek 3, and
//! must give the same bytes after it.

use boringtun::x25519::{PublicKey, StaticSecret};

fn bytes(hex_text: &str) -> [u8; 32] {
    let mut out = [0u8; 32];
    hex::decode_to_slice(hex_text, &mut out).expect("32 bytes of hex");
    out
}

/// X25519(k, u) as the handshake calls it.
fn x25519(k: [u8; 32], u: [u8; 32]) -> [u8; 32] {
    StaticSecret::from(k)
        .diffie_hellman(&PublicKey::from(u))
        .to_bytes()
}

/// RFC 7748 section 5.2, the two test vectors. The second has the top bit of `u` set,
/// which must be masked.
#[test]
fn the_two_vectors_of_section_5_2() {
    assert_eq!(
        x25519(
            bytes("a546e36bf0527c9d3b16154b82465edd62144c0ac1fc5a18506a2244ba449ac4"),
            bytes("e6db6867583030db3594c1a424b15f7c726624ec26b3353b10a903a6d0ab1c4c"),
        ),
        bytes("c3da55379de9c6908e94ea4df28d084f32eccf03491c71f754b4075577a28552")
    );
    assert_eq!(
        x25519(
            bytes("4b66e9d4d1b4673c5ad22691957d6af5c11b6421e0ea01d42ca4169e7918ba0d"),
            bytes("e5210f12786811d3f4b7959d0538ae2c31dbe7106fc03c3efc4cd549c715a493"),
        ),
        bytes("95cbde9476e8907d7aade45cb4b873f88b595a68799fa152e6f8f7647aac7957")
    );
}

/// RFC 7748 section 5.2, the iterated vector: after 1 and after 1000 rounds.
#[test]
fn the_iterated_vector_of_section_5_2() {
    let mut k = bytes("0900000000000000000000000000000000000000000000000000000000000000");
    let mut u = k;
    for round in 1..=1000 {
        let next = x25519(k, u);
        u = k;
        k = next;
        if round == 1 {
            assert_eq!(
                k,
                bytes("422c8e7a6227d7bca1350b3e2bb7279f7897b87bb6854b783c60e80311ae3079")
            );
        }
    }
    assert_eq!(
        k,
        bytes("684cf59ba83309552800ef566f2f4d3c1c3887c49360e3875f2eb94d99532c51")
    );
}

/// RFC 7748 section 6.1: both public keys and the shared secret, from both sides.
#[test]
fn the_exchange_of_section_6_1() {
    let alice = StaticSecret::from(bytes(
        "77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a",
    ));
    let bob = StaticSecret::from(bytes(
        "5dab087e624a8a4b79e17f8b83800ee66f3bb1292618b6fd1c2f8b27ff88e0eb",
    ));
    let (alice_public, bob_public) = (PublicKey::from(&alice), PublicKey::from(&bob));
    assert_eq!(
        alice_public.to_bytes(),
        bytes("8520f0098930a754748b7ddcb43ef75a0dbf3a0d26381af4eba4a98eaa9b4e6a")
    );
    assert_eq!(
        bob_public.to_bytes(),
        bytes("de9edb7d7b7dc1b4d35b61c2ece435373f8343c85b78674dadfc7e146f882b4f")
    );
    let shared = bytes("4a5d9d5ba4ce2de1728e3bf480350f25e07e21c947d19e3376f09b3c1e161742");
    assert_eq!(alice.diffie_hellman(&bob_public).to_bytes(), shared);
    assert_eq!(bob.diffie_hellman(&alice_public).to_bytes(), shared);
}

/// A point of small order gives the all-zero secret, and says it did not contribute.
#[test]
fn a_point_of_small_order_gives_zero_and_says_so() {
    let secret = StaticSecret::from([0x42u8; 32]);
    for point in [
        [0u8; 32],
        bytes("0100000000000000000000000000000000000000000000000000000000000000"),
        bytes("e0eb7a7c3b41b8ae1656e3faf19fc46ada098deb9c32b1fd866205165f49b800"),
        bytes("5f9c95bca3508c24b1d0b1559c83ef5b04445cc4581c8e86d8224eddd09f1157"),
        bytes("ecffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f"),
    ] {
        let shared = secret.diffie_hellman(&PublicKey::from(point));
        assert_eq!(shared.to_bytes(), [0u8; 32], "{}", hex::encode(point));
        assert!(!shared.was_contributory(), "{}", hex::encode(point));
    }
}
