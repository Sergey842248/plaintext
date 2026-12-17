//! Crypto wallets made inside this process and saved straight into a vault (DESIGN "Crypto wallets"). `make` is the
//! only way in: it returns addresses and a `pt://` reference, never the phrase or a key, so neither the CLI nor MCP
//! has a secret to print.

use bip39::{Language, Mnemonic};
use plaintext_client::plaintext_core::api::{Changes, Contents, Hex};
use plaintext_client::plaintext_core::crypto::{random, sha256};
use plaintext_client::plaintext_core::item::{Field, template};
use plaintext_client::plaintext_core::new_item_id;
use plaintext_client::{import, now, now_ms};
use zeroize::Zeroizing;

use crate::state::{self, Res, S};

/// How a chain's wallets turn a phrase into keys.
#[derive(Clone, Copy, PartialEq)]
enum Seed {
    /// A BIP39 phrase, so it's a wallet on every chain of this kind.
    Bip39,
    /// TON's own 24 words.
    Ton,
    /// Algorand's own 25 words.
    Algo,
}

pub struct Chain {
    pub id: &'static str,
    pub name: &'static str,
    /// `{i}` is the account; without it, a phrase has one account here.
    pub path: &'static str,
    seed: Seed,
}

impl Chain {
    pub fn path(&self, i: u32) -> String {
        self.path.replace("{i}", &i.to_string())
    }
}

const fn c(id: &'static str, name: &'static str, path: &'static str, seed: Seed) -> Chain {
    Chain { id, name, path, seed }
}

/// Every chain, as DESIGN "Crypto wallets" lists them.
pub const CHAINS: &[Chain] = &[
    c("evm", "Ethereum and every EVM chain", "m/44'/60'/0'/0/{i}", Seed::Bip39),
    c("btc", "Bitcoin (native SegWit)", "m/84'/0'/0'/0/{i}", Seed::Bip39),
    c("btc-taproot", "Bitcoin (Taproot)", "m/86'/0'/0'/0/{i}", Seed::Bip39),
    c("ltc", "Litecoin", "m/84'/2'/0'/0/{i}", Seed::Bip39),
    c("doge", "Dogecoin", "m/44'/3'/0'/0/{i}", Seed::Bip39),
    c("bch", "Bitcoin Cash", "m/44'/145'/0'/0/{i}", Seed::Bip39),
    // Tron, XRP and Cosmos wallets disagree on where account N goes (address index or account), so one account here.
    c("trx", "Tron", "m/44'/195'/0'/0/0", Seed::Bip39),
    c("xrp", "XRP Ledger", "m/44'/144'/0'/0/0", Seed::Bip39),
    c("atom", "Cosmos", "m/44'/118'/0'/0/0", Seed::Bip39),
    c("kas", "Kaspa", "m/44'/111111'/0'/0/{i}", Seed::Bip39),
    c("sol", "Solana", "m/44'/501'/{i}'/0'", Seed::Bip39),
    c("xlm", "Stellar", "m/44'/148'/{i}'", Seed::Bip39),
    c("near", "NEAR", "m/44'/397'/0'", Seed::Bip39),
    c("apt", "Aptos", "m/44'/637'/{i}'/0'/0'", Seed::Bip39),
    c("sui", "Sui", "m/44'/784'/{i}'/0'/0'", Seed::Bip39),
    c("xtz", "Tezos", "m/44'/1729'/{i}'/0'", Seed::Bip39),
    c("dot", "Polkadot", "Substrate root key (sr25519)", Seed::Bip39),
    c("ada", "Cardano", "m/1852'/1815'/{i}'/0/0", Seed::Bip39),
    c("ton", "TON", "TON's own phrase, wallet W5", Seed::Ton),
    c("algo", "Algorand", "Algorand's own phrase", Seed::Algo),
];

pub fn chain(id: &str) -> Res<&'static Chain> {
    let id = id.trim().to_lowercase();
    CHAINS.iter().find(|c| c.id == id).ok_or_else(|| format!("no chain {id}; `plaintext wallet chains` lists them").into())
}

