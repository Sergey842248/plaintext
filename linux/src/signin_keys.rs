//! Settings → the account → Security keys for signing in (DESIGN "Signing in with a security key"): the keys a new
//! device's sign-in needs besides the password and Secret Key, with how many recovery codes are left. Adding one asks
//! the key itself over USB (`plaintext_ffi::usb_key`), as the CLI does; removing one takes the password.

use crate::l10n::{lookup, t, tf};
use crate::model::{Model, error_text};
use crate::settings::{PasswordRun, day, group, password_dialog};
use crate::store::Known;
use crate::ui::{self, boxed_list, label, vbox};
use adw::prelude::*;
use gtk::glib;
use plaintext_ffi::{SigninKeyAnswer, SigninKeysData};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use zeroize::Zeroizing;

/// What the group says under its title, from what the server keeps.
fn description(k: &SigninKeysData) -> String {
    if k.keys.is_empty() {
        return t("Signing in on a new device can also need a security key, besides your password and Secret Key. Plug one in to add it.").into();
    }
    // Whole sentences, one after another.
    let mut s = vec![tf("Signing in on a new device needs one of these keys, besides your password and Secret Key. {n} recovery codes left.", &[("n", &k.codes_left)])];
    if k.direct_only {
        s.push(t("Only the key itself or a recovery code signs in: the approval page is refused.").into());
    }
    s.push(t("Adding another key or removing one works only where you signed in with a key itself or a recovery code, not with the approval page.").into());
    s.join(" ")
}

pub fn group_for(model: &Rc<Model>, k: &Known) -> adw::PreferencesGroup {
    let g = group(t("Security keys for signing in"));
    let list = boxed_list();
    g.add(&list);
    let add = ui::pill(t("Add a security key"), false);
    add.set_halign(gtk::Align::Start);
    add.set_margin_top(10);
    add.set_visible(false);
    g.add(&add);
    // The credential ids already added, so the same key isn't added twice.
    let have: Rc<RefCell<Vec<Vec<u8>>>> = Rc::default();
    let fill: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::default();
    let f2 = Rc::downgrade(&fill);
    // The latest read: an older one finishing after it doesn't bring back a key removed since.
    let reads = Rc::new(Cell::new(0u32));
    let (m, kk, l, gw, aw, have2) = (model.clone(), k.clone(), list.downgrade(), g.downgrade(), add.downgrade(), have.clone());
    *fill.borrow_mut() = Some(Rc::new(move || {
        let (Some(l), Some(f), Some(g), Some(add)) = (l.upgrade(), f2.upgrade(), gw.upgrade(), aw.upgrade()) else { return };
        let read = reads.get() + 1;
        reads.set(read);
        // The keys read last show at once (UI.md: what's known shows at once), unless a change here put them out of date
        // (`changed`).
        let known = m.cache.borrow().signin_keys.get(&kk.id).cloned();
        match known {
            Some(d) => draw(&l, &g, &add, &have2, &m, &kk, &f, d),
            None => {
                l.remove_all();
                l.set_visible(true);
                // A key's row: its icon, name and when it was added, and Remove.
                ui::skeleton_rows(&l, 3, Some(80));
                // The list's frame too, or a quick read would flash an empty one.
                ui::reveal_later(&l);
            }
        }
        let (m, kk, l, gw, aw, have, reads) = (m.clone(), kk.clone(), l.downgrade(), gw.clone(), aw.clone(), have2.clone(), reads.clone());
        let e = m.epoch();
        glib::spawn_future_local(async move {
            let id = kk.id.clone();
            let r = m.call(move |c| c.signin_keys(id)).await;
            let (Some(l), Some(g), Some(add)) = (l.upgrade(), gw.upgrade(), aw.upgrade()) else { return };
            if m.epoch() != e || reads.get() != read || m.account(&kk.id).is_none() {
                return;
            }
            let known = m.cache.borrow().signin_keys.get(&kk.id).cloned();
            match r {
                // Drawn already, from what was kept: drawing it again would lose the focus, and put back the switch
                // under an open dialog.
                Ok(d) if known.as_ref() == Some(&d) => {}
                Ok(d) => {
                    m.cache.borrow_mut().signin_keys.insert(kk.id.clone(), d.clone());
                    draw(&l, &g, &add, &have, &m, &kk, &f, d);
                }
                // Reading them again failed: the ones read before stay.
                Err(_) if known.is_some() => {}
                Err(x) => {
                    l.remove_all();
                    l.set_opacity(1.0);
                    let row = adw::ActionRow::new();
                    row.set_title(&glib::markup_escape_text(&error_text(&x)));
                    let retry = ui::button(t("Try again"), &["flat"]);
                    retry.set_valign(gtk::Align::Center);
                    let f = f.clone();
                    retry.connect_clicked(move |_| {
                        let g = f.borrow().clone();
                        if let Some(g) = g {
                            g();
                        }
                    });
                    row.add_suffix(&retry);
                    l.append(&row);
                }
            }
        });
    }));
    let f = fill.borrow().clone();
    if let Some(f) = f {
        f();
    }
    let (m, kk, fw) = (model.clone(), k.clone(), Rc::downgrade(&fill));
    add.connect_clicked(move |b| {
        let Some(f) = fw.upgrade() else { return };
        add_key(b, &m, &kk, have.borrow().clone(), f);
    });
    // Kept with the list: its rows hold it only weakly.
    let keep = RefCell::new(Some(fill));
    list.connect_destroy(move |_| drop(keep.take()));
    g
}

