//! "Compare with Another Tree…": choose a file, review what it suggests, add what you tick.
//! The core does the matching and the applying (`docs/compare.md`); this only shows it.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::Path;
use std::rc::Rc;

use adw::prelude::*;
use famille_core::compare::{self, Attach, Comparison, Selection};
use famille_core::edit::IdSource;
use famille_core::model::{Id, Timestamp, Tree};
use gtk::gio;

use crate::window::Ui;

/// Asks for the other tree's file, then compares.
pub fn choose(ui: &Rc<Ui>) {
    let filters = gio::ListStore::new::<gtk::FileFilter>();
    let f = gtk::FileFilter::new();
    f.set_name(Some("Family trees (.famille, .txt, .ged, .gdz)"));
    f.add_suffix(famille_core::EXTENSION);
    f.add_suffix(famille_core::OLD_EXTENSION);
    for ext in famille_core::import::EXTENSIONS {
        f.add_suffix(ext);
    }
    filters.append(&f);
    let dialog = gtk::FileDialog::builder()
        .title("Compare with Another Tree")
        .filters(&filters)
        .modal(true)
        .build();
    let w = Rc::downgrade(ui);
    dialog.open(Some(&ui.window), gio::Cancellable::NONE, move |res| {
        if let (Some(ui), Ok(file)) = (w.upgrade(), res)
            && let Some(path) = file.path()
        {
            compare_with(&ui, &path);
        }
    });
}

/// Opens a .famille file, or imports any other kind, without touching the open tree.
fn read_tree(path: &Path) -> Result<Tree, String> {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if ext == famille_core::EXTENSION || ext == famille_core::OLD_EXTENSION {
        famille_core::file::open(path)
            .map(|o| o.document.tree)
            .map_err(|e| e.to_string())
    } else {
        famille_core::import::from_path(path, &mut IdSource::Random, Timestamp::now())
            .map(|i| i.document.tree)
            .map_err(|e| e.to_string())
    }
}

/// Compares the open tree with the one in `path` and shows what it suggests.
pub fn compare_with(ui: &Rc<Ui>, path: &Path) {
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let theirs = match read_tree(path) {
        Ok(t) => t,
        Err(e) => return ui.toast(&format!("Couldn't read {file_name}: {e}")),
    };
    let Some(c) = ui.with_tree(|mine| compare::compare(mine, &theirs)) else {
        return;
    };
    if c.missing.is_empty() && c.fields.is_empty() {
        let msg = if c.matches.is_empty() {
            format!("Found no one from your tree in {file_name}")
        } else {
            format!(
                "Nothing new in {file_name}: {} people in both trees",
                c.matches.len()
            )
        };
        return ui.toast(&msg);
    }
    review(ui, &file_name, theirs, c);
}

/// Shows what `theirs` suggests (from `source`: a file name, or WikiTree) and applies what is ticked.
pub fn review(ui: &Rc<Ui>, source: &str, theirs: Tree, c: Comparison) {
    let Some(mine) = ui.with_tree(Tree::clone) else {
        return;
    };
    let page = adw::PreferencesPage::new();
    page.set_description(&format!(
        "{}. Tick what to add to yours; you can undo it afterwards.",
        match c.matches.len() {
            1 => "1 person is in both trees".to_owned(),
            n => format!("{n} people are in both trees"),
        }
    ));

    // New people, in the order the core found them: each comes after whom they attach to.
    let people: Rc<RefCell<Vec<(Id, Attach, gtk::CheckButton)>>> = Rc::default();
    if !c.missing.is_empty() {
        let group = adw::PreferencesGroup::builder()
            .title(format!("People Only in {source}"))
            .build();
        for m in &c.missing {
            let Some(p) = theirs.person(m.theirs) else {
                continue;
            };
            let check = gtk::CheckButton::builder()
                .active(true)
                .valign(gtk::Align::Center)
                .build();
            let row = adw::ActionRow::builder()
                .title(compare::describe_person(p))
                .subtitle(capitalise(&m.describe(&mine, &theirs)))
                .use_markup(false)
                .activatable_widget(&check)
                .build();
            row.add_prefix(&check);
            group.add(&row);
            people.borrow_mut().push((m.theirs, m.attach_to, check));
        }
        page.add(&group);
    }
    // Someone attached to an unticked person can't be added: untick and dim them too.
    let sync = {
        let people = people.clone();
        move || {
            let list = people.borrow();
            let mut on: BTreeMap<Id, bool> = BTreeMap::new();
            for (id, attach, check) in list.iter() {
                let ok = match attach {
                    Attach::Mine(_) => true,
                    Attach::Theirs(x) => on.get(x).copied().unwrap_or(false),
                };
                check.set_sensitive(ok);
                on.insert(*id, ok && check.is_active());
            }
        }
    };
    let sync = Rc::new(sync);
    for (_, _, check) in people.borrow().iter() {
        let s = sync.clone();
        check.connect_toggled(move |_| s());
    }

    // Facts, grouped by your person.
    let facts: Rc<RefCell<Vec<(Id, compare::Field, gtk::CheckButton)>>> = Rc::default();
    let mut by_person: BTreeMap<Id, Vec<&compare::FieldSuggestion>> = BTreeMap::new();
    for f in &c.fields {
        by_person.entry(f.mine).or_default().push(f);
    }
    for (id, list) in by_person {
        let Some(p) = mine.person(id) else {
            continue;
        };
        let group = adw::PreferencesGroup::builder()
            .title(compare::describe_person(p))
            .build();
        for f in list {
            let check = gtk::CheckButton::builder()
                .active(!f.conflict)
                .valign(gtk::Align::Center)
                .build();
            let subtitle = if f.conflict {
                format!("Yours: {}  ·  Theirs: {}", f.mine_value, f.theirs_value)
            } else {
                f.theirs_value.clone()
            };
            let row = adw::ActionRow::builder()
                .title(if f.conflict {
                    format!("{} (differs)", f.field.label())
                } else {
                    f.field.label().to_owned()
                })
                .subtitle(subtitle)
                .subtitle_lines(3)
                .use_markup(false)
                .activatable_widget(&check)
                .build();
            row.add_prefix(&check);
            group.add(&row);
            facts.borrow_mut().push((f.mine, f.field, check));
        }
        page.add(&group);
    }

    let add = gtk::Button::builder()
        .label("_Add Selected")
        .use_underline(true)
        .build();
    add.add_css_class("suggested-action");
    let header = adw::HeaderBar::new();
    header.pack_end(&add);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&header);
    toolbar.set_content(Some(&page));
    let dialog = adw::Dialog::builder()
        .title(format!("Add from {source}"))
        .content_width(560)
        .content_height(640)
        .child(&toolbar)
        .build();

    let source = source.to_owned();
    let w = Rc::downgrade(ui);
    let d = dialog.clone();
    add.connect_clicked(move |_| {
        let Some(ui) = w.upgrade() else {
            return;
        };
        let selection = Selection {
            people: people
                .borrow()
                .iter()
                .filter(|(_, _, c)| c.is_active() && c.is_sensitive())
                .map(|(id, _, _)| *id)
                .collect(),
            fields: facts
                .borrow()
                .iter()
                .filter(|(_, _, c)| c.is_active())
                .map(|(id, f, _)| (*id, *f))
                .collect(),
        };
        let facts = selection.fields.len();
        d.close();
        if let Some(added) = ui.edit(true, |e| e.apply_comparison(&theirs, &c, &selection)) {
            ui.toast(&format!(
                "Added {} people and {facts} facts from {source}",
                added.len()
            ));
        }
    });
    dialog.present(Some(&ui.window));
}

fn capitalise(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}