/// One account of a wallet: what may be shown, and its key.
pub struct Account {
    pub address: String,
    pub path: String,
    /// Another address of the same key worth keeping (TON's older wallet contract).
    pub also: Option<(&'static str, String)>,
    key: Option<Zeroizing<String>>,
}

/// What `make` returns: nothing secret.
pub struct Made {
    pub title: String,
    pub vault: String,
    pub reference: String,
    pub chain: &'static Chain,
    pub accounts: Vec<(String, String)>,
    pub also: Option<(&'static str, String)>,
    /// Whether it has a `Private key` field (wallets of some chains import only the phrase).
    pub has_key: bool,
}

/// The address prefixes `--prefix` takes: chains on Cosmos' coin type 118 with plain secp256k1 keys (cosmos/chain-registry),
/// so the phrase imported into their wallets shows the same address.
pub const COSMOS_PREFIXES: &[&str] = &["cosmos", "osmo", "celestia", "juno", "stars", "akash", "neutron", "dydx", "noble", "axelar"];

/// What `wallet new` and `create_wallet` refuse before any secret exists (and `wallet address` too).
fn check(chain: &Chain, count: u32, prefix: Option<&str>) -> Res<()> {
    if !(1..=100).contains(&count) {
        return Err("count is 1 to 100".into());
    }
    if count > 1 && !chain.path.contains("{i}") {
        return Err(format!("{} wallets here have one account per recovery phrase: make another wallet for another address", chain.name).into());
    }
    match prefix {
        Some(_) if chain.id != "atom" => Err("a prefix is only for Cosmos (--chain atom)".into()),
        Some(p) if !COSMOS_PREFIXES.contains(&p) => Err(format!("--prefix is one of {}", COSMOS_PREFIXES.join(", ")).into()),
        Some(_) => Ok(()),
        None => Ok(()),
    }
}

/// Make a wallet for `chain` with `count` accounts and save it in `vault` (the default vault without one). Every
/// secret stays in this function.
pub fn make(s: &mut S, chain: &'static Chain, vault: Option<Hex>, title: Option<&str>, purpose: Option<&str>, count: u32, prefix: Option<&str>) -> Res<Made> {
    let vid = match vault {
        Some(v) => v,
        None => s.default_vault()?,
    };
    s.need(&vid, Contents::Names, Changes::Add)?;
    // With names only, text it chose could be lined up with values it can't see (as `create_item`'s notes).
    if purpose.is_some_and(|p| !p.is_empty()) && s.policy(&vid).contents == Contents::Names {
        return Err(format!("{} sees names only in {}: leave out the purpose", s.username(), s.vaults[&vid].meta.name).into());
    }
    check(chain, count, prefix)?;
    for (k, v) in [("title", title), ("purpose", purpose)] {
        if v.is_some_and(|t| t.chars().any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))) {
            return Err(format!("a {k} is one line, without control characters").into());
        }
    }
    let base = match title.map(str::trim) {
        Some("") => return Err("a title can't be empty".into()),
        Some(t) => t.to_string(),
        None => format!("{} wallet ({})", short_name(chain), import::days_to_date((now() / 86400) as i64)),
    };
    // Everything that can be refused before there's a secret is checked above.
    let phrase = new_phrase(chain.seed);
    let accounts = (0..count).map(|i| derive(chain, &phrase, i, prefix)).collect::<Res<Vec<_>>>()?;

    let mut item = template("crypto_wallet");
    let fields = &mut item.sections[0].fields;
    // The template's wallet password is for wallets that ask for one: these have none.
    fields.retain(|f| f.label != "Password");
    let set = |fields: &mut Vec<Field>, label: &str, kind: &str, value: &str| match fields.iter_mut().find(|f| f.label == label) {
        Some(f) => f.value = value.into(),
        None => fields.push(Field { label: label.into(), kind: kind.into(), value: value.into(), ..Default::default() }),
    };
    set(fields, "Recovery phrase", "concealed", &phrase);
    set(fields, "Chain", "text", chain.id);
    for (n, a) in accounts.iter().enumerate() {
        let num = if n == 0 { String::new() } else { format!(" {}", n + 1) };
        set(fields, &format!("Wallet address{num}"), "text", &a.address);
        set(fields, &format!("Derivation path{num}"), "text", &a.path);
        if let Some(k) = &a.key {
            set(fields, &format!("Private key{num}"), "concealed", k);
        }
    }
    if let Some((label, v)) = &accounts[0].also {
        set(fields, label, "text", v);
    }
    if let Some(p) = purpose.map(str::trim).filter(|p| !p.is_empty()) {
        set(fields, "Purpose", "text", p);
    }
    // A title of its own in the vault, so the reference printed finds exactly this item: as `Session::find_in` matches
    // (lower case, or an id it begins), among all the vault's items, also those outside an agent's tags (it learns
    // only that some item has that title).
    let taken = |t: &str| {
        let t = t.to_lowercase();
        s.vaults[&vid].items().any(|(id, i)| !i.is_trashed() && (i.title.to_lowercase() == t || id.to_string().starts_with(&t)))
    };
    let mut title = base.clone();
    for n in 2.. {
        if !taken(&title) {
            break;
        }
        title = format!("{base} {n}");
    }
    (item.title, item.created, item.updated) = (title.clone(), now_ms(), now_ms());
    s.within_tags(&vid, &mut item);
    let iid = new_item_id();
    if let Err(e) = s.put_item(&vid, iid, item) {
        // Take a refused item back out, or a retry would queue it twice (as `create_item` does).
        if let Some(v) = s.vaults.get_mut(&vid)
            && v.get(&iid).is_some()
        {
            v.delete(iid);
        }
        return Err(e.into());
    }
    state::save(s)?;
    let vault = s.vaults[&vid].meta.name.clone();
    Ok(Made {
        reference: format!("pt://{vault}/{title}"),
        title,
        vault,
        chain,
        has_key: accounts[0].key.is_some(),
        also: accounts[0].also.clone(),
        accounts: accounts.into_iter().map(|a| (a.address, a.path)).collect(),
    })
}

