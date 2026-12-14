//! Every chain against its published vectors and an independent implementation: Python's `bip_utils` 2.x (BIP32,
//! BIP44/84/86, SLIP-10, Substrate, Cardano Icarus/CIP-1852), `@ton/ton` + `@ton/crypto`, `algosdk`, and the
//! documents linked at each test. None of these values came from this code.

use super::*;

/// BIP84/BIP86's test phrase (16 zero bytes of entropy).
const A: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
/// 32 zero bytes of entropy: Trezor's BIP39 vector, and the length `wallet new` makes.
const B: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon art";

fn get(id: &str, phrase: &str, i: u32) -> Account {
    derive(chain(id).unwrap(), phrase, i, None).unwrap()
}

fn key(a: &Account) -> &str {
    a.key.as_deref().map(String::as_str).unwrap_or_default()
}

/// (chain, account, address, key as bip_utils gives it: WIF for the Bitcoin family, hex for the rest, "" not checked).
const BIP_UTILS: &[(&str, &str, u32, &str, &str)] = &[
    ("A", "evm", 0, "0x9858EfFD232B4033E47d90003D41EC34EcaEda94", "0x1ab42cc412b618bdea3a599e3c9bae199ebf030895b039e9db1e30dafb12b727"),
    ("A", "evm", 1, "0x6Fac4D18c912343BF86fa7049364Dd4E424Ab9C0", "0x9a983cb3d832fbde5ab49d692b7a8bf5b5d232479c99333d0fc8e1d21f1b55b6"),
    ("A", "btc", 1, "bc1qnjg0jd8228aq7egyzacy8cys3knf9xvrerkf9g", "Kxpf5b8p3qX56DKEe5NqWbNUP9MnqoRFzZwHRtsFqhzuvUJsYZCy"),
    ("A", "btc-taproot", 1, "bc1p4qhjn9zdvkux4e44uhx8tc55attvtyu358kutcqkudyccelu0was9fqzwh", "L1jhNnZZAAAppoSYQuaAQEj935VpmishMomuWXgJ3Qy5HNqkhhus"),
    ("A", "ltc", 0, "ltc1qjmxnz78nmc8nq77wuxh25n2es7rzm5c2rkk4wh", "T5ZCYhLqXu6EJKk2nhjvwsaLH357CisixhLGWpKXEiqWTUtzte6o"),
    ("A", "ltc", 1, "ltc1qwlezpr3890hcp6vva9twqh27mr6edadreqvhnn", "T6LRyVtoN2JxywNyYXwk9KoMpWa34Fjino4upyy9RKs5QQmC8RSr"),
    ("A", "doge", 0, "DBus3bamQjgJULBJtYXpEzDWQRwF5iwxgC", "QPkeC1ZfHx3c9g7WTj9cQ8gnvk2iSAfAcbq1aVAWjNTwDAKfZUzx"),
    ("A", "doge", 1, "DAcDAtJRztxBHyA6D6h8du1HguyTR43Mas", "QP3j5SpiwZk9k8z9kaV2S6gbrVkoPaWyfW1Wy4x1WUQoyTab9VfH"),
    ("A", "bch", 0, "bitcoincash:qqyx49mu0kkn9ftfj6hje6g2wfer34yfnq5tahq3q6", "KxbEv3FeYig2afQp7QEA9R3gwqdTBFwAJJ6Ma7j1SkmZoxC9bAXZ"),
    ("A", "bch", 1, "bitcoincash:qp8sfdhgjlq68hlzka9lcsxtcnvuvnd0xqxugfzzc5", "L2pVLGemH51g7BCgofKYxKJJThh1GBbwfNMCje2WjDBQwRqaKau5"),
    ("A", "trx", 0, "TUEZSdKsoDHQMeZwihtdoBiN46zxhGWYdH", "b5a4cea271ff424d7c31dc12a3e43e401df7a40d7412a15750f3f0b6b5449a28"),
    ("A", "xrp", 0, "rHsMGQEkVNJmpGWs8XUBoTBiAAbwxZN5v3", "90802a50aa84efb6cdb225f17c27616ea94048c179142fecf03f4712a07ea7a4"),
    ("A", "atom", 0, "cosmos19rl4cm2hmr8afy4kldpxz3fka4jguq0auqdal4", "c4a48e2fce1481cd3294b4490f6678090ea98d3d0e5cd984558ab0968741b104"),
    ("A", "sol", 0, "HAgk14JpMQLgt6rVgv7cBQFJWFto5Dqxi472uT3DKpqk", ""),
    ("A", "sol", 1, "Hh8QwFUA6MtVu1qAoq12ucvFHNwCcVTV7hpWjeY1Hztb", ""),
    ("A", "xlm", 1, "GDVSYYTUAJ3ACHTPQNSTQBDQ4LDHQCMNY4FCEQH5TJUMSSLWQSTG42MV", ""),
    ("A", "near", 0, "5510e2b44cae6eb807e3e0e45d579dda058c274abcba15e5cb84636f5d1ee412", ""),
    ("A", "apt", 0, "0xeb663b681209e7087d681c5d3eed12aaa8e1915e7c87794542c3f96e94b3d3bf", "0xcc92c0eaf80206d817f150e21917f797e49cf644a33ac514de3c316baa2f1bf5"),
    ("A", "apt", 1, "0xf867372dfec13fb6c0740d4b574363685e10e6f243e9554ffa8f6e698e940efa", ""),
    ("A", "sui", 0, "0x5e93a736d04fbb25737aa40bee40171ef79f65fae833749e3c089fe7cc2161f1", ""),
    ("A", "sui", 1, "0x082d099250999ab8450a9ef3a962edf9e2449e1045be32ba5a0f2c6117ff7167", ""),
    ("A", "xtz", 0, "tz1VQA4RP4fLjEEMW2FR4pE9kAg5abb5h5GL", ""),
    ("A", "xtz", 1, "tz1gvekQVEwFFdxT2KrcY6kZgFK1qMN3mmWF", ""),
    ("A", "ada", 0, "addr1qy8ac7qqy0vtulyl7wntmsxc6wex80gvcyjy33qffrhm7sh927ysx5sftuw0dlft05dz3c7revpf7jx0xnlcjz3g69mq4afdhv", ""),
    ("A", "ada", 1, "addr1q9kjqjg3yfql7uspafzanp0xq4fvuqzgyewhqhcqnk94w4gk9jlajcx98yc9g8rxgw0zrdsprlkkjl4l2s9ls6hvxlsqj9j8fm", ""),
    ("A", "dot", 0, "13KVd4f2a4S5pLp4gTTFezyXdPWx27vQ9vS6xBXJ9yWVd7xo", "0x4ed8d4b17698ddeaa1f1559f152f87b5d472f725ca86d341bd0276f1b61197e2"),
    ("B", "evm", 0, "0xF278cF59F82eDcf871d630F28EcC8056f25C1cdb", "0x1053fae1b3ac64f178bcc21026fd06a3f4544ec2f35338b001f02d1d8efa3d5f"),
    ("B", "evm", 1, "0xf785bD075874b8423D3583728a981399f31e95aA", "0x0855b75d03a8830e390b5483d81694c9c7121d971e092145cf8b9c6fa3a5b373"),
    ("B", "btc", 0, "bc1qzmtrqsfuaf6l6kkcsseumq26ukaphfj9skkug6", "Kwej7t6aewN3Zur424Fqb2BN9eRiZ83pnA2LWJABcWDCWrtVPvZa"),
    ("B", "btc-taproot", 0, "bc1p68a8a3vuv2cxzs7e2gjc5v3qy3zdnfaxwftyqe9k9nquvm6r4w2ssldtzp", "KwkuH29aDSdcMoafd3oSSo9BanhFtWnoTAszM2DbsZtXr4rhFDnX"),
    ("B", "btc-taproot", 1, "bc1p0qhnlyxpg7wc5wz62ksn9d4vc7jmjqgshyx8ddndmjxzefyuwmeq5sf8qd", "Kxmjscyhzv1i34Fos4WdYzKBNbN1WksdtzJfit85n4sT6KxEKea2"),
    ("B", "ltc", 0, "ltc1qj0xmcw3ttxgsfhzzcft9ac9nwp8smzq778lu3c", "TBKLVh5eGEFa4j19b1KuLb7BHJBd4ML24J2BsEXJEjVUAKJZiNfx"),
    ("B", "doge", 0, "DL1DoPj4HvpnRT9n3YfCkhHXe5287wMyWD", "QSMmFVLHzpT2i4L8rUHZNZUyq2y9gLVbX2CtqTn3wqknJJwAJtRu"),
    ("B", "bch", 0, "bitcoincash:qzlpu4vqftmmufrt2zvh8v2l8kskjuwllcmx6mydzm", "Kz6aWPqZJa7s8N2mym7zGNQNLCLs25a379PM1SfJVLC2QVTrVZ4T"),
    ("B", "trx", 0, "TEfhiqsW1SdN44DeHrAWVmbyr8ZbvChrtS", "8ede55b42e315eb58ad4d98cbb3be223ae197708e015d8b635a47696f920c1a3"),
    ("B", "xrp", 0, "rKxpJQ6hLWYbo7p1oo7WHjrcrRFv1TUQeC", "b6f3c1aaf5c005a2838b864c73fb00de0432a1ebb8e1c0e696f95c11c0fc6457"),
    ("B", "atom", 0, "cosmos1r5v5srda7xfth3hn2s26txvrcrntldjumt8mhl", "8088c2ed2149c34f6d6533b774da4e1692eb5cb426fdbaef6898eeda489630b7"),
    ("B", "sol", 0, "3Cy3YNTFywCmxoxt8n7UH6hg6dLo5uACowX3CFceaSnx", ""),
    ("B", "sol", 1, "5frqxtii9LeGq2bz3dSNokvZcEooF483MzeU24JrhcTA", ""),
    ("B", "xlm", 0, "GB3TCCIC6KLYKM72PX7KA6RNYC2BHC7DQYDMEAAN7PDMUZQD7UKJGSSY", ""),
    ("B", "xlm", 1, "GBDJ5GGW764LWDTKNYZWXFLOTLCTIFWQDEV2HGPRSCAIPLVRK5SVDXQZ", ""),
    ("B", "near", 0, "5cd11aa446d8db56ace1bd3781673e351af6481b86c4660a8acd424973f9827b", ""),
    ("B", "apt", 0, "0x226b5b5c15d19946b1fd26c3e4ad36833fd8c9c11c612b1327e608f824a5f2d4", ""),
    ("B", "sui", 0, "0xf967e21c16a4757daafec13ee79c0dc5c5329199be5d70c86fd07b8e75db892c", ""),
    ("B", "xtz", 0, "tz1YegD188fgGzXotMUQMcM4UFCyNAvHtw6p", ""),
    ("B", "ada", 0, "addr1qyqt0pru382hy9vjlsxv3ye02z50sfvt8xunscg5pgden77z73dpdfng2ctw2ekqplqgrljelz7h4dneac27nn3qx3rqrhqvwd", ""),
    ("B", "ada", 1, "addr1q8xchm0g4la6hqfd9wq6vuuldx7l20az52t7lvgpgujr8pvwmpzru5kuf4mpmvtaf0hlsjtz7t4r2h7tj9v3c02dhljqvcak4k", ""),
];

