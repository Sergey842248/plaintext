//! An agent makes a vault that's its owner's too (DESIGN "Agents"), moves items into it through `plaintext mcp`, can't
//! raise its own access there or let anyone else in, and leaves it to its owner.

#[path = "../../server/src/testdir.rs"]
mod testdir;

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

use plaintext_client::plaintext_core::api::{Changes, Contents, Policy, Role};
use plaintext_client::plaintext_core::crypto::{AgentKey, derive_agent};
use plaintext_client::plaintext_core::item::Item;
use plaintext_client::{Http, Session};
use serde_json::{Value, json};

fn server() -> String {
    let path = testdir::dir().join(format!("plaintext-agent-vaults-{}.db", hex::encode(plaintext_client::plaintext_core::crypto::random::<8>())));
    let db = plaintext_server::open_db(path.to_str().unwrap()).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        tokio::runtime::Runtime::new().unwrap().block_on(async move {
            let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            tx.send(l.local_addr().unwrap()).unwrap();
            plaintext_server::serve(l, db, Default::default()).await.unwrap();
        });
    });
    format!("http://{}", rx.recv().unwrap())
}

fn tool(key: &str, url: &str, calls: &[(&str, Value)]) -> Vec<(String, bool)> {
    let mut c = Command::new(env!("CARGO_BIN_EXE_plaintext"));
    c.arg("mcp").env("PLAINTEXT_SERVER", url).env("PLAINTEXT_AGENT_KEY", key).stdin(Stdio::piped()).stdout(Stdio::piped());
    let mut child = c.spawn().unwrap();
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let mut ask = |n: u64, method: &str, params: Value| {
        writeln!(child.stdin.as_mut().unwrap(), "{}", json!({"jsonrpc": "2.0", "id": n, "method": method, "params": params})).unwrap();
        let mut line = String::new();
        out.read_line(&mut line).unwrap();
        serde_json::from_str::<Value>(&line).unwrap()["result"].clone()
    };
    ask(0, "initialize", json!({}));
    let r = calls
        .iter()
        .enumerate()
        .map(|(i, (name, args))| {
            let r = ask(i as u64 + 1, "tools/call", json!({"name": name, "arguments": args}));
            (r["content"][0]["text"].as_str().unwrap().to_string(), r["isError"] == true)
        })
        .collect();
    let _ = child.kill();
    let _ = child.wait();
    r
}

#[test]
fn agent_makes_a_vault_for_its_owner() {
    let url = server();
    let (_, alice) = Session::signup(Http::new(&url), "alice", "correct horse", None, "test").unwrap();
    let mut alice = alice.unwrap();
    alice.sync().unwrap();
    let code = alice.invite().unwrap();
    let (_, bob) = Session::signup(Http::new(&url), "bob", "battery staple", Some(&code), "test").unwrap();
    bob.unwrap().sync().unwrap();
    let docs = alice.create_vault("Docs").unwrap();
    let seed = Item { kind: "login".into(), title: "Seed".into(), password: "zq-seed-phrase".into(), ..Default::default() };
    alice.put_item(&docs, plaintext_client::plaintext_core::new_item_id(), seed).unwrap();
    let names = Policy { contents: Contents::Names, changes: Changes::Delete, tags: vec![], ask: false, compare: false };
    let (key, _) = alice.new_agent_with("bot", &[(docs, names.clone())], false, None, |e| e.to_string()).unwrap();

    // It makes Crypto at names only, so it may move a names-only vault's items there, and does.
    let seed_id = alice.vaults[&docs].items().next().unwrap().0.to_string();
    let r = tool(&key, &url, &[("create_vault", json!({"name": "Crypto", "level": "names+delete"})), ("move_item", json!({"id": seed_id, "to_vault": "Crypto"}))]);
    assert!(r.iter().all(|(_, err)| !err), "{r:?}");
    // Into one it makes at see it may not: that would show it the secrets of a vault where it sees names only.
    let other = Item { kind: "login".into(), title: "Other".into(), password: "zq-other".into(), ..Default::default() };
    let other_id = plaintext_client::plaintext_core::new_item_id();
    alice.put_item(&docs, other_id, other).unwrap();
    let r = tool(&key, &url, &[("create_vault", json!({"name": "Peek"})), ("move_item", json!({"id": other_id.to_string(), "to_vault": "Peek"}))]);
    assert!(!r[0].1 && r[1].1, "{r:?}");

    // Its owner has it, as an owner, with the item and its secret.
    alice.sync().unwrap();
    let crypto = *alice.vaults.iter().find(|(_, v)| v.meta.name == "Crypto").unwrap().0;
    assert_eq!(alice.vaults[&crypto].role("alice", u64::MAX / 2), Some(Role::Owner));
    assert_eq!(alice.vaults[&crypto].items().next().unwrap().1.password, "zq-seed-phrase");
    assert!(alice.vaults[&docs].items().all(|(_, i)| i.is_trashed() || i.title != "Seed"));
    assert!(alice.vaults.values().any(|v| v.meta.name == "Peek"));

    // The agent can't raise its own level there, nor let anyone else in.
    let mut bot = Session::login(Http::new(&url), &derive_agent(&AgentKey::parse(&key).unwrap()), "agent").unwrap();
    bot.sync().unwrap();
    assert!(bot.share_vault(&crypto, "bot", Role::Owner, None).is_err(), "it raised its own level");
    assert!(bot.share_vault(&crypto, "bob", Role::Reader, None).is_err(), "it let bob in");

    // It leaves; its owner keeps the vault and the item.
    bot.leave_vault(&crypto).unwrap();
    alice.sync().unwrap();
    assert_eq!(alice.vaults[&crypto].items().count(), 1);
    assert!(alice.vaults[&crypto].role("bot", u64::MAX / 2).is_none());
}

#[test]
fn within_never_widens() {
    let p = |s: &str| Policy::parse(s).unwrap();
    assert!(p("names+add").within(&p("names+delete")));
    assert!(!p("see+delete").within(&p("names+delete")));
    assert!(!p("names+delete").within(&p("names+add")));
    assert!(p("names:a").within(&p("names:a,b")) && !p("names").within(&p("names:a")) && !p("names:c").within(&p("names:a")));
    assert!(!p("names").within(&p("names+none+ask")) && p("names+none+ask").within(&p("names")));
    assert!(!p("names+none+compare").within(&p("names")) && p("names").within(&p("names+none+compare")));
}
