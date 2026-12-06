//! `famille`: a developer tool for the core: import other formats and inspect files.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use famille_core::edit::IdSource;
use famille_core::file;
use famille_core::layout::{self, LayoutOptions};
use famille_core::model::{Id, Person, Timestamp, Tree};
use famille_core::relationship::Relations;
use famille_core::svg;

#[derive(Parser)]
#[command(
    name = "famille",
    version,
    about = "Inspect and convert Famille family trees"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Import a Family Echo FamilyScript (.txt), GEDCOM (.ged) or GEDZIP (.gdz) file into a new
    /// .famille file, with photos found beside it.
    Import {
        input: PathBuf,
        /// Output file (default: the input name with .famille).
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// The tree's name (default: the input file name).
        #[arg(short, long)]
        name: Option<String>,
        /// Replace the output file if it exists.
        #[arg(short, long)]
        force: bool,
    },
    /// Export a .famille file as GEDCOM 7 (.ged), GEDCOM 5.5.1 or GEDZIP with photos (.gdz).
    Export {
        file: PathBuf,
        output: PathBuf,
        /// Write GEDCOM 5.5.1 instead of 7.0 (for older programs; ignored for .gdz).
        #[arg(long)]
        v551: bool,
    },
    /// Draw the whole family around one person as an SVG file.
    RenderSvg {
        file: PathBuf,
        /// Who to draw it around: a name, a Family Echo id or a Famille id (default: the
        /// tree's home person).
        #[arg(long = "home", short = 'H', alias = "focus")]
        focus: Option<String>,
        #[arg(short, long, default_value = "tree.svg")]
        output: PathBuf,
        /// Show relationship labels under each name.
        #[arg(short, long)]
        labels: bool,
        /// Show photos (or initials) in each box.
        #[arg(long)]
        photos: bool,
    },
    /// List how everyone in the tree is related to one person.
    Relations {
        file: PathBuf,
        #[arg(short, long)]
        focus: Option<String>,
    },
    /// Compare a tree with another one (a .famille, FamilyScript, GEDCOM or GEDZIP file): who
    /// they share, who the other has that yours doesn't, and which facts differ. Changes nothing.
    Compare { file: PathBuf, other: PathBuf },
    /// Show what a .famille file contains, and any problems in it.
    Info {
        file: PathBuf,
        /// Also list every person.
        #[arg(short, long)]
        people: bool,
    },
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Import {
            input,
            output,
            name,
            force,
        } => import(&input, output, name, force),
        Command::Info { file, people } => info(&file, people),
        Command::Compare { file, other } => compare(&file, &other),
        Command::Export { file, output, v551 } => {
            let doc = file::open(&file)?.document;
            let gdz = output
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("gdz"));
            let bytes = if gdz {
                famille_core::gedcom::export::export_gedzip(&doc)?
            } else {
                let v = if v551 {
                    famille_core::gedcom::Version::V551
                } else {
                    famille_core::gedcom::Version::V7
                };
                famille_core::gedcom::export::export(&doc, v).into_bytes()
            };
            fs::write(&output, bytes)?;
            println!(
                "Exported {} people to {}",
                doc.tree.living_people().count(),
                output.display()
            );
            Ok(())
        }
        Command::RenderSvg {
            file,
            focus,
            output,
            labels,
            photos,
        } => {
            let opened = file::open(&file)?;
            let tree = &opened.document.tree;
            let focus = find_person(tree, focus.as_deref())?;
            let opts = LayoutOptions {
                show_labels: labels,
                show_photos: photos,
            };
            let l = layout::layout(tree, focus, &layout::Folds::default(), &opts);
            fs::write(&output, svg::render(&l, Some(&opened.document)))?;
            println!(
                "Drew {} boxes around {} into {}",
                l.boxes.len(),
                tree.people[&focus].display_name(),
                output.display()
            );
            Ok(())
        }
        Command::Relations { file, focus } => {
            let opened = file::open(&file)?;
            let tree = &opened.document.tree;
            let focus = find_person(tree, focus.as_deref())?;
            let rel = Relations::new(tree, focus);
            let mut rows: Vec<(String, String)> = tree
                .living_people()
                .map(|(id, p)| (rel.describe(*id), p.display_name()))
                .collect();
            rows.sort();
            for (label, name) in rows {
                println!("{label:<36} {name}");
            }
            Ok(())
        }
    }
}

fn import(input: &Path, output: Option<PathBuf>, name: Option<String>, force: bool) -> Result<()> {
    let output = output.unwrap_or_else(|| input.with_extension("famille"));
    if output.exists() && !force {
        bail!("{} exists; pass --force to replace it", output.display());
    }
    let mut result =
        famille_core::import::from_path(input, &mut IdSource::Random, Timestamp::now())
            .with_context(|| format!("importing {}", input.display()))?;
    if let Some(name) = name {
        result.document.tree.name = name;
    }
    let photos = result.media;
    for w in &result.warnings {
        eprintln!("warning: {w}");
    }
    file::save(&result.document, &output)?;
    let tree = &result.document.tree;
    println!(
        "Imported {} people, {} partnerships, {} parent sets and {} photos into {}",
        tree.people.len(),
        tree.partnerships.len(),
        tree.parent_sets.len(),
        photos,
        output.display()
    );
    Ok(())
}