/// The keys in `l`, in place of what it showed, with what goes with them.
#[allow(clippy::too_many_arguments)]
fn draw(l: &gtk::ListBox, g: &adw::PreferencesGroup, add: &gtk::Button, have: &Rc<RefCell<Vec<Vec<u8>>>>, m: &Rc<Model>, kk: &Known, f: &Rc<RefCell<Option<Rc<dyn Fn()>>>>, data: SigninKeysData) {
    l.remove_all();
    l.set_opacity(1.0);
    g.set_description(Some(&description(&data)));
    add.set_visible(true);
    l.set_visible(!data.keys.is_empty());
    *have.borrow_mut() = data.keys.iter().map(|k| k.id.clone()).collect();
    let last = data.keys.len() == 1;
    let (has, direct) = (!data.keys.is_empty(), data.direct_only);
    for key in data.keys {
        let row = adw::ActionRow::new();
        row.set_title(&glib::markup_escape_text(&key.name));
        row.set_subtitle(&glib::markup_escape_text(&tf("Added {date}", &[("date", &day(key.added))])));
        row.add_prefix(&gtk::Image::from_icon_name("auth-fingerprint-symbolic"));
        let rm = ui::button(t("Remove"), &["flat", "error"]);
        rm.set_valign(gtk::Align::Center);
        rm.update_property(&[gtk::accessible::Property::Label(&tf("Remove {name}", &[("name", &key.name)]))]);
        let (m, kk, f) = (m.clone(), kk.clone(), f.clone());
        rm.connect_clicked(move |b| remove(b, &m, &kk, &key.name, key.id.clone(), last, f.clone()));
        row.add_suffix(&rm);
        l.append(&row);
    }
    if has {
        let codes = adw::ActionRow::new();
        codes.set_title(t("New recovery codes"));
        codes.set_subtitle(t("The ones you have now stop working"));
        codes.set_activatable(true);
        codes.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
        // Weak: the group holds these rows.
        let (m2, kk2, f2, g2) = (m.clone(), kk.clone(), f.clone(), g.downgrade());
        codes.connect_activated(move |_| {
            if let Some(g) = g2.upgrade() {
                new_codes(&g, &m2, &kk2, f2.clone());
            }
        });
        l.append(&codes);
        let sw = adw::SwitchRow::new();
        sw.set_title(t("Refuse sign-ins approved on the server’s page"));
        sw.set_subtitle(t("Then only a key asked by the device signing in (the Plaintext apps, the CLI, the browser extension or the web app), or a recovery code, finishes a sign-in. An iPad then needs a recovery code to sign in, except on Plaintext Cloud."));
        sw.set_active(direct);
        let (m2, kk2, f2, g2) = (m.clone(), kk.clone(), f.clone(), g.downgrade());
        sw.connect_active_notify(move |s| {
            if let Some(g) = g2.upgrade().filter(|_| s.is_active() != direct) {
                set_direct(&g, &m2, &kk2, s.is_active(), f2.clone());
            }
        });
        l.append(&sw);
    }
}

