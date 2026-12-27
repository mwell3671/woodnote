use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::catalog::Catalog;
use crate::folders::{FolderTree, F_INBOX, F_SYSTEM, ROOT};
use crate::layout::{ManualLayout, ManualLayouts, NodeSizes};
use crate::merge::{claim_if_needed, RegistryRecord, ScanReport};
use crate::model::AppItem;
use crate::settings::{
    is_managed_canvas_background, CanvasMode, CanvasPreset, GroupingMode, Settings, ViewMode,
    AUTO_CLASSIFY_REV,
};
use crate::ui::layout::{compute_layout_with_options, manual_layout_nodes_with_options, Layout};
use crate::ui::outline::{build_outline, OutlineRow};
use crate::ui::physics::{CameraSpring, Jelly};
use crate::view::{build_view, ViewData, ViewOptions};

#[derive(Clone, Debug)]
pub struct DataPaths {
    pub dir: PathBuf,
    pub catalog: PathBuf,
    pub folders: PathBuf,
    /// Pre-3.0 single manual snapshot; read once to seed `layouts` and deliberately retained.
    pub layout: PathBuf,
    pub layouts: PathBuf,
    pub sizes: PathBuf,
    pub settings: PathBuf,
    pub sources: PathBuf,
    pub canvas_state: PathBuf,
    pub alpha_state: PathBuf,
}

impl DataPaths {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        let dir = dir.into();
        Self {
            catalog: dir.join("catalog.tsv"),
            folders: dir.join("folders.tsv"),
            layout: dir.join("layout.tsv"),
            layouts: dir.join("layouts.tsv"),
            sizes: dir.join("sizes.tsv"),
            settings: dir.join("settings.tsv"),
            sources: dir.join("sources.txt"),
            canvas_state: dir.join("canvas_collapsed.txt"),
            alpha_state: dir.join("alpha_collapsed.txt"),
            dir,
        }
    }
}

pub struct LocalReadOutcome {
    pub report: crate::local_groups::ReadReport,
    pub applied: crate::local_groups::ApplyReport,
    pub baseline_warning: Option<String>,
}