fn years(p: &Person) -> String {
    let year = |e: &famille_core::model::Event| {
        e.date
            .and_then(|d| d.sort_point().year)
            .map(|y| y.to_string())
    };
    match (year(&p.birth), year(&p.death)) {
        (Some(b), Some(d)) => format!("{b}–{d}"),
        (Some(b), None) => format!("b. {b}"),
        (None, Some(d)) => format!("d. {d}"),
        (None, None) => String::new(),
    }
}

fn info(path: &Path, list_people: bool) -> Result<()> {
    let opened = file::open(path).with_context(|| format!("opening {}", path.display()))?;
    let tree = &opened.document.tree;
    let live = |deleted: bool| !deleted;
    println!("{} ({})", tree.name, tree.id);
    println!(
        "format version {}{}",
        tree.version,
        if opened.read_only {
            " (read-only: newer than this tool)"
        } else {
            ""
        }
    );
    println!(
        "people:       {}",
        tree.people
            .values()
            .filter(|p| live(p.meta.deleted))
            .count()
    );
    println!(
        "partnerships: {}",
        tree.partnerships
            .values()
            .filter(|p| live(p.meta.deleted))
            .count()
    );
    println!(
        "parent sets:  {}",
        tree.parent_sets
            .values()
            .filter(|p| live(p.meta.deleted))
            .count()
    );
    println!(
        "media:        {} ({} files)",
        tree.media.values().filter(|m| live(m.meta.deleted)).count(),
        opened.document.media.len()
    );
    println!(
        "fields:       {}",
        tree.fields
            .values()
            .filter(|f| live(f.meta.deleted))
            .count()
    );
    if let Some(home) = tree.home().and_then(|id| tree.person(id)) {
        println!("home person:  {}", home.display_name());
    }
    if list_people {
        let mut people: Vec<_> = tree.living_people().collect();
        people.sort_by_key(|(_, p)| (p.name.surname.clone(), p.name.given.clone()));
        for (id, p) in people {
            println!("  {id}  {}  {}", p.display_name(), years(p));
        }
    }
    if opened.issues.is_empty() {
        println!("no problems found");
    } else {
        println!("{} problems:", opened.issues.len());
        for issue in &opened.issues {
            println!("  {issue}");
        }
    }
    Ok(())
}

/// Finds a person by Famille id, Family Echo id or (part of) their name.
fn find_person(tree: &Tree, query: Option<&str>) -> Result<Id> {
    let Some(q) = query else {
        return tree.home().context("the tree has no people");
    };
    if let Ok(id) = q.parse::<Id>()
        && tree.person(id).is_some()
    {
        return Ok(id);
    }
    let q_lower = q.to_lowercase();
    let matches: Vec<(Id, String)> = tree
        .living_people()
        .filter(|(_, p)| {
            p.external_ids.values().any(|v| v == q)
                || p.display_name().to_lowercase().contains(&q_lower)
        })
        .map(|(id, p)| (*id, p.display_name()))
        .collect();
    match matches.as_slice() {
        [(id, _)] => Ok(*id),
        [] => bail!("nobody matches {q:?}"),
        many => {
            let names: Vec<String> = many.iter().map(|(id, n)| format!("  {id}  {n}")).collect();
            bail!(
                "{q:?} matches several people; use an id:\n{}",
                names.join("\n")
            )
        }
    }
}

/// Opens a .famille file, or imports any other kind.
fn open_any(path: &Path) -> Result<Tree> {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if ext == famille_core::EXTENSION || ext == famille_core::OLD_EXTENSION {
        return Ok(file::open(path)?.document.tree);
    }
    let imported = famille_core::import::from_path(path, &mut IdSource::Random, Timestamp::now())
        .with_context(|| format!("importing {}", path.display()))?;
    Ok(imported.document.tree)
}

fn compare(path: &Path, other: &Path) -> Result<()> {
    use famille_core::compare::{compare, describe_person};
    let mine = open_any(path)?;
    let theirs = open_any(other)?;
    let c = compare(&mine, &theirs);
    let name = |t: &Tree, id: Id| t.people.get(&id).map_or_else(String::new, describe_person);

    println!("{} people in both trees:", c.matches.len());
    for m in &c.matches {
        let why: Vec<String> = m.reasons.iter().map(|r| r.describe(&mine)).collect();
        println!(
            "  {} = {}  [{:?}, {}: {}]",
            name(&mine, m.mine),
            name(&theirs, m.theirs),
            m.how,
            m.score,
            why.join(", ")
        );
    }
    println!("\n{} people only in {}:", c.missing.len(), other.display());
    for m in &c.missing {
        println!(
            "  {}: {}",
            name(&theirs, m.theirs),
            m.describe(&mine, &theirs)
        );
    }
    println!("\n{} facts to consider:", c.fields.len());
    for f in &c.fields {
        let mine_value = if f.mine_value.is_empty() {
            "—"
        } else {
            &f.mine_value
        };
        println!(
            "  {} {}: {} → {}{}",
            name(&mine, f.mine),
            f.field.label().to_lowercase(),
            mine_value,
            f.theirs_value.replace('\n', " "),
            if f.conflict { "  (differs)" } else { "" }
        );
    }
    Ok(())
}
