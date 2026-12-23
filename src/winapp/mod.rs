#![allow(dead_code)]
mod input;
mod render;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Instant;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateFontW, CreateSolidBrush, DeleteObject, GetStockObject, InvalidateRect, UpdateWindow,
    CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_GUI_FONT, DEFAULT_PITCH,
    FF_DONTCARE, FW_NORMAL, HBRUSH, HGDIOBJ, OUT_DEFAULT_PRECIS,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use woodnote::app::App;
use woodnote::scan::deep::{self, DeepProgress};
use woodnote::scan::{portable, registry, start_menu, steam, store_apps, ScanBatch, SourceStatus};
use woodnote::settings::{CanvasMode, ViewMode};
use woodnote::ui::layout::LayoutKind;

use crate::gdi::{BackBuffer, GdiPlus};
use woodnote::ui::theme::WARM;

pub const IDC_SEARCH: i32 = 101;
pub const IDC_EDITOR: i32 = 102;
pub const TIMER_FRAME: usize = 1;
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

pub struct ScanResult {
    pub batch: ScanBatch,
    pub elapsed_ms: u128,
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
    pub search_hwnd: HWND,
    pub editor_hwnd: HWND,
    pub editor: Option<EditorState>,
    pub hfont: HGDIOBJ,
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
    pub outline_hits: Vec<(String, f32, f32, f32, f32)>,
    pub search_rect: (f32, f32, f32, f32),
    pub outline_content: (f32, f32, f32, f32),
    pub outline_scroll_max: f32,
    pub outline_thumb: Option<(f32, f32, f32, f32)>,
    pub dragging_scroll: Option<f32>,
    pub node_screen: HashMap<String, (f32, f32, f32, f32)>,
    pub hover_action: Option<Action>,
    pub hover_key: Option<String>,
    pub mouse: (f32, f32),
    pub selected: Option<String>,
    pub drag: Option<DragState>,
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
    pub status: String,
    pub status_error: bool,
    pub pending_editor_folder: Option<String>,
    pub hover_anim: f32,
    pub suppress_capture_lost: bool,
    /// True until the first post-scan refit (or first manual camera gesture).
    pub auto_fit: bool,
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

pub fn run(data_dir: PathBuf) -> Result<(), String> {
    unsafe {
        let _ = windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(
            windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        );
    }
    let gdip = GdiPlus::new().ok_or("GDI+ 初始化失败")?;
    let core = App::load(&data_dir)?;
    let scroll = core.settings.outline_scroll as f32;
    let search_brush = unsafe { CreateSolidBrush(colorref(WARM.panel_alt)) };
    let editor_brush = unsafe { CreateSolidBrush(colorref(WARM.panel)) };
    let hfont = unsafe { GetStockObject(DEFAULT_GUI_FONT) };
    let state = Box::new(WinApp {
        core,
        hwnd: HWND::default(),
        gdip,
        back: None,
        search_hwnd: HWND::default(),
        editor_hwnd: HWND::default(),
        editor: None,
        hfont,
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
        dragging_scroll: None,
        node_screen: HashMap::new(),
        hover_action: None,
        hover_key: None,
        mouse: (-100.0, -100.0),
        selected: None,
        drag: None,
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
        status: "准备就绪".into(),
        status_error: false,
        pending_editor_folder: None,
        hover_anim: 0.0,
        suppress_capture_lost: false,
        auto_fit: false,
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
            WS_OVERLAPPEDWINDOW,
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

    /// Frame the current mind-map bounds inside the usable viewport with quiet margins.
    fn fitted_camera(&self) -> (f32, f32, f32) {
        let l = &self.core.layout;
        let bw = (l.max_x - l.min_x).max(1.0);
        let bh = (l.max_y - l.min_y).max(1.0);
        let left = 72.0f32;
        let top = 88.0f32;
        let avail_w = (self.client_w as f32 - 144.0).max(200.0);
        let avail_h = (self.client_h as f32 - 32.0 - 24.0 - top).max(160.0);
        // Never shrink a dense multi-branch view into unreadable confetti: stop at 0.38 and
        // anchor an oversized tree at the top-left so the root stays visible while panning.
        let z = (avail_w / bw).min(avail_h / bh).clamp(0.38, 1.12);
        let spare_w = avail_w - bw * z;
        let spare_h = avail_h - bh * z;
        let camx = left + spare_w.max(0.0) * 0.5 - l.min_x * z;
        let camy = top + spare_h.max(0.0) * 0.5 - l.min_y * z;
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
            && !self.core.settings.manual_layout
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
            for child in [self.search_hwnd, self.editor_hwnd] {
                if !child.0.is_null() {
                    SendMessageW(
                        child,
                        WM_SETFONT,
                        Some(WPARAM(self.hfont.0 as usize)),
                        Some(LPARAM(1)),
                    );
                }
            }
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

    pub fn ensure_timer(&mut self) {
        if !self.timer_on && !self.hwnd.0.is_null() {
            unsafe {
                SetTimer(Some(self.hwnd), TIMER_FRAME, 15, None);
            }
            self.timer_on = true;
            self.last_tick = Instant::now();
        }
    }

    /// Event-driven half of the animation loop: mouse moves and wheel events call this
    /// immediately, so high-rate input can never starve the low-priority WM_TIMER queue while
    /// the user is dragging. WM_TIMER remains responsible for the post-release tail.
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
        let mut changed = false;
        if self.core.camera.is_active() {
            let _ = self.core.camera.step(dt);
            changed = true;
        }
        if let Some(j) = self.core.jelly.as_mut() {
            if j.is_active() {
                j.step(dt);
                changed = true;
            }
        }
        if changed {
            self.invalidate();
            if self.core.jelly.as_ref().is_some_and(|j| j.is_active())
                || self.core.camera.is_active()
            {
                self.ensure_timer();
            }
        }
    }

    pub fn stop_timer_if_idle(&mut self) {
        let scanning = self.scanning || self.deep_rx.is_some();
        let animating = self.core.settings.view == ViewMode::Canvas
            && self.core.settings.canvas_mode == CanvasMode::Life
            && self.core.settings.animation
            && (self.core.jelly.as_ref().is_some_and(|j| j.is_active())
                || self.core.camera.is_active());
        if !scanning && !animating && self.timer_on {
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
                        && !self.core.settings.manual_layout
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
            WM_PAINT => {
                self.on_paint(hwnd);
                LRESULT(0)
            }
            WM_TIMER => {
                if wparam.0 == TIMER_FRAME {
                    self.on_timer(hwnd);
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
                // Closing the window is an implicit commit of an open rename/notes editor.
                // If validation fails (empty/duplicate folder name), keep the editor focused.
                if self.editor.is_some() {
                    self.commit_editor();
                    if self.editor.is_some() {
                        return LRESULT(0);
                    }
                }
                self.save_window_state();
                let _ = DestroyWindow(hwnd);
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
                    let report = woodnote::merge::merge_scan_with_completeness(
                        &mut self.core.catalog,
                        res.batch.live,
                        res.batch.records,
                        complete,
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
                                        "刷新完成 · 共 {} 项 · 本次新增 {} · {:.2}s",
                                        self.core.view.total,
                                        report.added,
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
        {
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
        }
        self.gdip.end();
    }
}