#[test]
fn bip39_chains_match_bip_utils() {
    for &(p, id, i, addr, k) in BIP_UTILS {
        let a = get(id, if p == "A" { A } else { B }, i);
        assert_eq!(a.address, addr, "{id} {p} account {i}");
        if !k.is_empty() {
            assert_eq!(key(&a), k, "{id} {p} account {i} key");
        }
    }
}

/// The SLIP-10 chains' keys, against bip_utils' raw private keys for phrase A at account 0, in each chain's format.
#[test]
fn ed25519_keys() {
    let raw = |id: &str| hex::encode(slip10(&Mnemonic::parse(A).unwrap().to_seed(""), &chain(id).unwrap().path(0)).unwrap().to_bytes());
    assert_eq!(raw("sol"), "37df573b3ac4ad5b522e064e25b63ea16bcbe79d449e81a0268d1047948bb445");
    assert_eq!(raw("near"), "0c158d858a52316667d03d1d04aad51b3b542cd705215810629b78c501492fba");
    assert_eq!(raw("sui"), "8869cb07178bf67e08d7c4abdf45487dbf379c9a452fcec2836854bf4a3d29b0");
    assert_eq!(raw("xtz"), "c62dc125754854b804d4d40b3559bc239e5bacf0da85e2f25e9970b0be1f8705");
    // Phantom's keypair export: base58 of the seed and the public key.
    let sol = get("sol", A, 0);
    let pair = bs58::decode(key(&sol)).into_vec().unwrap();
    assert_eq!((hex::encode(&pair[..32]), bs58::encode(&pair[32..]).into_string()), (raw("sol"), sol.address));
    let near = get("near", A, 0);
    let pair = bs58::decode(key(&near).strip_prefix("ed25519:").unwrap()).into_vec().unwrap();
    assert_eq!((hex::encode(&pair[..32]), hex::encode(&pair[32..])), (raw("near"), near.address));
    // Sui's `suiprivkey`: bech32 of flag 0 (ed25519) and the seed.
    let (h, data) = bech32::decode(key(&get("sui", A, 0))).unwrap();
    assert_eq!((h.as_str(), hex::encode(&data)), ("suiprivkey", format!("00{}", raw("sui"))));
    // Tezos' `edsk` seed: base58check of its 4-byte prefix and the seed.
    let edsk = bs58::decode(key(&get("xtz", A, 0))).with_check(None).into_vec().unwrap();
    assert!(key(&get("xtz", A, 0)).starts_with("edsk"));
    assert_eq!((&edsk[..4], hex::encode(&edsk[4..])), (&[13u8, 15, 58, 7][..], raw("xtz")));
}

