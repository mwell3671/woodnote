use std::path::PathBuf;

use softquick::catalog::Catalog;
use softquick::folders::FolderTree;
use softquick::tsv::read_tsv;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("usage: import_legacy <legacy 软件清单.tsv> <data-dir> [--force]");
        std::process::exit(2);
    }
    let legacy = PathBuf::from(&args[1]);
    let data_dir = PathBuf::from(&args[2]);
    let force = args.iter().any(|a| a == "--force");
    std::fs::create_dir_all(&data_dir).expect("create data dir");
    let catalog_path = data_dir.join("catalog.tsv");
    let folders_path = data_dir.join("folders.tsv");
    if !force && (catalog_path.exists() || folders_path.exists()) {
        eprintln!(
            "data already exists in {} (use --force to overwrite)",
            data_dir.display()
        );
        std::process::exit(1);
    }
    let rows = read_tsv(&legacy).expect("read legacy");
    let mut tree = FolderTree::default_tree();
    let catalog = Catalog::import_legacy_rows(&rows, &mut tree).expect("import");
    tree.save(&folders_path).expect("save folders");
    catalog.save(&catalog_path).expect("save catalog");
    let nonempty_notes = catalog.items.iter().filter(|i| !i.notes.is_empty()).count();
    println!(
        "imported {} items into {}",
        catalog.items.len(),
        catalog_path.display()
    );
    println!("non-empty notes: {nonempty_notes}");
    let counts = catalog.counts_by_folder();
    let mut keys: Vec<_> = counts.keys().collect();
    keys.sort();
    for k in keys {
        println!("  {k}: {}", counts[k]);
    }
}
