use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::catalog::Catalog;
use crate::folders::{FolderTree, F_INBOX, F_SYSTEM, ROOT};
use crate::layout::ManualLayout;
use crate::merge::{claim_if_needed, RegistryRecord, ScanReport};
use crate::model::AppItem;
use crate::settings::{CanvasMode, Settings, ViewMode};
use crate::ui::layout::{
    compute_layout_with_collapsed, manual_layout_nodes_with_collapsed, Layout,
};
use crate::ui::outline::{build_outline, OutlineRow};
use crate::ui::physics::{CameraSpring, Jelly};
use crate::view::{build_view, ViewData, ViewOptions};

#[derive(Clone, Debug)]
pub struct DataPaths {
    pub dir: PathBuf,
    pub catalog: PathBuf,
    pub folders: PathBuf,
    pub layout: PathBuf,
    pub settings: PathBuf,
    pub sources: PathBuf,
    pub canvas_state: PathBuf,
}

impl DataPaths {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        let dir = dir.into();
        Self {
            catalog: dir.join("catalog.tsv"),
            folders: dir.join("folders.tsv"),
            layout: dir.join("layout.tsv"),
            settings: dir.join("settings.tsv"),
            sources: dir.join("sources.txt"),
            canvas_state: dir.join("canvas_collapsed.txt"),
            dir,
        }
    }
}

pub struct App {
    pub paths: DataPaths,
    pub catalog: Catalog,
    pub folders: FolderTree,
    pub manual: ManualLayout,
    pub settings: Settings,
    pub query: String,
    pub view: ViewData,
    pub rows: Vec<OutlineRow>,
    pub layout: Layout,
    pub jelly: Option<Jelly>,
    pub camera: CameraSpring,
    pub portable_roots: Vec<PathBuf>,
    /// Canvas-only folding state. The outline keeps its own `Folder.expanded` state, so the
    /// mind-map can open as a tidy root→categories overview while the outline lists everything.
    pub canvas_collapsed: HashSet<String>,
    pub scan_summary: String,
    pub deep_summary: String,
}

impl App {
    pub fn load(data_dir: impl Into<PathBuf>) -> Result<Self, String> {
        let paths = DataPaths::new(data_dir);
        std::fs::create_dir_all(&paths.dir)
            .map_err(|e| format!("无法创建数据目录 {}：{e}", paths.dir.display()))?;
        let folders = if paths.folders.exists() {
            FolderTree::load(&paths.folders)?
        } else {
            FolderTree::default_tree()
        };
        let catalog = Catalog::load_or_default(&paths.catalog)?;
        let v = ViewOptions::default();
        let view = build_view(&catalog, &folders, &v);
        let rows = build_outline(&catalog, &folders, &view);
        let canvas_collapsed = load_canvas_collapsed(&paths.canvas_state, &folders);
        let layout = compute_layout_with_collapsed(&catalog, &folders, &view, &canvas_collapsed);
        let mut settings = Settings::load(&paths.settings).unwrap_or_default();
        let manual = ManualLayout::load(&paths.layout).unwrap_or_default();
        if manual.is_empty() {
            settings.manual_layout = false;
        }
        if settings.canvas_layout_rev != crate::settings::CANVAS_LAYOUT_REV {
            if !settings.manual_layout {
                // Automatic geometry changed (radial fan). Refit on first launch instead of
                // showing the new tree through a stale single-column camera.
                settings.camera_x = 64.0;
                settings.camera_y = -1.0;
                settings.zoom = 1.0;
            }
            settings.canvas_layout_rev = crate::settings::CANVAS_LAYOUT_REV;
            let _ = settings.save(&paths.settings);
        }
        let portable_roots = crate::scan::portable::load_sources(&paths.sources);
        let zoom = settings.zoom;
        let camera = CameraSpring::new(settings.camera_x, settings.camera_y, zoom);
        let jelly = if settings.view == ViewMode::Canvas && settings.canvas_mode == CanvasMode::Life
        {
            Some(Jelly::new(&layout))
        } else {
            None
        };
        let mut app = Self {
            paths,
            catalog,
            folders,
            manual,
            settings,
            query: String::new(),
            view,
            rows,
            layout,
            jelly,
            camera,
            portable_roots,
            canvas_collapsed,
            scan_summary: String::new(),
            deep_summary: String::new(),
        };
        let keep = app.settings.manual_layout;
        app.apply_layout(keep);
        Ok(app)
    }

