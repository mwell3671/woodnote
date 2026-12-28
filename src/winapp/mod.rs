#![allow(dead_code)]
mod chrome;
mod dialogs_paper;
mod input;
mod menu;
mod paper;
mod paper_fan;
mod paper_folio;
mod plates;
mod search_results;
pub use menu::PopupMenu;
mod render;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Instant;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_ROUND,
};
use windows::Win32::Graphics::Gdi::{
    CreateFontW, CreateSolidBrush, DeleteObject, GetStockObject, InvalidateRect, ScreenToClient,
    UpdateWindow, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_GUI_FONT,
    DEFAULT_PITCH, FF_DONTCARE, FW_BOLD, FW_NORMAL, HBRUSH, HGDIOBJ, OUT_DEFAULT_PRECIS,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{MARGINS, WM_MOUSELEAVE};
use windows::Win32::UI::WindowsAndMessaging::*;
use woodnote::app::App;
use woodnote::scan::deep::{self, DeepProgress};
use woodnote::scan::{portable, registry, start_menu, steam, store_apps, ScanBatch, SourceStatus};
use woodnote::settings::{
    CanvasDirection, CanvasMode, CanvasPreset, CanvasRender, CanvasStyle, GroupingMode, ViewMode,
};
use woodnote::ui::layout::LayoutKind;

use crate::gdi::{BackBuffer, GdiPlus};
use woodnote::ui::theme::WARM;
use woodnote::update::{spawn_update_helper, UpdateEvent, UpdateService};

pub const IDC_SEARCH: i32 = 101;
pub const IDC_EDITOR: i32 = 102;
/// Canvas paint and hit-testing both run from the toolbar's bottom edge. The floating
/// 合枝/开枝 and layout pills are painted after the tree and occlude only where they sit.
pub const CANVAS_CLIP_TOP: f32 = chrome::BAR_H;
type UiRect = (f32, f32, f32, f32);

pub(super) fn about_dialog_rect(w: f32, h: f32) -> (UiRect, UiRect) {
    let cw = 400.0f32.min(w - 40.0);
    let ch = 248.0f32.min(h - 40.0);
    let x = ((w - cw) * 0.5).max(8.0);
    let centered_y = (h - ch) * 0.5 + 32.0;
    let y = centered_y.min(h - ch - 20.0).max(8.0);
    let close = (x + cw - 32.0 - 112.0, y + ch - 58.0, 112.0, 36.0);
    ((x, y, cw, ch), close)
}

pub const TIMER_FRAME: usize = 1;
pub const TIMER_WALLPAPER: usize = 2;
pub const WM_APP_EDIT_ENTER: u32 = WM_APP + 1;
pub const WM_APP_EDIT_ESC: u32 = WM_APP + 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    ViewOutline,
    ViewCanvas,
    ModeLife,
    ModeEdit,
    NewFolder,
    Refresh,
    DeepScan,
    More,
    GatherBranches,
    ExpandBranches,
    SelectCanvasRender(CanvasRender),
    ToggleLayoutMenu,
    LayoutDirection(CanvasDirection),
    LayoutStyle(CanvasStyle),
    ResetCurrentLayout,
    LocalGroupsMenu,
    ExportLocalGroups,
    ReadLocalGroups,
    TitleMinimize,
    TitleMaximize,
    TitleClose,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Modal {
    Settings,
    About,
    CloseConfirm,
    ResetLayout,
    LocalOverwrite,
    LocalResult,
}

#[derive(Clone, Debug)]
pub struct HitRegion {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub action: Action,
}

impl HitRegion {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum EditorKind {
    RenameFolder(String),
    EditNotes(String),
}

#[derive(Clone, Debug)]
pub struct EditorState {
    pub kind: EditorKind,
    pub rect: (i32, i32, i32, i32),
}

#[derive(Clone, Copy, Debug)]
pub struct LabelLayout {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub font_px: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragDomain {
    Outline,
    Canvas,
}

#[derive(Clone, Debug)]
pub struct DragState {
    pub domain: DragDomain,
    pub key: String,
    pub start_screen: (f32, f32),
    pub pointer: (f32, f32),
    pub active: bool,
    pub kind: LayoutKind,
    pub label: String,
    pub color_idx: usize,
    pub grab_world: (f32, f32),
    pub edit_orig: Vec<(String, f32, f32)>,
    pub target: Option<String>,
    pub target_valid: bool,
    pub ghost_w: f32,
    pub ghost_h: f32,
    pub guide_v: Option<f32>,
    pub guide_h: Option<f32>,
    pub started_manual: bool,
}

#[derive(Clone, Debug)]
pub struct PanState {
    pub last: (f32, f32),
    pub moved: bool,
}

#[derive(Clone, Debug)]
pub struct ResizeState {
    pub key: String,
    pub start_pointer: (f32, f32),
    pub orig_w: f32,
    pub orig_h: f32,
    pub orig_custom: Option<(f32, f32)>,
    pub active: bool,
    pub started_manual: bool,
}

pub struct ScanResult {
    pub batch: ScanBatch,
    pub elapsed_ms: u128,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WallpaperSource {
    pub path: PathBuf,
    pub len: u64,
    pub modified_ns: u128,
}

#[derive(Clone, PartialEq, Eq)]
pub struct FrameCacheKey {
    pub pixel_w: i32,
    pub pixel_h: i32,
    pub scale_bits: u32,
    pub background: String,
    pub background_gen: u64,
    pub preset: CanvasPreset,
    pub more_open: bool,
    pub grouping: GroupingMode,
    pub scanning: bool,
    pub query_empty: bool,
    pub search_focused: bool,
    pub animation: bool,
    pub total: usize,
    pub zoomed: bool,
}

/// Opt-in (`WOODNOTE_FRAME_LOG=1`) diagnostics for the local drag-performance harness.
#[derive(Clone, Debug)]
pub struct ReadyUpdate {
    pub version: String,
    pub path: PathBuf,
    pub sha256: String,
}

pub struct FrameStats {
    pub moves: u64,
    pub frames: u64,
    pub physics_ns: u128,
    pub paint_ns: u128,
    pub bg_ns: u128,
    pub canvas_ns: u128,
    pub chrome_ns: u128,
    pub present_ns: u128,
    pub edges_ns: u128,
    pub nodes_ns: u128,
    pub soft_edges: u64,
    pub straight_edges: u64,
    pub detail_nodes: u64,
    pub simple_nodes: u64,
    pub physics_ticks: u64,
    pub scene_hits: u64,
    pub last_frame: Option<Instant>,
    pub gaps_ms: Vec<f32>,
}

pub enum DeepMsg {
    Progress(DeepProgress),
    Done {
        items: Vec<woodnote::model::AppItem>,
        elapsed_ms: u128,
        cancelled: bool,
    },
}

pub struct WinApp {
    pub core: App,
    pub hwnd: HWND,
    pub gdip: GdiPlus,
    pub back: Option<BackBuffer>,
    /// Full static compositing layer for the live canvas: backdrop + toolbar + status.
    pub frame_cache: Option<BackBuffer>,
    pub scene_cache: Option<BackBuffer>,
    pub scene_cache_key: Option<(FrameCacheKey, u64)>,
    pub settle_full_redraw_pending: bool,
    pub plate_cache: plates::PlateCache,
    pub frame_cache_key: Option<FrameCacheKey>,
    pub wallpaper_source: Option<WallpaperSource>,
    pub background_generation: u64,
    pub search_hwnd: HWND,
    pub editor_hwnd: HWND,
    pub editor: Option<EditorState>,
    pub folder_labels: HashMap<String, LabelLayout>,
    pub hfont: HGDIOBJ,
    pub editor_owned_font: HGDIOBJ,
    pub editor_font_px: f32,
    pub editor_font_bold: bool,
    pub search_brush: HBRUSH,
    pub editor_brush: HBRUSH,
    /// Logical layout size (physical client pixels divided by `ui_scale`).
    pub client_w: i32,
    pub client_h: i32,
    /// Actual back-buffer size in physical pixels.
    pub pixel_w: i32,
    pub pixel_h: i32,
    /// Responsive UI magnification: 1.0 for the base window, >1 on maximized/large displays.
    pub ui_scale: f32,
    pub owns_font: bool,
    pub toolbar_hits: Vec<HitRegion>,
    /// Visible painted rows: (real `core.rows` index, key, x, y, w, h). Positions in this
    /// visible-only cache are never valid indices into the complete row list.
    pub outline_hits: Vec<(usize, String, f32, f32, f32, f32)>,
    pub search_rect: (f32, f32, f32, f32),
    pub outline_content: (f32, f32, f32, f32),
    pub outline_scroll_max: f32,
    pub outline_thumb: Option<(f32, f32, f32, f32)>,
    pub outline_track: Option<(f32, f32, f32, f32)>,
    pub dragging_scroll: Option<f32>,
    pub branch_slider_drag: bool,
    pub folio_scroll: f32,
    /// Logical scroll offset of the transient unified search-results page only.
    pub search_scroll: f32,
    pub last_fold_click: Option<Instant>,
    pub branch_slider_rect: UiRect,
    pub node_screen: HashMap<String, (f32, f32, f32, f32)>,
    pub hover_action: Option<Action>,
    /// Toolbar action under an active button press, drawn until the button is released.
    pub pressed_action: Option<Action>,
    pub hover_key: Option<String>,
    pub mouse: (f32, f32),
    pub selected: Option<String>,
    pub drag: Option<DragState>,
    pub resize: Option<ResizeState>,
    pub pan: Option<PanState>,
    pub scroll: f32,
    pub scan_rx: Option<Receiver<ScanResult>>,
    pub scan_handle: Option<JoinHandle<()>>,
    pub scanning: bool,
    pub deep_rx: Option<Receiver<DeepMsg>>,
    pub deep_cancel: Option<Arc<AtomicBool>>,
    pub deep_handle: Option<JoinHandle<()>>,
    pub deep_progress: Option<DeepProgress>,
    pub timer_on: bool,
    pub last_tick: Instant,
    pub last_frame_request: Instant,
    pub status: String,
    pub status_error: bool,
    pub pending_editor_folder: Option<String>,
    pub hover_anim: f32,
    pub suppress_capture_lost: bool,
    /// True until the first post-scan refit (or first manual camera gesture).
    pub auto_fit: bool,
    pub frame_stats: Option<FrameStats>,
    pub update_service: Option<UpdateService>,
    pub update_status: String,
    pub ready_update: Option<ReadyUpdate>,
    pub modal: Option<Modal>,
    pub layout_menu_open: bool,
    pub layout_flyout: Option<CanvasDirection>,
    pub layout_menu_hits: Vec<HitRegion>,
    pub layout_button_rect: UiRect,
    pub local_menu_open: bool,
    pub local_menu_hits: Vec<HitRegion>,
    pub local_button_rect: UiRect,
    /// The single open popup menu, if any.
    pub menu: Option<PopupMenu>,
    pub local_notice_title: String,
    pub local_notice_lines: Vec<String>,
    pub local_notice_error: bool,
    pub exit_after_update_choice: bool,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn colorref(rgb: woodnote::ui::theme::Rgb) -> COLORREF {
    COLORREF((rgb.0 as u32) | ((rgb.1 as u32) << 8) | ((rgb.2 as u32) << 16))
}

pub fn resolve_data_dir() -> PathBuf {
    // WOODNOTE_DATA_DIR is the current name. SOFTQUICK_DATA_DIR keeps existing scripts and
    // older hand-written launchers working after the rename.
    let configured = std::env::var("WOODNOTE_DATA_DIR")
        .ok()
        .filter(|d| !d.trim().is_empty())
        .or_else(|| {
            std::env::var("SOFTQUICK_DATA_DIR")
                .ok()
                .filter(|d| !d.trim().is_empty())
        });
    if let Some(d) = configured {
        return PathBuf::from(d);
    }
    let args: Vec<String> = std::env::args().collect();
    for i in 0..args.len() {
        if args[i] == "--data-dir" {
            if let Some(v) = args.get(i + 1) {
                return PathBuf::from(v);
            }
        }
        if let Some(v) = args[i].strip_prefix("--data-dir=") {
            return PathBuf::from(v);
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let data = dir.join("data");
            if std::fs::create_dir_all(&data).is_ok() {
                let probe = data.join(".write-probe");
                if std::fs::write(&probe, b"ok").is_ok() {
                    let _ = std::fs::remove_file(&probe);
                    return data;
                }
            }
        }
    }
    let base = std::env::var("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir());
    let current = base.join("Woodnote").join("data");
    let legacy = base.join("SoftQuick").join("data");
    if !current.exists() && legacy.is_dir() {
        legacy
    } else {
        current
    }
}

fn wallpaper_source_from_path(path: &Path) -> Option<WallpaperSource> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() == 0 {
        return None;
    }
    let modified_ns = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    Some(WallpaperSource {
        path: path.to_path_buf(),
        len: meta.len(),
        modified_ns,
    })
}

fn desktop_wallpaper_source() -> Option<WallpaperSource> {
    let mut buf = vec![0u16; 32768];
    unsafe {
        SystemParametersInfoW(
            SPI_GETDESKWALLPAPER,
            buf.len() as u32,
            Some(buf.as_mut_ptr() as *mut std::ffi::c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .ok()?;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    if len > 0 {
        let original = PathBuf::from(String::from_utf16_lossy(&buf[..len]));
        if let Some(source) = wallpaper_source_from_path(&original) {
            return Some(source);
        }
    }
    // Windows Slideshow/Spotlight often points at a moved original while the active,
    // display-ready bitmap lives in TranscodedWallpaper (updated in place on each slide).
    let transcoded = PathBuf::from(std::env::var_os("APPDATA")?)
        .join("Microsoft")
        .join("Windows")
        .join("Themes")
        .join("TranscodedWallpaper");
    wallpaper_source_from_path(&transcoded)
}

pub fn run(data_dir: PathBuf) -> Result<(), String> {
    unsafe {
        let _ = windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(
            windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        );
    }
    let mut gdip = GdiPlus::new().ok_or("GDI+ 初始化失败")?;
    let core = App::load(&data_dir)?;
    let mut initial_wallpaper = None;
    if core.settings.canvas_wallpaper {
        if let Some(source) = desktop_wallpaper_source() {
            if gdip.load_background(&source.path).is_ok() {
                initial_wallpaper = Some(source);
            }
        }
    } else if let Some(path) = core.canvas_background_path() {
        let _ = gdip.load_background(&path);
    }
    let scroll = core.settings.outline_scroll as f32;
    let search_brush = unsafe { CreateSolidBrush(colorref(WARM.paper_lo)) };
    let editor_brush = unsafe { CreateSolidBrush(colorref(WARM.paper)) };
    let hfont = unsafe { GetStockObject(DEFAULT_GUI_FONT) };
    let state = Box::new(WinApp {
        core,
        hwnd: HWND::default(),
        gdip,
        back: None,
        frame_cache: None,
        frame_cache_key: None,
        scene_cache: None,
        scene_cache_key: None,
        settle_full_redraw_pending: true,
        plate_cache: plates::PlateCache::new(),
        wallpaper_source: initial_wallpaper,
        background_generation: 0,
        search_hwnd: HWND::default(),
        editor_hwnd: HWND::default(),
        editor: None,
        folder_labels: HashMap::new(),
        hfont,
        editor_owned_font: HGDIOBJ::default(),
        editor_font_px: 14.0,
        editor_font_bold: false,
        search_brush,
        editor_brush,
        client_w: 0,
        client_h: 0,
        pixel_w: 0,
        pixel_h: 0,
        ui_scale: 1.0,
        owns_font: false,
        toolbar_hits: Vec::new(),
        outline_hits: Vec::new(),
        search_rect: (0.0, 0.0, 0.0, 0.0),
        outline_content: (0.0, 0.0, 0.0, 0.0),
        outline_scroll_max: 0.0,
        outline_thumb: None,
        outline_track: None,
        dragging_scroll: None,
        branch_slider_drag: false,
        folio_scroll: 0.0,
        search_scroll: 0.0,
        last_fold_click: None,
        branch_slider_rect: (0.0, 0.0, 0.0, 0.0),
        node_screen: HashMap::new(),
        hover_action: None,
        pressed_action: None,
        hover_key: None,
        mouse: (-100.0, -100.0),
        selected: None,
        drag: None,
        resize: None,
        pan: None,
        scroll,
        scan_rx: None,
        scan_handle: None,
        scanning: false,
        deep_rx: None,
        deep_cancel: None,
        deep_handle: None,
        deep_progress: None,
        timer_on: false,
        last_tick: Instant::now(),
        last_frame_request: Instant::now() - std::time::Duration::from_secs(1),
        status: "准备就绪".into(),
        status_error: false,
        pending_editor_folder: None,
        hover_anim: 0.0,
        suppress_capture_lost: false,
        auto_fit: false,
        frame_stats: (std::env::var_os("WOODNOTE_FRAME_LOG").is_some()
            || data_dir.join("frame-log.on").exists())
        .then(|| FrameStats {
            moves: 0,
            frames: 0,
            physics_ns: 0,
            paint_ns: 0,
            bg_ns: 0,
            canvas_ns: 0,
            chrome_ns: 0,
            present_ns: 0,
            edges_ns: 0,
            nodes_ns: 0,
            soft_edges: 0,
            straight_edges: 0,
            detail_nodes: 0,
            simple_nodes: 0,
            physics_ticks: 0,
            scene_hits: 0,
            last_frame: None,
            gaps_ms: Vec::with_capacity(4096),
        }),
        update_service: None,
        update_status: "尚未检查更新".into(),
        ready_update: None,
        modal: None,
        layout_menu_open: false,
        layout_flyout: None,
        layout_menu_hits: Vec::new(),
        layout_button_rect: (0.0, 0.0, 0.0, 0.0),
        local_menu_open: false,
        local_menu_hits: Vec::new(),
        local_button_rect: (0.0, 0.0, 0.0, 0.0),
        menu: None,
        local_notice_title: String::new(),
        local_notice_lines: Vec::new(),
        local_notice_error: false,
        exit_after_update_choice: false,
    });
    let ptr = Box::into_raw(state);
    unsafe {
        let hinst = GetModuleHandleW(None).map_err(|e| format!("GetModuleHandleW: {e}"))?;
        let hinstance = HINSTANCE(hinst.0);
        let class_name = windows::core::w!("WoodnoteMainWindow");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
            lpfnWndProc: Some(wndproc),
            hInstance: hinstance,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: HBRUSH::default(),
            lpszClassName: class_name,
            ..Default::default()
        };
        RegisterClassExW(&wc);
        let (mut x, mut y, w, h) = {
            let s = &(*ptr).core.settings;
            (s.window_x, s.window_y, s.window_w, s.window_h)
        };
        let sw = GetSystemMetrics(SM_CXSCREEN);
        let sh = GetSystemMetrics(SM_CYSCREEN);
        if x == i32::MIN || y == i32::MIN {
            x = ((sw - w) / 2).max(0);
            y = ((sh - h) / 2).max(0);
        }
        let title = wide("木笺 · Woodnote");
        let hwnd = match CreateWindowExW(
            WS_EX_APPWINDOW,
            class_name,
            PCWSTR(title.as_ptr()),
            WS_POPUP
                | WS_THICKFRAME
                | WS_MINIMIZEBOX
                | WS_MAXIMIZEBOX
                | WS_SYSMENU
                | WS_CLIPCHILDREN
                | WS_CLIPSIBLINGS,
            x,
            y,
            w,
            h,
            None,
            None,
            Some(hinstance),
            Some(ptr as *const std::ffi::c_void),
        ) {
            Ok(h) if !h.0.is_null() => h,
            Ok(_) => return Err("创建窗口失败（空句柄）".into()),
            Err(e) => return Err(format!("创建窗口失败：{e}")),
        };
        (*ptr).hwnd = hwnd;
        (*ptr).setup_custom_chrome();
        {
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            (*ptr).apply_viewport(rc.right - rc.left, rc.bottom - rc.top);
            if (*ptr).core.camera.y < 0.0 {
                (*ptr).auto_fit = true;
                (*ptr).fit_overview();
            }
        }
        (*ptr).setup_children();
        (*ptr).sync_wallpaper_timer();
        (*ptr).sync_updater();
        if (*ptr).core.settings.maximized {
            let _ = ShowWindow(hwnd, SW_SHOWMAXIMIZED);
        } else {
            let _ = ShowWindow(hwnd, SW_SHOW);
        }
        let _ = UpdateWindow(hwnd);
        let demo = std::env::args().any(|a| a == "--no-scan")
            || std::env::var_os("WOODNOTE_NO_SCAN").is_some()
            || std::env::var_os("SOFTQUICK_NO_SCAN").is_some();
        if demo {
            (*ptr).set_status("本地示例清单 · 所有数据只保存在这台电脑", false);
        } else {
            (*ptr).start_standard_scan();
        }
        (*ptr).ensure_timer();
        (*ptr).invalidate();
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    let boxed = unsafe { Box::from_raw(ptr) };
    drop(boxed);
    Ok(())
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        if msg == WM_NCCREATE {
            let cs = &*(lparam.0 as *const CREATESTRUCTW);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut WinApp;
        if ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let app = &mut *ptr;
        app.dispatch(hwnd, msg, wparam, lparam)
    }
}

impl WinApp {
    pub fn set_status(&mut self, msg: impl Into<String>, error: bool) {
        self.status = msg.into();
        self.status_error = error;
    }

    pub fn canvas_controls_visible(&self) -> bool {
        self.core.settings.view == ViewMode::Canvas
            && self.core.settings.canvas_mode == CanvasMode::Life
    }

    fn setup_custom_chrome(&self) {
        unsafe {
            let margins = MARGINS {
                cxLeftWidth: 1,
                cxRightWidth: 1,
                cyTopHeight: 1,
                cyBottomHeight: 1,
            };
            let _ = DwmExtendFrameIntoClientArea(self.hwnd, &margins);
            let pref = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(
                self.hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &pref as *const _ as *const std::ffi::c_void,
                std::mem::size_of::<i32>() as u32,
            );
        }
    }

    fn nonclient_hit_test(&self, lparam: LPARAM) -> LRESULT {
        let sx = (lparam.0 & 0xffff) as i16 as i32;
        let sy = ((lparam.0 >> 16) & 0xffff) as i16 as i32;
        unsafe {
            let mut rect = RECT::default();
            let _ = GetWindowRect(self.hwnd, &mut rect);
            let border = (7.0 * self.ui_scale).round().max(5.0) as i32;
            if !IsZoomed(self.hwnd).as_bool() {
                let left = sx - rect.left;
                let right = rect.right - sx;
                let top = sy - rect.top;
                let bottom = rect.bottom - sy;
                let hit = if top < border && left < border {
                    Some(HTTOPLEFT)
                } else if top < border && right < border {
                    Some(HTTOPRIGHT)
                } else if bottom < border && left < border {
                    Some(HTBOTTOMLEFT)
                } else if bottom < border && right < border {
                    Some(HTBOTTOMRIGHT)
                } else if left < border {
                    Some(HTLEFT)
                } else if right < border {
                    Some(HTRIGHT)
                } else if top < border {
                    Some(HTTOP)
                } else if bottom < border {
                    Some(HTBOTTOM)
                } else {
                    None
                };
                if let Some(code) = hit {
                    return LRESULT(code as isize);
                }
            }
            let mut pt = POINT { x: sx, y: sy };
            let _ = ScreenToClient(self.hwnd, &mut pt);
            let lx = pt.x as f32 / self.ui_scale;
            let ly = pt.y as f32 / self.ui_scale;
            if self.toolbar_hits.iter().any(|h| h.contains(lx, ly)) {
                return LRESULT(HTCLIENT as isize);
            }
            let (sxr, syr, swr, shr) = self.search_rect;
            if lx >= sxr && lx <= sxr + swr && ly >= syr && ly <= syr + shr {
                return LRESULT(HTCLIENT as isize);
            }
            // The empty top strip and brand area act as the draggable caption; interactive
            // controls above stay client-side. Double-clicking here maximizes/restores natively.
            if ly <= 64.0 {
                return LRESULT(HTCAPTION as isize);
            }
            LRESULT(HTCLIENT as isize)
        }
    }

    pub fn about_layout(&self) -> (UiRect, UiRect) {
        about_dialog_rect(self.client_w as f32, self.client_h as f32)
    }

    pub fn settings_layout(&self) -> (UiRect, UiRect) {
        let w = self.client_w as f32;
        let h = self.client_h as f32;
        let cw = 500.0f32.min(w - 40.0);
        let ch = 310.0f32.min(h - 40.0);
        let x = ((w - cw) * 0.5).max(8.0);
        let y = ((h - ch) * 0.5).max(8.0);
        let auto_row = (x + 32.0, y + 102.0, cw - 64.0, 48.0);
        let close = (x + cw - 46.0, y + 14.0, 30.0, 30.0);
        let _ = (auto_row, close);
        ((x, y, cw, ch), close)
    }

    pub fn close_confirm_layout(&self) -> (UiRect, UiRect, UiRect) {
        let w = self.client_w as f32;
        let h = self.client_h as f32;
        let cw = 410.0f32.min(w - 40.0);
        let ch = 210.0f32.min(h - 40.0);
        let x = ((w - cw) * 0.5).max(8.0);
        let y = ((h - ch) * 0.5).max(8.0);
        let cancel = (x + cw - 242.0, y + ch - 62.0, 102.0, 36.0);
        let close = (x + cw - 128.0, y + ch - 62.0, 100.0, 36.0);
        ((x, y, cw, ch), cancel, close)
    }

    pub fn reset_layout_layout(&self) -> (UiRect, UiRect, UiRect) {
        let w = self.client_w as f32;
        let h = self.client_h as f32;
        let cw = 460.0f32.min(w - 40.0);
        let ch = 236.0f32.min(h - 40.0);
        let x = ((w - cw) * 0.5).max(8.0);
        let y = ((h - ch) * 0.5).max(8.0);
        let cancel = (x + cw - 252.0, y + ch - 62.0, 108.0, 36.0);
        let confirm = (x + cw - 132.0, y + ch - 62.0, 104.0, 36.0);
        ((x, y, cw, ch), cancel, confirm)
    }

    pub fn local_modal_layout(&self) -> (UiRect, UiRect, UiRect) {
        let w = self.client_w as f32;
        let h = self.client_h as f32;
        let cw = 580.0f32.min(w - 40.0);
        let ch = 320.0f32.min(h - 40.0);
        let x = ((w - cw) * 0.5).max(8.0);
        let y = ((h - ch) * 0.5).max(8.0);
        let cancel = (x + cw - 270.0, y + ch - 62.0, 112.0, 36.0);
        let confirm = (x + cw - 142.0, y + ch - 62.0, 110.0, 36.0);
        ((x, y, cw, ch), cancel, confirm)
    }

    pub fn canvas_view_top(&self) -> f32 {
        if self.canvas_controls_visible() {
            108.0
        } else {
            66.0
        }
    }

    /// Frame the current mind-map bounds inside the usable viewport with quiet margins.
    fn fitted_camera(&self) -> (f32, f32, f32) {
        if self.core.settings.canvas_render != woodnote::settings::CanvasRender::BranchTree {
            return woodnote::ui::presentation::camera(self.client_w as f32, self.client_h as f32);
        }
        if self.core.settings.canvas_preset.direction == woodnote::settings::CanvasDirection::Center
        {
            return woodnote::ui::branch::overview_camera(
                &self.core.layout,
                self.client_w as f32,
                self.client_h as f32,
            );
        }
        let l = &self.core.layout;
        let bw = (l.max_x - l.min_x).max(1.0);
        let bh = (l.max_y - l.min_y).max(1.0);
        let left = 72.0f32;
        let top = self.canvas_view_top() + 22.0;
        let avail_w = (self.client_w as f32 - 144.0).max(200.0);
        let avail_h = (self.client_h as f32 - 32.0 - 24.0 - top).max(160.0);
        // An overview must actually contain every visible card. Very dense layouts may therefore
        // zoom far out; the user can always zoom back in for reading.
        let z = (avail_w / bw).min(avail_h / bh).clamp(0.02, 1.12);
        let spare_w = avail_w - bw * z;
        let spare_h = avail_h - bh * z;
        let root = l
            .node("")
            .map(|n| n.rect())
            .unwrap_or((0.0, 0.0, 184.0, 72.0));
        let mut camx = left + spare_w.max(0.0) * 0.5 - l.min_x * z;
        let mut camy = top + spare_h.max(0.0) * 0.5 - l.min_y * z;
        // When a very dense map cannot fit at the readable minimum zoom, keep the root itself
        // on-screen. For leftward layouts the root is the right edge, so anchoring the bounding
        // box's left edge (as rightward layouts can) would hide the whole tree off to the right.
        if spare_w < 0.0 {
            camx = match self.core.settings.canvas_preset.direction {
                woodnote::settings::CanvasDirection::Right => left - root.0 * z,
                woodnote::settings::CanvasDirection::Left => {
                    self.client_w as f32 - left - (root.0 + root.2) * z
                }
                woodnote::settings::CanvasDirection::Center => {
                    self.client_w as f32 * 0.5 - (root.0 + root.2 * 0.5) * z
                }
            };
        }
        if spare_h < 0.0 {
            camy = top + avail_h * 0.5 - (root.1 + root.3 * 0.5) * z;
        }
        (camx, camy, z)
    }

    pub fn fit_overview(&mut self) {
        let (camx, camy, z) = self.fitted_camera();
        self.core.camera.jump_to(camx, camy, z);
        self.auto_fit = true;
    }

    /// Animated framing for user-triggered reflow: the camera spring eases both pan and zoom
    /// to the exact same destination an immediate fit would choose.
    pub fn fit_overview_smooth(&mut self) {
        let (camx, camy, z) = self.fitted_camera();
        self.core.camera.set_target(camx, camy);
        self.core.camera.set_zoom_target(z);
        self.auto_fit = true;
    }

    /// Re-frame an automatic layout after expand/collapse or a drop that revealed a branch.
    pub fn refit_canvas(&mut self) {
        if self.core.settings.view == ViewMode::Canvas
            && !self.core.manual_layout()
            && self.core.settings.canvas_mode == CanvasMode::Life
        {
            let animating = self.core.settings.animation
                && self.core.jelly.as_ref().is_some_and(|j| j.is_active());
            if animating {
                self.fit_overview_smooth();
            } else {
                self.fit_overview();
            }
            self.invalidate();
            self.ensure_timer();
        }
    }

    pub fn invalidate(&self) {
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    /// Hover changes only alter the old and new outline rows; keep the paper page, top bar and
    /// every other row outside the update region.
    pub fn invalidate_outline_rows(&self, keys: &[&str]) {
        if self.hwnd.0.is_null() || keys.is_empty() {
            return;
        }
        for &(_, ref key, _, y, _, h) in &self.outline_hits {
            if !keys.contains(&key.as_str()) {
                continue;
            }
            let rect = windows::Win32::Foundation::RECT {
                left: 0,
                top: ((y - 1.0) * self.ui_scale).floor() as i32,
                right: ((self.client_w as f32) * self.ui_scale).ceil() as i32,
                bottom: ((y + h + 1.0) * self.ui_scale).ceil() as i32,
            };
            unsafe {
                let _ = InvalidateRect(Some(self.hwnd), Some(&rect), false);
            }
        }
    }

    /// Convert a physical client size into the logical design viewport and update the
    /// responsive magnification. Returns true when the scale changed.
    pub fn apply_viewport(&mut self, pixel_w: i32, pixel_h: i32) -> bool {
        let pw = pixel_w.max(1);
        let ph = pixel_h.max(1);
        self.pixel_w = pw;
        self.pixel_h = ph;
        let scale = woodnote::ui::viewport::responsive_scale(pw, ph);
        let old = self.ui_scale;
        self.ui_scale = scale;
        let (lw, lh) = woodnote::ui::viewport::logical_size(pw, ph, scale);
        self.client_w = lw;
        self.client_h = lh;
        let changed = (scale - old).abs() > 0.001;
        if changed {
            self.rebuild_native_font();
            self.reposition_native_children();
        }
        changed
    }

    fn rebuild_native_font(&mut self) {
        unsafe {
            if self.owns_font {
                let _ = DeleteObject(self.hfont);
                self.owns_font = false;
            }
            let face: Vec<u16> = "Microsoft YaHei UI"
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            let height = -(14.0 * self.ui_scale).round() as i32;
            let hf = CreateFontW(
                height,
                0,
                0,
                0,
                FW_NORMAL.0 as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
                PCWSTR(face.as_ptr()),
            );
            if hf.0.is_null() {
                self.hfont = GetStockObject(DEFAULT_GUI_FONT);
            } else {
                self.hfont = HGDIOBJ(hf.0);
                self.owns_font = true;
            }
            if !self.search_hwnd.0.is_null() {
                SendMessageW(
                    self.search_hwnd,
                    WM_SETFONT,
                    Some(WPARAM(self.hfont.0 as usize)),
                    Some(LPARAM(1)),
                );
            }
        }
        if self.editor.is_some() {
            self.apply_editor_font();
        }
    }

    fn make_editor_font(&self, font_px: f32, bold: bool) -> HGDIOBJ {
        unsafe {
            let face: Vec<u16> = "Microsoft YaHei UI"
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            let height = -(font_px * self.ui_scale).round().max(8.0) as i32;
            let weight = if bold {
                FW_BOLD.0 as i32
            } else {
                FW_NORMAL.0 as i32
            };
            let hf = CreateFontW(
                height,
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
                PCWSTR(face.as_ptr()),
            );
            if hf.0.is_null() {
                GetStockObject(DEFAULT_GUI_FONT)
            } else {
                HGDIOBJ(hf.0)
            }
        }
    }

    pub(super) fn apply_editor_font(&mut self) {
        unsafe {
            if !self.editor_owned_font.0.is_null() {
                let _ = DeleteObject(self.editor_owned_font);
                self.editor_owned_font = HGDIOBJ::default();
            }
            if self.editor.is_some() && !self.editor_hwnd.0.is_null() {
                self.editor_owned_font =
                    self.make_editor_font(self.editor_font_px, self.editor_font_bold);
                SendMessageW(
                    self.editor_hwnd,
                    WM_SETFONT,
                    Some(WPARAM(self.editor_owned_font.0 as usize)),
                    Some(LPARAM(1)),
                );
            }
        }
    }

    pub(super) fn apply_editor_brush(&mut self, bg: woodnote::ui::theme::Rgb) {
        unsafe {
            if !self.editor_brush.0.is_null() {
                let _ = DeleteObject(HGDIOBJ(self.editor_brush.0));
            }
            self.editor_brush = CreateSolidBrush(colorref(bg));
        }
    }

    fn logical_rect_to_px(&self, r: (i32, i32, i32, i32)) -> (i32, i32, i32, i32) {
        woodnote::ui::viewport::physical_rect(r, self.ui_scale)
    }

    fn reposition_native_children(&self) {
        unsafe {
            if let Some(ed) = &self.editor {
                let (x, y, w, h) = self.logical_rect_to_px(ed.rect);
                if !self.editor_hwnd.0.is_null() {
                    let _ = SetWindowPos(
                        self.editor_hwnd,
                        None,
                        x,
                        y,
                        w,
                        h,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
            }
        }
    }

    /// Single source of truth for z-order in painting, hit-testing and drop targeting:
    /// ordinary nodes keep layout order, hovered nodes rise, the selected node is on top.
    pub(crate) fn visual_order(&self) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.core.layout.nodes.len()).collect();
        order.sort_by_key(|&i| {
            let k = self.core.layout.nodes[i].key.as_str();
            let sel = self.selected.as_deref() == Some(k);
            let hov = self.hover_key.as_deref() == Some(k);
            if sel {
                2
            } else if hov {
                1
            } else {
                0
            }
        });
        order
    }

    /// Coalesce high-rate pointer input into display-rate frames; direct positions are already
    /// updated per event, so skipping a redundant paint never delays hit-testing or the drop.
    pub fn request_animation_frame(&mut self) {
        self.ensure_timer();
        let now = Instant::now();
        if now.duration_since(self.last_frame_request) >= std::time::Duration::from_millis(12) {
            self.last_frame_request = now;
            self.invalidate();
        }
    }

    pub fn sync_updater(&mut self) {
        self.update_service = None;
        if self.core.settings.auto_update && self.ready_update.is_none() {
            self.update_service = Some(UpdateService::start());
        }
    }

    pub fn poll_update_events(&mut self) {
        let events: Vec<UpdateEvent> = self
            .update_service
            .as_ref()
            .map(|s| s.rx.try_iter().collect())
            .unwrap_or_default();
        for event in events {
            match event {
                UpdateEvent::Status(text) => {
                    self.update_status = text;
                    if self.modal == Some(Modal::Settings) {
                        self.invalidate();
                    }
                }
                UpdateEvent::Ready {
                    version,
                    path,
                    sha256,
                } => {
                    self.update_status = format!("新版本 {version} 已下载并通过签名校验");
                    self.update_service = None;
                    self.ready_update = Some(ReadyUpdate {
                        version,
                        path,
                        sha256,
                    });
                    self.invalidate();
                    self.prompt_ready_update();
                }
            }
        }
    }

    fn prompt_ready_update(&mut self) {
        let Some(r) = self.ready_update.clone() else {
            return;
        };
        let text = wide(&format!(
            "新版本 {} 已下载，并通过签名校验。\n\n现在重启更新吗？\n\n选择“是”：立即保存并重启。\n选择“否”：退出木笺后自动更新。",
            r.version
        ));
        let cap = wide("木笺自动更新");
        let yes = unsafe {
            MessageBoxW(
                Some(self.hwnd),
                PCWSTR(text.as_ptr()),
                PCWSTR(cap.as_ptr()),
                MB_YESNO | MB_ICONQUESTION,
            ) == IDYES
        };
        if yes {
            self.finish_exit(true);
        } else {
            self.exit_after_update_choice = true;
            self.update_status = "新版本已就绪，退出木笺后自动更新".into();
            self.set_status("新版本已就绪，退出木笺后会自动更新", false);
            if self.modal == Some(Modal::Settings) {
                self.invalidate();
            }
        }
    }

    pub fn finish_exit(&mut self, relaunched_for_update: bool) {
        if self.editor.is_some() {
            self.commit_editor();
            if self.editor.is_some() {
                return;
            }
        }
        self.save_window_state();
        if self.core.settings.auto_update {
            if let Some(ready) = &self.ready_update {
                if relaunched_for_update || self.exit_after_update_choice {
                    if let Err(e) =
                        spawn_update_helper(&ready.path, &ready.sha256, relaunched_for_update)
                    {
                        let text = wide(&format!("无法启动自动更新：{e}"));
                        let cap = wide("木笺自动更新");
                        unsafe {
                            let _ = MessageBoxW(
                                Some(self.hwnd),
                                PCWSTR(text.as_ptr()),
                                PCWSTR(cap.as_ptr()),
                                MB_OK | MB_ICONWARNING,
                            );
                        }
                        return;
                    }
                }
            }
        }
        self.update_service = None;
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }

    pub fn show_settings_window(&mut self) {
        if self.editor.is_some() {
            self.commit_editor();
            if self.editor.is_some() {
                return;
            }
        }
        self.modal = Some(Modal::Settings);
        self.layout_menu_open = false;
        self.layout_flyout = None;
        self.invalidate();
    }

    pub fn sync_wallpaper_timer(&mut self) {
        if self.hwnd.0.is_null() {
            return;
        }
        unsafe {
            if self.core.settings.canvas_wallpaper {
                let _ = SetTimer(Some(self.hwnd), TIMER_WALLPAPER, 2000, None);
            } else {
                let _ = KillTimer(Some(self.hwnd), TIMER_WALLPAPER);
            }
        }
    }

    pub fn refresh_desktop_wallpaper(&mut self, announce: bool) {
        if !self.core.settings.canvas_wallpaper {
            return;
        }
        let Some(source) = desktop_wallpaper_source() else {
            if self.wallpaper_source.is_some() {
                self.gdip.clear_background();
                self.wallpaper_source = None;
                self.background_generation = self.background_generation.wrapping_add(1);
                self.invalidate();
            }
            if announce {
                self.set_status("当前桌面壁纸不是可读取的图片文件", true);
            }
            return;
        };
        if self.wallpaper_source.as_ref() == Some(&source) {
            return;
        }
        match self.gdip.load_background(&source.path) {
            Ok(()) => {
                self.wallpaper_source = Some(source);
                self.background_generation = self.background_generation.wrapping_add(1);
                if announce {
                    self.set_status("画布背景正在跟随当前 Windows 桌面壁纸", false);
                }
                self.invalidate();
            }
            Err(e) => {
                if announce {
                    self.set_status(format!("无法读取当前桌面壁纸：{e}"), true);
                }
            }
        }
    }

    pub fn reset_frame_stats(&mut self) {
        if let Some(stats) = self.frame_stats.as_mut() {
            stats.moves = 0;
            stats.frames = 0;
            stats.physics_ns = 0;
            stats.paint_ns = 0;
            stats.bg_ns = 0;
            stats.canvas_ns = 0;
            stats.chrome_ns = 0;
            stats.present_ns = 0;
            stats.edges_ns = 0;
            stats.nodes_ns = 0;
            stats.soft_edges = 0;
            stats.straight_edges = 0;
            stats.detail_nodes = 0;
            stats.simple_nodes = 0;
            stats.physics_ticks = 0;
            stats.scene_hits = 0;
            stats.last_frame = None;
            stats.gaps_ms.clear();
        }
        self.core.layout_ns_total = 0;
        self.core.layout_calls = 0;
    }

    pub fn ensure_timer(&mut self) {
        if !self.timer_on && !self.hwnd.0.is_null() {
            unsafe {
                SetTimer(Some(self.hwnd), TIMER_FRAME, 15, None);
            }
            self.timer_on = true;
            self.last_tick = Instant::now();
        }
    }

    pub fn trace_drag(&self, event: &str) {
        let Some(path) = std::env::var_os("WOODNOTE_DRAG_TRACE") else {
            return;
        };
        let Some(j) = self.core.jelly.as_ref() else {
            return;
        };
        let Some(anchor) = j.drag_key.as_deref() else {
            return;
        };
        let mut keys = std::collections::HashSet::from([anchor.to_string()]);
        loop {
            let before = keys.len();
            for edge in &j.edges {
                if keys.contains(&edge.from) {
                    keys.insert(edge.to.clone());
                }
            }
            if keys.len() == before {
                break;
            }
        }
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let mut text = format!(
            "FRAME,{nanos},{event},{:.3},{:.3},{anchor}\n",
            self.mouse.0, self.mouse.1
        );
        let mut entries: Vec<_> = keys
            .iter()
            .filter_map(|key| j.nodes.get(key).map(|node| (key, node)))
            .collect();
        entries.sort_by(|a, b| a.0.cmp(b.0));
        for (key, node) in entries {
            text.push_str(&format!(
                "POS,{key},{:.4},{:.4},{:.4},{:.4}\n",
                node.pos.x, node.pos.y, node.w, node.h
            ));
        }
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
        {
            use std::io::Write;
            let _ = file.write_all(text.as_bytes());
        }
    }

    /// Advance springs at most once per actual frame. Directly dragged cards already follow the
    /// pointer on every input event; the paint frame advances their tethers and settling springs.
    pub fn pump_motion(&mut self) {
        if self.core.settings.view != ViewMode::Canvas {
            return;
        }
        if self.core.settings.canvas_mode != CanvasMode::Life || !self.core.settings.animation {
            return;
        }
        let now = Instant::now();
        let dt = (now - self.last_tick).as_secs_f32().clamp(0.0, 0.05);
        self.last_tick = now;
        if dt <= 0.0 {
            return;
        }
        let physics_start = Instant::now();
        let mut changed = false;
        if self.core.camera.is_active() {
            let _ = self.core.camera.step(dt);
            changed = true;
        }
        if let Some(j) = self.core.jelly.as_mut() {
            if j.is_active() {
                j.step(dt);
                self.trace_drag("tick");
                changed = true;
            }
        }
        if let Some(stats) = self.frame_stats.as_mut() {
            stats.physics_ns += physics_start.elapsed().as_nanos();
            if changed {
                stats.physics_ticks += 1;
            }
        }
        if changed
            && (self.core.jelly.as_ref().is_some_and(|j| j.is_active())
                || self.core.camera.is_active())
        {
            self.ensure_timer();
        }
    }

    pub fn stop_timer_if_idle(&mut self) {
        let scanning = self.scanning || self.deep_rx.is_some();
        let updating = self.update_service.is_some();
        let animating = self.core.settings.view == ViewMode::Canvas
            && self.core.settings.canvas_mode == CanvasMode::Life
            && self.core.settings.animation
            && (self.core.jelly.as_ref().is_some_and(|j| j.is_active())
                || self.core.camera.is_active());
        if !scanning && !animating && !updating && self.timer_on {
            unsafe {
                let _ = KillTimer(Some(self.hwnd), TIMER_FRAME);
            }
            self.timer_on = false;
        }
    }

    fn setup_children(&mut self) {
        unsafe {
            let title = wide("");
            let h = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                windows::core::w!("EDIT"),
                PCWSTR(title.as_ptr()),
                WS_CHILD | WS_VISIBLE | WINDOW_STYLE((ES_AUTOHSCROLL | ES_LEFT) as u32),
                0,
                0,
                10,
                10,
                Some(self.hwnd),
                Some(HMENU(IDC_SEARCH as *mut _)),
                None,
                None,
            )
            .unwrap_or_default();
            self.search_hwnd = h;
            let font = self.hfont;
            SendMessageW(
                h,
                WM_SETFONT,
                Some(WPARAM(font.0 as usize)),
                Some(LPARAM(1)),
            );
            let cue: Vec<u16> = "搜索软件、备注、发布者…".encode_utf16().collect();
            SendMessageW(
                h,
                0x1501,
                Some(WPARAM(1)),
                Some(LPARAM(cue.as_ptr() as isize)),
            );
            input::subclass_child_edit(h);
        }
    }

    pub unsafe fn dispatch(
        &mut self,
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_ERASEBKGND => LRESULT(1),
            WM_SIZE => {
                let pw = (lparam.0 & 0xffff) as i32;
                let ph = ((lparam.0 >> 16) & 0xffff) as i32;
                if pw > 0 && ph > 0 {
                    let resized = self.apply_viewport(pw, ph);
                    if resized
                        && self.core.settings.view == ViewMode::Canvas
                        && self.core.settings.canvas_mode == CanvasMode::Life
                        && self.auto_fit
                        && !self.core.manual_layout()
                    {
                        self.fit_overview();
                    }
                    self.invalidate();
                }
                LRESULT(0)
            }
            WM_DPICHANGED => {
                if lparam.0 != 0 {
                    let suggested = *(lparam.0 as *const RECT);
                    let _ = SetWindowPos(
                        hwnd,
                        None,
                        suggested.left,
                        suggested.top,
                        suggested.right - suggested.left,
                        suggested.bottom - suggested.top,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
                LRESULT(0)
            }
            WM_NCCALCSIZE => {
                if wparam.0 != 0 {
                    LRESULT(0)
                } else {
                    DefWindowProcW(hwnd, msg, wparam, lparam)
                }
            }
            WM_NCHITTEST => self.nonclient_hit_test(lparam),
            WM_PAINT => {
                self.on_paint(hwnd);
                LRESULT(0)
            }
            WM_TIMER => {
                if wparam.0 == TIMER_FRAME {
                    self.on_timer(hwnd);
                } else if wparam.0 == TIMER_WALLPAPER {
                    self.refresh_desktop_wallpaper(false);
                }
                LRESULT(0)
            }
            WM_COMMAND => {
                let id = (wparam.0 & 0xffff) as i32;
                let code = ((wparam.0 >> 16) & 0xffff) as u32;
                if id == IDC_SEARCH && code == EN_CHANGE as u32 {
                    self.on_search_changed();
                }
                LRESULT(0)
            }
            WM_CTLCOLOREDIT => self.on_ctlcolor(wparam, lparam),
            w if w == WM_APP_EDIT_ENTER => {
                self.on_editor_enter((wparam.0 & 0xffff) as i32);
                LRESULT(0)
            }
            w if w == WM_APP_EDIT_ESC => {
                self.on_editor_escape((wparam.0 & 0xffff) as i32);
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                self.on_mouse_move(hwnd, lparam);
                LRESULT(0)
            }
            WM_MOUSELEAVE => {
                if self.hover_action.take().is_some() {
                    self.invalidate();
                }
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                self.on_lbutton_down(hwnd, wparam, lparam);
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                self.on_lbutton_up(hwnd, wparam, lparam);
                LRESULT(0)
            }
            WM_LBUTTONDBLCLK => {
                self.on_dblclick(hwnd, wparam, lparam);
                LRESULT(0)
            }
            WM_MBUTTONDOWN => {
                self.on_mbutton_down(hwnd, lparam);
                LRESULT(0)
            }
            WM_MBUTTONUP => {
                self.on_mbutton_up(hwnd);
                LRESULT(0)
            }
            WM_MOUSEWHEEL => {
                self.on_wheel(hwnd, wparam, lparam);
                LRESULT(0)
            }
            WM_RBUTTONUP => {
                self.on_rbutton_up(hwnd, lparam);
                LRESULT(0)
            }
            WM_KEYDOWN => {
                self.on_keydown(hwnd, wparam, lparam);
                LRESULT(0)
            }
            WM_SETCURSOR => {
                if self.set_cursor_for_hover() {
                    LRESULT(1)
                } else {
                    DefWindowProcW(hwnd, msg, wparam, lparam)
                }
            }
            WM_CAPTURECHANGED | WM_CANCELMODE => {
                self.on_capture_lost();
                LRESULT(0)
            }
            WM_CLOSE => {
                self.menu = None;
                self.layout_menu_open = false;
                self.layout_flyout = None;
                self.modal = Some(Modal::CloseConfirm);
                self.invalidate();
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    pub fn save_window_state(&mut self) {
        unsafe {
            let mut r = RECT::default();
            if GetWindowRect(self.hwnd, &mut r).is_ok()
                && !IsIconic(self.hwnd).as_bool()
                && !IsZoomed(self.hwnd).as_bool()
            {
                self.core.settings.window_x = r.left;
                self.core.settings.window_y = r.top;
                self.core.settings.window_w = (r.right - r.left).max(1000);
                self.core.settings.window_h = (r.bottom - r.top).max(640);
            }
            self.core.settings.maximized = IsZoomed(self.hwnd).as_bool();
        }
        self.core.settings.outline_scroll = self.scroll.max(0.0) as i32;
        let _ = self.core.save_settings();
    }

    pub fn start_standard_scan(&mut self) {
        if self.scanning || self.deep_rx.is_some() {
            return;
        }
        self.scanning = true;
        self.set_status("正在刷新软件来源…（先显示上次清单）", false);
        let roots = self.core.portable_roots.clone();
        let (tx, rx) = channel();
        self.scan_rx = Some(rx);
        let handle = std::thread::Builder::new()
            .name("woodnote-scan".into())
            .spawn(move || {
                let t0 = Instant::now();
                let mut batch = ScanBatch::default();
                match start_menu::scan_start_menu_checked() {
                    Ok((v, complete)) => {
                        batch.statuses.push(SourceStatus {
                            name: "开始菜单".into(),
                            count: v.len(),
                            error: if complete {
                                None
                            } else {
                                Some("部分开始菜单目录或快捷方式无法读取".into())
                            },
                        });
                        batch.live.extend(v);
                    }
                    Err(e) => batch.statuses.push(SourceStatus {
                        name: "开始菜单".into(),
                        count: 0,
                        error: Some(e),
                    }),
                }
                match store_apps::scan_store_apps() {
                    Ok(v) => {
                        batch.statuses.push(SourceStatus {
                            name: "AppsFolder".into(),
                            count: v.len(),
                            error: None,
                        });
                        batch.live.extend(v);
                    }
                    Err(e) => batch.statuses.push(SourceStatus {
                        name: "AppsFolder".into(),
                        count: 0,
                        error: Some(e),
                    }),
                }
                let rec = registry::scan_registry();
                batch.statuses.push(SourceStatus {
                    name: "注册表".into(),
                    count: rec.len(),
                    error: None,
                });
                batch.records = rec;
                match steam::scan_steam() {
                    Ok(v) => {
                        batch.statuses.push(SourceStatus {
                            name: "Steam".into(),
                            count: v.len(),
                            error: None,
                        });
                        batch.live.extend(v);
                    }
                    Err(e) => batch.statuses.push(SourceStatus {
                        name: "Steam".into(),
                        count: 0,
                        error: Some(e),
                    }),
                }
                if !roots.is_empty() {
                    let v = portable::scan_portable(&roots, 6);
                    batch.statuses.push(SourceStatus {
                        name: "便携目录".into(),
                        count: v.len(),
                        error: None,
                    });
                    batch.live.extend(v);
                }
                let _ = tx.send(ScanResult {
                    batch,
                    elapsed_ms: t0.elapsed().as_millis(),
                });
            });
        self.scan_handle = handle.ok();
        self.ensure_timer();
        self.invalidate();
    }

    pub fn start_deep_scan(&mut self) {
        if self.deep_rx.is_some() || self.scanning {
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.deep_cancel = Some(cancel.clone());
        self.deep_progress = Some(DeepProgress::default());
        self.set_status("全盘深挖已开始…", false);
        let (tx, rx) = channel();
        self.deep_rx = Some(rx);
        let roots = self.core.portable_roots.clone();
        let known: std::collections::HashSet<String> = self
            .core
            .catalog
            .items
            .iter()
            .filter(|i| !i.target.is_empty() && i.status != "dormant")
            .filter(|i| {
                !matches!(
                    i.kind,
                    woodnote::model::ItemKind::Other
                        | woodnote::model::ItemKind::StoreApp
                        | woodnote::model::ItemKind::Steam
                )
            })
            .map(|i| woodnote::merge::normalize_path(&i.target))
            .collect();
        let handle = std::thread::Builder::new()
            .name("woodnote-deep".into())
            .spawn(move || {
                let t0 = Instant::now();
                let drives = deep::fixed_drives();
                let mut opts = deep::DeepOptions {
                    exclude_dirs: deep::system_exclusions(&roots),
                    known_exes: known,
                    max_depth: 48,
                };
                opts.exclude_dirs.retain(|p| p.exists());
                let mut last_sent = Instant::now() - std::time::Duration::from_secs(5);
                let items = deep::scan_dirs(&drives, &opts, &cancel, &mut |p| {
                    if last_sent.elapsed() >= std::time::Duration::from_millis(80) {
                        last_sent = Instant::now();
                        let _ = tx.send(DeepMsg::Progress(p.clone()));
                    }
                });
                let cancelled = cancel.load(Ordering::Relaxed);
                let _ = tx.send(DeepMsg::Done {
                    items: if cancelled { Vec::new() } else { items },
                    elapsed_ms: t0.elapsed().as_millis(),
                    cancelled,
                });
            });
        self.deep_handle = handle.ok();
        self.ensure_timer();
        self.invalidate();
    }

    pub fn stop_deep_scan(&mut self) {
        if let Some(c) = &self.deep_cancel {
            c.store(true, Ordering::Relaxed);
            self.set_status("正在停止全盘深挖…", false);
        }
    }

    pub fn on_timer(&mut self, hwnd: HWND) {
        self.poll_update_events();
        let now = Instant::now();
        let dt = (now - self.last_tick).as_secs_f32().min(0.05);
        self.last_tick = now;
        let mut changed = false;

        if let Some(rx) = &self.scan_rx {
            match rx.try_recv() {
                Ok(res) => {
                    self.scan_rx = None;
                    if let Some(h) = self.scan_handle.take() {
                        let _ = h.join();
                    }
                    self.scanning = false;
                    let refit_after_scan = self.auto_fit;
                    self.auto_fit = false;
                    let complete = res.batch.statuses.iter().all(|s| s.error.is_none());
                    let report = woodnote::merge::merge_scan_with_classifier(
                        &mut self.core.catalog,
                        res.batch.live,
                        res.batch.records,
                        complete,
                        |item| {
                            woodnote::classify::classify(item)
                                .filter(|folder| self.core.folders.contains(folder))
                        },
                    );
                    match self.core.apply_scan_report(&report, res.elapsed_ms) {
                        Ok(()) => {
                            let errs: Vec<String> = res
                                .batch
                                .statuses
                                .iter()
                                .filter_map(|s| s.error.clone())
                                .collect();
                            if errs.is_empty() {
                                self.set_status(
                                    format!(
                                        "刷新完成 · 共 {} 项 · 新增 {} · 自动归类 {} · {:.2}s",
                                        self.core.view.total,
                                        report.added,
                                        report.auto_classified,
                                        res.elapsed_ms as f64 / 1000.0
                                    ),
                                    false,
                                );
                            } else {
                                self.set_status(
                                    format!("刷新完成，但部分来源失败：{}", errs.join("；")),
                                    true,
                                );
                            }
                        }
                        Err(e) => self.set_status(format!("保存账本失败：{e}"), true),
                    }
                    if refit_after_scan {
                        self.fit_overview();
                    }
                    changed = true;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.scan_rx = None;
                    self.scanning = false;
                    self.set_status("扫描线程异常结束", true);
                    changed = true;
                }
                Err(_) => {}
            }
        }
        if let Some(rx) = &self.deep_rx {
            loop {
                match rx.try_recv() {
                    Ok(DeepMsg::Progress(p)) => {
                        self.deep_progress = Some(p);
                        changed = true;
                    }
                    Ok(DeepMsg::Done {
                        items,
                        elapsed_ms,
                        cancelled,
                    }) => {
                        self.deep_rx = None;
                        self.deep_cancel = None;
                        if let Some(h) = self.deep_handle.take() {
                            let _ = h.join();
                        }
                        if cancelled {
                            self.deep_progress = None;
                            self.set_status("全盘深挖已取消，未写入任何候选", false);
                        } else {
                            let report =
                                woodnote::merge::merge_deep_scan(&mut self.core.catalog, items);
                            let total_pending = self
                                .core
                                .catalog
                                .items
                                .iter()
                                .filter(|i| i.is_deep_unclaimed())
                                .count();
                            match self.core.save_catalog() {
                                Ok(()) => self.set_status(
                                    format!(
                                        "全盘深挖完成 · 新候选 {} · 待确认共 {} · {:.1}s",
                                        report.added,
                                        total_pending,
                                        elapsed_ms as f64 / 1000.0
                                    ),
                                    false,
                                ),
                                Err(e) => self.set_status(format!("深挖结果保存失败：{e}"), true),
                            }
                            self.core.rebuild(true);
                            self.deep_progress = None;
                        }
                        changed = true;
                        break;
                    }
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        self.deep_rx = None;
                        self.deep_cancel = None;
                        self.deep_progress = None;
                        self.set_status("全盘深挖异常结束", true);
                        changed = true;
                        break;
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                }
            }
        }

        if self.core.settings.view == ViewMode::Canvas
            && self.core.settings.canvas_mode == CanvasMode::Life
            && self.core.settings.animation
            && (self.core.camera.is_active()
                || self.core.jelly.as_ref().is_some_and(|j| j.is_active()))
        {
            if let Some(stats) = self.frame_stats.as_mut() {
                stats.physics_ticks += 1;
            }
            let camera_active = self.core.camera.is_active();
            if camera_active {
                let _ = self.core.camera.step(dt);
                changed = true;
            }
            // Keep last_tick shared with pump_motion: only advance the simulation for the
            // portion of elapsed time not already consumed by a mouse/wheel event.
            if let Some(j) = self.core.jelly.as_mut() {
                if j.is_active() {
                    j.step(dt);
                    changed = true;
                }
            }
            let _ = now;
        }
        self.stop_timer_if_idle();
        if changed {
            self.invalidate();
        }
        let _ = hwnd;
    }
}

impl Drop for WinApp {
    fn drop(&mut self) {
        if let Some(stats) = self.frame_stats.as_mut() {
            stats.gaps_ms.sort_by(|a, b| a.total_cmp(b));
            let pct = |p: f32| -> f32 {
                if stats.gaps_ms.is_empty() {
                    0.0
                } else {
                    stats.gaps_ms[((stats.gaps_ms.len() - 1) as f32 * p) as usize]
                }
            };
            let avg_paint = if stats.frames > 0 {
                stats.paint_ns as f64 / stats.frames as f64 / 1_000_000.0
            } else {
                0.0
            };
            let report = format!(
                "[woodnote-frame] moves={} paints={} ticks={} scene_hits={} layouts={} layout_ms={:.1} paint_avg_ms={:.2} bg_ms={:.1} canvas_ms={:.1} edges_ms={:.1} nodes_ms={:.1} chrome_ms={:.1} present_ms={:.1} physics_ms={:.1} soft_edges={} straight_edges={} detail_nodes={} simple_nodes={} gap_p50_ms={:.2} gap_p95_ms={:.2} gap_max_ms={:.2}",
                stats.moves,
                stats.frames,
                stats.physics_ticks,
                stats.scene_hits,
                self.core.layout_calls,
                self.core.layout_ns_total as f64 / 1_000_000.0,
                avg_paint,
                stats.bg_ns as f64 / 1_000_000.0,
                stats.canvas_ns as f64 / 1_000_000.0,
                stats.edges_ns as f64 / 1_000_000.0,
                stats.nodes_ns as f64 / 1_000_000.0,
                stats.chrome_ns as f64 / 1_000_000.0,
                stats.present_ns as f64 / 1_000_000.0,
                stats.physics_ns as f64 / 1_000_000.0,
                stats.soft_edges,
                stats.straight_edges,
                stats.detail_nodes,
                stats.simple_nodes,
                pct(0.50),
                pct(0.95),
                stats.gaps_ms.last().copied().unwrap_or(0.0)
            );
            eprintln!("{report}");
            if self.core.paths.dir.join("frame-log.on").exists() {
                let _ = std::fs::write(self.core.paths.dir.join("frame-stats.log"), report);
            }
        }
        if let Some(c) = &self.deep_cancel {
            c.store(true, Ordering::Relaxed);
        }
        if let Some(h) = self.deep_handle.take() {
            let _ = h.join();
        }
        // Never block window teardown on a slow COM/filesystem scan. The worker owns no UI
        // resources; it is detached and the OS reclaims it as this process exits.
        let _ = self.scan_handle.take();
        unsafe {
            if !self.hwnd.0.is_null() && self.timer_on {
                let _ = KillTimer(Some(self.hwnd), TIMER_FRAME);
            }
            let _ = DeleteObject(HGDIOBJ(self.search_brush.0));
            let _ = DeleteObject(HGDIOBJ(self.editor_brush.0));
            if self.owns_font {
                let _ = DeleteObject(self.hfont);
            }
            if !self.editor_owned_font.0.is_null() {
                let _ = DeleteObject(self.editor_owned_font);
            }
        }
        self.gdip.end();
    }
}

#[cfg(test)]
mod clip_tests {
    use super::*;

    #[test]
    fn canvas_clip_and_hit_top_reaches_toolbar_bottom_not_control_row() {
        let bar_h = chrome::toolbar_layout(1240.0, true, chrome::LabelWidths::default()).tabs[0].h;
        assert_eq!(CANVAS_CLIP_TOP, bar_h);
        assert!(bar_h < 98.0, "must not clip at the ~98px control bottom");
    }
}
