use std::fs;
use std::path::{Path, PathBuf};

use woodnote::catalog::Catalog;
use woodnote::folders::FolderTree;
use woodnote::model::{AppItem, ItemKind};

const CATEGORIES: [(&str, usize); 10] = [
    ("cat01", 28),
    ("cat02", 14),
    ("cat03", 11),
    ("cat04", 9),
    ("cat05", 26),
    ("cat06", 15),
    ("cat07", 12),
    ("cat08", 22),
    ("cat09", 37),
    ("inbox", 43),
];

const EXPECTED_TOTAL: usize = 217;

fn main() {
    if let Err(err) = run() {
        eprintln!("dense_217_fixture: {err}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1);
    let dir = args
        .next()
        .map(PathBuf::from)
        .ok_or_else(|| "usage: dense_217_fixture <empty-data-dir>".to_string())?;
    if args.next().is_some() {
        return Err("usage: dense_217_fixture <empty-data-dir>".into());
    }
    prepare_empty_dir(&dir)?;

    let tree = FolderTree::default_tree();
    let mut catalog = Catalog::new();
    let mut serial = 0usize;
    for &(folder_id, count) in &CATEGORIES {
        for _ in 0..count {
            let name = format!("Ledger App {serial:03}");
            catalog.items.push(AppItem {
                id: format!("dense217-{serial:03}"),
                kind: ItemKind::Exe,
                name: name.clone(),
                folder_id: folder_id.to_string(),
                target: format!(r"C:\Program Files\Ledger\{name}.exe"),
                args: String::new(),
                notes: String::new(),
                hidden: false,
                pinned: true,
                folder_locked: false,
                status: "normal".into(),
                version: String::new(),
                publisher: String::new(),
                source: "dense fixture".into(),
            });
            serial += 1;
        }
    }
    if catalog.items.len() != EXPECTED_TOTAL {
        return Err(format!(
            "internal error: built {} rows, expected {EXPECTED_TOTAL}",
            catalog.items.len()
        ));
    }

    tree.save(&dir.join("folders.tsv"))
        .map_err(|err| format!("failed to save folders.tsv: {err}"))?;
    catalog
        .save(&dir.join("catalog.tsv"))
        .map_err(|err| format!("failed to save catalog.tsv: {err}"))?;

    println!(
        "seeded {} fictional apps into {}",
        catalog.items.len(),
        dir.display()
    );
    let summary = CATEGORIES
        .iter()
        .map(|(folder_id, _)| {
            let count = catalog
                .items
                .iter()
                .filter(|item| item.folder_id == *folder_id)
                .count();
            format!("{folder_id}={count}")
        })
        .collect::<Vec<_>>()
        .join(", ");
    println!("category counts: {summary}");
    Ok(())
}

fn prepare_empty_dir(dir: &Path) -> Result<(), String> {
    match fs::metadata(dir) {
        Ok(meta) => {
            if !meta.is_dir() {
                return Err(format!(
                    "data path exists and is not a directory: {}",
                    dir.display()
                ));
            }
            let mut entries = fs::read_dir(dir)
                .map_err(|err| format!("cannot read data directory {}: {err}", dir.display()))?;
            if let Some(entry) = entries.next() {
                let entry = entry.map_err(|err| {
                    format!("cannot read data directory {}: {err}", dir.display())
                })?;
                return Err(format!(
                    "data directory is not empty (contains {}): {}",
                    entry.file_name().to_string_lossy(),
                    dir.display()
                ));
            }
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            fs::create_dir_all(dir)
                .map_err(|err| format!("cannot create data directory {}: {err}", dir.display()))?;
        }
        Err(err) => {
            return Err(format!("cannot inspect data path {}: {err}", dir.display()));
        }
    }
    Ok(())
}