#[derive(clap::Subcommand)]
pub enum Cmd {
    /// Make a wallet and save it in a vault. Prints its addresses and where it's saved, never the recovery phrase or a
    /// key: read those with `plaintext get` (or hand them to a command with `plaintext run`)
    New {
        /// Which chain: `plaintext wallet chains` lists them (evm is one key for every EVM chain)
        #[arg(long)]
        chain: String,
        #[arg(long)]
        vault: Option<String>,
        /// Defaults to "<chain> wallet (<date>)"
        #[arg(long)]
        title: Option<String>,
        /// What it's for, kept with it
        #[arg(long)]
        purpose: Option<String>,
        /// Addresses (accounts of the same recovery phrase) to keep
        #[arg(long, default_value_t = 1)]
        count: u32,
        /// Cosmos only: the address prefix of another chain on coin type 118 (osmo, celestia…; `wallet chains` lists them)
        #[arg(long)]
        prefix: Option<String>,
    },
    /// The chains wallets can be made for
    Chains,
    /// A saved wallet's addresses, worked out again from its recovery phrase; with --chain, on another chain the
    /// phrase works on (a BIP39 phrase works on all but TON and Algorand)
    Address {
        item: String,
        #[arg(long)]
        chain: Option<String>,
        #[arg(long)]
        vault: Option<String>,
        #[arg(long, default_value_t = 1)]
        count: u32,
        #[arg(long)]
        prefix: Option<String>,
    },
}

fn say(s: &str) {
    if std::io::IsTerminal::is_terminal(&std::io::stdout()) { println!("{}", crate::clean(s)) } else { println!("{s}") }
}

pub fn run(cmd: Cmd) -> Res<()> {
    match cmd {
        Cmd::New { chain: id, vault, title, purpose, count, prefix } => {
            let chain = chain(&id)?;
            let mut s = state::open()?;
            let vid = vault.as_deref().map(|v| s.vault(v)).transpose()?;
            let m = make(&mut s, chain, vid, title.as_deref(), purpose.as_deref(), count, prefix.as_deref())?;
            say(&format!("Made {} in {}.", m.title, m.vault));
            for (addr, path) in &m.accounts {
                say(&format!("  {addr}  ({path})"));
            }
            if let Some((label, a)) = &m.also {
                say(&format!("  {a}  ({label})"));
            }
            let key = if m.has_key { format!(" and {}/Private key", m.reference) } else { String::new() };
            say(&format!("Its recovery phrase is {}/Recovery phrase{key}: `plaintext run` hands them to a command, `plaintext read` shows them.", m.reference));
        }
        Cmd::Chains => {
            for c in CHAINS {
                say(&format!("{:<12} {:<30} {}", c.id, c.name, c.path(0)));
            }
            say(&format!("--prefix (atom): {}", COSMOS_PREFIXES.join(", ")));
        }
        Cmd::Address { item, chain, vault, count, prefix } => {
            let s = state::open()?;
            let vid = vault.as_deref().map(|v| s.vault(v)).transpose()?;
            let (_, out) = addresses(&s, &item, vid.as_ref(), chain.as_deref(), count, prefix.as_deref())?;
            for (addr, path) in out {
                say(&format!("{addr}  ({path})"));
            }
        }
    }
    Ok(())
}

/// The name in a default title: "Ethereum", not "Ethereum and every EVM chain".
fn short_name(chain: &Chain) -> &str {
    if chain.id == "evm" { "EVM" } else { chain.name }
}

