//! Child agents end to end through the real CLI and MCP server (DESIGN "Agents"): an agent with 3 items makes a child
//! for 1, the child uses that one and can't reach the others, sees the original's new value after the parent's next
//! run, and stops working once removed. Its key goes only where the caller says.

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

use plaintext_client::plaintext_core::api::{Changes, Contents, Policy};
use plaintext_client::plaintext_core::item::Item;
use plaintext_client::{Http, Session};
use serde_json::{Value, json};

fn server() -> String {
    let path = std::env::temp_dir().join(format!("plaintext-children-{}.db", hex::encode(plaintext_client::plaintext_core::crypto::random::<8>())));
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

/// The CLI as the agent with `key`: (exit success, stdout, stderr).
fn cli(url: &str, key: &str, args: &[&str], env: &[(&str, &str)]) -> (bool, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_plaintext")).args(args).envs(env.iter().copied()).env("PLAINTEXT_SERVER", url).env("PLAINTEXT_AGENT_KEY", key).stdin(Stdio::null()).output().unwrap();
    (out.status.success(), String::from_utf8_lossy(&out.stdout).into(), String::from_utf8_lossy(&out.stderr).into())
}

fn login(title: &str, pw: &str) -> Item {
    Item { kind: "login".into(), title: title.into(), username: "u".into(), password: pw.into(), ..Default::default() }
}

/// Whether the child's `pt://` reference gives `want` to a command (it never prints the value).
fn has(url: &str, key: &str, reference: &str, want: &str) -> bool {
    cli(url, key, &["run", "--", "sh", "-c", &format!("test \"$X\" = {want}")], &[("X", reference)]).0
}

#[test]
fn child_agent_end_to_end() {
    let url = server();
    let (_, alice) = Session::signup(Http::new(&url), "alice", "correct horse", None, "test").unwrap();
    let mut alice = alice.unwrap();
    alice.sync().unwrap();
    let ai = alice.create_vault("AI agents").unwrap();
    let stripe = plaintext_client::plaintext_core::new_item_id();
    alice.put_item(&ai, stripe, login("Stripe", "sk_live_1")).unwrap();
    alice.put_item(&ai, plaintext_client::plaintext_core::new_item_id(), login("GitHub", "ghp_2")).unwrap();
    alice.put_item(&ai, plaintext_client::plaintext_core::new_item_id(), login("AWS", "aws_3")).unwrap();
    let use_only = Policy { contents: Contents::Use, changes: Changes::None, tags: vec![], ask: false };
    let (parent, _) = alice.new_agent_with("t3", &[(ai, use_only)], false, None, |e| e.to_string()).unwrap();

    let dir = std::env::temp_dir().join(format!("plaintext-children-{}", hex::encode(plaintext_client::plaintext_core::crypto::random::<8>())));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("deploy.key");
    let (ok, out, err) = cli(&url, &parent, &["agent", "child", "create", "deploy", "--item", "pt://AI agents/Stripe", "--save-to", &format!("file:{}", file.display())], &[]);
    assert!(ok, "{err}");
    assert!(!out.contains("ptk_") && !err.contains("ptk_"), "the key isn't shown: {out}{err}");
    assert!(err.contains("t3.deploy"), "{err}");
    #[cfg(unix)]
    assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&file).unwrap().permissions()) & 0o777, 0o600);
    let child = std::fs::read_to_string(&file).unwrap().trim().to_string();
    assert!(child.starts_with("ptk_"));
    // The same file again is refused before anything is made.
    let (ok, _, err) = cli(&url, &parent, &["agent", "child", "create", "again", "--item", "pt://AI agents/Stripe", "--save-to", &format!("file:{}", file.display())], &[]);
    assert!(!ok && err.contains("exists"), "{err}");
    // Standard output only when asked for by name, and only into a pipe (here, the test's).
    let (ok, _, err) = cli(&url, &parent, &["agent", "child", "create", "piped", "--item", "pt://AI agents/AWS"], &[]);
    assert!(!ok && err.contains("--save-to"), "{err}");
    let (ok, out, err) = cli(&url, &parent, &["agent", "child", "create", "piped", "--item", "pt://AI agents/AWS", "--save-to", "-"], &[]);
    assert!(ok && out.trim().starts_with("ptk_"), "{err}");
    let piped = out.trim().to_string();
    assert!(has(&url, &piped, "pt://t3.piped/AWS/password", "aws_3"));
    // More than the parent may: refused.
    let (ok, _, err) = cli(&url, &parent, &["agent", "child", "create", "peek", "--item", "pt://AI agents/Stripe", "--level", "see", "--save-to", &format!("file:{}", dir.join("peek").display())], &[]);
    assert!(!ok && err.contains("never sees more"), "{err}");

    // The child uses its one item and can't reach the others.
    assert!(has(&url, &child, "pt://t3.deploy/Stripe/password", "sk_live_1"));
    assert!(!has(&url, &child, "pt://AI agents/GitHub/password", "ghp_2"));
    let (ok, out, _) = cli(&url, &child, &["ls"], &[]);
    assert!(ok && out.contains("Stripe") && !out.contains("GitHub") && !out.contains("AWS"), "{out}");
    let (ok, _, err) = cli(&url, &child, &["read", "pt://t3.deploy/Stripe/password"], &[]);
    assert!(!ok, "its level is use, not see: {err}");

    // The parent lists it, and not its vault among its own.
    let (ok, out, err) = cli(&url, &parent, &["agent", "child", "ls"], &[]);
    assert!(ok && out.contains("t3.deploy") && out.contains("uses without seeing") && out.contains("Stripe"), "{out}{err}");
    let (ok, out, err) = cli(&url, &parent, &["vault", "ls"], &[]);
    assert!(ok && out.contains("AI agents") && !out.contains("t3.deploy"), "{out}{err}");

    // The original changes; after the parent's next run the child sees the new value.
    let mut it = alice.vaults[&ai].get(&stripe).unwrap().clone();
    it.password = "sk_live_rotated".into();
    alice.put_item(&ai, stripe, it).unwrap();
    assert!(has(&url, &child, "pt://t3.deploy/Stripe/password", "sk_live_1"), "not before a refresh");
    assert!(cli(&url, &parent, &["ls"], &[]).0);
    assert!(has(&url, &child, "pt://t3.deploy/Stripe/password", "sk_live_rotated"));

    // MCP: the key goes to the file it names, and the answer never holds it.
    let mut c = Command::new(env!("CARGO_BIN_EXE_plaintext"));
    c.arg("mcp").env("PLAINTEXT_SERVER", &url).env("PLAINTEXT_AGENT_KEY", &parent).stdin(Stdio::piped()).stdout(Stdio::piped());
    let mut mcp = c.spawn().unwrap();
    let mut out = BufReader::new(mcp.stdout.take().unwrap());
    let mut ask = |id: u64, method: &str, params: Value| {
        writeln!(mcp.stdin.as_mut().unwrap(), "{}", json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})).unwrap();
        let mut line = String::new();
        out.read_line(&mut line).unwrap();
        line
    };
    ask(1, "initialize", json!({}));
    assert!(ask(2, "tools/list", json!({})).contains("create_child_key"));
    let mcp_file = dir.join("mcp.key");
    let said = ask(3, "tools/call", json!({"name": "create_child_key", "arguments": {"name": "ci", "items": ["pt://AI agents/GitHub"], "save_to": format!("file:{}", mcp_file.display())}}));
    assert!(!said.contains("ptk_") && said.contains("t3.ci"), "{said}");
    for to in ["", "-"] {
        let said = ask(4, "tools/call", json!({"name": "create_child_key", "arguments": {"name": "nowhere", "items": ["pt://AI agents/GitHub"], "save_to": to}}));
        assert!(said.contains("isError") && !said.contains("ptk_"), "no standard output over MCP: {said}");
    }
    let _ = mcp.kill();
    let _ = mcp.wait();
    let ci = std::fs::read_to_string(&mcp_file).unwrap().trim().to_string();
    assert!(has(&url, &ci, "pt://t3.ci/GitHub/password", "ghp_2"));
    // A child's MCP server offers no child keys: children make none.
    let mut c = Command::new(env!("CARGO_BIN_EXE_plaintext"));
    c.arg("mcp").env("PLAINTEXT_SERVER", &url).env("PLAINTEXT_AGENT_KEY", &ci).stdin(Stdio::piped()).stdout(Stdio::piped());
    let mut mcp = c.spawn().unwrap();
    writeln!(mcp.stdin.as_mut().unwrap(), "{}", json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {}})).unwrap();
    let mut line = String::new();
    BufReader::new(mcp.stdout.take().unwrap()).read_line(&mut line).unwrap();
    assert!(line.contains("list_items") && !line.contains("create_child_key"), "{line}");
    let _ = mcp.kill();
    let _ = mcp.wait();

    // The person sees both under the parent; removing one stops its key.
    alice.sync().unwrap();
    let kids: Vec<String> = alice.agents().unwrap().into_iter().flat_map(|a| a.children).map(|c| c.name).collect();
    assert_eq!(kids, ["t3.ci", "t3.deploy", "t3.piped"]);
    let (ok, out, err) = cli(&url, &parent, &["agent", "child", "rm", "deploy"], &[]);
    assert!(ok && out.contains("Removed t3.deploy"), "{out}{err}");
    assert!(!cli(&url, &child, &["ls"], &[]).0, "its key stopped working");
    assert!(has(&url, &ci, "pt://t3.ci/GitHub/password", "ghp_2"), "the other child is untouched");
    let _ = std::fs::remove_dir_all(&dir);
}