fn refill(f: &Rc<RefCell<Option<Rc<dyn Fn()>>>>) {
    let g = f.borrow().clone();
    if let Some(g) = g {
        g();
    }
}

/// The keys changed: what was read before is out of date, so they're read again with placeholders meanwhile.
fn changed(m: &Model, account: &str, f: &Rc<RefCell<Option<Rc<dyn Fn()>>>>) {
    m.cache.borrow_mut().signin_keys.remove(account);
    refill(f);
}

fn remove(parent: &gtk::Button, model: &Rc<Model>, k: &Known, name: &str, id: Vec<u8>, last: bool, fill: Rc<RefCell<Option<Rc<dyn Fn()>>>>) {
    // Whole sentences, one after another.
    let text = [
        if last { t("It’s the last one, so signing in won’t need a key any more, and the recovery codes stop working.") } else { t("Signing in won't take this key any more.") },
        t("Your server allows this only if this computer signed in with the key itself or a recovery code. If it signed in through the approval page, remove the key from the CLI or the web app instead."),
    ]
    .join(" ");
    let (m, kk, name2) = (model.clone(), k.clone(), name.to_string());
    let run: PasswordRun = Rc::new(move |password| {
        let (m, kk, id, fill, name) = (m.clone(), kk.clone(), id.clone(), fill.clone(), name2.clone());
        Box::pin(async move {
            let sk = m.keys.secret_key(&kk.id).ok_or(t("This device lost its copy of the Secret Key. Sign in again with your Emergency Kit."))?.to_string();
            let e = m.epoch();
            let account = kk.id.clone();
            let r = m.call(move |c| c.remove_signin_key(account, sk, password.to_string(), id)).await;
            if m.epoch() != e {
                return Ok(());
            }
            r.map_err(|x| error_text(&x))?;
            changed(&m, &kk.id, &fill);
            m.toast(&tf("Removed {name}", &[("name", &name)]));
            Ok(())
        })
    });
    password_dialog(parent, &tf("Remove {name}?", &[("name", &name)]), &text, None, t("Remove"), t("Removing"), true, run);
}

/// Replace the recovery codes, shown once.
fn new_codes(parent: &adw::PreferencesGroup, model: &Rc<Model>, k: &Known, fill: Rc<RefCell<Option<Rc<dyn Fn()>>>>) {
    let (m, kk, pw) = (model.clone(), k.clone(), parent.downgrade());
    let run: PasswordRun = Rc::new(move |password| {
        let (m, kk, fill, pw) = (m.clone(), kk.clone(), fill.clone(), pw.clone());
        Box::pin(async move {
            let sk = m.keys.secret_key(&kk.id).ok_or(t("This device lost its copy of the Secret Key. Sign in again with your Emergency Kit."))?.to_string();
            let e = m.epoch();
            let account = kk.id.clone();
            let r = m.call(move |c| c.new_recovery_codes(account, sk, password.to_string())).await;
            // A lock mid-call: the server may have replaced the codes, and they can't be shown now.
            if m.epoch() != e {
                m.after_unlock(t("Plaintext locked before it could show your new recovery codes, so the old ones may no longer work. Make new ones again under Settings → your account.").into());
                return Ok(());
            }
            let codes = r.map_err(|x| match x {
                // No answer: the server may have made them all the same.
                plaintext_ffi::PlaintextError::Network { .. } => [error_text(&x), t("Your old recovery codes may no longer work, so make new ones again.").into()].join(" "),
                x => error_text(&x),
            })?;
            if let Some(p) = pw.upgrade() {
                recovery_codes(&p, &m, codes);
            }
            changed(&m, &kk.id, &fill);
            Ok(())
        })
    });
    password_dialog(parent, t("New recovery codes?"), t("The recovery codes you have now stop working, and the new ones show once."), None, t("Make new codes"), t("Making codes"), false, run);
}