/// BIP84 and BIP86's own vectors (github.com/bitcoin/bips, bip-0084.mediawiki and bip-0086.mediawiki).
#[test]
fn bip84_and_bip86() {
    let a = get("btc", A, 0);
    assert_eq!((a.address.as_str(), key(&a), a.path.as_str()), ("bc1qcr8te4kr609gcawutmrza0j4xv80jy8z306fyu", "KyZpNDKnfs94vbrwhJneDi77V6jF64PWPF8x5cdJb8ifgg2DUc9d", "m/84'/0'/0'/0/0"));
    assert_eq!(get("btc-taproot", A, 0).address, "bc1p5cyxnuxmeuwuvkwfem96lqzszd02n6xdcjrs20cac6yqjjwudpxqkedrcr");
}

/// BIP39: Trezor's vector for 32 zero bytes, and what `wallet new` makes.
#[test]
fn bip39_phrases() {
    assert_eq!(Mnemonic::from_entropy(&[0; 32]).unwrap().to_string(), B);
    let (one, two) = (new_phrase(Seed::Bip39), new_phrase(Seed::Bip39));
    assert_eq!(one.split(' ').count(), 24);
    assert!(Mnemonic::parse_in_normalized(Language::English, &one).is_ok());
    assert_ne!(*one, *two);
}