    fn options(&self) -> ViewOptions {
        ViewOptions {
            show_hidden: self.settings.show_hidden,
            show_system: self.settings.show_system,
            query: self.query.clone(),
        }
    }

    fn apply_layout(&mut self, keep_motion: bool) {
        self.layout = if self.settings.manual_layout {
            manual_layout_nodes_with_collapsed(
                &self.catalog,
                &self.folders,
                &self.view,
                &self.manual.coords,
                &self.canvas_collapsed,
            )
        } else {
            compute_layout_with_collapsed(
                &self.catalog,
                &self.folders,
                &self.view,
                &self.canvas_collapsed,
            )
        };
        let life_canvas =
            self.settings.view == ViewMode::Canvas && self.settings.canvas_mode == CanvasMode::Life;
        if life_canvas {
            let animate = keep_motion && self.settings.animation;
            match self.jelly.as_mut() {
                Some(j) if animate => j.sync_layout(&self.layout, true),
                Some(j) => {
                    j.sync_layout(&self.layout, false);
                    j.snap(&self.layout);
                }
                None => self.jelly = Some(Jelly::new(&self.layout)),
            }
        } else {
            self.jelly = None;
        }
    }

    /// Recompute filtered view, outline rows, canvas layout and spring targets.
    pub fn rebuild(&mut self, keep_motion: bool) {
        let opts = self.options();
        self.view = build_view(&self.catalog, &self.folders, &opts);
        self.rows = build_outline(&self.catalog, &self.folders, &self.view);
        self.apply_layout(keep_motion);
    }

    pub fn save_catalog(&self) -> Result<(), String> {
        self.catalog.save(&self.paths.catalog)
    }
    pub fn save_folders(&self) -> Result<(), String> {
        self.folders.save(&self.paths.folders)
    }
    pub fn save_settings(&self) -> Result<(), String> {
        let mut s = self.settings.clone();
        s.camera_x = self.camera.x;
        s.camera_y = self.camera.y;
        s.zoom = self.camera.zoom;
        s.save(&self.paths.settings)
    }
    pub fn save_manual(&self) -> Result<(), String> {
        self.manual.save(&self.paths.layout)
    }

    pub fn set_query(&mut self, q: &str) {
        if self.query != q {
            self.query = q.to_string();
            self.rebuild(true);
        }
    }

    pub fn set_view(&mut self, view: ViewMode) -> Result<(), String> {
        if self.settings.view != view {
            self.settings.view = view;
            self.jelly = None;
            self.rebuild(false);
            self.save_settings()?;
        }
        Ok(())
    }

    pub fn set_canvas_mode(&mut self, mode: CanvasMode) -> Result<(), String> {
        if self.settings.canvas_mode != mode {
            self.settings.canvas_mode = mode;
            self.jelly = None;
            self.rebuild(false);
            self.save_settings()?;
        }
        Ok(())
    }

    pub fn set_animation(&mut self, on: bool) -> Result<(), String> {
        self.settings.animation = on;
        if !on {
            if let Some(j) = self.jelly.as_mut() {
                j.snap(&self.layout);
            }
        }
        self.save_settings()
    }

    pub fn set_show_system(&mut self, on: bool) -> Result<(), String> {
        self.settings.show_system = on;
        self.rebuild(true);
        self.save_settings()
    }

    pub fn set_show_hidden(&mut self, on: bool) -> Result<(), String> {
        self.settings.show_hidden = on;
        self.rebuild(true);
        self.save_settings()
    }

    pub fn toggle_expanded(&mut self, id: &str) -> Result<(), String> {
        let Some(f) = self.folders.get(id) else {
            return Ok(());
        };
        let newv = !f.expanded;
        self.folders.set_expanded(id, newv);
        self.rebuild(true);
        self.save_folders()
    }

    pub fn canvas_is_expanded(&self, id: &str) -> bool {
        id == ROOT || !self.canvas_collapsed.contains(id)
    }

    /// Toggle a branch in the mind-map only; the outline keeps its own expansion state.
    pub fn toggle_canvas_expanded(&mut self, id: &str) -> Result<(), String> {
        if id == ROOT || !self.folders.contains(id) {
            return Ok(());
        }
        if !self.canvas_collapsed.remove(id) {
            self.canvas_collapsed.insert(id.to_string());
        }
        self.rebuild(true);
        self.save_canvas_state()
    }