/// Refuse (`on`) or allow sign-ins approved on the server's page. Closing the dialog reloads the group, which also
/// puts the switch back when nothing changed.
fn set_direct(parent: &adw::PreferencesGroup, model: &Rc<Model>, k: &Known, on: bool, fill: Rc<RefCell<Option<Rc<dyn Fn()>>>>) {
    let (title, text, yes, doing) = if on {
        (t("Refuse the approval page?"), t("Sign-ins approved on the server's page stop working, and the devices your key didn't let in are signed out. Signing in on a computer then takes your key itself, or a recovery code."), t("Refuse"), t("Refusing"))
    } else {
        (t("Allow the approval page again?"), t("Sign-ins can then be approved on the server's page with your key again."), t("Allow"), t("Allowing"))
    };
    let (m, kk) = (model.clone(), k.clone());
    let run: PasswordRun = Rc::new(move |password| {
        let (m, kk) = (m.clone(), kk.clone());
        Box::pin(async move {
            let sk = m.keys.secret_key(&kk.id).ok_or(t("This device lost its copy of the Secret Key. Sign in again with your Emergency Kit."))?.to_string();
            let e = m.epoch();
            let account = kk.id.clone();
            let r = m.call(move |c| c.set_signin_direct_only(account, sk, password.to_string(), on)).await;
            if m.epoch() != e {
                return Ok(());
            }
            r.map_err(|x| error_text(&x))?;
            // Read again when the dialog closes.
            m.cache.borrow_mut().signin_keys.remove(&kk.id);
            m.toast(if on { t("The approval page is refused now") } else { t("The approval page works again") });
            Ok(())
        })
    });
    password_dialog(parent, title, text, None, yes, doing, on, run).connect_closed(move |_| refill(&fill));
}

