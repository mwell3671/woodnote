use softquick::catalog::Catalog;
use softquick::merge::merge_scan;
use softquick::scan::{registry, start_menu, steam, store_apps};

fn main() {
    let t0 = std::time::Instant::now();
    let sm = start_menu::scan_start_menu().unwrap_or_default();
    println!("start_menu: {} ({:?})", sm.len(), t0.elapsed());
    let t = std::time::Instant::now();
    let st = match store_apps::scan_store_apps() {
        Ok(v) => v,
        Err(e) => {
            println!("store_apps error: {e}");
            Vec::new()
        }
    };
    println!("store_apps: {} ({:?})", st.len(), t.elapsed());
    let t = std::time::Instant::now();
    let rec = registry::scan_registry();
    println!("registry records: {} ({:?})", rec.len(), t.elapsed());
    let t = std::time::Instant::now();
    let ste = match steam::scan_steam() {
        Ok(v) => v,
        Err(e) => {
            println!("steam error: {e}");
            Vec::new()
        }
    };
    println!("steam: {} ({:?})", ste.len(), t.elapsed());
    let mut live = Vec::new();
    live.extend(sm.iter().cloned());
    live.extend(st.iter().cloned());
    live.extend(ste.iter().cloned());
    let mut cat = Catalog::new();
    let report = merge_scan(&mut cat, live, rec);
    println!(
        "report: added={} updated={} matched_pinned={} arp_only={} dup={}",
        report.added,
        report.updated,
        report.matched_pinned,
        report.arp_only,
        report.skipped_duplicate
    );
    let mut counts = std::collections::BTreeMap::new();
    for i in &cat.items {
        *counts.entry(i.folder_id.clone()).or_insert(0usize) += 1;
    }
    println!("by folder: {:?}", counts);
    println!("total rows: {}", cat.items.len());
    for i in cat
        .items
        .iter()
        .filter(|i| i.folder_id == "installed_only")
        .take(10)
    {
        println!("  ARP-only: {} | {} | {}", i.name, i.version, i.target);
    }
    for i in cat.items.iter().filter(|i| i.folder_id == "inbox").take(8) {
        println!(
            "  inbox: {} [{}] -> {} {}",
            i.name,
            i.kind.as_str(),
            i.target,
            i.args
        );
    }
    let sys = cat
        .items
        .iter()
        .filter(|i| i.folder_id == "system_components")
        .count();
    println!("system_components: {sys}");
}