    /// Reveal a branch after a successful canvas drop: remove the folder and all its ancestors
    /// from the canvas-only collapsed set so the moved item is visibly under its new parent.
    pub fn reveal_canvas_branch(&mut self, folder_id: &str) -> Result<bool, String> {
        let mut changed = false;
        let mut cur = folder_id.to_string();
        let mut guard = 0usize;
        while cur != ROOT && guard <= self.folders.folders.len() {
            if self.canvas_collapsed.remove(&cur) {
                changed = true;
            }
            let Some(f) = self.folders.get(&cur) else {
                break;
            };
            cur = f.parent_id.clone();
            guard += 1;
        }
        if changed {
            self.rebuild(true);
            self.save_canvas_state()?;
        }
        Ok(changed)
    }

    pub fn save_canvas_state(&self) -> Result<(), String> {
        let mut ids: Vec<&String> = self.canvas_collapsed.iter().collect();
        ids.sort();
        let text = ids
            .iter()
            .map(|s| s.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        let tmp = self.paths.canvas_state.with_extension("txt.tmp");
        std::fs::write(&tmp, text).map_err(|e| format!("保存画布折叠状态失败：{e}"))?;
        std::fs::rename(&tmp, &self.paths.canvas_state)
            .map_err(|e| format!("替换画布折叠状态失败：{e}"))
    }

    pub fn create_folder(&mut self, parent: &str, name: &str) -> Result<String, String> {
        let id = self.folders.create(parent, name)?;
        self.rebuild(true);
        self.save_folders()?;
        Ok(id)
    }

    /// Create a uniquely-named user folder then let the caller rename it inline.
    pub fn create_folder_auto(&mut self, parent: &str) -> Result<String, String> {
        let parent =
            if parent == ROOT || self.folders.contains(parent) && !FolderTree::protected(parent) {
                parent
            } else {
                ROOT
            };
        for i in 1..1000 {
            let name = if i == 1 {
                "新建文件夹".to_string()
            } else {
                format!("新建文件夹 {i}")
            };
            if self.folders.validate_name(&name, parent, None).is_ok() {
                return self.create_folder(parent, &name);
            }
        }
        Err("无法创建文件夹".into())
    }

    pub fn rename_folder(&mut self, id: &str, name: &str) -> Result<(), String> {
        self.folders.rename(id, name)?;
        self.rebuild(true);
        self.save_folders()
    }

    pub fn delete_folder(&mut self, id: &str) -> Result<(), String> {
        if FolderTree::protected(id) {
            return Err("内置文件夹不可删除".into());
        }
        let moved = self.catalog.move_folder_items(id, F_INBOX);
        self.folders.delete(id)?;
        self.manual.coords.remove(id);
        self.canvas_collapsed.remove(id);
        let _ = self.save_canvas_state();
        self.rebuild(true);
        self.save_catalog()?;
        self.save_folders()?;
        self.save_manual()?;
        let _ = moved;
        Ok(())
    }

    pub fn move_sibling(&mut self, id: &str, delta: i32) -> Result<(), String> {
        self.folders.move_sibling(id, delta)?;
        self.rebuild(true);
        self.save_folders()
    }

    pub fn move_item_to(&mut self, item_id: &str, target_folder: &str) -> Result<bool, String> {
        if target_folder != ROOT && !self.folders.contains(target_folder) {
            return Err("目标文件夹不存在".into());
        }
        let target = if target_folder == ROOT {
            F_INBOX
        } else {
            target_folder
        };
        if target == crate::folders::F_SYSTEM {
            return Ok(false);
        }
        let Some(item) = self.catalog.get(item_id) else {
            return Ok(false);
        };
        if item.folder_id == target {
            return Ok(false);
        }
        claim_if_needed(&mut self.catalog, item_id, target);
        self.rebuild(true);
        self.save_catalog()?;
        Ok(true)
    }

    pub fn rename_item_note(&mut self, id: &str, notes: &str) -> Result<(), String> {
        if self.catalog.set_notes(id, notes) {
            self.rebuild(false);
            self.save_catalog()?;
        }
        Ok(())
    }

    pub fn toggle_item_hidden(&mut self, id: &str) -> Result<(), String> {
        let Some(i) = self.catalog.get(id) else {
            return Ok(());
        };
        let h = !i.hidden;
        self.catalog.set_hidden(id, h);
        self.rebuild(false);
        self.save_catalog()
    }

    pub fn move_folder_to(
        &mut self,
        id: &str,
        new_parent: &str,
        index: Option<usize>,
    ) -> Result<bool, String> {
        if FolderTree::protected(id) || !self.folders.contains(id) {
            return Ok(false);
        }
        let parent = if new_parent == ROOT { ROOT } else { new_parent };
        if parent == F_SYSTEM {
            return Ok(false);
        }
        if self.folders.get(id).map(|f| f.parent_id.as_str()) == Some(parent) && index.is_none() {
            return Ok(false);
        }
        self.folders.reparent(id, parent, index)?;
        self.rebuild(true);
        self.save_folders()?;
        Ok(true)
    }

    /// Persist a snapshot of the current displayed layout as the manual layout.
    pub fn snapshot_manual(&mut self) -> Result<(), String> {
        self.manual.coords.clear();
        for n in &self.layout.nodes {
            self.manual.set(&n.key, n.x, n.y);
        }
        self.settings.manual_layout = true;
        self.save_manual()?;
        self.save_settings()
    }

    pub fn reset_auto_layout(&mut self) -> Result<(), String> {
        self.settings.manual_layout = false;
        self.manual.reset(&self.paths.layout)?;
        self.jelly = None;
        self.rebuild(true);
        self.save_settings()
    }

    pub fn mark_manual_changed(&mut self) -> Result<(), String> {
        // Called after edit-mode drags updated self.manual and self.layout live.
        self.save_manual()?;
        if !self.settings.manual_layout {
            self.settings.manual_layout = true;
            self.save_settings()?;
        }
        Ok(())
    }

    pub fn apply_scan_report(
        &mut self,
        report: &ScanReport,
        elapsed_ms: u128,
    ) -> Result<(), String> {
        self.scan_summary = format!(
            "本次新增 {} · 已更新 {} · 仅安装记录 {} · {:.2}s",
            report.added,
            report.updated,
            report.arp_only,
            elapsed_ms as f64 / 1000.0
        );
        self.rebuild(true);
        self.save_catalog()
    }

    pub fn update_item_with_publisher(&mut self, _rec: &RegistryRecord) {}

    pub fn item(&self, id: &str) -> Option<&AppItem> {
        self.catalog.get(id)
    }

    pub fn data_dir_exists(path: &Path) -> bool {
        path.is_dir()
    }
}

fn load_canvas_collapsed(path: &Path, folders: &FolderTree) -> HashSet<String> {
    if let Ok(text) = std::fs::read_to_string(path) {
        let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
        return text
            .lines()
            .map(|l| l.trim())
            .filter(|l| !l.is_empty() && folders.contains(l))
            .map(|l| l.to_string())
            .collect();
    }
    // First run: show the mind-map as a clean root → category constellation. Expanding a
    // branch or searching reveals its leaves; the outline still opens fully listed.
    folders.ordered_children(ROOT).into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ItemKind;
    use crate::settings::CanvasMode;

    fn tmpdir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("softquick_app_{}_{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn sample(id: &str, name: &str, folder: &str) -> AppItem {
        AppItem {
            id: id.into(),
            kind: ItemKind::Exe,
            name: name.into(),
            folder_id: folder.into(),
            target: r"C:\demo\x.exe".into(),
            args: String::new(),
            notes: String::new(),
            hidden: false,
            pinned: true,
            status: "normal".into(),
            version: String::new(),
            publisher: String::new(),
            source: "t".into(),
        }
    }

    #[test]
    fn app_load_edit_persist_reopen() {
        let dir = tmpdir("persist");
        {
            let mut app = App::load(&dir).unwrap();
            app.catalog.insert_or_replace(sample("a", "Alpha", "cat01"));
            app.save_catalog().unwrap();
            app.save_folders().unwrap();
            let id = app.create_folder("cat01", "我的子夹").unwrap();
            app.move_item_to("a", &id).unwrap();
            app.rename_item_note("a", "备注").unwrap();
            app.set_view(ViewMode::Canvas).unwrap();
            app.set_canvas_mode(CanvasMode::Life).unwrap();
            app.camera.x = 12.0;
            app.save_settings().unwrap();
        }
        let app = App::load(&dir).unwrap();
        assert_eq!(app.catalog.get("a").unwrap().notes, "备注");
        let f = app
            .folders
            .folders
            .iter()
            .find(|f| f.name == "我的子夹")
            .unwrap();
        assert_eq!(app.catalog.get("a").unwrap().folder_id, f.id);
        assert_eq!(app.settings.view, ViewMode::Canvas);
        assert_eq!(app.settings.canvas_mode, CanvasMode::Life);
        assert!((app.camera.x - 12.0).abs() < 0.01);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn delete_folder_moves_items_and_children_to_inbox_without_losing_notes() {
        let dir = tmpdir("delete");
        let mut app = App::load(&dir).unwrap();
        app.catalog.insert_or_replace(sample("a", "Alpha", "cat01"));
        app.save_catalog().unwrap();
        let sub = app.create_folder("cat01", "子夹").unwrap();
        let mut b = sample("b", "Beta", &sub);
        b.notes = "keep".into();
        app.catalog.insert_or_replace(b);
        app.save_catalog().unwrap();
        app.delete_folder("cat01").unwrap();
        assert!(!app.folders.contains("cat01"));
        assert_eq!(app.catalog.get("a").unwrap().folder_id, F_INBOX);
        assert_eq!(app.folders.get(&sub).unwrap().parent_id, F_INBOX);
        assert_eq!(app.catalog.get("b").unwrap().folder_id, sub);
        assert_eq!(app.catalog.get("b").unwrap().notes, "keep");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn manual_snapshot_survives_switch_to_life_and_reset_clears() {
        let dir = tmpdir("manual");
        let mut app = App::load(&dir).unwrap();
        app.catalog.insert_or_replace(sample("a", "Alpha", "cat01"));
        app.save_catalog().unwrap();
        app.rebuild(false);
        app.set_view(ViewMode::Canvas).unwrap();
        app.set_canvas_mode(CanvasMode::Life).unwrap();
        assert!(
            app.layout.node("a").is_none(),
            "canvas starts as a tidy collapsed overview"
        );
        app.toggle_canvas_expanded("cat01").unwrap();
        assert!(app.layout.node("a").is_some());
        assert!(app.jelly.is_some());
        app.snapshot_manual().unwrap();
        assert!(app.settings.manual_layout);
        assert!(!app.manual.is_empty());
        app.rebuild(false);
        assert!(app.jelly.is_some());
        // Move node in manual coordinates and rebuild; life mode must use the saved position as rest.
        let old = app.layout.node("a").unwrap().clone();
        app.manual.set("a", old.x + 123.0, old.y + 45.0);
        app.save_manual().unwrap();
        app.settings.canvas_mode = CanvasMode::Life;
        app.rebuild(false);
        let n = app.layout.node("a").unwrap();
        assert!((n.x - (old.x + 123.0)).abs() < 0.01 && (n.y - (old.y + 45.0)).abs() < 0.01);
        let spring = app.jelly.as_ref().unwrap().node_pos("a").unwrap();
        assert!((spring.x - n.x).abs() < 0.01);
        app.reset_auto_layout().unwrap();
        assert!(!app.settings.manual_layout);
        assert!(app.manual.is_empty());
        let back = app.layout.node("a").unwrap();
        assert!((back.x - old.x).abs() < 0.01);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn deep_candidate_claimed_when_dragged_out() {
        let dir = tmpdir("claim");
        let mut app = App::load(&dir).unwrap();
        let mut cand = sample("exe:c:\\green\\x.exe|", "GreenX", crate::folders::F_PENDING);
        cand.pinned = false;
        cand.status = "deep_unclaimed".into();
        app.catalog.insert_or_replace(cand);
        app.save_catalog().unwrap();
        app.rebuild(false);
        assert!(app.view.total >= 1);
        app.move_item_to("exe:c:\\green\\x.exe|", "cat02").unwrap();
        let got = app.catalog.get("exe:c:\\green\\x.exe|").unwrap();
        assert!(got.pinned);
        assert_eq!(got.status, "normal");
        assert_eq!(got.folder_id, "cat02");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reflow_after_a_settled_idle_period_wakes_the_springs() {
        let dir = tmpdir("reflow_wake");
        let mut app = App::load(&dir).unwrap();
        app.catalog.insert_or_replace(sample("a", "Zulu", "cat01"));
        app.save_catalog().unwrap();
        app.set_view(ViewMode::Canvas).unwrap();
        app.set_canvas_mode(CanvasMode::Life).unwrap();
        app.toggle_canvas_expanded("cat01").unwrap();
        app.rebuild(false);
        let jelly = app.jelly.as_ref().unwrap();
        assert!(!jelly.is_active(), "fresh rest state is idle");
        let old_rest_y = app.layout.node("a").unwrap().y;
        // A new sibling sorts before Zulu, shifting its auto-layout target.
        app.catalog.insert_or_replace(sample("b", "Alpha", "cat01"));
        app.rebuild(true);
        assert!(
            app.jelly.as_ref().unwrap().is_active(),
            "target changes must wake the integrator"
        );
        let new_y = app.layout.node("a").unwrap().y;
        assert!((new_y - old_rest_y).abs() > 1.0);
        for _ in 0..600 {
            app.jelly.as_mut().unwrap().step(1.0 / 60.0);
            if !app.jelly.as_ref().unwrap().is_active() {
                break;
            }
        }
        assert!(!app.jelly.as_ref().unwrap().is_active());
        let pos = app.jelly.as_ref().unwrap().node_pos("a").unwrap();
        assert!(
            (pos.y - new_y).abs() < 0.2,
            "node must actually travel to its new target"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn folders_cannot_be_dropped_into_the_hidden_system_bucket() {
        let dir = tmpdir("no_system_drop");
        let mut app = App::load(&dir).unwrap();
        let leaf = app.create_folder("", "My Tool").unwrap();
        let moved = app.move_folder_to(&leaf, F_SYSTEM, None).unwrap();
        assert!(!moved);
        assert_eq!(app.folders.get(&leaf).unwrap().parent_id, ROOT);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn canvas_fold_state_is_independent_from_outline_fold_state() {
        let dir = tmpdir("canvas_fold_independent");
        let mut app = App::load(&dir).unwrap();
        app.catalog.insert_or_replace(sample("a", "Alpha", "cat01"));
        app.save_catalog().unwrap();
        app.set_view(ViewMode::Canvas).unwrap();
        app.toggle_canvas_expanded("cat01").unwrap(); // canvas: expanded
        app.toggle_expanded("cat01").unwrap(); // outline: collapsed
        assert!(!app.folders.get("cat01").unwrap().expanded);
        app.rebuild(false);
        assert!(
            app.layout.node("a").is_some(),
            "canvas expansion must survive an outline collapse"
        );
        app.toggle_expanded("cat01").unwrap(); // outline expanded again, canvas still independent
        app.toggle_canvas_expanded("cat01").unwrap(); // canvas: collapsed
        app.rebuild(false);
        assert!(
            app.layout.node("a").is_none(),
            "canvas double-click must be able to collapse regardless of outline state"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn moving_to_a_collapsed_branch_persists_and_reveal_makes_it_visible_there() {
        let dir = tmpdir("cross_branch_reveal");
        let mut app = App::load(&dir).unwrap();
        app.catalog
            .insert_or_replace(sample("app-x", "CrossBranch", "cat02"));
        app.save_catalog().unwrap();
        app.set_view(ViewMode::Canvas).unwrap();
        app.toggle_canvas_expanded("cat02").unwrap(); // source expanded
                                                      // cat04 remains collapsed by default.
        assert!(app.canvas_collapsed.contains("cat04"));
        assert!(app.move_item_to("app-x", "cat04").unwrap());
        assert_eq!(app.catalog.get("app-x").unwrap().folder_id, "cat04");
        assert!(
            app.layout.node("app-x").is_none(),
            "collapsed destination initially hides it"
        );
        assert!(app.reveal_canvas_branch("cat04").unwrap());
        let moved = app
            .layout
            .node("app-x")
            .expect("revealed branch shows moved software");
        assert_eq!(moved.parent.as_deref(), Some("cat04"));
        assert_eq!(moved.folder_id, "cat04");
        assert!(!app.canvas_collapsed.contains("cat04"));
        // Persist and reload: classification and expanded destination survive restart.
        app.save_canvas_state().unwrap();
        let again = App::load(&dir).unwrap();
        assert_eq!(again.catalog.get("app-x").unwrap().folder_id, "cat04");
        assert!(again.layout.node("app-x").is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