/// Add the plugged-in key: its name, the password and the key's PIN, then two touches (one makes the credential, one
/// proves it, within the two minutes the server takes the proof). The first key brings recovery codes.
fn add_key(parent: &gtk::Button, model: &Rc<Model>, k: &Known, exclude: Vec<Vec<u8>>, fill: Rc<RefCell<Option<Rc<dyn Fn()>>>>) {
    let d = adw::Dialog::new();
    d.set_title(t("Add a security key"));
    d.set_content_width(460);
    let body = vbox(12);
    body.append(&label(t("Plug in the key to add, and only that one. Signing in on a new device will then need it, or a recovery code, besides your password and Secret Key."), &["muted"]));
    let list = boxed_list();
    let name = adw::EntryRow::new();
    name.set_title(t("Name"));
    name.set_text(t("Security key"));
    list.append(&name);
    let pw = adw::PasswordEntryRow::new();
    pw.set_title(t("Password"));
    list.append(&pw);
    let pin = adw::PasswordEntryRow::new();
    pin.set_title(t("Security key PIN"));
    list.append(&pin);
    body.append(&list);
    body.append(&label(t("Leave the PIN empty if your key has none."), &["muted", "caption"]));
    let status = label("", &["heading"]);
    status.set_visible(false);
    body.append(&status);
    let error = ui::note("error");
    body.append(&error);
    let go = ui::pill(t("Add"), true);
    go.set_sensitive(false);
    body.append(&go);
    let ready = {
        let (name, pw, go) = (name.downgrade(), pw.downgrade(), go.downgrade());
        move || {
            // Not while it adds.
            if let (Some(n), Some(p), Some(g)) = (name.upgrade(), pw.upgrade(), go.upgrade().filter(|g| !g.has_css_class("busy"))) {
                g.set_sensitive(!n.text().trim().is_empty() && !p.text().is_empty());
            }
        }
    };
    let r = ready.clone();
    name.connect_changed(move |_| r());
    let r = ready.clone();
    pw.connect_changed(move |_| r());
    let g = go.downgrade();
    let activate = move || {
        if let Some(g) = g.upgrade().filter(|g| g.is_sensitive()) {
            g.emit_clicked();
        }
    };
    let a = activate.clone();
    pw.connect_entry_activated(move |_| a());
    pin.connect_entry_activated(move |_| activate());
    // Not closed while the key is being asked: what it answered shows here.
    let busy = Rc::new(std::cell::Cell::new(false));
    d.set_can_close(false);
    let b2 = busy.clone();
    d.connect_close_attempt(move |d| {
        if !b2.get() {
            d.force_close();
        }
    });
    // The codes show over the window: the Add button may be gone with the dialog, or the group refilled.
    let win = parent.root().map(|r| r.downgrade());
    let (m, kk, dd, nw, pww, pinw, status_w) = (model.clone(), k.clone(), d.downgrade(), name.downgrade(), pw.downgrade(), pin.downgrade(), status.downgrade());
    go.connect_clicked(move |b| {
        let (Some(n), Some(p), Some(pn), Some(status)) = (nw.upgrade(), pww.upgrade(), pinw.upgrade(), status_w.upgrade()) else { return };
        if busy.get() {
            return;
        }
        let Some(sk) = m.keys.secret_key(&kk.id) else {
            return ui::set_note(&error, Some(t("This device lost its copy of the Secret Key. Sign in again with your Emergency Kit.")));
        };
        busy.set(true);
        ui::busy(b, t("Adding"));
        ui::set_note(&error, None);
        status.set_visible(true);
        status.set_text(t("Touch your security key to add it."));
        let key_name = n.text().trim().to_string();
        let password = Zeroizing::new(p.text().to_string());
        let pin = Zeroizing::new(pn.text().to_string());
        let (m, kk, dd, error, b, busy, fill, exclude, sk, win, rd) = (m.clone(), kk.clone(), dd.clone(), error.clone(), b.clone(), busy.clone(), fill.clone(), exclude.clone(), sk.to_string(), win.clone(), ready.clone());
        let e = m.epoch();
        glib::spawn_future_local(async move {
            let id = kk.id.clone();
            let pin2 = pin.clone();
            // The first touch: the RP ID a browser on the server's address would use, from Rust.
            let made = m
                .call(move |c| -> Result<(String, Vec<u8>, bool), String> {
                    let req = c.signin_key_request(id).map_err(|x| error_text(&x))?;
                    let key = plaintext_ffi::usb_key::the_key()?;
                    let pin = match (plaintext_ffi::usb_key::has_pin(&key)?, pin2.is_empty()) {
                        (true, true) => return Err(t("This security key has a PIN: type it above.").into()),
                        (true, false) => Some(pin2.as_str()),
                        (false, _) => None,
                    };
                    // Whether the PIN went with it: the proof asks the same way.
                    Ok((req.rp_id.clone(), plaintext_ffi::usb_key::register(&key, &req.rp_id, &exclude, pin)?, pin.is_some()))
                })
                .await;
            let done = |r: Result<Vec<String>, String>| {
                busy.set(false);
                ui::unbusy(&b);
                // The fields may have changed meanwhile.
                rd();
                status.set_visible(false);
                if m.epoch() != e {
                    // The first key's recovery codes show only once, and a lock mid-call hid them.
                    if r.is_ok_and(|c| !c.is_empty()) {
                        m.after_unlock(t("Plaintext locked before it could show the recovery codes for your new security key. Make new ones under Settings → your account.").into());
                    }
                    return;
                }
                match r {
                    Ok(codes) => {
                        if let Some(d) = dd.upgrade() {
                            d.force_close();
                        }
                        changed(&m, &kk.id, &fill);
                        m.toast(t("Security key added"));
                        if let Some(w) = win.as_ref().and_then(|w| w.upgrade()).filter(|_| !codes.is_empty()) {
                            recovery_codes(&w, &m, codes);
                        }
                    }
                    Err(e) => ui::set_note(&error, Some(&lookup(&e))),
                }
            };
            let (rp, registration, with_pin) = match made {
                Ok(x) => x,
                Err(e) => return done(Err(e)),
            };
            if m.epoch() != e {
                return done(Err(String::new()));
            }
            status.set_text(t("Touch it once more, to check it."));
            let id = kk.id.clone();
            let r = m
                .call(move |c| -> Result<Vec<String>, String> {
                    let proof = c.signin_key_proof(id.clone(), registration).map_err(|x| error_text(&x))?;
                    let key = plaintext_ffi::usb_key::the_key()?;
                    let pin = with_pin.then_some(pin.as_str());
                    let (auth_data, signature) = plaintext_ffi::usb_key::prove(&key, &rp, &proof.credential_id, &proof.client_data, pin)?;
                    c.add_signin_key(id, sk, password.to_string(), key_name, proof, SigninKeyAnswer { auth_data, signature }).map_err(|x| error_text(&x))
                })
                .await;
            done(r);
        });
    });
    let tv = adw::ToolbarView::new();
    tv.add_top_bar(&adw::HeaderBar::new());
    tv.set_content(Some(&ui::page_body(&body, 460)));
    d.set_child(Some(&tv));
    d.present(Some(parent));
    pw.grab_focus();
}