/// A saved wallet's addresses on `chain` (its own chain without one), worked out from its phrase.
pub fn addresses(s: &S, item: &str, vault: Option<&Hex>, chain_id: Option<&str>, count: u32, prefix: Option<&str>) -> Res<(&'static Chain, Vec<(String, String)>)> {
    let (vid, _, it) = s.one(item, vault)?;
    s.need(&vid, Contents::Use, Changes::None)?;
    let phrase = Zeroizing::new(it.field("Recovery phrase").filter(|p| !p.is_empty()).ok_or("that item has no recovery phrase")?.to_string());
    let own = it.field("Chain").and_then(|c| chain(c).ok());
    let chain = match (chain_id, own) {
        (Some(c), _) => chain(c)?,
        (None, Some(c)) => c,
        (None, None) => return Err("that item doesn't say its chain: pass --chain".into()),
    };
    if own.is_some_and(|o| o.seed != chain.seed) || (own.is_none() && chain.seed != Seed::Bip39) {
        return Err(format!("that phrase isn't a {} phrase", chain.name).into());
    }
    check(chain, count, prefix)?;
    // A Cosmos wallet keeps the prefix it was made with (bech32's separator is the last 1).
    let saved = it.field("Wallet address").and_then(|a| a.rsplit_once('1')).map(|(hrp, _)| hrp.to_string());
    let prefix = prefix.map(String::from).or(saved.filter(|_| own.is_some_and(|o| o.id == "atom") && chain.id == "atom"));
    let out = (0..count).map(|i| derive(chain, &phrase, i, prefix.as_deref()).map(|a| (a.address, a.path))).collect::<Res<_>>()?;
    Ok((chain, out))
}

// ----- Phrases -----

fn new_phrase(seed: Seed) -> Zeroizing<String> {
    match seed {
        Seed::Bip39 => {
            let entropy = Zeroizing::new(random::<32>());
            Zeroizing::new(Mnemonic::from_entropy(&*entropy).expect("32 bytes is a valid length").to_string())
        }
        Seed::Ton => loop {
            // 11 bits of a random u16 each: 2048 divides 65536, so every word is as likely.
            let r = Zeroizing::new(random::<48>());
            let words = Language::English.word_list();
            let phrase = Zeroizing::new(r.chunks(2).map(|b| words[(u16::from_be_bytes([b[0], b[1]]) & 0x7ff) as usize]).collect::<Vec<_>>().join(" "));
            // TON's wallets take only phrases whose "basic seed" check passes (one in 256).
            if ton_basic(&ton_entropy(&phrase)) {
                break phrase;
            }
        },
        Seed::Algo => algo_phrase(&Zeroizing::new(random::<32>())),
    }
}

/// A TON phrase as `@ton/crypto` takes it (words trimmed, lower case, one space apart), if its mnemonicValidate would.
fn ton_words(phrase: &str) -> Res<Zeroizing<String>> {
    let words = Zeroizing::new(phrase.split_whitespace().map(str::to_lowercase).collect::<Vec<_>>());
    let joined = Zeroizing::new(words.join(" "));
    if words.len() != 24 || words.iter().any(|w| Language::English.find_word(w).is_none()) || !ton_basic(&ton_entropy(&joined)) {
        return Err("that isn't a TON recovery phrase".into());
    }
    Ok(joined)
}

/// `@ton/crypto`'s mnemonicToEntropy, without a password.
fn ton_entropy(phrase: &str) -> Zeroizing<[u8; 64]> {
    use hmac::{Hmac, KeyInit, Mac};
    let mut m = Hmac::<sha2::Sha512>::new_from_slice(phrase.as_bytes()).expect("HMAC takes any key");
    m.update(b"");
    Zeroizing::new(m.finalize().into_bytes().into())
}

fn ton_basic(entropy: &[u8; 64]) -> bool {
    let mut out = Zeroizing::new([0u8; 64]);
    pbkdf2::pbkdf2_hmac::<sha2::Sha512>(entropy, b"TON seed version", 100_000 / 256, &mut *out);
    out[0] == 0
}

/// Algorand's 25 words: the seed in 11-bit groups, least significant first, then a checksum word.
fn algo_phrase(seed: &[u8; 32]) -> Zeroizing<String> {
    let words = Language::English.word_list();
    let mut idx = Zeroizing::new(elevens(seed));
    idx.push(elevens(&sha512_256(seed)[..2])[0]);
    Zeroizing::new(idx.iter().map(|&i| words[i as usize]).collect::<Vec<_>>().join(" "))
}

fn elevens(bytes: &[u8]) -> Vec<u16> {
    let (mut out, mut acc, mut n) = (vec![], 0u32, 0);
    for &b in bytes {
        acc |= (b as u32) << n;
        n += 8;
        if n >= 11 {
            out.push((acc & 0x7ff) as u16);
            (acc, n) = (acc >> 11, n - 11);
        }
    }
    if n > 0 {
        out.push(acc as u16);
    }
    out
}

