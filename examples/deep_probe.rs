use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use softquick::catalog::Catalog;
use softquick::merge::{merge_deep_scan, normalize_path};
use softquick::scan::deep;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let secs: u64 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(10);
    let roots: Vec<std::path::PathBuf> = if args.len() > 2 {
        args[2..].iter().map(std::path::PathBuf::from).collect()
    } else {
        deep::fixed_drives()
    };
    // Point SOFTQUICK_DATA_DIR at the ledger you want to probe; default is .\data.
    let data_dir = std::env::var_os("SOFTQUICK_DATA_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("data"));
    let portable = softquick::scan::portable::load_sources(&data_dir.join("sources.txt"));
    let catalog = Catalog::load_or_default(&data_dir.join("catalog.tsv")).unwrap_or_default();
    let known: std::collections::HashSet<String> = catalog
        .items
        .iter()
        .filter(|i| {
            !i.target.is_empty()
                && !matches!(
                    i.kind,
                    softquick::model::ItemKind::Other
                        | softquick::model::ItemKind::StoreApp
                        | softquick::model::ItemKind::Steam
                )
        })
        .map(|i| normalize_path(&i.target))
        .collect();
    let t0 = Instant::now();
    let ex = deep::system_exclusions(&portable);
    println!(
        "roots={:?} excludes={} known={} ({:?})",
        roots,
        ex.len(),
        known.len(),
        t0.elapsed()
    );
    let cancel = Arc::new(AtomicBool::new(false));
    let c2 = cancel.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(secs));
        c2.store(true, Ordering::Relaxed);
    });
    let opts = deep::DeepOptions {
        exclude_dirs: ex,
        known_exes: known,
        max_depth: 48,
    };
    let mut last = Instant::now() - Duration::from_secs(10);
    let mut updates = 0usize;
    let items = deep::scan_dirs(&roots, &opts, &cancel, &mut |p| {
        if last.elapsed() >= Duration::from_millis(1500) {
            last = Instant::now();
            updates += 1;
            println!(
                "  progress candidates={} dir={}",
                p.candidates, p.current_dir
            );
        }
    });
    println!(
        "raw done cancelled={} candidates={} elapsed={:?} updates={updates}",
        cancel.load(Ordering::Relaxed),
        items.len(),
        t0.elapsed()
    );
    let mut merged = catalog.clone();
    let rep = merge_deep_scan(&mut merged, items.clone());
    println!(
        "after merge new pending={} (filtered {} duplicates/known)",
        rep.added,
        items.len().saturating_sub(rep.added)
    );
    for it in merged.items.iter().filter(|i| i.is_deep_unclaimed()) {
        println!("  {} -> {}", it.name, it.target);
    }
}