/// SEP-0005's Test 1 (github.com/stellar/stellar-protocol, ecosystem/sep-0005.md).
#[test]
fn sep5() {
    let p = "illness spike retreat truth genius clock brain pass fit cave bargain toe";
    let a = get("xlm", p, 0);
    assert_eq!((a.address.as_str(), key(&a)), ("GDRXE2BQUC3AZNPVFSCEZ76NJ3WWL25FYFK6RGZGIEKWE4SOOHSUJUJ6", "SBGWSG6BTNCKCOB3DIFBGCVMUPQFYPA2G4O34RMTB343OYPXU5DJDVMN"));
    let a = get("xlm", p, 2);
    assert_eq!((a.address.as_str(), key(&a)), ("GAY5PRAHJ2HIYBYCLZXTHID6SPVELOOYH2LBPH3LD4RUMXUW3DOYTLXW", "SDAILLEZCSA67DUEP3XUPZJ7NYG7KGVRM46XA7K5QWWUIGADUZCZWTJP"));
}

/// SLIP-10's ed25519 test vector 1 (github.com/satoshilabs/slips, slip-0010.md).
#[test]
fn slip10_vector() {
    let k = slip10(&hex::decode("000102030405060708090a0b0c0d0e0f").unwrap(), "m/0'/1'/2'/2'").unwrap();
    assert_eq!(hex::encode(k.to_bytes()), "30d1dc7e5fc04c31219ab25a27ae00b50f6fd66622f6e9c913253d6511d1e662");
    assert_eq!(hex::encode(k.verifying_key().to_bytes()), "8abae2d66361c879b900d204ad2cc4984fa2aa344dd7ddc46007329ac76c429c");
}