/// New recovery codes, shown once: each signs in once instead of the key.
pub fn recovery_codes(parent: &impl IsA<gtk::Widget>, model: &Rc<Model>, codes: Vec<String>) {
    let d = adw::Dialog::new();
    d.set_title(t("Recovery codes"));
    d.set_content_width(420);
    let body = vbox(12);
    body.append(&label(
        t("Each code signs you in once instead of your security key, if you lose it. Keep them somewhere safe, away from this computer: they're shown only now."),
        &[],
    ));
    let text = Zeroizing::new(codes.join("\n"));
    let l = label(&text, &["monospace", "title-3"]);
    l.set_selectable(true);
    body.append(&l);
    let copy = ui::pill(t("Copy"), false);
    let (m, codes) = (model.clone(), text.clone());
    copy.connect_clicked(move |_| m.copy(&codes, t("Recovery codes"), true));
    body.append(&copy);
    let ok = ui::pill(t("I've saved them"), true);
    let dd = d.downgrade();
    ok.connect_clicked(move |_| {
        if let Some(d) = dd.upgrade() {
            d.close();
        }
    });
    body.append(&ok);
    let tv = adw::ToolbarView::new();
    tv.add_top_bar(&adw::HeaderBar::new());
    tv.set_content(Some(&ui::page_body(&body, 420)));
    d.set_child(Some(&tv));
    d.present(Some(parent));
}

#[cfg(test)]
mod tests {
    use plaintext_ffi::{SigninKeyData, SigninKeysData};

    #[test]
    fn the_description_says_what_signing_in_needs() {
        let none = SigninKeysData { keys: vec![], codes_left: 0, direct_only: false, let_in: true };
        assert!(super::description(&none).contains("can also need"));
        let key = SigninKeyData { id: vec![1], name: "YubiKey".into(), rp_id: "example.com".into(), added: 0 };
        let one = SigninKeysData { keys: vec![key], codes_left: 7, direct_only: true, let_in: true };
        let t = super::description(&one);
        assert!(t.contains("7 recovery codes left"));
        assert!(t.contains("the approval page is refused"));
    }
}