fn algo_seed(phrase: &str) -> Res<Zeroizing<[u8; 32]>> {
    let bad = || -> Box<dyn std::error::Error> { "that isn't an Algorand recovery phrase".into() };
    let words = Zeroizing::new(phrase.split_whitespace().map(str::to_lowercase).collect::<Vec<_>>());
    let idx = Zeroizing::new(words.iter().map(|w| Language::English.find_word(w).ok_or_else(bad)).collect::<Res<Vec<u16>>>()?);
    if idx.len() != 25 {
        return Err(bad());
    }
    let (mut bytes, mut acc, mut n) = (Zeroizing::new(Vec::with_capacity(33)), 0u32, 0);
    for &i in &idx[..24] {
        acc |= (i as u32) << n;
        n += 11;
        while n >= 8 {
            bytes.push(acc as u8);
            (acc, n) = (acc >> 8, n - 8);
        }
    }
    let mut seed = Zeroizing::new([0u8; 32]);
    seed.copy_from_slice(&bytes[..32]);
    // The whole phrase again: that checks the checksum word, and that word 24's top bits (past the seed) are zero.
    if *algo_phrase(&seed) != *Zeroizing::new(words.join(" ")) {
        return Err(bad());
    }
    Ok(seed)
}

// ----- Keys and addresses -----

/// Account `i` of `chain` from `phrase`.
fn derive(chain: &Chain, phrase: &str, i: u32, prefix: Option<&str>) -> Res<Account> {
    let path = chain.path(i);
    let mut a = match chain.seed {
        Seed::Ton => ton(&ton_key(&ton_words(phrase)?)),
        Seed::Algo => algo(&*algo_seed(phrase)?),
        Seed::Bip39 => {
            // As wallets read it: any case and spacing.
            let words = Zeroizing::new(phrase.split_whitespace().map(str::to_lowercase).collect::<Vec<_>>());
            let m = Mnemonic::parse_in_normalized(Language::English, &Zeroizing::new(words.join(" "))).map_err(|_| "that isn't a BIP39 recovery phrase")?;
            let seed = Zeroizing::new(m.to_seed(""));
            match chain.id {
                "dot" => polkadot(&Zeroizing::new(m.to_entropy())),
                "ada" => cardano(&Zeroizing::new(m.to_entropy()), i),
                "sol" | "xlm" | "near" | "apt" | "sui" | "xtz" => ed25519(chain.id, &slip10(&*seed, &path)?)?,
                _ => secp(chain.id, &bip32::XPrv::derive_from_path(&*seed, &path.parse()?)?, prefix)?,
            }
        }
    };
    a.path = path;
    Ok(a)
}

fn account(address: String, key: Option<Zeroizing<String>>) -> Account {
    Account { address, path: String::new(), also: None, key }
}

fn keccak(b: &[u8]) -> [u8; 32] {
    use sha3::Digest;
    sha3::Keccak256::digest(b).into()
}

fn hash160(b: &[u8]) -> [u8; 20] {
    use ripemd::Digest;
    ripemd::Ripemd160::digest(sha256(b)).into()
}

/// BLAKE2b with an `O`-byte output (digest_length `O`, as Blake2bVar gave).
fn blake2b<O>(parts: &[&[u8]]) -> blake2::digest::Output<blake2::Blake2b<O>>
where
    O: blake2::digest::array::ArraySize + blake2::digest::typenum::IsLessOrEqual<blake2::digest::consts::U64, Output = blake2::digest::typenum::True>,
{
    use blake2::Digest;
    let mut h = blake2::Blake2b::<O>::new();
    parts.iter().for_each(|p| h.update(p));
    h.finalize()
}

fn sha512_256(b: &[u8]) -> [u8; 32] {
    use sha2::Digest;
    sha2::Sha512_256::digest(b).into()
}

fn b58check(parts: &[&[u8]]) -> String {
    bs58::encode(&*Zeroizing::new(parts.concat())).with_check().into_string()
}

fn hrp(s: &str) -> Res<bech32::Hrp> {
    Ok(bech32::Hrp::parse(s).map_err(|_| format!("{s:?} isn't a bech32 prefix"))?)
}