pub struct App {
    pub paths: DataPaths,
    pub catalog: Catalog,
    pub folders: FolderTree,
    /// Temporary alphabetical view models. The canonical catalog/folders above are
    /// never rewritten while this mode is active.
    pub group_catalog: Option<Catalog>,
    pub group_folders: Option<FolderTree>,
    pub alpha_outline_collapsed: HashSet<String>,
    /// The active preset's hand-placed coordinates. Other presets stay in `manuals`.
    pub manual: ManualLayout,
    pub manuals: ManualLayouts,
    pub sizes: NodeSizes,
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
    pub layout_ns_total: u128,
    pub layout_calls: u64,
    pub layout_revision: u64,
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
        let mut catalog = Catalog::load_or_default(&paths.catalog)?;
        let mut settings = Settings::load(&paths.settings).unwrap_or_default();
        if settings.auto_classify_rev < AUTO_CLASSIFY_REV {
            let changed = crate::classify::classify_unplaced(&mut catalog, &folders);
            if changed == 0 || catalog.save(&paths.catalog).is_ok() {
                settings.auto_classify_rev = AUTO_CLASSIFY_REV;
                let _ = settings.save(&paths.settings);
            }
        }
        let canvas_collapsed = load_canvas_collapsed(&paths.canvas_state, &folders);
        let alpha_outline_collapsed = load_plain_set(&paths.alpha_state);
        let sizes = NodeSizes::load(&paths.sizes).unwrap_or_default();
        let mut manuals = ManualLayouts::load(&paths.layouts).unwrap_or_default();
        if !paths.layouts.exists() && paths.layout.exists() {
            // The first upgraded launch assigns the lone old snapshot to the migrated preset.
            // Keep layout.tsv as a fallback until the new store has been written successfully.
            if let Ok(legacy) = ManualLayout::load(&paths.layout) {
                if !legacy.is_empty() {
                    let preset = settings.canvas_preset;
                    manuals.set(preset, legacy);
                    let _ = manuals.save(&paths.layouts);
                }
            }
        }
        let manual = manuals.take(settings.canvas_preset);
        let initial_view = settings.grouping == GroupingMode::Initial;
        let group_catalog = initial_view.then(|| crate::grouping::build_catalog(&catalog));
        let group_folders =
            initial_view.then(|| crate::grouping::build_tree(&alpha_outline_collapsed));
        let view_catalog = group_catalog.as_ref().unwrap_or(&catalog);
        let view_folders = group_folders.as_ref().unwrap_or(&folders);
        let v = ViewOptions::default();
        let view = build_view(view_catalog, view_folders, &v);
        let rows = build_outline(view_catalog, view_folders, &view);
        let layout = if initial_view || manual.is_empty() {
            compute_layout_with_options(
                view_catalog,
                view_folders,
                &view,
                &canvas_collapsed,
                settings.canvas_preset,
                &sizes,
            )
        } else {
            manual_layout_nodes_with_options(
                view_catalog,
                view_folders,
                &view,
                &manual.coords,
                &canvas_collapsed,
                settings.canvas_preset,
                &sizes,
            )
        };
        if settings.canvas_layout_rev != crate::settings::CANVAS_LAYOUT_REV {
            if manual.is_empty() {
                // Automatic geometry changed. Refit on first launch instead of showing the new
                // tree through a stale camera.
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
            group_catalog,
            group_folders,
            alpha_outline_collapsed,
            manual,
            manuals,
            sizes,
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
            layout_ns_total: 0,
            layout_calls: 0,
            layout_revision: 1,
        };
        let keep = app.manual_layout();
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

    pub fn manual_layout(&self) -> bool {
        !self.manual.is_empty()
    }

    pub fn is_initial_grouping(&self) -> bool {
        self.settings.grouping == GroupingMode::Initial
    }

    pub fn active_catalog(&self) -> &Catalog {
        self.group_catalog.as_ref().unwrap_or(&self.catalog)
    }

    pub fn active_folders(&self) -> &FolderTree {
        self.group_folders.as_ref().unwrap_or(&self.folders)
    }

    pub fn folder_name(&self, id: &str) -> &str {
        self.active_folders().name_of(id)
    }

    pub fn refresh_grouping_sources(&mut self) {
        if self.is_initial_grouping() {
            self.group_catalog = Some(crate::grouping::build_catalog(&self.catalog));
            self.group_folders = Some(crate::grouping::build_tree(&self.alpha_outline_collapsed));
        } else {
            self.group_catalog = None;
            self.group_folders = None;
        }
    }

    pub fn set_grouping(&mut self, mode: GroupingMode) -> Result<bool, String> {
        if self.settings.grouping == mode {
            return Ok(false);
        }
        let old = self.settings.grouping;
        self.settings.grouping = mode;
        self.rebuild(true);
        if let Err(e) = self.save_settings() {
            self.settings.grouping = old;
            self.rebuild(true);
            return Err(e);
        }
        Ok(true)
    }

    fn apply_layout(&mut self, keep_motion: bool) {
        let initial = self.is_initial_grouping();
        self.layout = {
            let catalog = self.group_catalog.as_ref().unwrap_or(&self.catalog);
            let folders = self.group_folders.as_ref().unwrap_or(&self.folders);
            if !initial && self.manual_layout() {
                manual_layout_nodes_with_options(
                    catalog,
                    folders,
                    &self.view,
                    &self.manual.coords,
                    &self.canvas_collapsed,
                    self.settings.canvas_preset,
                    &self.sizes,
                )
            } else {
                compute_layout_with_options(
                    catalog,
                    folders,
                    &self.view,
                    &self.canvas_collapsed,
                    self.settings.canvas_preset,
                    &self.sizes,
                )
            }
        };
        let searching = self.view.query_active;
        let manual = !initial && self.manual_layout();
        let (view, mode, preset, render) = (
            self.settings.view,
            self.settings.canvas_mode,
            self.settings.canvas_preset,
            self.settings.canvas_render,
        );
        crate::ui::presentation::apply(
            &mut self.layout,
            view,
            mode,
            preset,
            render,
            manual,
            searching,
        );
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
        let started = std::time::Instant::now();
        let opts = self.options();
        self.refresh_grouping_sources();
        {
            let catalog = self.group_catalog.as_ref().unwrap_or(&self.catalog);
            let folders = self.group_folders.as_ref().unwrap_or(&self.folders);
            self.view = build_view(catalog, folders, &opts);
            self.rows = build_outline(catalog, folders, &self.view);
        }
        self.apply_layout(keep_motion);
        self.layout_ns_total += started.elapsed().as_nanos();
        self.layout_calls += 1;
        self.layout_revision = self.layout_revision.wrapping_add(1);
    }

    pub fn local_groups_changes(&self) -> Result<crate::local_groups::ExternalChanges, String> {
        crate::local_groups::external_changes(&self.paths.dir)
    }

    pub fn local_groups_dir(&self) -> PathBuf {
        crate::local_groups::local_groups_root(&self.paths.dir)
    }

    pub fn export_local_groups(&mut self) -> Result<crate::local_groups::ExportReport, String> {
        let mut report =
            crate::local_groups::export(&self.paths.dir, &self.catalog, &self.folders)?;
        if report.failures.is_empty() {
            if let Err(reason) = crate::local_groups::save_baseline(&self.paths.dir) {
                report.failures.push(crate::local_groups::FileFailure {
                    path: self.paths.dir.join(".woodnote-local-groups-baseline.tsv"),
                    reason,
                });
            }
        }
        Ok(report)
    }

    pub fn read_local_groups(&mut self) -> Result<LocalReadOutcome, String> {
        let report = crate::local_groups::read(&self.paths.dir, &self.catalog, &self.folders)?;
        if !report.complete {
            return Ok(LocalReadOutcome {
                report,
                applied: crate::local_groups::ApplyReport::default(),
                baseline_warning: None,
            });
        }
        let mut candidate = self.catalog.clone();
        let applied = crate::local_groups::apply(&mut candidate, &self.folders, &report);
        if applied.moved > 0 || applied.added > 0 {
            candidate.save(&self.paths.catalog)?;
            self.catalog = candidate;
            self.rebuild(true);
        }
        let baseline_warning = crate::local_groups::save_baseline(&self.paths.dir).err();
        Ok(LocalReadOutcome {
            report,
            applied,
            baseline_warning,
        })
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
        let mut all = self.manuals.clone();
        all.set(self.settings.canvas_preset, self.manual.clone());
        all.save(&self.paths.layouts)
    }
    pub fn save_sizes(&self) -> Result<(), String> {
        self.sizes.save(&self.paths.sizes)
    }

    pub fn canvas_background_path(&self) -> Option<PathBuf> {
        let name = self.settings.canvas_background.as_str();
        if is_managed_canvas_background(name) {
            Some(self.paths.dir.join(name))
        } else {
            None
        }
    }

    pub fn import_canvas_background(&mut self, source: &Path) -> Result<PathBuf, String> {
        let ext = source
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        if !matches!(
            ext.as_str(),
            "png" | "jpg" | "jpeg" | "bmp" | "gif" | "tif" | "tiff"
        ) {
            return Err("请选择 PNG、JPG、BMP、GIF 或 TIFF 图片".into());
        }
        let meta = std::fs::metadata(source).map_err(|e| format!("无法读取图片：{e}"))?;
        if !meta.is_file() || meta.len() == 0 || meta.len() > 64 * 1024 * 1024 {
            return Err("图片为空或超过 64 MB".into());
        }
        let bytes = std::fs::read(source).map_err(|e| format!("无法读取图片：{e}"))?;
        std::fs::create_dir_all(&self.paths.dir).map_err(|e| format!("无法准备数据目录：{e}"))?;
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let name = format!("canvas_background_{nonce}.{ext}");
        let dest = self.paths.dir.join(&name);
        std::fs::write(&dest, &bytes).map_err(|e| format!("无法保存画布图片：{e}"))?;
        let old_name = std::mem::replace(&mut self.settings.canvas_background, name);
        let old_wallpaper = self.settings.canvas_wallpaper;
        self.settings.canvas_wallpaper = false;
        if let Err(e) = self.save_settings() {
            self.settings.canvas_background = old_name;
            self.settings.canvas_wallpaper = old_wallpaper;
            let _ = std::fs::remove_file(&dest);
            return Err(e);
        }
        if is_managed_canvas_background(&old_name) && old_name != self.settings.canvas_background {
            let _ = std::fs::remove_file(self.paths.dir.join(old_name));
        }
        Ok(dest)
    }

    pub fn clear_canvas_background(&mut self) -> Result<(), String> {
        let old = std::mem::take(&mut self.settings.canvas_background);
        let old_wallpaper = self.settings.canvas_wallpaper;
        self.settings.canvas_wallpaper = false;
        if let Err(e) = self.save_settings() {
            self.settings.canvas_background = old;
            self.settings.canvas_wallpaper = old_wallpaper;
            return Err(e);
        }
        if is_managed_canvas_background(&old) {
            let _ = std::fs::remove_file(self.paths.dir.join(old));
        }
        Ok(())
    }

    pub fn set_canvas_wallpaper(&mut self, on: bool) -> Result<bool, String> {
        if self.settings.canvas_wallpaper == on {
            return Ok(false);
        }
        let old_name = std::mem::take(&mut self.settings.canvas_background);
        self.settings.canvas_wallpaper = on;
        if let Err(e) = self.save_settings() {
            self.settings.canvas_background = old_name;
            self.settings.canvas_wallpaper = !on;
            return Err(e);
        }
        if is_managed_canvas_background(&old_name) {
            let _ = std::fs::remove_file(self.paths.dir.join(old_name));
        }
        Ok(true)
    }

    pub fn set_auto_update(&mut self, on: bool) -> Result<(), String> {
        if self.settings.auto_update != on {
            self.settings.auto_update = on;
            if let Err(e) = self.save_settings() {
                self.settings.auto_update = !on;
                return Err(e);
            }
        }
        Ok(())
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

    /// Switch direction/arrangement without touching any preset's hand-placed snapshot. The
    /// target comes from its saved snapshot when present, otherwise from its initial auto layout.
    pub fn set_canvas_preset(&mut self, preset: CanvasPreset, animate: bool) -> Result<(), String> {
        if self.settings.canvas_preset == preset {
            return Ok(());
        }
        let old_preset = self.settings.canvas_preset;
        let old_manual = self.manual.clone();
        let old_manuals = self.manuals.clone();
        self.manuals.set(old_preset, self.manual.clone());
        self.manual = self.manuals.take(preset);
        self.settings.canvas_preset = preset;
        // Persist both halves before changing any on-screen layout. A failed write must leave
        // the active preset, its live coordinates, and the selected menu state truthful.
        if let Err(e) = self.save_manual() {
            self.settings.canvas_preset = old_preset;
            self.manual = old_manual;
            self.manuals = old_manuals;
            return Err(e);
        }
        if let Err(e) = self.save_settings() {
            self.settings.canvas_preset = old_preset;
            self.manual = old_manual;
            self.manuals = old_manuals;
            let _ = self.save_manual();
            return Err(e);
        }
        // `rebuild(true)` keeps every card's live position and velocity for the jelly transition.
        self.rebuild(animate);
        if animate {
            if let Some(j) = self.jelly.as_mut() {
                j.bounce_all();
            }
        }
        Ok(())
    }

    pub fn reset_auto_layout(&mut self) -> Result<(), String> {
        let old_manual = self.manual.clone();
        let mut old_manuals = self.manuals.clone();
        self.manual = ManualLayout::default();
        self.manuals.snapshots.remove(&self.settings.canvas_preset);
        if let Err(e) = self.save_manual() {
            self.manual = old_manual;
            old_manuals.snapshots.remove(&self.settings.canvas_preset);
            self.manuals = old_manuals;
            return Err(e);
        }
        self.rebuild(true);
        if self.settings.view == ViewMode::Canvas
            && self.settings.canvas_mode == CanvasMode::Life
            && self.settings.animation
        {
            if let Some(j) = self.jelly.as_mut() {
                j.bounce_all();
            }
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
        if self.is_initial_grouping() {
            if self.group_folders.as_ref().is_none_or(|t| !t.contains(id)) {
                return Ok(());
            }
            if !self.alpha_outline_collapsed.remove(id) {
                self.alpha_outline_collapsed.insert(id.to_string());
            }
            self.rebuild(true);
            return self.save_alpha_state();
        }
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

    pub fn canvas_all_expanded(&self) -> bool {
        let folders = self.active_folders();
        !folders.folders.is_empty()
            && folders
                .folders
                .iter()
                .all(|f| f.id == ROOT || !self.canvas_collapsed.contains(&f.id))
    }

    pub fn canvas_all_gathered(&self) -> bool {
        let folders = self.active_folders();
        let mut folders = folders.folders.iter().filter(|f| f.id != ROOT);
        let mut any = false;
        for folder in &mut folders {
            any = true;
            if !self.canvas_collapsed.contains(&folder.id) {
                return false;
            }
        }
        any
    }

    pub fn expand_all_canvas_branches(&mut self) -> Result<bool, String> {
        let active: HashSet<String> = self
            .active_folders()
            .folders
            .iter()
            .map(|f| f.id.clone())
            .collect();
        let before = self.canvas_collapsed.len();
        self.canvas_collapsed.retain(|id| !active.contains(id));
        if self.canvas_collapsed.len() == before {
            return Ok(false);
        }
        self.rebuild(true);
        self.save_canvas_state()?;
        Ok(true)
    }

    /// Collapse every non-root folder so only the root and first-level directories stay visible.
    pub fn gather_canvas_branches(&mut self) -> Result<bool, String> {
        let active: Vec<String> = self
            .active_folders()
            .folders
            .iter()
            .filter(|f| f.id != ROOT)
            .map(|f| f.id.clone())
            .collect();
        if active.iter().all(|id| self.canvas_collapsed.contains(id)) {
            return Ok(false);
        }
        let active_set: HashSet<&str> = active.iter().map(String::as_str).collect();
        self.canvas_collapsed
            .retain(|id| !active_set.contains(id.as_str()));
        self.canvas_collapsed.extend(active);
        self.rebuild(true);
        self.save_canvas_state()?;
        Ok(true)
    }

    /// Toggle a branch in the mind-map only; the outline keeps its own expansion state.
    pub fn toggle_canvas_expanded(&mut self, id: &str) -> Result<(), String> {
        if id == ROOT || !self.active_folders().contains(id) {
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

    pub fn save_alpha_state(&self) -> Result<(), String> {
        save_plain_set(&self.paths.alpha_state, &self.alpha_outline_collapsed)
    }

    pub fn create_folder(&mut self, parent: &str, name: &str) -> Result<String, String> {
        if self.is_initial_grouping() {
            return Err("首字母分组仅用于浏览，请先切回自分类".into());
        }
        let id = self.folders.create(parent, name)?;
        self.rebuild(true);
        self.save_folders()?;
        Ok(id)
    }

    /// Create a uniquely-named user folder then let the caller rename it inline.
    pub fn create_folder_auto(&mut self, parent: &str) -> Result<String, String> {
        if self.is_initial_grouping() {
            return Err("首字母分组仅用于浏览，请先切回自分类".into());
        }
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
        if self.is_initial_grouping() {
            return Err("首字母分组仅用于浏览，请先切回自分类".into());
        }
        self.folders.rename(id, name)?;
        self.rebuild(true);
        self.save_folders()
    }

    pub fn delete_folder(&mut self, id: &str) -> Result<(), String> {
        if self.is_initial_grouping() {
            return Err("首字母分组仅用于浏览，请先切回自分类".into());
        }
        if FolderTree::protected(id) {
            return Err("内置文件夹不可删除".into());
        }
        let moved = self.catalog.move_folder_items(id, F_INBOX);
        self.folders.delete(id)?;
        self.manual.coords.remove(id);
        self.manuals.forget_node(id);
        self.sizes.remove(id);
        let _ = self.save_sizes();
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
        if self.is_initial_grouping() {
            return Err("首字母分组仅用于浏览，请先切回自分类".into());
        }
        self.folders.move_sibling(id, delta)?;
        self.rebuild(true);
        self.save_folders()
    }

    pub fn move_item_to(&mut self, item_id: &str, target_folder: &str) -> Result<bool, String> {
        if self.is_initial_grouping() {
            return Err("首字母分组仅用于浏览，请先切回自分类".into());
        }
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
        if self.is_initial_grouping() {
            return Err("首字母分组仅用于浏览，请先切回自分类".into());
        }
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
        if self.is_initial_grouping() {
            return Ok(());
        }
        self.manual.coords.clear();
        for n in &self.layout.nodes {
            self.manual.set(&n.key, n.x, n.y);
        }
        self.save_manual()
    }

    pub fn mark_manual_changed(&mut self) -> Result<(), String> {
        if self.is_initial_grouping() {
            return Ok(());
        }
        // Called after edit-mode drags updated self.manual and self.layout live.
        self.save_manual()
    }

    pub fn apply_scan_report(
        &mut self,
        report: &ScanReport,
        elapsed_ms: u128,
    ) -> Result<(), String> {
        self.scan_summary = format!(
            "本次新增 {} · 自动归类 {} · 已更新 {} · 仅安装记录 {} · {:.2}s",
            report.added,
            report.auto_classified,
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

fn load_plain_set(path: &Path) -> HashSet<String> {
    std::fs::read_to_string(path)
        .map(|text| {
            let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
            text.lines()
                .map(|l| l.trim())
                .filter(|l| !l.is_empty())
                .map(|l| l.to_string())
                .collect()
        })
        .unwrap_or_default()
}

fn save_plain_set(path: &Path, set: &HashSet<String>) -> Result<(), String> {
    let mut ids: Vec<&String> = set.iter().collect();
    ids.sort();
    let text = ids
        .iter()
        .map(|s| s.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let tmp = path.with_extension("txt.tmp");
    std::fs::write(&tmp, text).map_err(|e| format!("保存折叠状态失败：{e}"))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("替换折叠状态失败：{e}"))
}

fn load_canvas_collapsed(path: &Path, folders: &FolderTree) -> HashSet<String> {
    if let Ok(text) = std::fs::read_to_string(path) {
        let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
        return text
            .lines()
            .map(|l| l.trim())
            .filter(|l| !l.is_empty() && (folders.contains(l) || crate::grouping::is_virtual(l)))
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
    use crate::settings::{CanvasDirection, CanvasStyle};

    fn tmpdir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("woodnote_app_{}_{}", name, std::process::id()));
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
            folder_locked: false,
            status: "normal".into(),
            version: String::new(),
            publisher: String::new(),
            source: "t".into(),
        }
    }

    #[test]
    fn initial_grouping_is_a_restart_safe_view_and_never_rewrites_categories() {
        let dir = tmpdir("grouping");
        let original_folders;
        let custom_id;
        {
            let mut app = App::load(&dir).unwrap();
            let custom = app.create_folder("cat04", "我的通讯").unwrap();
            custom_id = custom.clone();
            let mut wx = sample("wx", "微信", &custom);
            wx.pinned = false;
            app.catalog.insert_or_replace(wx);
            app.catalog
                .insert_or_replace(sample("word", "Word", "cat01"));
            app.save_catalog().unwrap();
            app.manual.set("word", 123.0, 456.0);
            app.save_manual().unwrap();
            original_folders = app.folders.clone();
            assert!(app.set_grouping(GroupingMode::Initial).unwrap());
            assert!(app.folders.contains(&custom));
            assert_eq!(app.catalog.get("wx").unwrap().folder_id, custom);
            assert!(app.is_initial_grouping());
            assert!(app
                .rows
                .iter()
                .any(|r| r.kind == crate::ui::outline::RowKind::Folder && r.label == "W"));
            assert!(app
                .rows
                .iter()
                .any(|r| r.kind == crate::ui::outline::RowKind::App && r.label == "微信"));
            assert!(!app
                .rows
                .iter()
                .any(|r| r.label == "我的通讯" || r.label == "办公与学习"));
            assert!(app.move_item_to("wx", "cat01").is_err());
            assert!(app.create_folder("cat01", "不允许").is_err());
            app.toggle_expanded(&crate::grouping::group_id('W'))
                .unwrap();
            assert!(app.alpha_outline_collapsed.contains("initial:W"));
        }
        {
            let mut app = App::load(&dir).unwrap();
            assert_eq!(app.settings.grouping, GroupingMode::Initial);
            assert_eq!(app.catalog.get("wx").unwrap().folder_id, custom_id);
            assert_eq!(app.folders.folders, original_folders.folders);
            assert!(app.set_grouping(GroupingMode::Category).unwrap());
            assert!(app.rows.iter().any(|r| r.label == "我的通讯"));
            assert!(app.rows.iter().any(|r| r.label == "办公与学习"));
            assert_eq!(app.catalog.get("wx").unwrap().folder_id, custom_id);
            assert_eq!(app.manual.get("word"), Some((123.0, 456.0)));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn legacy_inbox_is_classified_once_and_later_manual_inbox_move_is_kept() {
        let dir = tmpdir("auto_classify_once");
        {
            let mut app = App::load(&dir).unwrap();
            let mut auto_photo = sample("auto-photo", "Adobe Photoshop 2026", F_INBOX);
            auto_photo.pinned = false;
            auto_photo.target = r"C:\Program Files\Adobe\Adobe Photoshop 2026\Photoshop.exe".into();
            app.catalog.insert_or_replace(auto_photo);
            app.catalog
                .insert_or_replace(sample("fixed-photo", "Adobe Photoshop 2026", F_INBOX));
            app.catalog
                .insert_or_replace(sample("manual-photo", "Adobe Photoshop 2026", "cat01"));
            app.save_catalog().unwrap();
            let mut old_settings = app.settings.clone();
            old_settings.auto_classify_rev = 0;
            old_settings.save(&app.paths.settings).unwrap();
        }
        {
            let mut app = App::load(&dir).unwrap();
            assert_eq!(app.catalog.get("auto-photo").unwrap().folder_id, "cat03");
            assert_eq!(app.catalog.get("fixed-photo").unwrap().folder_id, F_INBOX);
            assert_eq!(app.catalog.get("manual-photo").unwrap().folder_id, "cat01");
            assert_eq!(
                app.settings.auto_classify_rev,
                crate::settings::AUTO_CLASSIFY_REV
            );
            app.move_item_to("auto-photo", F_INBOX).unwrap();
            assert_eq!(app.catalog.get("auto-photo").unwrap().folder_id, F_INBOX);
            assert!(app.catalog.get("auto-photo").unwrap().folder_locked);
            assert!(!app.catalog.get("auto-photo").unwrap().pinned);
            // Even if settings.tsv is lost or reset later, the per-item lock still
            // prevents the migration from undoing the user's deliberate move.
            let mut reset_settings = app.settings.clone();
            reset_settings.auto_classify_rev = 0;
            reset_settings.save(&app.paths.settings).unwrap();
        }
        let app = App::load(&dir).unwrap();
        assert_eq!(
            app.catalog.get("auto-photo").unwrap().folder_id,
            F_INBOX,
            "after the one-time migration a deliberate move back to inbox must stay there"
        );
        let _ = std::fs::remove_dir_all(&dir);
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
        assert!(app.manual_layout());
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
        assert!(!app.manual_layout());
        assert!(app.manual.is_empty());
        let back = app.layout.node("a").unwrap();
        assert!((back.x - old.x).abs() < 0.01);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn manual_placements_are_isolated_per_preset_and_reset_only_current() {
        let dir = tmpdir("mode_manuals");
        let right = CanvasPreset::new(CanvasDirection::Right, CanvasStyle::Repel);
        let left = CanvasPreset::new(CanvasDirection::Left, CanvasStyle::Tidy);
        let mut app = App::load(&dir).unwrap();
        app.catalog.insert_or_replace(sample("a", "Alpha", "cat02"));
        app.save_catalog().unwrap();
        app.expand_all_canvas_branches().unwrap();
        app.set_canvas_preset(right, false).unwrap();
        app.snapshot_manual().unwrap();
        app.manual.set("a", 777.0, 888.0);
        app.save_manual().unwrap();

        app.set_canvas_preset(left, false).unwrap();
        assert!(
            !app.manual_layout(),
            "new preset starts from its auto layout"
        );
        assert_eq!(app.settings.canvas_preset, left);
        app.snapshot_manual().unwrap();
        app.manual.set("a", -777.0, 333.0);
        app.save_manual().unwrap();

        app.set_canvas_preset(right, false).unwrap();
        assert_eq!(app.manual.get("a"), Some((777.0, 888.0)));
        assert_eq!(
            (
                app.layout.node("a").unwrap().x,
                app.layout.node("a").unwrap().y
            ),
            (777.0, 888.0)
        );
        app.reset_auto_layout().unwrap();
        assert!(!app.manual_layout());
        assert_eq!(app.manual.get("a"), None);

        app.set_canvas_preset(left, false).unwrap();
        assert_eq!(app.manual.get("a"), Some((-777.0, 333.0)));
        let reopened = App::load(&dir).unwrap();
        assert_eq!(reopened.settings.canvas_preset, left);
        assert_eq!(reopened.manual.get("a"), Some((-777.0, 333.0)));
        let mut reopened = reopened;
        reopened.set_canvas_preset(right, false).unwrap();
        assert!(!reopened.manual_layout());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn legacy_single_manual_file_migrates_without_being_deleted() {
        let dir = tmpdir("legacy_layout");
        let mut app = App::load(&dir).unwrap();
        app.catalog.insert_or_replace(sample("a", "Alpha", "cat02"));
        app.save_catalog().unwrap();
        app.expand_all_canvas_branches().unwrap();
        app.snapshot_manual().unwrap();
        app.manual.set("a", 612.0, -93.0);
        app.manual.save(&dir.join("layout.tsv")).unwrap();
        let _ = std::fs::remove_file(dir.join("layouts.tsv"));

        let mut migrated = App::load(&dir).unwrap();
        assert_eq!(migrated.manual.get("a"), Some((612.0, -93.0)));
        assert!(
            dir.join("layout.tsv").exists(),
            "legacy backup stays untouched"
        );
        assert!(dir.join("layouts.tsv").exists());
        let rows = crate::layout::ManualLayouts::load(&dir.join("layouts.tsv")).unwrap();
        let expected = migrated.settings.canvas_preset;
        assert_eq!(rows.get(expected).unwrap().get("a"), Some((612.0, -93.0)));
        migrated.reset_auto_layout().unwrap();
        let after_reset = App::load(&dir).unwrap();
        assert!(
            !after_reset.manual_layout(),
            "a header-only layouts.tsv must prevent the retained legacy backup from resurrecting"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn failed_preset_persistence_rolls_back_memory_and_settings() {
        let dir = tmpdir("preset_rollback");
        let mut app = App::load(&dir).unwrap();
        app.catalog.insert_or_replace(sample("a", "Alpha", "cat02"));
        app.save_catalog().unwrap();
        app.expand_all_canvas_branches().unwrap();
        app.snapshot_manual().unwrap();
        app.manual.set("a", 321.0, 654.0);
        app.save_manual().unwrap();
        let old_preset = app.settings.canvas_preset;
        let old_manual = app.manual.clone();
        let new_preset = CanvasPreset::new(CanvasDirection::Left, CanvasStyle::Tidy);

        let good_layouts = app.paths.layouts.clone();
        let layout_blocker = dir.join("layouts-is-a-directory");
        std::fs::create_dir(&layout_blocker).unwrap();
        app.paths.layouts = layout_blocker;
        assert!(app.set_canvas_preset(new_preset, false).is_err());
        assert_eq!(app.settings.canvas_preset, old_preset);
        assert_eq!(app.manual, old_manual);
        assert_eq!(app.manual.get("a"), Some((321.0, 654.0)));

        app.paths.layouts = good_layouts;
        let good_settings = app.paths.settings.clone();
        let settings_blocker = dir.join("settings-is-a-directory");
        std::fs::create_dir(&settings_blocker).unwrap();
        app.paths.settings = settings_blocker;
        assert!(app.set_canvas_preset(new_preset, false).is_err());
        assert_eq!(app.settings.canvas_preset, old_preset);
        assert_eq!(app.manual, old_manual);
        app.paths.settings = good_settings;

        let reopened = App::load(&dir).unwrap();
        assert_eq!(reopened.settings.canvas_preset, old_preset);
        assert_eq!(reopened.manual.get("a"), Some((321.0, 654.0)));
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

    #[test]
    fn open_all_and_gather_persist_and_gather_leaves_only_first_level() {
        let dir = tmpdir("branch_toggle");
        let mut app = App::load(&dir).unwrap();
        let nested = app.create_folder("cat02", "深层").unwrap();
        app.catalog
            .insert_or_replace(sample("deep-app", "Deep", &nested));
        app.catalog
            .insert_or_replace(sample("top-app", "Top", "cat02"));
        app.save_catalog().unwrap();
        app.set_view(ViewMode::Canvas).unwrap();
        assert!(!app.canvas_all_expanded());
        assert!(app.expand_all_canvas_branches().unwrap());
        assert!(app.canvas_all_expanded());
        assert!(app.layout.node("deep-app").is_some());
        let reopened = App::load(&dir).unwrap();
        assert!(reopened.canvas_all_expanded());
        let mut app = reopened;
        assert!(app.gather_canvas_branches().unwrap());
        assert!(!app.canvas_all_expanded());
        assert!(app.layout.node("cat02").is_some());
        assert!(app.layout.node("top-app").is_none());
        assert!(app.layout.node(&nested).is_none());
        let again = App::load(&dir).unwrap();
        assert!(!again.canvas_all_expanded());
        assert!(again.layout.node("cat02").is_some());
        assert!(again.layout.node("top-app").is_none());

        let mut partial = again;
        partial.toggle_canvas_expanded("cat02").unwrap();
        assert!(!partial.canvas_all_expanded());
        assert!(!partial.canvas_all_gathered());
        assert!(partial.layout.node("top-app").is_some());
        assert!(
            partial.gather_canvas_branches().unwrap(),
            "a partially open canvas must still be able to gather"
        );
        assert!(partial.canvas_all_gathered());
        assert!(partial.layout.node("top-app").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn canvas_preset_and_independent_card_sizes_survive_restart_and_auto_reset() {
        let dir = tmpdir("flow_sizes");
        let mut app = App::load(&dir).unwrap();
        app.catalog.insert_or_replace(sample("a", "Alpha", "cat02"));
        app.save_catalog().unwrap();
        let center = CanvasPreset::new(CanvasDirection::Center, CanvasStyle::Repel);
        app.set_canvas_preset(center, false).unwrap();
        app.expand_all_canvas_branches().unwrap();
        app.sizes.set("a", 420.0, 88.0);
        app.sizes.set("cat02", 310.0, 76.0);
        app.save_sizes().unwrap();
        app.snapshot_manual().unwrap();
        let mut again = App::load(&dir).unwrap();
        assert_eq!(again.settings.canvas_preset, center);
        assert_eq!(again.layout.node("a").unwrap().rect().2, 420.0);
        assert_eq!(again.layout.node("a").unwrap().rect().3, 88.0);
        assert_eq!(again.layout.node("cat02").unwrap().rect().2, 310.0);
        again.reset_auto_layout().unwrap();
        let after_reset = App::load(&dir).unwrap();
        assert_eq!(after_reset.settings.canvas_preset, center);
        assert!(!after_reset.manual_layout());
        assert_eq!(after_reset.layout.node("a").unwrap().w, 420.0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn imported_canvas_background_is_copied_remembered_replaced_and_cleared() {
        let dir = tmpdir("canvas_bg");
        let source_dir = tmpdir("canvas_bg_source");
        let ledger = dir.join("sentinel.txt");
        std::fs::write(&ledger, b"sentinel-ledger").unwrap();
        let first = source_dir.join("first.png");
        let second = source_dir.join("second.jpg");
        std::fs::write(&first, b"first-image-bytes").unwrap();
        std::fs::write(&second, b"second-image-bytes").unwrap();
        let mut app = App::load(&dir).unwrap();
        let saved = app.import_canvas_background(&first).unwrap();
        assert!(saved.starts_with(&dir));
        assert_eq!(std::fs::read(&saved).unwrap(), b"first-image-bytes");
        let reopened = App::load(&dir).unwrap();
        assert_eq!(reopened.canvas_background_path(), Some(saved.clone()));
        let mut app = reopened;
        let replaced = app.import_canvas_background(&second).unwrap();
        assert_ne!(replaced, saved);
        assert!(
            !saved.exists(),
            "old copied image is removed after replacement"
        );
        assert_eq!(std::fs::read(&replaced).unwrap(), b"second-image-bytes");
        assert!(app
            .import_canvas_background(&source_dir.join("x.webp"))
            .is_err());
        app.settings.canvas_background = "sentinel.txt".into();
        assert_eq!(app.canvas_background_path(), None);
        let third = source_dir.join("third.png");
        std::fs::write(&third, b"third-image-bytes").unwrap();
        let replaced_again = app.import_canvas_background(&third).unwrap();
        assert_eq!(std::fs::read(&ledger).unwrap(), b"sentinel-ledger");
        app.clear_canvas_background().unwrap();
        assert_eq!(std::fs::read(&ledger).unwrap(), b"sentinel-ledger");
        assert!(!replaced_again.exists());
        let _ = std::fs::remove_file(&replaced);
        assert_eq!(App::load(&dir).unwrap().canvas_background_path(), None);
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&source_dir);
    }

    #[test]
    fn wallpaper_mode_replaces_local_background_and_auto_update_defaults_on() {
        let dir = tmpdir("canvas_wallpaper");
        let source_dir = tmpdir("canvas_wallpaper_src");
        let source = source_dir.join("local.png");
        std::fs::write(&source, b"local-image").unwrap();
        let mut app = App::load(&dir).unwrap();
        assert!(
            app.settings.auto_update,
            "fresh settings default to auto update on"
        );
        let local = app.import_canvas_background(&source).unwrap();
        assert!(local.exists());
        assert!(app.set_canvas_wallpaper(true).unwrap());
        assert!(app.settings.canvas_wallpaper);
        assert_eq!(app.settings.canvas_background, "");
        assert!(!local.exists());
        let mut again = App::load(&dir).unwrap();
        assert!(again.settings.canvas_wallpaper);
        assert_eq!(again.canvas_background_path(), None);
        again.set_auto_update(false).unwrap();
        let again = App::load(&dir).unwrap();
        assert!(!again.settings.auto_update);
        let mut again = again;
        again.clear_canvas_background().unwrap();
        assert!(!App::load(&dir).unwrap().settings.canvas_wallpaper);
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&source_dir);
    }
}
