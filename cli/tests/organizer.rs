//! Organizer agents end to end (DESIGN "Agents"): the owner makes one, it tidies vaults through the real `plaintext mcp`
//! without ever being shown a value, the owner sees the result and the audit log, and the CLI refuses it everything
//! that shows or uses contents. A plain agent works as before.

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

use plaintext_client::plaintext_core::api::{B64, Hex, Role};
use plaintext_client::plaintext_core::item::{Field, Item, OldPassword, Passkey, Section};
use plaintext_client::{Http, Session};
use serde_json::{Value, json};

const SENTINEL: &str = "zq-sentinel";

fn server() -> String {
    let path = std::env::temp_dir().join(format!("plaintext-organizer-{}.db", hex::encode(plaintext_client::plaintext_core::crypto::random::<8>())));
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

/// An item with the sentinel in every value: password, code, notes, every field kind, a passkey, both histories and
/// data kept from an import.
fn loaded(kind: &str, title: &str, n: usize) -> Item {
    let v = |what: &str| format!("{SENTINEL}-{what}-{n}");
    let kinds = ["text", "concealed", "url", "email", "phone", "date", "month_year", "otp", "address", "menu", "card_number", "card_type", "ssh_key", "boolean", "password", "pin"];
    let b = B64(v("bytes").into_bytes());
    Item {
        kind: kind.into(),
        title: title.into(),
        username: format!("user{n}"),
        password: v("password"),
        totp: v("totp"),
        notes: v("notes"),
        urls: vec![format!("https://site{n}.example/login")],
        sections: vec![Section { title: "More".into(), fields: kinds.iter().map(|k| Field { label: format!("{k} {n}"), kind: (*k).into(), value: v(k), extra: Default::default() }).collect() }],
        passkeys: vec![Passkey { rp_id: format!("site{n}.example"), credential_id: b.clone(), user_handle: b.clone(), user_name: v("pkuser"), private_key: b.clone(), counter: 0, created: 0, extra: Default::default() }],
        password_history: vec![OldPassword { password: v("oldpw"), changed: 1 }],
        history: vec![json!({"title": "was", "password": v("hist")})],
        extra: [("bitwarden_passkeys".to_string(), json!([v("extra")]))].into_iter().collect(),
        created: 1000 + n as u64,
        updated: 2000 + n as u64,
        ..Default::default()
    }
}

struct Mcp {
    child: std::process::Child,
    out: BufReader<std::process::ChildStdout>,
    next: u64,
    /// Everything it said, to check no value is in it.
    said: String,
}

impl Mcp {
    fn start(url: &str, key: &str, reveal: bool) -> Mcp {
        let mut c = Command::new(env!("CARGO_BIN_EXE_plaintext"));
        c.arg("mcp").env("PLAINTEXT_SERVER", url).env("PLAINTEXT_AGENT_KEY", key).stdin(Stdio::piped()).stdout(Stdio::piped());
        if reveal {
            c.env("PLAINTEXT_MCP_REVEAL", "1");
        }
        let mut child = c.spawn().unwrap();
        let out = BufReader::new(child.stdout.take().unwrap());
        let mut m = Mcp { child, out, next: 0, said: String::new() };
        m.ask("initialize", json!({}));
        m
    }

    fn ask(&mut self, method: &str, params: Value) -> Value {
        self.next += 1;
        let req = json!({"jsonrpc": "2.0", "id": self.next, "method": method, "params": params});
        writeln!(self.child.stdin.as_mut().unwrap(), "{req}").unwrap();
        let mut line = String::new();
        self.out.read_line(&mut line).unwrap();
        self.said.push_str(&line);
        serde_json::from_str::<Value>(&line).unwrap()["result"].clone()
    }

    /// A tool's answer as (text, is_error).
    fn tool(&mut self, name: &str, args: Value) -> (String, bool) {
        let r = self.ask("tools/call", json!({"name": name, "arguments": args}));
        (r["content"][0]["text"].as_str().unwrap().to_string(), r["isError"] == true)
    }

    fn ok(&mut self, name: &str, args: Value) -> Value {
        let (text, err) = self.tool(name, args);
        assert!(!err, "{name}: {text}");
        serde_json::from_str(&text).unwrap_or(Value::String(text))
    }

    fn tool_names(&mut self) -> Vec<String> {
        self.ask("tools/list", json!({}))["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_string()).collect()
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

/// The CLI, as the agent: (exit success, stdout + stderr).
fn cli(url: &str, key: &str, args: &[&str]) -> (bool, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_plaintext")).args(args).env("PLAINTEXT_SERVER", url).env("PLAINTEXT_AGENT_KEY", key).stdin(Stdio::null()).output().unwrap();
    (out.status.success(), format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)))
}

fn id(v: &Value) -> Hex {
    v.as_str().unwrap().parse().unwrap()
}

#[test]
fn organizer_tidies_without_seeing() {
    let url = server();
    let (_, alice) = Session::signup(Http::new(&url), "alice", "correct horse", None, "test").unwrap();
    let mut alice = alice.unwrap();
    alice.sync().unwrap();
    let imported = alice.create_vault("Imported").unwrap();
    let work = alice.create_vault("Work").unwrap();
    // Duplicates from two imports (the same title, password and site), and one with an attachment to move.
    let mut a = loaded("login", "GitHub", 1);
    let mut b = loaded("login", "GitHub", 1);
    (a.password, b.password) = (format!("{SENTINEL}-shared"), format!("{SENTINEL}-shared"));
    b.totp.clear();
    b.notes = format!("{SENTINEL}-other-notes");
    b.updated = 5000;
    let mut c = loaded("login", "Work / VPN", 3);
    c.sections[0].fields.push(Field { label: String::new(), kind: "text".into(), value: format!("{SENTINEL}-unlabelled"), extra: Default::default() });
    c.files.push(alice.upload_file(&imported, "cert.pem", format!("{SENTINEL}-file").as_bytes()).unwrap());
    let (ia, ib, ic) = (plaintext_client::plaintext_core::new_item_id(), plaintext_client::plaintext_core::new_item_id(), plaintext_client::plaintext_core::new_item_id());
    alice.put_item(&imported, ia, a.clone()).unwrap();
    alice.put_item(&imported, ib, b).unwrap();
    alice.put_item(&imported, ic, c).unwrap();
    let kinds = ["password", "note", "card", "identity", "document", "bank", "database", "server", "ssh_key", "api_credential", "wifi", "passport", "license", "membership", "crypto_wallet"];
    for (n, k) in kinds.iter().enumerate() {
        alice.put_item(&imported, plaintext_client::plaintext_core::new_item_id(), loaded(k, &format!("{k} item"), 10 + n)).unwrap();
    }
    let trash_me = plaintext_client::plaintext_core::new_item_id();
    alice.put_item(&imported, trash_me, loaded("login", "Old forum", 40)).unwrap();

    // The owner makes an organizer for both vaults; it's a writer whatever role is asked for.
    let (key, warning) = alice.new_agent("Tidy", &imported, Role::Reader, true, None, |e| e.to_string()).unwrap();
    assert!(warning.is_none(), "{warning:?}");
    alice.share_vault(&work, "tidy", Role::Writer, None).unwrap();
    let ro = alice.create_vault("Shared").unwrap();
    alice.share_vault(&ro, "tidy", Role::Reader, None).unwrap();
    let (plain_key, _) = alice.new_agent("ci", &imported, Role::Reader, false, None, |e| e.to_string()).unwrap();
    let agents = alice.agents().unwrap();
    let tidy = agents.iter().find(|x| x.name == "tidy").unwrap();
    assert!(tidy.organizer && tidy.access.iter().filter(|x| x.role == Role::Writer).count() == 2, "{tidy:?}");
    assert!(!agents.iter().find(|x| x.name == "ci").unwrap().organizer);

    // Its tools: none that shows or uses a value, PLAINTEXT_MCP_REVEAL or not.
    let mut m = Mcp::start(&url, &key, true);
    let names = m.tool_names();
    assert_eq!(names, ["list_vaults", "list_items", "search_items", "get_item", "find_duplicates", "list_tags", "watchtower", "generate_password", "create_item", "create_wallet", "rename_tag", "remove_tag", "update_item", "move_item", "delete_item", "merge_items", "request_access"]);
    // Tools it isn't offered are refused before they're looked at: no command runs, even with nothing to resolve.
    for args in [json!({"command": ["sh", "-c", "echo ran"], "env": {}}), json!({"command": ["echo"], "env": {"X": "pt://Imported/GitHub/password"}})] {
        let (text, err) = m.tool("run_with_secrets", args);
        assert!(err && text.contains("unknown tool"), "{text}");
    }
    let (text, err) = m.tool("read_secret", json!({"reference": "pt://Imported/GitHub/password"}));
    assert!(err && text.contains("unknown tool") && !text.contains(SENTINEL), "{text}");
    // Names only: a title is found only whole (a search there would match notes and fields), and a new item takes
    // only a generated password (one it chose could be matched against the others' by find_duplicates).
    let (text, err) = m.tool("get_item", json!({"item": "other-notes", "vault": "Imported"}));
    assert!(err && text.contains("no item titled"), "{text}");
    assert_eq!(m.ok("get_item", json!({"item": "work / vpn", "vault": "Imported"}))["id"], json!(ic.to_string()));
    let (text, err) = m.tool("create_item", json!({"title": "Guess", "vault": "Imported", "password": "hunter2"}));
    assert!(err && text.contains("generate=true"), "{text}");

    let vaults = m.ok("list_vaults", json!({}));
    assert_eq!(vaults.as_array().unwrap().iter().filter(|v| v["role"] == "writer").count(), 2, "{vaults}");
    let list = m.ok("list_items", json!({"vault": "Imported"}));
    assert_eq!(list["total"], 19);
    let github = list["items"].as_array().unwrap().iter().find(|i| i["id"] == json!(ia.to_string())).unwrap().clone();
    assert!(github["has_password"] == true && github["has_one_time_code"] == true && github["has_notes"] == true && github["passkeys"] == 1, "{github}");
    assert_eq!(github["fields"].as_array().unwrap().len(), 16);
    let found = m.ok("search_items", json!({"query": "card_number 1"}));
    assert!(found["items"].as_array().unwrap().iter().any(|i| i["id"] == json!(ia.to_string())), "found by a field label");
    assert_eq!(m.ok("search_items", json!({"query": SENTINEL}))["total"], 0, "values are never searched");
    let vpn = m.ok("get_item", json!({"id": ic.to_string()}));
    assert_eq!((vpn["title"].as_str(), vpn["files"][0]["name"].as_str()), (Some("Work / VPN"), Some("cert.pem")));
    let (text, err) = m.tool("get_item", json!({"id": "Work / VPN"}));
    assert!(err && text.contains("id"), "titles aren't ids: {text}");

    let dups = m.ok("find_duplicates", json!({"vault": "Imported"}));
    let g = dups["groups"].as_array().unwrap().iter().find(|g| g["items"].as_array().unwrap().len() == 2 && g["items"].as_array().unwrap().iter().any(|i| i["id"] == json!(ia.to_string()))).unwrap();
    let reasons: Vec<&str> = g["reasons"].as_array().unwrap().iter().map(|r| r.as_str().unwrap()).collect();
    assert_eq!(reasons, ["same password", "same title", "same username on the same site"]);

    // Metadata only: a secret is refused, labels are renamed, the old version stays in the history.
    for bad in [json!({"username": "user1\nguess"}), json!({"title": "GitHub\u{2028}x"})] {
        let mut args = bad;
        args["id"] = json!(ia.to_string());
        let (text, err) = m.tool("update_item", args);
        assert!(err && text.contains("one line"), "{text}");
    }
    for bad in [json!({"title": " "}), json!({"title": 5}), json!({"favorite": "yes"}), json!({"archived": 1})] {
        let mut args = bad;
        args["id"] = json!(ia.to_string());
        let (text, err) = m.tool("update_item", args);
        assert!(err && (text.contains("empty") || text.contains("is text") || text.contains("true or false")), "{text}");
    }
    assert_eq!(m.ok("list_items", json!({"vault": "Imported", "cursor": usize::MAX.to_string()}))["next_cursor"], Value::Null, "a huge cursor is just past the end");
    let (text, err) = m.tool("update_item", json!({"id": ia.to_string(), "password": "x"}));
    assert!(err && text.contains("can't change password"), "{text}");
    m.ok("update_item", json!({"id": ia.to_string(), "title": "GitHub (alice)", "tags": ["dev"], "favorite": true, "rename_fields": {"text 1": "Recovery email"}}));
    let (text, err) = m.tool("update_item", json!({"id": ia.to_string(), "rename_fields": {"nope": "x"}}));
    assert!(err && text.contains("nope"), "{text}");
    for bad in [json!({"email 1": ""}), json!({"email 1": "phone 1"}), json!({"email 1": "x", "phone 1": " X"}), json!({"email 1": "Password"}), json!({"email 1": "PHONE 1"}), json!({"email 1": "a\tb"})] {
        let (text, err) = m.tool("update_item", json!({"id": ia.to_string(), "rename_fields": bad}));
        assert!(err && text.contains("can't rename"), "{text}");
    }
    // Not swapped in one go: the history would say whether the two values are equal ("Edited") or not.
    for bad in [json!({"email 1": "phone 1", "phone 1": "email 1"}), json!({"email 1": "phone 1", "phone 1": "x"})] {
        let (text, err) = m.tool("update_item", json!({"id": ia.to_string(), "rename_fields": bad}));
        assert!(err && text.contains("can't rename"), "{text}");
    }
    // A new case is fine, and so is "Field", which the history calls a field without a label but never compares with one.
    m.ok("update_item", json!({"id": ic.to_string(), "rename_fields": {"text 3": "Text 3", "url 3": "Field"}}));
    m.ok("update_item", json!({"id": ia.to_string(), "urls": [" https://site1.example/login ", ""]}));
    assert_eq!(m.ok("update_item", json!({"id": ia.to_string(), "favorite": true}))["unchanged"], json!(ia.to_string()), "no new version for nothing");
    let (text, err) = m.tool("move_item", json!({"id": ic.to_string(), "to_vault": "Shared"}));
    assert!(err && m.ok("get_item", json!({"id": ic.to_string()}))["vault"] == "Imported", "a vault it may only read takes nothing: {text}");

    let plan = m.ok("merge_items", json!({"keep": ia.to_string(), "others": [ib.to_string()], "dry_run": true}));
    assert!(plan["would_be"]["has_notes"] == true && plan["to_recently_deleted"] == json!([ib.to_string()]), "{plan}");
    assert!(plan["would_be"].get("fields").is_none(), "how many fields there'd be depends on which values are equal: {plan}");
    assert!(["has_history", "password_history", "versions"].iter().all(|k| plan["would_be"].get(k).is_none()), "nor its history: {plan}");
    let (text, err) = m.tool("merge_items", json!({"keep": ia.to_string(), "others": [ic.to_string(), ia.to_string()]}));
    assert!(err, "keep isn't one of the others: {text}");
    m.ok("merge_items", json!({"keep": ia.to_string(), "others": [ib.to_string()]}));
    let moved = m.ok("move_item", json!({"id": ic.to_string(), "to_vault": "Work"}));
    let vpn2 = id(&moved["new_id"]);
    m.ok("delete_item", json!({"id": trash_me.to_string()}));
    let (text, err) = m.tool("get_item", json!({"id": ib.to_string()}));
    assert!(err && text.contains("Recently Deleted"), "{text}");
    assert!(!m.ok("find_duplicates", json!({"vault": "Imported"}))["groups"].as_array().unwrap().iter().any(|g| g.to_string().contains(&ia.to_string())), "merged duplicates are gone");
    assert!(!m.said.contains(SENTINEL), "a value reached the model: {}", m.said);
    let cred = serde_json::to_string(&a.passkeys[0].credential_id).unwrap();
    assert!(!m.said.contains(cred.trim_matches('"')), "nor a passkey's bytes");
    drop(m);

    // The owner sees it all, with the agent's writes in the vault's log.
    alice.sync().unwrap();
    let merged = alice.vaults[&imported].get(&ia).unwrap().clone();
    assert_eq!((merged.title.as_str(), merged.password.as_str(), merged.totp.as_str()), ("GitHub (alice)", a.password.as_str(), a.totp.as_str()));
    assert!(merged.favorite && merged.tags == ["dev"] && merged.notes.contains("Merged from GitHub") && merged.notes.contains("other-notes"));
    assert!(merged.sections[0].fields.iter().any(|f| f.label == "Recovery email" && f.value == a.sections[0].fields[0].value), "renamed, value kept");
    assert_eq!(merged.history.len(), 3, "the import, the update and the merge are all versions (the URLs were already so)");
    let label = |v: &str| merged.sections[0].fields.iter().find(|f| f.value == v).unwrap().label.clone();
    assert_eq!((label(&format!("{SENTINEL}-email-1")), label(&format!("{SENTINEL}-phone-1"))), ("email 1".into(), "phone 1".into()));
    assert_eq!(merged.urls, ["https://site1.example/login"]);
    assert!(alice.files(&ro).unwrap().files.is_empty(), "nothing uploaded to the vault it can't write");
    assert!(alice.vaults[&imported].get(&ib).unwrap().is_trashed() && alice.vaults[&imported].get(&trash_me).unwrap().is_trashed());
    assert!(alice.vaults[&imported].get(&ic).is_none());
    let vpn = alice.vaults[&work].get(&vpn2).unwrap().clone();
    assert_eq!(alice.download_file(&work, &vpn.files[0]).unwrap(), format!("{SENTINEL}-file").as_bytes(), "the attachment came along");
    let log = alice.audit(&imported).unwrap();
    assert!(log.iter().any(|e| e.username == "tidy" && e.action.starts_with("write")), "{log:?}");
    assert!(alice.audit(&work).unwrap().iter().any(|e| e.username == "tidy" && e.action.starts_with("write")));

    // The CLI refuses an organizer everything that shows or uses contents; names it may list.
    let tpl = std::env::temp_dir().join(format!("plaintext-organizer-{}.tpl", std::process::id()));
    std::fs::write(&tpl, "{{ pt://Imported/GitHub (alice)/password }}").unwrap();
    for args in [&["read", "pt://Imported/GitHub (alice)/password"][..], &["inject", "-i", tpl.to_str().unwrap()], &["export"], &["get", "GitHub"], &["totp", "GitHub"]] {
        let (ok, out) = cli(&url, &key, args);
        assert!(!ok && out.contains("names only") && !out.contains(SENTINEL), "{args:?}: {out}");
    }
    let _ = std::fs::remove_file(&tpl);
    let (ok, out) = cli(&url, &key, &["ls"]);
    assert!(ok && out.contains("GitHub (alice)") && !out.contains(SENTINEL), "{out}");
    let (ok, out) = cli(&url, &key, &["whoami"]);
    assert!(ok && out.contains("tidy (organizer agent)"), "{out}");

    // A plain agent is as before: it reads, and its MCP has the usual tools.
    let (ok, out) = cli(&url, &plain_key, &["read", "pt://Imported/GitHub (alice)/password"]);
    assert!(ok && out.trim() == a.password, "{out}");
    // At See, `get --json` is the whole item, with has_history and versions as every level shows them.
    let (ok, out) = cli(&url, &plain_key, &["get", "GitHub (alice)", "--vault", "Imported", "--json"]);
    let got: Value = serde_json::from_str(&out).unwrap_or_else(|_| panic!("{out}"));
    assert!(ok && got["password"] == a.password.as_str() && got["has_history"] == true && got["versions"].as_array().is_some_and(|v| v.len() > 1), "{out}");
    let mut m = Mcp::start(&url, &plain_key, false);
    assert_eq!(m.tool_names(), ["list_vaults", "list_items", "search_items", "get_item", "find_duplicates", "list_tags", "watchtower", "run_with_secrets", "generate_password", "create_child_key", "request_access"]);
    let got = m.ok("get_item", json!({"item": "GitHub (alice)", "vault": "Imported"}));
    assert_eq!(got["password"], "pt://Imported/GitHub (alice)/password");
}

/// Access per vault (DESIGN "Agents"), end to end over the real CLI and `plaintext mcp`: one agent with names only in
/// Docs, and use without seeing plus add new items in CI.
#[test]
fn policies_per_vault() {
    use plaintext_client::plaintext_core::api::{Changes, Contents, Policy};
    let url = server();
    let (_, alice) = Session::signup(Http::new(&url), "alice", "correct horse", None, "test").unwrap();
    let mut alice = alice.unwrap();
    alice.sync().unwrap();
    let docs = alice.create_vault("Docs").unwrap();
    let ci = alice.create_vault("CI").unwrap();
    alice.put_item(&docs, plaintext_client::plaintext_core::new_item_id(), loaded("login", "Wiki", 1)).unwrap();
    let deploy = plaintext_client::plaintext_core::new_item_id();
    let mut d = loaded("login", "Deploy", 2);
    d.password = format!("{SENTINEL}-deploy-password");
    alice.put_item(&ci, deploy, d.clone()).unwrap();
    let names = Policy { contents: Contents::Names, changes: Changes::None, tags: vec![], ask: false };
    let adder = Policy { contents: Contents::Use, changes: Changes::Add, tags: vec![], ask: false };
    // Docs has the same password as Deploy: no vault where it may use secrets tells a names-only one's.
    let mut probe = loaded("login", "Probe", 3);
    probe.password = d.password.clone();
    let probe_id = plaintext_client::plaintext_core::new_item_id();
    alice.put_item(&docs, probe_id, probe).unwrap();
    // Its password is gone but not its history (#1568): every value of it, now and before, says zq-blank (its passkey's
    // site is site4.example, which may not show either).
    const MARCH: u64 = 1_742_947_200_000;
    let mut was = loaded("login", "Blank", 4);
    (was.history, was.password_history, was.updated) = (vec![], vec![], MARCH - 1000);
    let was: Item = serde_json::from_str(&serde_json::to_string(&was).unwrap().replace(SENTINEL, "zq-blank")).unwrap();
    let blank = Item {
        kind: "login".into(),
        title: "Blank".into(),
        password_history: vec![OldPassword { password: "zq-blank-oldpw".into(), changed: MARCH }],
        history: vec![serde_json::to_value(&was).unwrap()],
        created: was.created,
        updated: MARCH,
        ..Default::default()
    };
    alice.put_item(&docs, plaintext_client::plaintext_core::new_item_id(), blank).unwrap();
    let (key, warning) = alice.new_agent_with("bot", &[(docs, names.clone()), (ci, adder)], false, None, |e| e.to_string()).unwrap();
    assert!(warning.is_none(), "{warning:?}");

    // Its tools: what some vault allows; reveal or not, nothing shows a secret, since no vault lets it see them.
    let mut m = Mcp::start(&url, &key, true);
    assert_eq!(m.tool_names(), ["list_vaults", "list_items", "search_items", "get_item", "find_duplicates", "list_tags", "watchtower", "run_with_secrets", "generate_password", "create_item", "create_wallet", "create_child_key", "request_access"]);
    let vaults = m.ok("list_vaults", json!({}));
    let access = |n: &str| vaults.as_array().unwrap().iter().find(|v| v["name"] == n).unwrap()["access"].as_str().unwrap().to_string();
    assert_eq!((access("Docs"), access("CI")), ("names only · no changes".to_string(), "uses without seeing · adds items".to_string()));
    let wiki = m.ok("get_item", json!({"item": "Wiki", "vault": "Docs"}));
    assert!(wiki["has_password"] == true && wiki.get("password").is_none(), "names only: no references, {wiki}");
    // With names only, an item whose password is blank shows its history: counts, dates and labels, no value.
    let history = |b: &Value| {
        assert!(b["has_password"] != true && b["has_history"] == true, "{b}");
        assert_eq!(b["password_history"], json!({"count": 1, "changed": [MARCH]}), "{b}");
        let saves = b["versions"].as_array().unwrap();
        assert_eq!((saves.len(), &saves[0]["saved"], &saves[1]["saved"], &saves[1]["changes"]), (2, &json!(MARCH), &json!(MARCH - 1000), &json!(["Created"])), "{b}");
        let changes: Vec<&str> = saves[0]["changes"].as_array().unwrap().iter().map(|c| c.as_str().unwrap()).collect();
        assert!(["Password removed", "One-time code removed", "Notes removed", "concealed 4 removed", "Website removed", "Passkey removed"].iter().all(|c| changes.contains(c)), "{changes:?}");
    };
    let list = m.ok("list_items", json!({"vault": "Docs"}));
    history(list["items"].as_array().unwrap().iter().find(|i| i["title"] == "Blank").unwrap());
    assert!(list["items"].as_array().unwrap().iter().all(|i| i.get("has_history").is_some()));
    history(&m.ok("search_items", json!({"query": "blank"}))["items"][0]);
    history(&m.ok("get_item", json!({"item": "Blank", "vault": "Docs"})));
    let dep = m.ok("get_item", json!({"id": deploy.to_string()}));
    assert_eq!(dep["password"], "pt://CI/Deploy/password");
    assert!(dep["has_history"] == true && dep["password_history"]["count"] == 1 && dep["versions"].as_array().unwrap().len() == 2, "and where it uses them: {dep}");
    let ran = m.ok("run_with_secrets", json!({"command": ["sh", "-c", "echo got $X"], "env": {"X": "pt://CI/Deploy/password"}}));
    assert!(ran.as_str().unwrap().contains("got [secret]"), "{ran}");
    let (text, err) = m.tool("run_with_secrets", json!({"command": ["sh", "-c", "echo got $X"], "env": {"X": "pt://Docs/Wiki/password"}}));
    assert!(err && text.contains("may not use secrets in Docs"), "{text}");
    let (text, err) = m.tool("read_secret", json!({"reference": "pt://CI/Deploy/password"}));
    assert!(err && text.contains("unknown tool"), "no vault lets it see secrets: {text}");
    assert!(m.ok("create_item", json!({"title": "Signup", "vault": "CI", "generate": true})).as_str().unwrap().contains("pt://CI/Signup/password"));
    let (text, err) = m.tool("create_item", json!({"title": "Nope", "vault": "Docs"}));
    assert!(err, "Docs takes no changes: {text}");
    let (text, err) = m.tool("update_item", json!({"id": deploy.to_string(), "title": "Renamed"}));
    assert!(err && text.contains("unknown tool"), "add only: {text}");
    let dupes = m.ok("find_duplicates", json!({})).to_string();
    assert!(!dupes.contains(&probe_id.to_string()), "matched across contents levels: {dupes}");
    // Docs shows no value at all; CI its non-secret field values, never a secret.
    let leaked: Vec<&str> = ["-1\"", "zq-blank", "-oldpw-", "-hist-", "deploy-password", "-totp-2", "-notes-2", "-concealed-2", "-otp-2", "-password-2", "-pin-2", "-ssh_key-2", "-card_number-2", "-pkuser-2"]
        .into_iter()
        .filter(|x| m.said.contains(x))
        .collect();
    assert!(leaked.is_empty(), "{leaked:?} reached the model: {}", m.said);
    assert!(!m.said.contains("site4.example") && !m.said.contains("Passkey for"), "a passkey's site: {}", m.said);
    drop(m);

    // The CLI: names it may list, CI's secrets it may only put into commands and files, and it may only add there.
    let dir = std::env::temp_dir().join(format!("plaintext-policy-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (ci_tpl, docs_tpl, out) = (dir.join("ci.tpl"), dir.join("docs.tpl"), dir.join("out"));
    std::fs::write(&ci_tpl, "{{ pt://CI/Deploy/password }}").unwrap();
    std::fs::write(&docs_tpl, "{{ pt://Docs/Wiki/password }}").unwrap();
    let (ok, said) = cli(&url, &key, &["inject", "-i", ci_tpl.to_str().unwrap(), "-o", out.to_str().unwrap()]);
    assert!(ok && std::fs::read_to_string(&out).unwrap() == d.password, "{said}");
    let (ok, said) = cli(&url, &key, &["inject", "-i", docs_tpl.to_str().unwrap()]);
    assert!(!ok && said.contains("may not use secrets in Docs"), "{said}");
    for args in [&["read", "pt://CI/Deploy/password"][..], &["get", "Deploy"], &["export", "--vault", "CI"]] {
        let (ok, said) = cli(&url, &key, args);
        assert!(!ok && said.contains("may not see secrets") && !said.contains(SENTINEL), "{args:?}: {said}");
    }
    let (ok, said) = cli(&url, &key, &["ls"]);
    assert!(ok && said.contains("Wiki") && said.contains("Deploy"), "{said}");
    // The CLI's JSON shows the same history, no value; below see, `get` shows only that.
    let (ok, said) = cli(&url, &key, &["ls", "--json"]);
    assert!(ok && !said.contains("zq-blank") && !said.contains(SENTINEL), "{said}");
    let rows: Value = serde_json::from_str(&said).unwrap();
    history(rows.as_array().unwrap().iter().find(|i| i["title"] == "Blank").unwrap());
    for vault in ["Docs", "CI"] {
        let item = if vault == "Docs" { "Blank" } else { "Deploy" };
        let (ok, said) = cli(&url, &key, &["get", item, "--json", "--vault", vault]);
        assert!(ok && !said.contains("zq-blank") && !said.contains(SENTINEL), "{said}");
        let got: Value = serde_json::from_str(&said).unwrap();
        assert!(got["has_history"] == true && got["password_history"]["count"] == 1, "{got}");
        if vault == "Docs" {
            history(&got);
        }
    }
    for args in [&["get", "Blank"][..], &["get", "Blank", "--json", "--reveal"]] {
        let (ok, said) = cli(&url, &key, args);
        assert!(!ok && said.contains("may not see secrets"), "{args:?}: {said}");
    }
    let (ok, said) = cli(&url, &key, &["edit", "Deploy", "--title", "Renamed"]);
    assert!(!ok && said.contains("may not change items"), "{said}");
    let (ok, said) = cli(&url, &key, &["add", "From the CLI", "--vault", "CI"]);
    assert!(ok, "{said}");
    let (ok, said) = cli(&url, &key, &["add", "Nope", "--vault", "Docs"]);
    assert!(!ok, "{said}");
    let _ = std::fs::remove_dir_all(&dir);

    alice.sync().unwrap();
    assert!(alice.find("Signup", Some(&ci)).len() == 1 && alice.find("From the CLI", Some(&ci)).len() == 1);
    assert_eq!(alice.vaults[&ci].get(&deploy).unwrap().title, "Deploy");
    assert_eq!(alice.items(Some(&docs), false).count(), 3);

    // Narrowed while its MCP server runs: the tools follow at once. And with names only, a password is generated.
    let mut m = Mcp::start(&url, &key, true);
    assert!(m.tool_names().contains(&"run_with_secrets".to_string()));
    alice.set_agent_access(&ci, "bot", Policy { changes: Changes::Add, ..names }, None).unwrap();
    let (text, err) = m.tool("run_with_secrets", json!({"command": ["true"], "env": {"X": "pt://CI/Deploy/password"}}));
    assert!(err && text.contains("unknown tool"), "{text}");
    drop(m);
    let (ok, said) = cli(&url, &key, &["add", "Chosen", "--vault", "CI", "--password"]);
    assert!(!ok && said.contains("names only") && said.contains("--generate"), "{said}");
    for chosen in [&["--concealed", "PIN=0000"][..], &["--notes", "guess"], &["--field", "code=1234"]] {
        let (ok, said) = cli(&url, &key, &[&["add", "Chosen", "--vault", "CI"][..], chosen].concat());
        assert!(!ok && said.contains("names only"), "{chosen:?}: {said}");
    }
    let (ok, said) = cli(&url, &key, &["add", "Generated", "--vault", "CI", "--generate"]);
    assert!(ok, "{said}");
}

/// Tags and Watchtower for agents (DESIGN "Agents"), over the real `plaintext mcp` and CLI: an agent with names only and
/// edit in Imported, and use without seeing and no changes in Docs, lists and tidies tags where it may edit, and gets
/// Watchtower's flags without a value; a reader changes no tag.
#[test]
fn tags_and_watchtower_at_every_level() {
    use plaintext_client::plaintext_core::api::{Changes, Contents, Policy};
    let url = server();
    let (_, alice) = Session::signup(Http::new(&url), "alice", "correct horse", None, "test").unwrap();
    let mut alice = alice.unwrap();
    alice.sync().unwrap();
    let imported = alice.create_vault("Imported").unwrap();
    let docs = alice.create_vault("Docs").unwrap();
    let tags = |t: &[&str]| t.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    let shared = format!("{SENTINEL}-shared-Long-enough-to-be-strong-9");
    let put = |alice: &mut Session<Http>, vault: &Hex, it: Item| {
        let id = plaintext_client::plaintext_core::new_item_id();
        alice.put_item(vault, id, it).unwrap();
        id
    };
    let login = |title: &str, password: &str, url: &str, t: &[&str]| Item { kind: "login".into(), title: title.into(), password: password.into(), urls: vec![url.into()], tags: tags(t), ..Default::default() };
    let r1 = put(&mut alice, &imported, login("Reused one", &shared, "https://one.example", &["Starter Kit", "Work"]));
    let r2 = put(&mut alice, &imported, login("Reused two", &shared, "https://two.example", &["Starter Kit"]));
    let weak = put(&mut alice, &imported, login("Weak", "hunter2", "https://weak.example", &["Work"]));
    let http = put(&mut alice, &imported, login("Plain http", &format!("{SENTINEL}-http-Strong-enough-0"), "http://router.example", &["CSV Import 2021-10-28"]));
    let mut old = login("Old", &format!("{SENTINEL}-old-Strong-enough-1"), "https://old.example", &["Starter Kit"]);
    old.archived = true;
    let old = put(&mut alice, &imported, old);
    // Docs has Reused one's password: no vault where it may use secrets tells a names-only one's.
    let probe = put(&mut alice, &docs, login("Probe", &shared, "https://probe.example", &["Starter Kit"]));
    let names = Policy { contents: Contents::Names, changes: Changes::Edit, tags: vec![], ask: false };
    let user = Policy { contents: Contents::Use, changes: Changes::None, tags: vec![], ask: false };
    let (key, _) = alice.new_agent_with("tidy", &[(imported, names), (docs, user)], false, None, |e| e.to_string()).unwrap();

    let mut m = Mcp::start(&url, &key, true);
    assert_eq!(m.tool_names(), ["list_vaults", "list_items", "search_items", "get_item", "find_duplicates", "list_tags", "watchtower", "run_with_secrets", "generate_password", "create_item", "create_wallet", "rename_tag", "remove_tag", "update_item", "create_child_key", "request_access"]);
    // Flags only, by name; reused names the other item in its own level, not the probe.
    let wt = m.ok("watchtower", json!({}));
    let row = |id: Hex| wt["items"].as_array().unwrap().iter().find(|r| r["id"] == json!(id.to_string())).cloned();
    let r1row = row(r1).unwrap();
    assert_eq!((&r1row["flags"], &r1row["reused_with"]), (&json!(["reused", "no_two_factor"]), &json!([r2.to_string()])), "{wt}");
    assert_eq!(row(weak).unwrap()["flags"], json!(["weak", "no_two_factor"]));
    assert_eq!(row(http).unwrap()["flags"], json!(["unsecured", "no_two_factor"]));
    assert!(row(old).is_none(), "archived items are left out");
    let p = row(probe).unwrap();
    assert!(p["flags"] == json!(["no_two_factor"]) && p["reused_with"] == json!([]), "matched across contents levels: {p}");
    let only_docs = m.ok("watchtower", json!({"vault": "Docs"}));
    assert_eq!(only_docs["total"], 1, "{only_docs}");
    assert!(wt["items"].as_array().unwrap().iter().all(|r| r.as_object().unwrap().keys().all(|k| ["id", "vault", "title", "flags", "reused_with"].contains(&k.as_str()))), "{wt}");

    // Tags: counted per vault, archived items too.
    let listed = m.ok("list_tags", json!({}));
    assert_eq!(
        listed["tags"],
        json!([
            {"tag": "CSV Import 2021-10-28", "vault": "Imported", "items": 1},
            {"tag": "Starter Kit", "vault": "Docs", "items": 1},
            {"tag": "Starter Kit", "vault": "Imported", "items": 3},
            {"tag": "Work", "vault": "Imported", "items": 2},
        ])
    );
    // Renamed onto an existing tag: merged, in every vault it may edit; Docs it names as not changed.
    let renamed = m.ok("rename_tag", json!({"from": "Starter Kit", "to": "Work"}));
    assert_eq!(renamed, json!({"items_changed": {"Imported": 3}, "not_changed": ["Docs"]}));
    assert_eq!(m.ok("remove_tag", json!({"tag": "CSV Import 2021-10-28", "vault": "Imported"}))["items_changed"], json!({"Imported": 1}));
    for bad in [json!({"from": "Work", "to": "Job", "vault": "Docs"}), json!({"from": "Starter Kit", "to": "Kit"})] {
        let (text, err) = m.tool("rename_tag", bad);
        assert!(err && text.contains("may not change items"), "{text}");
    }
    let (text, err) = m.tool("rename_tag", json!({"from": "Work", "to": " ", "vault": "Imported"}));
    assert!(err && text.contains("can't be empty"), "{text}");
    let (text, err) = m.tool("rename_tag", json!({"from": "Work", "to": "Work "}));
    assert!(err && text.contains("already called"), "{text}");
    let (text, err) = m.tool("remove_tag", json!({"tag": "Nope", "vault": "Imported"}));
    assert!(err && text.contains("no item in Imported is tagged"), "{text}");
    // update_item sets tags at names level too.
    m.ok("update_item", json!({"id": weak.to_string(), "tags": ["Personal", "Work"]}));
    assert!(!m.said.contains(SENTINEL) && !m.said.contains("hunter2"), "a value reached the model: {}", m.said);
    drop(m);

    // The CLI: Watchtower at names level, flags only; a reader's rename is refused.
    let (ok, out) = cli(&url, &key, &["watchtower", "--json"]);
    assert!(ok && out.contains("\"weak\"") && out.contains(&r2.to_string()) && !out.contains(SENTINEL) && !out.contains("hunter2"), "{out}");
    let (ok, out) = cli(&url, &key, &["watchtower", "--vault", "Imported"]);
    assert!(ok && out.contains("Weak") && out.contains("no 2FA code saved") && !out.contains("Probe"), "{out}");
    let (ok, out) = cli(&url, &key, &["tag", "ls"]);
    assert!(ok && out.contains("Personal") && out.contains("Starter Kit") && !out.contains("CSV Import"), "{out}");
    let (ok, out) = cli(&url, &key, &["tag", "rename", "Starter Kit", "Kit", "--vault", "Docs"]);
    assert!(!ok && out.contains("may not change items"), "{out}");
    let (ro, _) = alice.new_agent("ro", &docs, Role::Reader, false, None, |e| e.to_string()).unwrap();
    let mut m = Mcp::start(&url, &ro, false);
    assert!(!m.tool_names().iter().any(|t| t.ends_with("_tag") && t != "list_tags"));
    let (text, err) = m.tool("remove_tag", json!({"tag": "Starter Kit"}));
    assert!(err && text.contains("unknown tool"), "{text}");
    drop(m);
    let (ok, out) = cli(&url, &ro, &["tag", "rm", "Starter Kit"]);
    assert!(!ok && out.contains("may not change items"), "{out}");

    // Limited to the tag in Docs (ignoring case) but not in Spare: a removal that would take Probe out of its reach
    // changes neither vault. Spare's id sorts first, so it would be pushed before Docs refused.
    let spare = loop {
        let v = alice.create_vault("Spare").unwrap();
        if v < docs {
            break v;
        }
    };
    let s1 = put(&mut alice, &spare, login("Spare one", &format!("{SENTINEL}-spare-Strong-enough-2"), "https://spare.example", &["Starter Kit"]));
    let scoped = Policy { contents: Contents::Names, changes: Changes::Edit, tags: tags(&["starter kit"]), ask: false };
    let free = Policy { contents: Contents::Names, changes: Changes::Edit, tags: vec![], ask: false };
    let (sk, _) = alice.new_agent_with("scoped", &[(docs, scoped), (spare, free)], false, None, |e| e.to_string()).unwrap();
    let (ok, out) = cli(&url, &sk, &["tag", "rm", "Starter Kit"]);
    assert!(!ok && out.contains("may only change items tagged starter kit in Docs, and that would take \"Probe\""), "checked before any push: {out}");

    alice.sync().unwrap();
    assert_eq!(alice.vaults[&spare].get(&s1).unwrap().tags, tags(&["Starter Kit"]), "Spare unchanged too");
    let t = |v: &Hex, id: &Hex| alice.vaults[v].get(id).unwrap().tags.clone();
    assert_eq!((t(&imported, &r1), t(&imported, &r2), t(&imported, &old)), (tags(&["Work"]), tags(&["Work"]), tags(&["Work"])), "merged, each once");
    assert_eq!((t(&imported, &http), t(&imported, &weak), t(&docs, &probe)), (tags(&[]), tags(&["Personal", "Work"]), tags(&["Starter Kit"])));
    assert!(alice.vaults[&imported].get(&old).unwrap().archived && alice.vaults[&imported].get(&r1).unwrap().history.len() == 1, "a new version each");
}

/// Ask me first (DESIGN "Agents"): a CLI run waits for its owner's approval with a message saying so, then goes on; one
/// turned down goes on without the vault. `plaintext mcp` doesn't wait at start: each answer says what it waits for.
#[test]
fn sessions_wait_for_the_owner() {
    use plaintext_client::plaintext_core::api::{Changes, Contents, Policy};
    let url = server();
    let (_, alice) = Session::signup(Http::new(&url), "alice", "correct horse", None, "test").unwrap();
    let mut alice = alice.unwrap();
    alice.sync().unwrap();
    let ci = alice.create_vault("CI").unwrap();
    let mut d = loaded("login", "Deploy", 1);
    d.password = "tok-deploy".into();
    alice.put_item(&ci, plaintext_client::plaintext_core::new_item_id(), d).unwrap();
    let ask = Policy { contents: Contents::Use, changes: Changes::None, tags: vec![], ask: true };
    let (key, _) = alice.new_agent_with("bot", &[(ci, ask)], false, None, |e| e.to_string()).unwrap();
    let dir = std::env::temp_dir().join(format!("plaintext-ask-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (tpl, out) = (dir.join("ci.tpl"), dir.join("out"));
    std::fs::write(&tpl, "{{ pt://CI/Deploy/password }}").unwrap();

    // Runs `inject`, answers its request once it says it waits (`allow`), and gives (success, what it said).
    let run = |allow: bool| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_plaintext"))
            .args(["inject", "-i", tpl.to_str().unwrap(), "-o", out.to_str().unwrap()])
            .env("PLAINTEXT_SERVER", &url)
            .env("PLAINTEXT_AGENT_KEY", &key)
            .stdin(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut err = BufReader::new(child.stderr.take().unwrap());
        let mut said = String::new();
        err.read_line(&mut said).unwrap();
        assert!(said.contains("waiting for alice to approve this session (") && said.contains(") in their Plaintext Inbox: until then 1 vault stays closed"), "{said}");
        let w = alice.approvals().unwrap();
        assert_eq!((w.len(), w[0].agent.as_str(), w[0].vault), (1, "bot", ci));
        assert!(said.contains(&format!("({})", w[0].session)), "the card's code is the one it printed: {said}");
        alice.answer_approval(&w[0].id, allow).unwrap();
        let mut rest = String::new();
        std::io::Read::read_to_string(&mut err, &mut rest).unwrap();
        (child.wait().unwrap().success(), said + &rest)
    };
    let (ok, said) = run(true);
    assert!(ok && std::fs::read_to_string(&out).unwrap() == "tok-deploy", "{said}");
    assert!(said.contains("approved"), "{said}");
    let (ok, said) = run(false);
    assert!(!ok && said.contains("turned this session down"), "{said}");

    // MCP: up at once, saying why CI is missing, and CI is there once its session is let in.
    let mut m = Mcp::start(&url, &key, false);
    assert!(m.tool_names().contains(&"run_with_secrets".to_string()), "every tool while a vault waits: clients read them once");
    let (text, err) = m.tool("list_vaults", json!({}));
    assert!(!err && text.contains("Note: waiting for alice to approve this session") && !text.contains("\"CI\""), "{text}");
    let w = alice.approvals().unwrap();
    alice.answer_approval(&w[0].id, true).unwrap();
    let (text, err) = m.tool("list_vaults", json!({}));
    assert!(!err && text.contains("\"CI\"") && !text.contains("waiting"), "{text}");
    let ran = m.ok("run_with_secrets", json!({"command": ["sh", "-c", "echo got $X"], "env": {"X": "pt://CI/Deploy/password"}}));
    assert!(ran.as_str().unwrap().contains("got [secret]"), "{ran}");
    drop(m);
    // Saying who it is, or asking for access, opens no vault: nothing waits, and the owner is asked nothing.
    let (ok, said) = cli(&url, &key, &["whoami"]);
    assert!(ok && said.starts_with("bot") && !said.contains("waiting"), "{said}");
    let (ok, said) = cli(&url, &key, &["request", "access to Prod, please", "--to", "alice"]);
    assert!(ok && said.contains("Asked alice") && !said.contains("waiting"), "{said}");
    // Neither takes anything back on its way out, so an empty Inbox means none was filed.
    assert!(alice.approvals().unwrap().is_empty(), "no request filed");
    // An organizer waiting for a vault still lists no tool that shows or uses a value.
    let organize = Policy { contents: Contents::Names, changes: Changes::Delete, tags: vec![], ask: true };
    let (okey, _) = alice.new_agent_with("tidy", &[(ci, organize)], true, None, |e| e.to_string()).unwrap();
    let mut o = Mcp::start(&url, &okey, true);
    let names = o.tool_names();
    assert!(names.contains(&"merge_items".to_string()) && !names.iter().any(|n| n == "run_with_secrets" || n == "read_secret"), "{names:?}");
    let _ = std::fs::remove_dir_all(&dir);
}