/// The secp256k1 chains, from the BIP32 key at the account's path.
fn secp(id: &str, x: &bip32::XPrv, prefix: Option<&str>) -> Res<Account> {
    let sk = Zeroizing::new(<[u8; 32]>::from(x.private_key().to_bytes()));
    let pk: [u8; 33] = x.public_key().to_bytes();
    let wif = |version: u8| Some(Zeroizing::new(b58check(&[&[version], &*sk, &[1]])));
    let hex_key = |pre: &str| Some(Zeroizing::new(format!("{pre}{}", hex::encode(&sk[..]))));
    let full = || -> [u8; 64] {
        let p = x.private_key().verifying_key().to_sec1_point(false);
        p.as_bytes()[1..].try_into().expect("an uncompressed point is 65 bytes")
    };
    use bech32::segwit::{VERSION_0, VERSION_1};
    Ok(match id {
        "evm" => account(eip55(&keccak(&full())[12..]), hex_key("0x")),
        "btc" => account(bech32::segwit::encode(hrp("bc")?, VERSION_0, &hash160(&pk))?, wif(0x80)),
        "btc-taproot" => account(bech32::segwit::encode(hrp("bc")?, VERSION_1, &taproot(&pk)?)?, wif(0x80)),
        "ltc" => account(bech32::segwit::encode(hrp("ltc")?, VERSION_0, &hash160(&pk))?, wif(0xb0)),
        "doge" => account(b58check(&[&[0x1e], &hash160(&pk)]), wif(0x9e)),
        "bch" => account(cashaddr("bitcoincash", &[&[0x00][..], &hash160(&pk)].concat()), wif(0x80)),
        "trx" => account(b58check(&[&[0x41], &keccak(&full())[12..]]), hex_key("")),
        "xrp" => account(bs58::encode([&[0u8][..], &hash160(&pk)].concat()).with_alphabet(bs58::Alphabet::RIPPLE).with_check().into_string(), hex_key("")),
        "atom" => account(bech32::encode::<bech32::Bech32>(hrp(prefix.unwrap_or("cosmos"))?, &hash160(&pk))?, hex_key("")),
        // Kaspa's Schnorr addresses: the key's x coordinate, as is (no tweak).
        "kas" => account(cashaddr("kaspa", &[&[0x00][..], &pk[1..]].concat()), hex_key("")),
        _ => unreachable!("every secp256k1 chain is above"),
    })
}

/// EIP-55: a hex letter is upper case where the Keccak hash of the lower-case address has a nibble of 8 or more.
fn eip55(addr: &[u8]) -> String {
    let lower = hex::encode(addr);
    let h = keccak(lower.as_bytes());
    let mixed: String = lower.chars().enumerate().map(|(i, c)| if (h[i / 2] >> (4 * (1 - i % 2))) & 0xf >= 8 { c.to_ascii_uppercase() } else { c }).collect();
    format!("0x{mixed}")
}

/// BIP86's output key: the internal key tweaked by its own TapTweak hash (BIP341), x coordinate only.
fn taproot(pk: &[u8; 33]) -> Res<[u8; 32]> {
    use k256::elliptic_curve::point::AffineCoordinates;
    use k256::elliptic_curve::{PrimeField, sec1::FromSec1Point};
    let x: [u8; 32] = pk[1..].try_into().expect("33 bytes");
    // The internal key with an even y, as BIP340 lifts an x coordinate.
    let even = k256::AffinePoint::from_sec1_point(&k256::Sec1Point::from_bytes([&[2u8][..], &x].concat()).map_err(|_| "bad point")?).into_option().ok_or("bad point")?;
    let tag = sha256(b"TapTweak");
    let t = k256::Scalar::from_repr(sha256(&[&tag[..], &tag, &x].concat()).into()).into_option().ok_or("tweak out of range")?;
    let q = (k256::ProjectivePoint::from(even) + k256::ProjectivePoint::GENERATOR * t).to_affine();
    Ok(q.x().into())
}

/// CashAddr (Bitcoin Cash, and Kaspa with its own prefix): bech32's characters, with a 40-bit BCH checksum over the
/// prefix's low 5 bits, a 0, the payload and eight zeros (spec: github.com/bitcoincashorg/bitcoincash.org cashaddr.md).
fn cashaddr(prefix: &str, payload: &[u8]) -> String {
    use bech32::primitives::iter::ByteIterExt;
    let data: Vec<u8> = payload.iter().copied().bytes_to_fes().map(|f| f.to_u8()).collect();
    let polymod = |v: &[u8]| {
        let mut c: u64 = 1;
        for &d in v {
            let c0 = c >> 35;
            c = ((c & 0x07_ffff_ffff) << 5) ^ d as u64;
            for (bit, g) in [0x98_f2bc_8e61u64, 0x79_b76d_99e2, 0xf3_3e5f_b3c4, 0xae_2eab_e2a8, 0x1e_4f43_e470].iter().enumerate() {
                if c0 >> bit & 1 == 1 {
                    c ^= g;
                }
            }
        }
        c ^ 1
    };
    let mut all: Vec<u8> = prefix.bytes().map(|b| b & 0x1f).collect();
    all.push(0);
    all.extend(&data);
    all.extend([0; 8]);
    let check = polymod(&all);
    let chars = data.iter().copied().chain((0..8).map(|i| ((check >> (5 * (7 - i))) & 0x1f) as u8));
    format!("{prefix}:{}", chars.map(|d| bech32::Fe32::try_from(d).expect("5 bits").to_char()).collect::<String>())
}