/// CashAddr's spec (github.com/bitcoincashorg/bitcoincash.org, spec/cashaddr.md) and rusty-kaspa's address tests
/// (crypto/addresses/src/lib.rs) and HD wallet test (wallet/keys/src/derivation/gen1/hd.rs, `hd_wallet_gen1`).
#[test]
fn cashaddr_and_kaspa() {
    let legacy = bs58::decode("1BpEi6DfDAUFd7GtittLSdBeYJvcoaVggu").with_check(None).into_vec().unwrap();
    assert_eq!(cashaddr("bitcoincash", &[&[0][..], &legacy[1..]].concat()), "bitcoincash:qpm2qsznhks23z7629mms6s4cwef74vcwvy22gdx6a");
    assert_eq!(cashaddr("kaspa", &[0; 33]), "kaspa:qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqkx9awp4e");
    let k = hex::decode("5fff3c4da18f45adcdd499e44611e9fff148ba69db3c4ea2ddd955fc46a59522").unwrap();
    assert_eq!(cashaddr("kaspa", &[&[0][..], &k].concat()), "kaspa:qp0l70zd5x85ttwd6jv7g3s3a8llzj96d8dncn4zmhv4tlzx5k2jyqh70xmfj");
    // Its master key is a BIP32 key with Kaspa's version bytes: swap in xprv's to read it here.
    let mut raw = bs58::decode("kprv5y2qurMHCsXYrNfU3GCihuwG3vMqFji7PZXajMEqyBkNh9UZUJgoHYBLTKu1eM4MvUtomcXPQ3Sw9HZ5ebbM4byoUciHo1zrPJBQfqpLorQ").with_check(None).into_vec().unwrap();
    raw[..4].copy_from_slice(&[0x04, 0x88, 0xad, 0xe4]);
    let mut x: bip32::XPrv = bs58::encode(&raw).with_check().into_string().parse().unwrap();
    for c in ["44'", "111111'", "0'", "0"] {
        x = x.derive_child(c.parse().unwrap()).unwrap();
    }
    for (i, want) in [(0, "kaspa:qz7ulu4c25dh7fzec9zjyrmlhnkzrg4wmf89q7gzr3gfrsj3uz6xjellj43pf"), (1, "kaspa:qzn3qjzf2nzyd3zj303nk4sgv0aae42v3ufutk5xsxckfels57dxjjed4qvlx")] {
        assert_eq!(secp("kas", &x.derive_child(bip32::ChildNumber::new(i, false).unwrap()).unwrap(), None).unwrap().address, want);
    }
    // And from a phrase: bip_utils' BIP32 key at m/44'/111111'/0'/0/0 for phrase A, x coordinate and secret.
    let a = get("kas", A, 0);
    assert_eq!(a.address, cashaddr("kaspa", &[&[0][..], &hex::decode("1bacea84ca721c95d67ecace19bc499a77c03726bc8739af637bcd89abaaf058").unwrap()].concat()));
    assert_eq!(key(&a), "24cd8d2875e8e17e4f88fbc554834a89b7b3e0c6f9d84fae36883604359ba440");
}

/// Substrate's dev phrase, whose root key `subkey inspect` shows as 0x46ebddef… (5DfhGy… on the generic prefix).
#[test]
fn polkadot_dev_phrase() {
    let a = get("dot", "bottom drive obey lake curtain smoke basket hold race lonely fit walk", 0);
    assert_eq!(a.address, "12bzRJfh7arnnfPPUZHeJUaE62QLEwhK48QnH9LXeK2m1iZU");
    assert_eq!(hex::encode(&bs58::decode(&a.address).into_vec().unwrap()[1..33]), "46ebddef8cd9bb167dc30878d7113b7e168e6f0646beffd77d69d39bad76b47a");
}

/// Trezor's BIP39 vector for 0x7f… entropy (24 words), as bip_utils' Substrate seed and Polkadot address give it.
#[test]
fn polkadot_24_words() {
    let p = "legal winner thank year wave sausage worth useful legal winner thank year wave sausage worth useful legal winner thank year wave sausage worth title";
    let a = get("dot", p, 0);
    assert_eq!((a.address.as_str(), key(&a)), ("12sHABCvJYb3Bk8YJKV7v1hqA4PzwFtx89HmTEf7fSrr3dYR", "0xf02cdc109954e34cd3f0c60fdb0c97ffb3a934ad1cc9a4df87b8417024b8bdbe"));
}

