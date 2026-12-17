//! Golden vectors for every crypto and encoding path the dependencies provide, recorded with the crates of
//! v0.1.10 (argon2 0.5, chacha20poly1305 0.10, ed25519-dalek 2, x25519-dalek 2, hkdf/hmac 0.12, sha1/sha2 0.10,
//! base64 0.22, getrandom 0.3). Blobs and keys already stored on servers and devices must keep opening and verifying
//! after any dependency upgrade, and deterministic outputs must stay byte for byte the same. Published vectors (RFCs,
//! FIPS) are checked as such; the rest were made by this code before the upgrade.
use super::*;
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE, URL_SAFE_NO_PAD};

fn h(s: &str) -> Vec<u8> {
    hex::decode(s).unwrap()
}

/// SHA-256 (FIPS 180-2), SHA-1 and SHA-512 (Have I Been Pwned, TOTP), HMAC-SHA256 (RFC 4231 case 2), HKDF-SHA256
/// (RFC 5869 case 1).
#[test]
fn hash_mac_kdf_vectors() {
    use sha2::Digest;
    assert_eq!(hex::encode(sha256(b"abc")), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    assert_eq!(hex::encode(sha1::Sha1::digest(b"abc")), "a9993e364706816aba3e25717850c26c9cd0d89d");
    assert_eq!(hex::encode(sha2::Sha512::digest(b"abc")), "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f");
    assert_eq!(crate::tools::breach_prefix("password"), ("5BAA6".into(), "1E4C9B93F3F0682250B6CF8331B7EE68FD8".into()));
    let mac = hmac(b"Jefe", b"what do ya want for nothing?");
    assert_eq!(hex::encode(mac), "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843");
    assert!(hmac_ok(b"Jefe", b"what do ya want for nothing?", &mac));
    assert!(!hmac_ok(b"Jefe", b"what do ya want for nothing!", &mac));
    assert!(!hmac_ok(b"Jefe", b"what do ya want for nothing?", &mac[..31]));
    let mut okm = [0u8; 42];
    hkdf::Hkdf::<sha2::Sha256>::new(Some(&h("000102030405060708090a0b0c")), &[0x0b; 22]).expand(&h("f0f1f2f3f4f5f6f7f8f9"), &mut okm).unwrap();
    assert_eq!(hex::encode(okm), "3cb25f25faacd57a90434f64d0362f2a2d2d0a90cf1a5a4c5db02d56ecc4c5bf34007208d5b887185865");
}

/// RFC 6238 appendix B with SHA-512 (the SHA-1 and SHA-256 rows are in tools.rs).
#[test]
fn totp_sha512_vector() {
    // "1234567890" × 6 + "1234", 64 bytes, in base32.
    let secret = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZDGNA";
    let uri = format!("otpauth://totp/x?secret={secret}&digits=8&algorithm=SHA512");
    assert_eq!(crate::tools::totp(&uri, 59).unwrap().0, "90693936");
    assert_eq!(crate::tools::totp(&uri, 20000000000).unwrap().0, "47863826");
}

/// XChaCha20-Poly1305 with a fixed nonce gives `BLOB_VECTOR` (made by tools/kat.py with libsodium), byte for byte.
#[test]
fn xchacha_seals_the_blob_vector() {
    use chacha20poly1305::aead::{Aead, KeyInit, Payload};
    let aad = [&[1u8][..], &ad("item", &[&[1u8; 16], &[2u8; 16]])].concat();
    let ct = chacha20poly1305::XChaCha20Poly1305::new(&[7u8; 32].into()).encrypt(&[3u8; 24].into(), Payload { msg: b"plaintext", aad: &aad }).unwrap();
    assert_eq!(hex::encode([&[1u8][..], &[3u8; 24], &ct].concat()), BLOB_VECTOR);
}

/// Ed25519 (RFC 8032 test 1) and X25519 (RFC 7748 section 6.1).
#[test]
fn curve25519_vectors() {
    use ed25519_dalek::Signer;
    let sk = ed25519_dalek::SigningKey::from_bytes(&h("9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60").try_into().unwrap());
    assert_eq!(hex::encode(sk.verifying_key().to_bytes()), "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a");
    let sig = sk.sign(b"");
    assert_eq!(hex::encode(sig.to_bytes()), "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901555fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b");
    assert!(sk.verifying_key().verify_strict(b"", &sig).is_ok() && sk.verifying_key().verify_strict(b"x", &sig).is_err());
    let a = x25519_dalek::StaticSecret::from(<[u8; 32]>::try_from(h("77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a")).unwrap());
    assert_eq!(hex::encode(x25519_dalek::PublicKey::from(&a).as_bytes()), "8520f0098930a754748b7ddcb43ef75a0dbf3a0d26381af4eba4a98eaa9b4e6a");
    let b = <[u8; 32]>::try_from(h("de9edb7d7b7dc1b4d35b61c2ece435373f8343c85b78674dadfc7e146f882b4f")).unwrap();
    assert_eq!(hex::encode(a.diffie_hellman(&x25519_dalek::PublicKey::from(b)).as_bytes()), "4a5d9d5ba4ce2de1728e3bf480350f25e07e21c947d19e3376f09b3c1e161742");
    assert_eq!(hex::encode(x25519_dalek::PublicKey::from(&x25519_dalek::StaticSecret::from([7u8; 32])).as_bytes()), "13be4feaeaf204c7fd3358fc9c00721881d174278128227ec674f37f7fe97b6d");
}

/// A hybrid signature made before the upgrade verifies; the Ed25519 half is deterministic and matches a fresh one; the
/// ML-DSA half from fixed randomness is pinned too.
#[test]
fn hybrid_signature_vector() {
    let k = SignKey::new(&[1; 32], &[2; 32]);
    assert_eq!(hex::encode(sha256(&k.public())), "9aad8f27c2490811bde1cecb81bd9be91220d70c02d6f8c0e0bd19f09f4096fd");
    let old = h(include_str!("hybrid_sig.hex"));
    assert!(verify(&k.public(), "golden", b"message", &old).is_ok());
    assert!(verify(&k.public(), "golden", b"messagf", &old).is_err());
    let fresh = sign(&k, "golden", b"message");
    assert_eq!(fresh[..64], old[..64]);
    assert!(verify(&k.public(), "golden", b"message", &fresh).is_ok());
    let dsa = ml_dsa::SigningKey::<ml_dsa::MlDsa65>::from_seed(&[2u8; 32].into());
    let s = dsa.expanded_key().sign_internal(&[&[0, 0], b"plaintext/v1/goldenmessage"], &[9u8; 32].into());
    assert_eq!(hex::encode(sha256(&s.encode())), "3b6a7391d43c941e59d3a4847fe69615ed462aa4500f48648d38f2e5c13e7db0");
}

/// ML-KEM-768 encapsulation from fixed randomness, and the pairing hash.
#[test]
fn ml_kem_vector() {
    let ek = ml_kem::EncapsulationKey::<ml_kem::MlKem768>::new(kem_pk(&kem_key(&[7u8; 64]))[..].try_into().unwrap()).unwrap();
    let (ct, ss) = ek.encapsulate_deterministic(&[5u8; 32].into());
    assert_eq!((hex::encode(sha256(&ct[..])), hex::encode(&ss[..])), ("a0a26f02f3f858b15346b98a7a7c839d5ee4566cbf00ecf19a2fd1bfd11f1b86".into(), "a460a9f9e894897103262a127e5fa7473bdedf586f6a4e24006a109f5fb435ca".into()));
    use ml_kem::Decapsulate;
    assert_eq!(kem_key(&[7u8; 64]).decapsulate_slice(&ct[..]).unwrap()[..], ss[..]);
    assert_eq!(hex::encode(pairing_hash(&[1u8; PAIRING_PK_LEN], "Linux")), "65db65fa98b3f7676f890ede5ff29612");
}

const SECRET_KEY_BLOB: &str = "40370db7eaf14336bc3dda2492ad5721019818f1f82c52a3d02fa2ce0a12f4093eb271e7102ee0beedc912bb1d6e00b0db87d27614b7897fd69625a8ba520d002b0a5009fb19485edd";
const SECURITY_KEY_BLOB: &str = "01e5b94b41ba864f426597e5226e743c7664602ad3f32dd8320cc3ef32791d494a02e645e4bc984768df9ed729a4e98e55154271d08d79e1c3b34609760f29e12f2867495191e250c54b98941e49";
const KEYRING_BLOB: &str = "013c4fc255fde2ac62d093e8a13f90a57a78dab7f8b2a577c5beb9a648ef93846893950ed8ea73624ee3d7445ae6d1a4432675789f03c70aa8b5c33a1b0646d2c6abe3f2e5ccb640d89a4fa8c6073a5e1836e454f3588fa5325f997a4a147efc6c74d3bea7360f14990d63666c242913feedbbada13a5aff0eec8ae6c5a5a6ead6039c75cf15fc613d0126bb10c42bb9c695564d0355a7cda277ea9385c999d23a54104ba14424599372c7eef325063e5a90610280bee1f8ff668882c001a3f596880aa85924d7a2422ea08e571444f61ead1cfbecec93264c806c1259f7ae2dc280b7b45df304067b159cbf0222f8e293e810e9f90ec9da02ea6edeaf5af602ad8097914e3635bc5c35c913fa57cb4b253432ef3f4170e322583eafa2483f75d9b1bea26c1f22b99ada06d52d43c03afe0fe0a15e8bfd05de2fc4775f60eb290973f07ac9fa9303d3a1a17f80503673e84747d79cdb348bfaa99f947580d899f01a52c4830e5191295137f218cffbfa692c67b4b7c4ea280a25ce49598b5a9dd5608c5a23712bcb0298ae8f0aa8183d821236b6ade97d5118f8862111ddfb8c595514e9c4f385618c81a736952d6cb333173bdf89710c0a9349b450bc43a9963976bb276e0f136d00b7ecd936f3b434bebc6228bc93852496f8dee1bbe895c6a1446f40562bdb0eced22a0052136e3ca30827602dde4921b6df2f256dd80648110606129ac2db78485c81fd0bb8237445aaff1acfc70217d2c5e11fdbda2318f26cbc7b7ca28841c6";

/// What devices keep at rest, sealed before the upgrade: the extension's Secret Key (Argon2id with a random salt), a
/// security key's session, and an account's keyring (whose keys must come out the same).
#[test]
fn stored_blobs_open() {
    assert_eq!(&open_secret_key("correct horse", &h(SECRET_KEY_BLOB)).unwrap().0[..], b"0123456789abcdef");
    assert_eq!(open_secret_key("wrong horse", &h(SECRET_KEY_BLOB)).err(), Some(Error::Tampered));
    let (k, t) = open_for_security_key(&[7u8; 32], &[1u8; 16], b"cred", &h(SECURITY_KEY_BLOB)).unwrap();
    assert_eq!((*k, t.as_str()), ([5u8; 32], "token"));
    let account = Account { id: [1; 16], account_key: Zeroizing::new([6u8; 32]) };
    let me = Keyring::open(&account, &h(KEYRING_BLOB)).unwrap().me();
    assert_eq!(me.username, "alice");
    assert_eq!(hex::encode(sha256(&me.sign_pk().0)), "9aad8f27c2490811bde1cecb81bd9be91220d70c02d6f8c0e0bd19f09f4096fd");
    assert_eq!(hex::encode(&me.enc_pk().0), "5dfedd3b6bd47f6fa28ee15d969d5bb0ea53774d488bdaf9df1c6e0124b3ef22");
    assert_eq!(hex::encode(sha256(&me.kem_pk().0)), "1bb4f444343d1ca7ccb629670dd2c37e2040fdc6723d2d0f674936b047262d9c");
    assert_eq!(me.fingerprint(), "BKZK4T 0T9VP0 W6G7TK BMBCA1");
}

/// The three base64 flavours on the wire: the same bytes out, and the same strings refused (padding, trailing bits,
/// whitespace, the other alphabet).
#[test]
fn base64_vectors() {
    let ok = |r: Result<Vec<u8>, base64::DecodeError>| r.ok().map(hex::encode);
    for (s, std, url, url_np) in [
        ("AQ==", Some("01"), Some("01"), None),
        ("AQ", None, None, Some("01")),
        ("AR==", None, None, None),
        ("AQ===", None, None, None),
        ("AQ==\n", None, None, None),
        ("A Q==", None, None, None),
        ("-_8=", None, Some("fbff"), None),
        ("+/8=", Some("fbff"), None, None),
        ("-_8", None, None, Some("fbff")),
    ] {
        let want = |w: Option<&str>| w.map(String::from);
        assert_eq!((ok(STANDARD.decode(s)), ok(URL_SAFE.decode(s)), ok(URL_SAFE_NO_PAD.decode(s))), (want(std), want(url), want(url_np)), "{s:?}");
    }
    assert_eq!((STANDARD.encode([0xfb, 0xff]), URL_SAFE.encode([0xfb, 0xff]), URL_SAFE_NO_PAD.encode([0xfb, 0xff])), ("+/8=".into(), "-_8=".into(), "-_8".into()));
    let b: B64 = serde_json::from_str("\"+/8=\"").unwrap();
    assert_eq!((b.0, serde_json::to_string(&B64(vec![0xfb, 0xff])).unwrap()), (vec![0xfb, 0xff], "\"+/8=\"".into()));
    assert!(serde_json::from_str::<B64>("\"-_8=\"").is_err());
}