fn slip10(seed: &[u8], path: &str) -> Res<ed25519_dalek::SigningKey> {
    let p: ed25519_dalek_bip32::DerivationPath = path.parse().map_err(|_| "bad derivation path")?;
    // ed25519-dalek-bip32 still hands out an ed25519-dalek 2 key: the same 32-byte seed.
    let k = ed25519_dalek_bip32::ExtendedSigningKey::from_seed(seed)?.derive(&p)?.signing_key;
    Ok(ed25519_dalek::SigningKey::from_bytes(&Zeroizing::new(k.to_bytes())))
}

/// The ed25519 (SLIP-10) chains.
fn ed25519(id: &str, k: &ed25519_dalek::SigningKey) -> Res<Account> {
    let pk = k.verifying_key().to_bytes();
    let seed = Zeroizing::new(k.to_bytes());
    let pair = Zeroizing::new(k.to_keypair_bytes());
    let key = |s: String| Some(Zeroizing::new(s));
    Ok(match id {
        "sol" => account(bs58::encode(pk).into_string(), key(bs58::encode(&*pair).into_string())),
        "xlm" => account(format!("{}", stellar_strkey::ed25519::PublicKey(pk)), key(format!("{}", stellar_strkey::ed25519::PrivateKey(*seed).as_unredacted()))),
        "near" => account(hex::encode(pk), key(format!("ed25519:{}", bs58::encode(&*pair).into_string()))),
        "apt" => {
            use sha3::Digest;
            account(format!("0x{}", hex::encode(sha3::Sha3_256::digest([&pk[..], &[0]].concat()))), key(format!("0x{}", hex::encode(&seed[..]))))
        }
        "sui" => account(
            format!("0x{}", hex::encode(blake2b::<blake2::digest::consts::U32>(&[&[0], &pk]))),
            key(bech32::encode::<bech32::Bech32>(hrp("suiprivkey")?, &Zeroizing::new([&[0u8][..], &*seed].concat()))?),
        ),
        "xtz" => account(b58check(&[&[6, 161, 159], &blake2b::<blake2::digest::consts::U20>(&[&pk])]), key(b58check(&[&[13, 15, 58, 7], &*seed]))),
        _ => unreachable!("every ed25519 chain is above"),
    })
}

/// Polkadot: Substrate's sr25519 key from the phrase's entropy (`substrate-bip39`), with an SS58 address on prefix 0.
fn polkadot(entropy: &[u8]) -> Account {
    let mini = substrate_bip39::mini_secret_from_entropy(entropy, "").expect("BIP39 entropy is 16 to 32 bytes");
    let pk = mini.expand_to_keypair(schnorrkel::ExpansionMode::Ed25519).public.to_bytes();
    let data = [&[0u8][..], &pk].concat();
    let check = blake2b::<blake2::digest::consts::U64>(&[b"SS58PRE", &data]);
    account(bs58::encode([&data[..], &check[..2]].concat()).into_string(), Some(Zeroizing::new(format!("0x{}", hex::encode(&Zeroizing::new(mini.to_bytes())[..])))))
}

/// Cardano: Icarus master key (CIP-3) from the phrase's entropy, CIP-1852 payment and stake keys, base address
/// (CIP-19). Wallets import the phrase, so no key of its own.
fn cardano(entropy: &[u8], i: u32) -> Account {
    use ed25519_bip32::{DerivationScheme::V2, XPrv};
    let mut raw = Zeroizing::new([0u8; 96]);
    pbkdf2::pbkdf2_hmac::<sha2::Sha512>(b"", entropy, 4096, &mut *raw);
    let h = 0x8000_0000;
    let acct = XPrv::normalize_bytes_force3rd(*raw).derive(V2, h | 1852).derive(V2, h | 1815).derive(V2, h | i);
    let key = |role: u32| blake2b::<blake2::digest::consts::U28>(&[&acct.derive(V2, role).derive(V2, 0).public().public_key()]);
    let addr = [&[0x01u8][..], &key(0), &key(2)].concat();
    account(bech32::encode::<bech32::Bech32>(bech32::Hrp::parse_unchecked("addr"), &addr).expect("short enough"), None)
}

