//! "Find on WikiTree…": search, let the user pick the profile, fetch its family and show it in
//! the comparison review. The core builds the URLs and reads the answers (`docs/wikitree.md`);
//! this only fetches, with libsoup on the main loop.

use std::rc::Rc;

use adw::prelude::*;
use famille_core::compare;
use famille_core::edit::IdSource;
use famille_core::import::wikitree::{self, Found};
use famille_core::model::{Id, Timestamp};
use gtk::{gio, glib};
use soup::prelude::*;

use crate::window::Ui;

/// Fetches a URL as text and calls `done` on the main loop.
fn get(url: &str, done: impl FnOnce(Result<String, String>) + 'static) {
    let session = soup::Session::new();
    session.set_user_agent(&format!(
        "Famille/{} (+https://github.com/michaelmassoni/famille)",
        env!("CARGO_PKG_VERSION")
    ));
    session.set_timeout(30);
    let Some(msg) = soup::Message::new("GET", url).ok() else {
        return done(Err("bad request".into()));
    };
    let s = session.clone();
    let m = msg.clone();
    session.send_and_read_async(
        &msg,
        glib::Priority::DEFAULT,
        gio::Cancellable::NONE,
        move |res| {
            let _keep = s;
            let result = match res {
                Ok(bytes) if m.status() == soup::Status::Ok => {
                    Ok(String::from_utf8_lossy(&bytes).into_owned())
                }
                Ok(_) => Err(format!("WikiTree answered {:?}", m.status())),
                Err(e) => Err(e.to_string()),
            };
            done(result);
        },
    );
}

/// Looks a person up: straight to their profile when the WikiTree ID is known, else a search.
pub fn look_up(ui: &Rc<Ui>, person: Id) {
    let Some(Some(p)) = ui.with_tree(|t| t.person(person).cloned()) else {
        return;
    };
    let name = p.display_name();
    if let Some(key) = p.external_ids.get("wikitree") {
        return fetch_family(ui, person, key.clone());
    }
    let Some(url) = wikitree::search_url(&p) else {
        return;
    };
    ui.toast(&format!("Looking up {name} on WikiTree…"));
    let w = Rc::downgrade(ui);
    get(&url, move |res| {
        let Some(ui) = w.upgrade() else { return };
        match res.and_then(|json| wikitree::search_results(&json)) {
            Ok(found) if found.is_empty() => {
                ui.toast(&format!("No one on WikiTree matches {name}"));
            }
            Ok(found) => choose(&ui, person, &name, found),
            Err(e) => ui.toast(&format!("Couldn't search WikiTree: {e}")),
        }
    });
}

/// Lets the user pick which WikiTree profile is their person.
fn choose(ui: &Rc<Ui>, person: Id, name: &str, found: Vec<Found>) {
    let list = gtk::ListBox::new();
    list.add_css_class("boxed-list");
    list.set_selection_mode(gtk::SelectionMode::None);
    list.set_margin_start(12);
    list.set_margin_end(12);
    list.set_margin_bottom(12);
    for f in &found {
        let open = gtk::Button::builder()
            .icon_name("web-browser-symbolic")
            .tooltip_text("Open their profile on wikitree.com")
            .valign(gtk::Align::Center)
            .build();
        open.add_css_class("flat");
        let page = wikitree::profile_page(&f.key);
        let window = ui.window.clone();
        open.connect_clicked(move |_| {
            gtk::UriLauncher::new(&page).launch(Some(&window), gio::Cancellable::NONE, |_| {});
        });
        let detail = if f.detail.is_empty() {
            f.key.clone()
        } else {
            format!("{} · {}", f.detail, f.key)
        };
        let row = adw::ActionRow::builder()
            .title(f.title.as_str())
            .subtitle(detail)
            .use_markup(false)
            .activatable(true)
            .build();
        row.add_suffix(&open);
        list.append(&row);
    }
    let intro = gtk::Label::builder()
        .label(format!(
            "Which of these is {name}? Their WikiTree family is then compared with yours."
        ))
        .wrap(true)
        .xalign(0.0)
        .margin_start(12)
        .margin_end(12)
        .margin_top(6)
        .margin_bottom(12)
        .build();
    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    content.append(&intro);
    content.append(&list);
    let scroll = gtk::ScrolledWindow::builder()
        .child(&content)
        .vexpand(true)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .build();
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&scroll));
    let dialog = adw::Dialog::builder()
        .title("Find on WikiTree")
        .content_width(480)
        .content_height(520)
        .child(&toolbar)
        .build();
    let w = Rc::downgrade(ui);
    let d = dialog.clone();
    list.connect_row_activated(move |_, row| {
        let (Some(ui), Some(f)) = (w.upgrade(), found.get(row.index() as usize)) else {
            return;
        };
        d.close();
        fetch_family(&ui, person, f.key.clone());
    });
    dialog.present(Some(&ui.window));
}

/// Fetches the profile's relatives and ancestors, then shows what they add.
pub fn fetch_family(ui: &Rc<Ui>, person: Id, key: String) {
    ui.toast(&format!("Fetching {key}'s family from WikiTree…"));
    let [relatives, ancestors] = wikitree::family_urls(&key);
    let w = Rc::downgrade(ui);
    get(&relatives, move |first| {
        let w2 = w.clone();
        get(&ancestors, move |second| {
            let Some(ui) = w2.upgrade() else { return };
            let answers = match (first, second) {
                (Ok(a), Ok(b)) => [a, b],
                (Err(e), _) | (_, Err(e)) => {
                    return ui.toast(&format!("Couldn't fetch from WikiTree: {e}"));
                }
            };
            let theirs = match wikitree::family_tree(
                &[&answers[0], &answers[1]],
                &key,
                person,
                &mut IdSource::Random,
                Timestamp::now(),
            ) {
                Ok(t) => t,
                Err(e) => return ui.toast(&e),
            };
            let Some(c) = ui.with_tree(|mine| compare::compare(mine, &theirs)) else {
                return;
            };
            if c.missing.is_empty() && c.fields.is_empty() {
                return ui.toast("WikiTree has nothing to add");
            }
            crate::compare::review(&ui, "WikiTree", theirs, c);
        });
    });
}