/// A phrase from `@ton/crypto`'s mnemonicNew, and its addresses from `@ton/ton`'s WalletContractV5R1 and V4.
#[test]
fn ton_vectors() {
    let p = "join grit hawk label equal bleak whale crowd pony sport coast inflict mansion decade green member height pole balance resist dwarf flash smoke rural";
    assert!(ton_basic(&ton_entropy(p)), "mnemonicValidate takes it");
    assert_eq!(hex::encode(ton_key(&ton_words(p).unwrap()).verifying_key().to_bytes()), "a6a47af79ee38be4236e69f4087fb35063549ad3ab493469c2a9cc7f11e3ee43");
    let a = get("ton", p, 0);
    assert_eq!(a.address, "UQCkqfxT6GaNdoCN36OfZgbozjrLEBaYxY_-NMwOZeEbPFh1");
    assert_eq!(a.also, Some(("Wallet address (v4R2)", "UQAhEOI1bhAwkr-LV1nJf3pfifWSGwprDVnGMnwDKKFTfbmD".into())));
    // As @ton/crypto reads it: any case and spacing, but 24 known words that pass its check.
    assert_eq!(get("ton", &format!("  {}\n", p.to_uppercase().replace(' ', "  ")), 0).address, a.address);
    assert!(derive(chain("ton").unwrap(), A, 0, None).is_err());
    assert!(derive(chain("ton").unwrap(), &p.replace("join", "xyzzy"), 0, None).is_err());
    let made = new_phrase(Seed::Ton);
    assert_eq!(made.split(' ').count(), 24);
    assert!(ton_basic(&ton_entropy(&made)));
}

/// `algosdk`'s mnemonicFromSeed and mnemonicToSecretKey.
#[test]
fn algorand_vectors() {
    for (seed, phrase, addr) in [
        ([0u8; 32], "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon invest", "HNVCPPGOW2SC2YVDVDICU3YNONSTEFLXDXREHJR2YBEKDC2Z3IUZSC6YGI"),
        (
            std::array::from_fn(|i| i as u8 + 1),
            "dizzy army link gate asthma dragon expect arch pave deal always baby category age post bid actual good minimum script demand shy abstract ability move",
            "PG2VMLUP4ZKPSQDYWEJORKMLU6IB7BJ242K35V7A4OIQXLIESZSCUKNU44",
        ),
    ] {
        assert_eq!(*algo_phrase(&seed), phrase);
        assert_eq!(*algo_seed(phrase).unwrap(), seed);
        assert_eq!(get("algo", phrase, 0).address, addr);
    }
    assert!(algo_seed(&B.replace("art", "zoo")).is_err());
    let zeros = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon invest";
    assert_eq!(get("algo", &zeros.to_uppercase().replace(' ', "   "), 0).address, "HNVCPPGOW2SC2YVDVDICU3YNONSTEFLXDXREHJR2YBEKDC2Z3IUZSC6YGI");
    // Word 24 with bits past the seed set decodes to the same seed, but algosdk refuses it.
    let w = Language::English.word_list()[8];
    assert!(algo_seed(&zeros.replace("abandon invest", &format!("{w} invest"))).is_err());
    let made = new_phrase(Seed::Algo);
    assert_eq!(algo_phrase(&algo_seed(&made).unwrap()), made);
}

/// One BIP39 phrase is a wallet on every BIP39 chain; TON's and Algorand's are their own.
#[test]
fn phrase_kinds() {
    assert!(derive(chain("algo").unwrap(), B, 0, None).is_err());
    assert!(derive(chain("evm").unwrap(), "join grit hawk", 0, None).is_err());
    assert_eq!(derive(chain("atom").unwrap(), A, 0, Some("osmo")).unwrap().address, {
        let (_, data) = bech32::decode("cosmos19rl4cm2hmr8afy4kldpxz3fka4jguq0auqdal4").unwrap();
        bech32::encode::<bech32::Bech32>(bech32::Hrp::parse("osmo").unwrap(), &data).unwrap()
    });
    assert!(CHAINS.iter().all(|c| chain(c.id).is_ok()) && chain("xmr").is_err());
    // Injective's inj is coin type 60 with Ethereum's addresses: this key isn't its wallet there.
    assert!(check(chain("atom").unwrap(), 1, Some("inj")).is_err() && check(chain("atom").unwrap(), 1, Some("osmo")).is_ok());
    assert!(check(chain("trx").unwrap(), 2, None).is_err() && check(chain("evm").unwrap(), 2, None).is_ok());
    // Wallets take a phrase in any case and spacing.
    assert_eq!(derive(chain("evm").unwrap(), &format!("  {}\n", A.to_uppercase()), 0, None).unwrap().address, derive(chain("evm").unwrap(), A, 0, None).unwrap().address);
}