fn ton_key(phrase: &str) -> ed25519_dalek::SigningKey {
    let mut seed = Zeroizing::new([0u8; 64]);
    pbkdf2::pbkdf2_hmac::<sha2::Sha512>(&*ton_entropy(phrase), b"TON default seed", 100_000, &mut *seed);
    ed25519_dalek::SigningKey::from_bytes(seed[..32].try_into().expect("64 bytes"))
}

/// TON: the wallet contract's address, which is the hash of its StateInit cell (TON's wallet code, and data holding
/// the public key). W5 is what Tonkeeper makes now; v4R2 is kept too, for wallets that import to it.
fn ton(k: &ed25519_dalek::SigningKey) -> Account {
    let pk = k.verifying_key().to_bytes();
    // W5R1: signatures allowed, seqno 0, wallet id 0x7fffff11 (mainnet, workchain 0, subwallet 0), key, no extensions.
    let w5 = bits(&[(1, 1), (0, 32), (0x7fff_ff11, 32)], &pk, 1);
    // v4R2: seqno 0, subwallet 698983191, key, no plugins.
    let v4 = bits(&[(0, 32), (698_983_191, 32)], &pk, 1);
    // Code hashes and depths from @ton/ton's WalletContractV5R1 and WalletContractV4.
    let w5 = ton_address(hex_32("20834b7b72b112147e1b2fb457b84e74d1a30f04f737d4f62a668e9552d2b72f"), 6, &w5, 322);
    let v4 = ton_address(hex_32("feb5ff6820e2ff0d9483e7e0d62c817d846789fb4ae580c878866d959dabd5c0"), 7, &v4, 321);
    let mut a = account(w5, Some(Zeroizing::new(hex::encode(&Zeroizing::new(k.to_bytes())[..]))));
    a.also = Some(("Wallet address (v4R2)", v4));
    a
}

fn hex_32(h: &str) -> [u8; 32] {
    hex::decode(h).expect("hex").try_into().expect("32 bytes")
}

/// `fields` (value, width) then the 256-bit key then `zeros` zero bits, packed most significant bit first.
fn bits(fields: &[(u32, u32)], key: &[u8; 32], zeros: usize) -> Vec<u8> {
    let mut v: Vec<bool> = fields.iter().flat_map(|&(x, w)| (0..w).rev().map(move |b| x >> b & 1 == 1)).collect();
    v.extend(key.iter().flat_map(|byte| (0..8).rev().map(move |b| byte >> b & 1 == 1)));
    v.extend(std::iter::repeat_n(false, zeros));
    v.chunks(8).map(|c| c.iter().enumerate().fold(0u8, |acc, (i, &b)| acc | (b as u8) << (7 - i))).collect()
}

/// A cell's representation hash (TON's tvm.pdf, 3.1.5): its two descriptor bytes, its bits padded with a 1 and zeros,
/// its refs' depths, then their hashes.
fn cell_hash(data: &[u8], len: usize, refs: &[(u16, [u8; 32])]) -> [u8; 32] {
    let mut d = data[..len.div_ceil(8)].to_vec();
    if !len.is_multiple_of(8) {
        *d.last_mut().expect("not empty") |= 0x80 >> (len % 8);
    }
    let mut all = vec![refs.len() as u8, (len / 8 + len.div_ceil(8)) as u8];
    all.extend(d);
    refs.iter().for_each(|(depth, _)| all.extend(depth.to_be_bytes()));
    refs.iter().for_each(|(_, h)| all.extend(h));
    sha256(&all)
}

/// The non-bounceable mainnet address (`UQ…`) of a basechain wallet with this code and data.
fn ton_address(code: [u8; 32], code_depth: u16, data: &[u8], len: usize) -> String {
    use base64::Engine;
    // StateInit: no split_depth, no special, code and data present, no library: bits 00110.
    let state = cell_hash(&[0b0011_0000], 5, &[(code_depth, code), (0, cell_hash(data, len, &[]))]);
    let body = [&[0x51u8, 0x00][..], &state].concat();
    let crc = crc::Crc::<u16>::new(&crc::CRC_16_XMODEM).checksum(&body);
    base64::engine::general_purpose::URL_SAFE.encode([&body[..], &crc.to_be_bytes()].concat())
}

/// Algorand: the address is the public key and the last 4 bytes of its SHA-512/256, in base32.
fn algo(seed: &[u8; 32]) -> Account {
    let pk = ed25519_dalek::SigningKey::from_bytes(seed).verifying_key().to_bytes();
    let check = sha512_256(&pk);
    account(data_encoding::BASE32_NOPAD.encode(&[&pk[..], &check[28..]].concat()), None)
}

#[cfg(test)]
mod tests;
