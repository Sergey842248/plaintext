//! The generator's other half (UI.md "The generator"): new usernames, and the history of what was generated and used.

use crate::l10n::{t, tf};
use crate::model::{Model, date_text};
use crate::ui::{self, boxed_list, hbox, label, vbox};
use adw::prelude::*;
use gtk::glib;
use plaintext_ffi::{GeneratedValue, Recipe};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const HIDDEN: &str = "••••••••••••";

/// A sheet with `body` under a header bar.
fn sheet(title: &str, body: &gtk::Box) -> adw::Dialog {
    let d = adw::Dialog::new();
    d.set_title(title);
    d.set_content_width(440);
    let tv = adw::ToolbarView::new();
    tv.add_top_bar(&adw::HeaderBar::new());
    tv.set_content(Some(&ui::page_body(body, 440)));
    d.set_child(Some(&tv));
    d
}

/// The button to the history, in the generator's sheets.
pub fn history_button(model: &Rc<Model>) -> gtk::Button {
    let b = ui::button(t("Generator history"), &["flat"]);
    b.set_halign(gtk::Align::Center);
    let m = model.clone();
    b.connect_clicked(move |b| history(b, &m));
    b
}

/// A username for a new login: a made-up one, or one of the person's own from their Identity items. `site`: the website
/// it's for, for the history.
pub fn usernames(parent: &impl IsA<gtk::Widget>, model: &Rc<Model>, site: &str, on_use: impl Fn(String) + 'static) {
    let on_use = Rc::new(on_use);
    let name = Rc::new(RefCell::new(plaintext_ffi::generate_password(Recipe::Username)));
    let body = vbox(14);
    let d = sheet(t("Generate a username"), &body);
    let preview = label(&name.borrow(), &["code", "monospace", "title-4"]);
    preview.set_selectable(false);
    body.append(&preview);
    let row = hbox(10);
    row.set_homogeneous(true);
    let another = ui::pill(t("Another one"), false);
    let copy = ui::pill(t("Copy"), false);
    row.append(&another);
    row.append(&copy);
    body.append(&row);
    let use_it = ui::pill(t("Use"), true);
    body.append(&use_it);
    let (n, c) = (name.clone(), copy.downgrade());
    another.connect_clicked(move |_| {
        *n.borrow_mut() = plaintext_ffi::generate_password(Recipe::Username);
        preview.set_text(&n.borrow());
        if let Some(c) = c.upgrade() {
            c.set_label(t("Copy"));
        }
    });
    let (m, n, s) = (model.clone(), name.clone(), site.to_string());
    copy.connect_clicked(move |b| {
        m.copy(&n.borrow(), t("Username"), false);
        m.core.record_generated(n.borrow().clone(), true, s.clone());
        b.set_label(t("Copied"));
    });
    let (dd, m, n, s, f) = (d.downgrade(), model.clone(), name, site.to_string(), on_use.clone());
    use_it.connect_clicked(move |_| {
        m.core.record_generated(n.borrow().clone(), true, s.clone());
        f(n.borrow().clone());
        dd.upgrade().into_iter().for_each(|d| {
            d.close();
        });
    });
    let own = model.core.own_names();
    if !own.is_empty() {
        body.append(&label(t("From your identities"), &["heading"]));
        let list = boxed_list();
        for o in own {
            let r = adw::ActionRow::new();
            r.set_title(&glib::markup_escape_text(&o.value));
            r.set_subtitle(&glib::markup_escape_text(&o.title));
            r.set_activatable(true);
            let (dd, f) = (d.downgrade(), on_use.clone());
            r.connect_activated(move |_| {
                f(o.value.clone());
                dd.upgrade().into_iter().for_each(|d| {
                    d.close();
                });
            });
            list.append(&r);
        }
        body.append(&list);
    }
    body.append(&history_button(model));
    d.present(Some(parent));
}

/// What was generated and used here in the last 30 days, latest first, passwords hidden until revealed.
pub fn history(parent: &impl IsA<gtk::Widget>, model: &Rc<Model>) {
    let body = vbox(14);
    let d = sheet(t("Generator history"), &body);
    body.append(&label(t("Passwords and usernames you generated and used in the last 30 days. They stay on this device."), &["muted"]));
    let all = model.core.generated_history();
    let empty = label(t("Nothing here yet. What you copy or use from the generator shows up here."), &["muted"]);
    empty.set_visible(all.is_empty());
    let list = boxed_list();
    list.set_visible(!all.is_empty());
    for g in all {
        list.append(&row(model, g));
    }
    body.append(&list);
    body.append(&empty);
    let clear = ui::pill(t("Clear history"), false);
    clear.add_css_class("destructive-action");
    clear.set_visible(list.is_visible());
    let m = model.clone();
    clear.connect_clicked(move |b| {
        let (m, list, empty, clear) = (m.clone(), list.clone(), empty.clone(), b.downgrade());
        ui::confirm(b, t("Clear the generator history?"), t("What’s in it is gone for good. Passwords you saved stay in your vaults."), t("Clear history"), move || {
            if let Err(e) = m.core.clear_generated_history() {
                return m.show(&e);
            }
            list.remove_all();
            list.set_visible(false);
            empty.set_visible(true);
            clear.upgrade().into_iter().for_each(|c| c.set_visible(false));
        });
    });
    body.append(&clear);
    d.present(Some(parent));
}

fn row(model: &Rc<Model>, g: GeneratedValue) -> adw::ActionRow {
    let what = if g.username { t("Username") } else { t("Password") };
    let r = adw::ActionRow::new();
    r.set_title(&if g.username { glib::markup_escape_text(&g.value) } else { HIDDEN.into() });
    let when = date_text(g.at * 1000);
    let about: Vec<&str> = [g.site.as_str(), if g.username { what } else { "" }, &when].into_iter().filter(|s| !s.is_empty()).collect();
    r.set_subtitle(&glib::markup_escape_text(&about.join(" · ")));
    if !g.username {
        let eye = ui::icon_button("view-reveal-symbolic", &tf("Reveal {label}", &[("label", &what)]));
        let (shown, rr, value) = (Cell::new(false), r.downgrade(), g.value.clone());
        eye.connect_clicked(move |b| {
            let s = !shown.get();
            shown.set(s);
            if let Some(r) = rr.upgrade() {
                r.set_title(&if s { glib::markup_escape_text(&value) } else { HIDDEN.into() });
            }
            b.set_icon_name(if s { "view-conceal-symbolic" } else { "view-reveal-symbolic" });
            let tip = if s { tf("Hide {label}", &[("label", &what)]) } else { tf("Reveal {label}", &[("label", &what)]) };
            b.set_tooltip_text(Some(&tip));
            b.update_property(&[gtk::accessible::Property::Label(&tip)]);
        });
        r.add_suffix(&eye);
    }
    let copy = ui::icon_button("edit-copy-symbolic", &tf("Copy {label}", &[("label", &what)]));
    let m = model.clone();
    copy.connect_clicked(move |_| m.copy(&g.value, what, !g.username));
    r.add_suffix(&copy);
    r
}
