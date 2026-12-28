#![allow(dead_code)]
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{DeleteObject, ScreenToClient, HGDIOBJ};
use windows::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows::Win32::UI::Controls::EM_SETSEL;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
    VK_CONTROL, VK_DELETE, VK_DOWN, VK_E, VK_ESCAPE, VK_F, VK_F2, VK_F5, VK_MENU, VK_RETURN,
    VK_SHIFT, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use woodnote::folders::{FolderTree, F_INBOX, F_SYSTEM, ROOT};
use woodnote::layout::resize_dimensions;
use woodnote::model::ItemKind;
use woodnote::settings::{CanvasMode, CanvasPreset, CanvasRender, ViewMode};
use woodnote::ui::layout::LayoutKind;
use woodnote::ui::outline::RowKind;
use woodnote::ui::physics::Vec2;
use woodnote::ui::theme::{Rgb, WARM};

use super::{
    Action, DragDomain, DragState, EditorKind, EditorState, Modal, PanState, ResizeState, WinApp,
    IDC_EDITOR, IDC_SEARCH, WM_APP_EDIT_ENTER, WM_APP_EDIT_ESC,
};

type OutlineHit = (usize, String, f32, f32, f32, f32);

/// Resolve painted geometry to the real `core.rows` index. `hits` contains only whole
/// visible rows, so its position must never be used as a row index after scrolling.
fn outline_row_hit(
    hits: &[OutlineHit],
    content: (f32, f32, f32, f32),
    x: f32,
    y: f32,
) -> Option<usize> {
    let (cx, cy, cw, ch) = content;
    if x < cx || x > cx + cw || y < cy + 4.0 || y > cy + ch - 2.0 {
        return None;
    }
    hits.iter()
        .find(|(_, _, rx, ry, rw, rh)| x >= *rx && x <= rx + rw && y >= *ry && y <= ry + rh)
        .map(|(row, _, _, _, _, _)| *row)
}

fn outline_target_from_hits(
    hits: &[OutlineHit],
    y: f32,
    dragged_key: &str,
    tree: &FolderTree,
) -> Option<String> {
    let (_, key, _, _, _, _) = hits
        .iter()
        .find(|(_, _, _, ry, _, rh)| y >= *ry && y <= ry + rh)?;
    if key == dragged_key {
        return None;
    }
    if tree.contains(key) && !tree.is_in_subtree(dragged_key, key) {
        Some(key.clone())
    } else {
        None
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn old_procs() -> &'static Mutex<HashMap<isize, isize>> {
    static MAP: OnceLock<Mutex<HashMap<isize, isize>>> = OnceLock::new();
    MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn subclass_child_edit(hwnd: HWND) {
    unsafe {
        let old = SetWindowLongPtrW(
            hwnd,
            GWLP_WNDPROC,
            child_edit_proc as *const () as usize as isize,
        );
        old_procs().lock().unwrap().insert(hwnd.0 as isize, old);
    }
}

unsafe extern "system" fn child_edit_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        let old = old_procs()
            .lock()
            .ok()
            .and_then(|m| m.get(&(hwnd.0 as isize)).copied())
            .unwrap_or(0);
        if msg == WM_KEYDOWN {
            let id = GetDlgCtrlID(hwnd);
            let vk = wparam.0 as u32;
            let ctrl = (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            let multiline = (style & ES_MULTILINE as isize) != 0;
            if vk == VK_RETURN.0 as u32 {
                if id == IDC_EDITOR && (!multiline || ctrl) {
                    if let Ok(parent) = GetParent(hwnd) {
                        let _ = PostMessageW(
                            Some(parent),
                            WM_APP_EDIT_ENTER,
                            WPARAM(id as usize),
                            LPARAM(0),
                        );
                    }
                    return LRESULT(0);
                }
                if id == IDC_SEARCH && !multiline {
                    if let Ok(parent) = GetParent(hwnd) {
                        let _ = PostMessageW(
                            Some(parent),
                            WM_APP_EDIT_ENTER,
                            WPARAM(id as usize),
                            LPARAM(0),
                        );
                    }
                    return LRESULT(0);
                }
            }
            if vk == VK_ESCAPE.0 as u32 {
                if let Ok(parent) = GetParent(hwnd) {
                    let _ = PostMessageW(
                        Some(parent),
                        WM_APP_EDIT_ESC,
                        WPARAM(id as usize),
                        LPARAM(0),
                    );
                }
                return LRESULT(0);
            }
            if id == IDC_SEARCH && search_edit_key_consumed(vk) {
                if let Ok(parent) = GetParent(hwnd) {
                    let _ = PostMessageW(Some(parent), WM_KEYDOWN, wparam, lparam);
                }
                return LRESULT(0);
            }
        }
        if msg == WM_NCDESTROY {
            if let Ok(mut m) = old_procs().lock() {
                m.remove(&(hwnd.0 as isize));
            }
        }
        if old != 0 {
            let proc: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT =
                std::mem::transmute(old);
            CallWindowProcW(Some(proc), hwnd, msg, wparam, lparam)
        } else {
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
    }
}

fn window_text(hwnd: HWND) -> String {
    unsafe {
        let len = GetWindowTextLengthW(hwnd).max(0) as usize;
        let mut buf = vec![0u16; len + 2];
        let got = GetWindowTextW(hwnd, &mut buf);
        String::from_utf16_lossy(&buf[..got.max(0) as usize])
    }
}

fn set_text(hwnd: HWND, s: &str) {
    let w = wide(s);
    unsafe {
        let _ = SetWindowTextW(hwnd, PCWSTR(w.as_ptr()));
    }
}

fn key_down(vk: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY) -> bool {
    unsafe { (GetKeyState(vk.0 as i32) as u16 & 0x8000) != 0 }
}

fn search_edit_key_consumed(vk: u32) -> bool {
    vk == VK_F5.0 as u32 || vk == VK_F2.0 as u32 || vk == VK_DOWN.0 as u32 || vk == VK_UP.0 as u32
}

impl WinApp {
    // ---------------------------------------------------------------- search / editors
    pub fn focus_search(&mut self) {
        if !self.search_hwnd.0.is_null() {
            unsafe {
                let _ = ShowWindow(self.search_hwnd, SW_SHOW);
                let _ = SetFocus(Some(self.search_hwnd));
            }
            self.invalidate();
        }
    }

    pub fn on_search_changed(&mut self) {
        let text = window_text(self.search_hwnd);
        self.core.set_query(&text);
        self.search_scroll = 0.0;
        self.selected = self.core.first_launchable_search_key();
        self.ensure_search_selection_visible();
        self.ensure_timer();
        self.invalidate();
    }

    fn clear_search_and_focus_main(&mut self) {
        set_text(self.search_hwnd, "");
        self.core.set_query("");
        self.search_scroll = 0.0;
        self.selected = None;
        unsafe {
            let _ = SetFocus(Some(self.hwnd));
        }
        self.invalidate();
    }

    fn ensure_search_selection_visible(&mut self) {
        let Some(key) = self.selected.as_deref() else {
            return;
        };
        if self.core.settings.view == ViewMode::Outline {
            if let Some(row_idx) = self.core.rows.iter().position(|row| row.key == key) {
                self.ensure_visible_row(row_idx);
            }
        } else if self.core.view.query_active {
            let keys = self.core.search_result_keys();
            if let Some(index) = keys.iter().position(|candidate| candidate == key) {
                let page =
                    woodnote::ui::search_results::sheet(self.client_w as f32, self.client_h as f32);
                self.search_scroll = woodnote::ui::search_results::reveal_scroll(
                    index,
                    keys.len(),
                    page.rows_height(),
                    self.search_scroll,
                );
            }
        }
    }

    fn move_search_selection(&mut self, forward: bool) {
        self.selected = self
            .core
            .step_search_selection(self.selected.as_deref(), forward);
        self.ensure_search_selection_visible();
        self.ensure_timer();
        self.invalidate();
    }

    fn activate_search_result(&mut self) {
        let Some(key) = self.core.search_enter_key(self.selected.as_deref()) else {
            return;
        };
        let launched = self.launch_item_by_id(&key);
        if launched {
            self.clear_search_and_focus_main();
        }
    }

    pub fn on_editor_enter(&mut self, id: i32) {
        if id == IDC_EDITOR {
            self.commit_editor();
        } else if id == IDC_SEARCH {
            self.activate_search_result();
        }
    }

    pub fn on_editor_escape(&mut self, id: i32) {
        if id == IDC_EDITOR {
            self.cancel_editor();
        } else if id == IDC_SEARCH {
            self.clear_search_and_focus_main();
        }
    }

    fn begin_editor(
        &mut self,
        kind: EditorKind,
        rect: (i32, i32, i32, i32),
        font_px: f32,
        bold: bool,
        bg: Rgb,
    ) {
        if self.editor.is_some() {
            self.commit_editor();
            if self.editor.is_some() {
                return;
            }
        }
        let multiline = matches!(kind, EditorKind::EditNotes(_));
        let (text, sel_all) = match &kind {
            EditorKind::RenameFolder(id) => (
                self.core
                    .folders
                    .get(id)
                    .map(|f| f.name.clone())
                    .unwrap_or_default(),
                true,
            ),
            EditorKind::EditNotes(id) => (
                self.core
                    .catalog
                    .get(id)
                    .map(|i| i.notes.clone())
                    .unwrap_or_default(),
                false,
            ),
        };
        unsafe {
            let empty = wide("");
            let style = if multiline {
                WINDOW_STYLE(
                    (WS_CHILD | WS_VISIBLE).0
                        | ES_MULTILINE as u32
                        | ES_WANTRETURN as u32
                        | ES_AUTOVSCROLL as u32
                        | WS_VSCROLL.0 as u32,
                )
            } else {
                WINDOW_STYLE((WS_CHILD | WS_VISIBLE).0 | ES_AUTOHSCROLL as u32 | ES_LEFT as u32)
            };
            let h = match CreateWindowExW(
                WINDOW_EX_STYLE(0),
                windows::core::w!("EDIT"),
                PCWSTR(empty.as_ptr()),
                style,
                rect.0,
                rect.1,
                rect.2,
                rect.3,
                Some(self.hwnd),
                Some(HMENU(IDC_EDITOR as *mut _)),
                None,
                None,
            ) {
                Ok(h) => h,
                Err(_) => return,
            };
            self.editor_hwnd = h;
            let wt = wide(&text);
            let _ = SetWindowTextW(h, PCWSTR(wt.as_ptr()));
            subclass_child_edit(h);
            self.editor_font_px = font_px;
            self.editor_font_bold = bold;
            self.editor = Some(EditorState { kind, rect });
            self.apply_editor_brush(bg);
            self.apply_editor_font();
            let (px, py, pw, ph) = self.logical_rect_to_px(rect);
            let _ = SetWindowPos(h, None, px, py, pw, ph, SWP_NOZORDER | SWP_SHOWWINDOW);
            let _ = SetFocus(Some(h));
            if sel_all {
                SendMessageW(h, EM_SETSEL as u32, Some(WPARAM(0)), Some(LPARAM(-1)));
            } else {
                let len = text.encode_utf16().count();
                SendMessageW(
                    h,
                    EM_SETSEL as u32,
                    Some(WPARAM(len)),
                    Some(LPARAM(len as isize)),
                );
            }
            self.invalidate();
        }
    }

    fn destroy_editor(&mut self) {
        if !self.editor_hwnd.0.is_null() {
            unsafe {
                let _ = DestroyWindow(self.editor_hwnd);
            }
            self.editor_hwnd = HWND::default();
        }
        self.editor = None;
        unsafe {
            if !self.editor_owned_font.0.is_null() {
                let _ = DeleteObject(self.editor_owned_font);
                self.editor_owned_font = HGDIOBJ::default();
            }
            let _ = SetFocus(Some(self.hwnd));
        }
        self.invalidate();
    }

    pub fn cancel_editor(&mut self) {
        if self.editor.is_some() {
            self.destroy_editor();
            self.set_status("已取消编辑", false);
        }
    }

    pub fn commit_editor(&mut self) {
        let Some(ed) = self.editor.clone() else {
            return;
        };
        let text = window_text(self.editor_hwnd);
        match &ed.kind {
            EditorKind::RenameFolder(id) => match self.core.rename_folder(id, &text) {
                Ok(()) => {
                    self.set_status(format!("文件夹已重命名为「{}」", text.trim()), false);
                    self.destroy_editor();
                }
                Err(e) => {
                    self.set_status(e, true);
                    self.invalidate();
                    unsafe {
                        let _ = SetFocus(Some(self.editor_hwnd));
                    }
                }
            },
            EditorKind::EditNotes(id) => match self.core.rename_item_note(id, &text) {
                Ok(()) => {
                    self.set_status("备注已保存", false);
                    self.destroy_editor();
                }
                Err(e) => {
                    self.set_status(e, true);
                    unsafe {
                        let _ = SetFocus(Some(self.editor_hwnd));
                    }
                }
            },
        }
    }

    pub fn begin_rename_folder(&mut self, id: &str) {
        let (rect, font_px) = if let Some(lab) = self.folder_labels.get(id).copied() {
            let eh = lab.h.max(22.0).round() as i32;
            let ey = (lab.y + (lab.h - eh as f32) * 0.5).round() as i32;
            (
                (
                    (lab.x - 3.0).round() as i32,
                    ey,
                    lab.w.max(48.0).round() as i32,
                    eh,
                ),
                lab.font_px,
            )
        } else {
            (self.fallback_rename_rect(), 14.0)
        };
        let bg = if self.core.settings.view == ViewMode::Outline {
            WARM.paper.blend(WARM.cinnabar_tint, 190.0 / 255.0)
        } else {
            WARM.branch_fill(self.core.view.color_of(id).min(7))
        };
        self.begin_editor(
            EditorKind::RenameFolder(id.to_string()),
            rect,
            font_px,
            true,
            bg,
        );
    }

    fn fallback_rename_rect(&self) -> (i32, i32, i32, i32) {
        let w = 240;
        let x = ((self.client_w - w) / 2).max(20);
        let y = 120;
        (x, y, w, 30)
    }

    pub fn begin_edit_notes(&mut self, id: &str) {
        let ew = 440i32.min((self.client_w - 80).max(200));
        let eh = 128;
        let card_h = eh + 142;
        let ex = (self.client_w - ew) / 2;
        let ey = ((self.client_h - card_h) / 2 + 78).max(86);
        self.begin_editor(
            EditorKind::EditNotes(id.to_string()),
            (ex, ey, ew, eh),
            14.0,
            false,
            WARM.paper,
        );
    }

    fn choose_canvas_background(&mut self) {
        let mut file_buf = vec![0u16; 32768];
        let filter: Vec<u16> = "图片文件 (*.png;*.jpg;*.jpeg;*.bmp;*.gif;*.tif;*.tiff)\0*.png;*.jpg;*.jpeg;*.bmp;*.gif;*.tif;*.tiff\0\0"
            .encode_utf16()
            .collect();
        let title = wide("选择画布背景图");
        let mut ofn = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: self.hwnd,
            lpstrFilter: PCWSTR(filter.as_ptr()),
            nFilterIndex: 1,
            lpstrFile: PWSTR(file_buf.as_mut_ptr()),
            nMaxFile: file_buf.len() as u32,
            lpstrTitle: PCWSTR(title.as_ptr()),
            Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
            ..Default::default()
        };
        let picked = unsafe { GetOpenFileNameW(&mut ofn).as_bool() };
        if !picked {
            return;
        }
        let len = file_buf
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(file_buf.len());
        let source = std::path::PathBuf::from(String::from_utf16_lossy(&file_buf[..len]));
        if let Err(e) = crate::gdi::GdiPlus::validate_image_file(&source) {
            self.set_status(format!("无法导入背景图：{e}"), true);
            return;
        }
        let dest = match self.core.import_canvas_background(&source) {
            Ok(p) => p,
            Err(e) => {
                self.set_status(e, true);
                return;
            }
        };
        if let Err(e) = self.gdip.load_background(&dest) {
            let _ = self.core.clear_canvas_background();
            self.gdip.clear_background();
            self.wallpaper_source = None;
            self.background_generation = self.background_generation.wrapping_add(1);
            self.sync_wallpaper_timer();
            self.set_status(format!("无法载入背景图：{e}"), true);
            return;
        }
        self.wallpaper_source = None;
        self.background_generation = self.background_generation.wrapping_add(1);
        self.sync_wallpaper_timer();
        self.set_status(
            "已设置画布背景图；可在「更多 → 画布背景」里更换或清除",
            false,
        );
        self.invalidate();
    }

    fn sync_branch_slider(&mut self, mx: f32) {
        let rect = self.branch_slider_rect;
        if rect.2 <= 0.0 {
            return;
        }
        let want_open = mx >= rect.0 + rect.2 * 0.5;
        if want_open {
            if !self.core.canvas_all_expanded() {
                self.trigger_action(Action::ExpandBranches);
            }
        } else if !self.core.canvas_all_gathered() {
            self.trigger_action(Action::GatherBranches);
        }
    }

    // ---------------------------------------------------------------- local groups
    fn show_local_notice(&mut self, title: impl Into<String>, lines: Vec<String>, error: bool) {
        self.local_notice_title = title.into();
        self.local_notice_lines = lines;
        self.local_notice_error = error;
        self.local_menu_open = false;
        self.modal = Some(Modal::LocalResult);
        self.invalidate();
    }

    fn export_and_open_local_groups(&mut self) {
        match self.core.export_local_groups() {
            Ok(report) => {
                let root = self.core.local_groups_dir();
                let opened = std::process::Command::new("explorer.exe")
                    .arg(&root)
                    .spawn();
                let mut lines = vec![
                    format!(
                        "新建 {}，更新 {}，未变 {}，清理过期 {}。",
                        report.created, report.updated, report.unchanged, report.removed
                    ),
                    format!("位置：{}", root.display()),
                ];
                if !report.skipped.is_empty() {
                    lines.push(format!(
                        "未导出 {} 项（条件不符或目标不可用）。",
                        report.skipped.len()
                    ));
                }
                let mut error = false;
                if report.failures.is_empty() {
                    match opened {
                        Ok(_) => lines.push("已用资源管理器打开。".into()),
                        Err(e) => {
                            error = true;
                            lines.push(format!("导出成功，但无法打开资源管理器：{e}"));
                        }
                    }
                } else {
                    error = true;
                    lines.push(format!("有 {} 个文件未写入：", report.failures.len()));
                    for failure in report.failures.iter().take(4) {
                        lines.push(format!("{} — {}", failure.path.display(), failure.reason));
                    }
                    lines.push("失败项未记入同步基线，下次打开会再次提示。".into());
                }
                self.show_local_notice("本地分类导出结果", lines, error);
            }
            Err(e) => {
                self.set_status(e.clone(), true);
                self.show_local_notice("无法打开本地分类文件夹", vec![e], true);
            }
        }
    }

    fn open_local_groups_clicked(&mut self) {
        self.local_menu_open = false;
        match self.core.local_groups_changes() {
            Ok(changes) if changes.total() == 0 => self.export_and_open_local_groups(),
            Ok(changes) => {
                self.local_notice_title = "覆盖外部未读改动？".into();
                self.local_notice_lines = vec![
                    format!(
                        "检测到快捷方式新增 {}、修改 {}、缺失 {}。",
                        changes.added, changes.modified, changes.removed
                    ),
                    "继续会按当前台账重写本地分类文件夹。".into(),
                    "外部移动、改目标或新增的快捷方式可能被覆盖；不会删除非受管文件。".into(),
                    "点“取消”不会改动任何文件。".into(),
                ];
                self.local_notice_error = false;
                self.modal = Some(Modal::LocalOverwrite);
                self.invalidate();
            }
            Err(e) => self.show_local_notice("无法检查外部改动", vec![e], true),
        }
    }

    fn read_local_groups_clicked(&mut self) {
        self.local_menu_open = false;
        let root = self.core.local_groups_dir();
        if !root.is_dir() {
            self.show_local_notice(
                "还没有本地分类文件夹",
                vec![
                    format!("请先点「打开本地分类文件夹」生成：{}", root.display()),
                    "读取不会自动创建目录，也不会改动台账。".into(),
                ],
                false,
            );
            return;
        }
        match self.core.read_local_groups() {
            Ok(outcome) => {
                let r = &outcome.report;
                let a = &outcome.applied;
                let mut lines = vec![
                    format!("已移动 {} 项，新增 {} 项。", a.moved, a.added),
                    format!(
                        "缺失 {}，冲突 {}，重复 {}，无效 {}，未知目录 {}。",
                        r.missing.len(),
                        r.conflicts.len(),
                        r.duplicates.len(),
                        r.invalid.len(),
                        r.unknown_folders.len()
                    ),
                    "备注、固定状态、手工锁和布局保持不变。".into(),
                ];
                if !a.skipped.is_empty() {
                    lines.push(format!("未应用 {} 项：", a.skipped.len()));
                    for skip in a.skipped.iter().take(3) {
                        lines.push(format!("{} — {}", skip.id, skip.reason));
                    }
                }
                if !r.complete {
                    lines.push("目录或条目读取不完整，本次没有应用任何移动或新增。".into());
                }
                if !r.missing.is_empty() {
                    lines.push("缺失项只报告，不删除记录。".into());
                }
                if !r.conflicts.is_empty() {
                    lines.push("冲突项保留原分类；请先处理同一软件出现在多个目录的情况。".into());
                }
                if !r.issues.is_empty() {
                    for issue in r.issues.iter().take(3) {
                        lines.push(format!(
                            "读取问题：{} — {}",
                            issue.path.display(),
                            issue.reason
                        ));
                    }
                }
                if let Some(warning) = &outcome.baseline_warning {
                    lines.push(format!("同步基线未保存：{warning}"));
                }
                let error = !r.complete
                    || !r.issues.is_empty()
                    || !r.conflicts.is_empty()
                    || outcome.baseline_warning.is_some();
                self.show_local_notice("本地分类读取结果", lines, error);
            }
            Err(e) => {
                self.set_status(e.clone(), true);
                self.show_local_notice("无法读取本地分类", vec![e], true);
            }
        }
    }

    // ---------------------------------------------------------------- actions
    pub fn trigger_action(&mut self, action: Action) {
        match action {
            Action::ViewOutline => match self.core.set_view(ViewMode::Outline) {
                Ok(()) => {
                    self.set_status("文件夹树 · 拖到文件夹即可归类，F2 改名", false);
                }
                Err(e) => self.set_status(e, true),
            },
            Action::ViewCanvas => match self.core.set_view(ViewMode::Canvas) {
                Ok(()) => {
                    if self.core.camera.y < 0.0 {
                        let y = self.client_h as f32 * 0.5 - 29.0;
                        self.core.camera.jump_to(
                            self.core.camera.tx.max(64.0),
                            y,
                            self.core.camera.tzoom,
                        );
                    }
                    self.set_status(
                        "瀑布树图 · 拖动节点归类；空白拖动平移，Ctrl+滚轮缩放",
                        false,
                    );
                }
                Err(e) => self.set_status(e, true),
            },
            Action::ModeLife => match self.core.set_canvas_mode(CanvasMode::Life) {
                Ok(()) => {
                    self.set_status(
                        "生命模式 · 拖动归类，松手弹性回位；按 E 切到编辑模式",
                        false,
                    );
                    self.ensure_timer();
                }
                Err(e) => self.set_status(e, true),
            },
            Action::ModeEdit => {
                let mut switched_to_branch = false;
                if self.core.settings.canvas_render != CanvasRender::BranchTree {
                    match self.core.set_canvas_render(CanvasRender::BranchTree) {
                        Ok(_) => switched_to_branch = true,
                        Err(e) => {
                            self.set_status(e, true);
                            self.invalidate();
                            return;
                        }
                    }
                }
                if self.core.is_initial_grouping() {
                    self.set_status("首字母分组仅用于浏览，请先切回自分类再编辑", true);
                    self.invalidate();
                    return;
                }
                match self.core.set_canvas_mode(CanvasMode::Edit) {
                    Ok(()) => {
                        self.set_status(
                            if switched_to_branch {
                                "手动摆位置在枝图模式下进行 · 已切换为「枝图」并进入编辑模式"
                            } else {
                                "编辑模式 · 直接拖动排版；拖到文件夹卡片改分支；Alt 可暂时关闭吸附"
                            },
                            false,
                        );
                    }
                    Err(e) => self.set_status(e, true),
                }
                self.stop_timer_if_idle();
            }
            Action::NewFolder => {
                let parent = match self.selected.as_deref() {
                    Some(k) if self.core.folders.contains(k) && !FolderTree::protected(k) => {
                        k.to_string()
                    }
                    _ => ROOT.to_string(),
                };
                match self.core.create_folder_auto(&parent) {
                    Ok(id) => {
                        self.selected = Some(id.clone());
                        self.draw_all();
                        self.set_status("给新文件夹起个名字，Enter 确认；Esc 保留默认名", false);
                        self.begin_rename_folder(&id);
                    }
                    Err(e) => self.set_status(e, true),
                }
            }
            Action::Refresh => self.start_standard_scan(),
            Action::DeepScan => {
                if self.deep_rx.is_some() {
                    self.stop_deep_scan();
                } else if self.scanning {
                    self.set_status("正在刷新软件来源，稍等一下再开始全盘深挖", true);
                } else {
                    self.start_deep_scan();
                }
            }
            Action::More => self.open_more_menu(),
            Action::TitleMinimize => {
                unsafe {
                    let _ = ShowWindow(self.hwnd, SW_MINIMIZE);
                }
                return;
            }
            Action::TitleMaximize => {
                unsafe {
                    let _ = ShowWindow(
                        self.hwnd,
                        if IsZoomed(self.hwnd).as_bool() {
                            SW_RESTORE
                        } else {
                            SW_SHOWMAXIMIZED
                        },
                    );
                }
                self.invalidate();
                return;
            }
            Action::TitleClose => {
                self.layout_menu_open = false;
                self.menu = None;
                self.layout_flyout = None;
                self.modal = Some(Modal::CloseConfirm);
                self.invalidate();
                return;
            }
            Action::GatherBranches => self.set_branches_open(false),
            Action::ExpandBranches => self.set_branches_open(true),
            Action::SelectCanvasRender(mode) => self.select_canvas_render_ui(mode),
            Action::ToggleLayoutMenu => {
                self.layout_menu_open = false;
                self.layout_flyout = None;
                self.invalidate();
                return;
            }
            Action::LayoutDirection(direction) => {
                let preset = CanvasPreset::new(direction, self.core.settings.canvas_preset.style);
                self.layout_flyout = Some(direction);
                self.apply_layout_preset(preset);
                return;
            }
            Action::LayoutStyle(style) => {
                let direction = self
                    .layout_flyout
                    .unwrap_or(self.core.settings.canvas_preset.direction);
                let preset = CanvasPreset::new(direction, style);
                self.layout_menu_open = false;
                self.layout_flyout = None;
                self.apply_layout_preset(preset);
                return;
            }
            Action::ResetCurrentLayout => {
                self.layout_menu_open = false;
                self.layout_flyout = None;
                self.modal = Some(Modal::ResetLayout);
                self.invalidate();
                return;
            }
            Action::LocalGroupsMenu => {
                self.menu = None;
                self.layout_menu_open = false;
                self.layout_flyout = None;
                self.local_menu_open = !self.local_menu_open;
                self.invalidate();
                return;
            }
            Action::ExportLocalGroups => {
                self.open_local_groups_clicked();
                return;
            }
            Action::ReadLocalGroups => {
                self.read_local_groups_clicked();
                return;
            }
        }
        if self.core.settings.view == ViewMode::Canvas
            && self.core.settings.canvas_mode == CanvasMode::Life
            && self.core.settings.animation
        {
            self.ensure_timer();
        }
        self.invalidate();
    }

    fn set_branches_open(&mut self, open: bool) {
        self.reset_frame_stats();
        let mode = self.core.settings.canvas_render;
        match self
            .core
            .set_canvas_fold_open(open, self.selected.as_deref())
        {
            Ok(changed) => {
                if changed || !open {
                    self.folio_scroll = 0.0;
                }
                if changed {
                    let msg = match (mode, open) {
                        (CanvasRender::PaperFolio, true) => "纸叶：展开单张大纸叶",
                        (CanvasRender::PaperFolio, false) => "纸叶：已合回纸叶总览",
                        (CanvasRender::PaperColumns, true) => "纸列：已展开全部列的软件纸签",
                        (CanvasRender::PaperColumns, false) => "纸列：已收起各列软件，只留列头",
                        (CanvasRender::BranchTree, true) => "已开枝：展开全部分支",
                        (CanvasRender::BranchTree, false) => "已合枝：只保留一级目录",
                    };
                    self.set_status(msg, false);
                }
                self.refit_canvas();
            }
            Err(e) => self.set_status(e, true),
        }
        self.ensure_timer();
        self.invalidate();
    }

    fn select_canvas_render_ui(&mut self, mode: CanvasRender) {
        match self.core.set_canvas_render(mode) {
            Ok(_) => {
                self.folio_scroll = 0.0;
                self.layout_menu_open = false;
                if mode == CanvasRender::BranchTree {
                    if self.core.settings.animation {
                        self.fit_overview_smooth();
                    } else {
                        self.fit_overview();
                    }
                } else {
                    let (cx, cy, cz) = woodnote::ui::presentation::camera(
                        self.client_w as f32,
                        self.client_h as f32,
                    );
                    if self.core.settings.animation {
                        self.core.camera.set_target(cx, cy);
                        self.core.camera.set_zoom_target(cz);
                    } else {
                        self.core.camera.jump_to(cx, cy, cz);
                    }
                }
                self.set_status(format!("画布样式：{}", mode.label()), false);
                self.ensure_timer();
            }
            Err(e) => self.set_status(e, true),
        }
        self.invalidate();
    }

    fn apply_layout_from_more(&mut self, preset: CanvasPreset) {
        if self.core.settings.canvas_render != CanvasRender::BranchTree {
            if let Err(e) = self.core.set_canvas_render(CanvasRender::BranchTree) {
                self.set_status(e, true);
                self.invalidate();
                return;
            }
        }
        self.apply_layout_preset(preset);
        self.ensure_timer();
        self.invalidate();
    }

    fn apply_layout_preset(&mut self, preset: CanvasPreset) {
        let animate =
            self.core.settings.animation && self.core.settings.canvas_mode == CanvasMode::Life;
        match self.core.set_canvas_preset(preset, animate) {
            Ok(()) => {
                self.set_status(format!("布局已切换为「{}」", preset.name()), false);
                if self.core.settings.canvas_mode == CanvasMode::Life {
                    if animate {
                        self.fit_overview_smooth();
                    } else {
                        self.fit_overview();
                    }
                }
                self.ensure_timer();
            }
            Err(e) => self.set_status(e, true),
        }
        self.invalidate();
    }

    fn launch_item_by_id(&mut self, key: &str) -> bool {
        let Some(it) = self.core.item(key).cloned() else {
            return false;
        };
        if it.kind == ItemKind::Other {
            if woodnote::launch::file_location(&it).is_some() {
                self.open_selected_location(key);
            } else {
                self.view_system_apps(key);
            }
            return false;
        }
        let result = woodnote::launch::launch(&it);
        let launched = match result {
            Ok(()) => {
                self.set_status(format!("已启动 {}", it.name), false);
                true
            }
            Err(e) => {
                self.set_status(format!("无法启动 {}：{e}", it.name), true);
                let msg = wide(&format!("无法启动「{}」。\n\n{}", it.name, e));
                let cap = wide("木笺");
                unsafe {
                    let _ = MessageBoxW(
                        Some(self.hwnd),
                        PCWSTR(msg.as_ptr()),
                        PCWSTR(cap.as_ptr()),
                        MB_OK | MB_ICONWARNING,
                    );
                }
                false
            }
        };
        self.invalidate();
        launched
    }

    fn open_selected_location(&mut self, key: &str) {
        let Some(it) = self.core.item(key).cloned() else {
            return;
        };
        match woodnote::launch::open_in_explorer(&it) {
            Ok(()) => self.set_status(format!("已在资源管理器中打开 {} 所在位置", it.name), false),
            Err(e) => self.set_status(format!("无法打开 {} 所在位置：{e}", it.name), true),
        }
        self.invalidate();
    }

    fn view_system_apps(&mut self, key: &str) {
        let name = self
            .core
            .item(key)
            .map(|it| it.name.clone())
            .unwrap_or_else(|| "此条目".into());
        match woodnote::launch::open_system_apps_settings() {
            Ok(()) => self.set_status(
                format!("{name} 没有普通本地路径（仅安装记录），已在系统安装列表中打开"),
                false,
            ),
            Err(e) => {
                self.set_status(format!("无法打开系统安装列表：{e}"), true);
                let msg = wide(&format!("无法为「{name}」打开系统安装列表。\n\n{e}"));
                let cap = wide("木笺");
                unsafe {
                    let _ = MessageBoxW(
                        Some(self.hwnd),
                        PCWSTR(msg.as_ptr()),
                        PCWSTR(cap.as_ptr()),
                        MB_OK | MB_ICONWARNING,
                    );
                }
            }
        }
        self.invalidate();
    }

    // ---------------------------------------------------------------- hit helpers
    fn toolbar_hit(&self, x: f32, y: f32) -> Option<Action> {
        let (lx, ly, lw, lh) = self.local_button_rect;
        if self.core.settings.view == ViewMode::Outline
            && lw > 0.0
            && x >= lx
            && x <= lx + lw
            && y >= ly
            && y <= ly + lh
        {
            return Some(Action::LocalGroupsMenu);
        }
        if self.local_menu_open {
            if let Some(hit) = self.local_menu_hits.iter().find(|h| h.contains(x, y)) {
                return Some(hit.action);
            }
        }
        self.toolbar_hits
            .iter()
            .find(|h| h.contains(x, y))
            .or_else(|| {
                self.layout_menu_open
                    .then(|| {
                        // Flyout rows are appended after parent rows and paint on top; in a
                        // narrow window they must also win the hit test.
                        self.layout_menu_hits
                            .iter()
                            .rev()
                            .find(|h| h.contains(x, y))
                    })
                    .flatten()
            })
            .map(|h| h.action)
    }

    fn outline_row_at(&self, x: f32, y: f32) -> Option<usize> {
        outline_row_hit(&self.outline_hits, self.outline_content, x, y)
    }

    fn outline_target_at(&self, y: f32, dragged_key: &str, tree: &FolderTree) -> Option<String> {
        outline_target_from_hits(&self.outline_hits, y, dragged_key, tree)
    }

    fn search_result_at(&self, x: f32, y: f32) -> Option<String> {
        if !self.core.view.query_active {
            return None;
        }
        let catalog = self.core.active_catalog();
        self.core
            .view
            .ranked_items
            .iter()
            .filter_map(|&index| catalog.items.get(index))
            .find(|item| {
                self.node_screen
                    .get(&item.id)
                    .is_some_and(|&(rx, ry, rw, rh)| {
                        x >= rx && x <= rx + rw && y >= ry && y <= ry + rh
                    })
            })
            .map(|item| item.id.clone())
    }

    fn canvas_node_at(&self, x: f32, y: f32) -> Option<(String, LayoutKind)> {
        if self.core.view.query_active {
            return self
                .search_result_at(x, y)
                .map(|key| (key, LayoutKind::App));
        }
        let order = self.visual_order();
        let kinds: Vec<LayoutKind> = self.core.layout.nodes.iter().map(|n| n.kind).collect();
        let rects: Vec<Option<(f32, f32, f32, f32)>> = self
            .core
            .layout
            .nodes
            .iter()
            .map(|n| self.node_screen.get(&n.key).copied())
            .collect();
        let app_first = self.core.settings.canvas_render == CanvasRender::PaperFolio;
        hit_from_screens(&order, &kinds, &rects, x, y, app_first)
            .map(|ni| (self.core.layout.nodes[ni].key.clone(), kinds[ni]))
    }

    fn current_node_pos(&self, key: &str) -> Option<(f32, f32)> {
        if let Some(j) = self.core.jelly.as_ref() {
            return j.node_pos(key).map(|p| (p.x, p.y));
        }
        self.core.layout.node(key).map(|n| (n.x, n.y))
    }

    fn resize_handle_at(&self, x: f32, y: f32) -> Option<String> {
        if self.core.settings.view != ViewMode::Canvas
            || self.core.settings.canvas_mode != CanvasMode::Edit
        {
            return None;
        }
        let key = self.selected.as_deref()?;
        let n = self.core.layout.node(key)?;
        if n.kind == LayoutKind::Root {
            return None;
        }
        let z = self.core.camera.zoom.max(0.02);
        let hx = (n.x + n.w) * z + self.core.camera.x;
        let hy = (n.y + n.h) * z + self.core.camera.y;
        let dx = x - hx;
        let dy = y - hy;
        if dx * dx + dy * dy <= 12.0 * 12.0 {
            Some(key.to_string())
        } else {
            None
        }
    }

    fn begin_resize(&mut self, hwnd: HWND, key: &str, mx: f32, my: f32) {
        let Some(n) = self.core.layout.node(key) else {
            return;
        };
        self.resize = Some(ResizeState {
            key: key.to_string(),
            start_pointer: (mx, my),
            orig_w: n.w,
            orig_h: n.h,
            orig_custom: self.core.sizes.get(key),
            active: false,
            started_manual: false,
        });
        unsafe {
            let _ = SetCapture(hwnd);
        }
    }

    fn update_resize(&mut self, mx: f32, my: f32) {
        let Some(mut r) = self.resize.take() else {
            return;
        };
        if !r.active {
            let dx = mx - r.start_pointer.0;
            let dy = my - r.start_pointer.1;
            if dx * dx + dy * dy < 4.0 {
                self.resize = Some(r);
                return;
            }
            if !self.core.manual_layout() {
                if let Err(e) = self.core.snapshot_manual() {
                    self.release_resize_capture();
                    self.set_status(e, true);
                    return;
                }
                r.started_manual = true;
            }
            r.active = true;
        }
        let z = self.core.camera.zoom.max(0.02);
        let (w, h) = resize_dimensions(
            r.orig_w,
            r.orig_h,
            (mx - r.start_pointer.0) / z,
            (my - r.start_pointer.1) / z,
            !key_down(VK_MENU),
        );
        self.core.sizes.set(&r.key, w, h);
        if let Some(n) = self.core.layout.node_mut(&r.key) {
            n.w = w;
            n.h = h;
        }
        self.resize = Some(r);
        self.invalidate();
    }

    fn finish_resize(&mut self) {
        let Some(r) = self.resize.take() else {
            return;
        };
        if !r.active {
            self.invalidate();
            return;
        }
        let label = self
            .core
            .layout
            .node(&r.key)
            .map(|n| n.w)
            .unwrap_or(r.orig_w);
        let h = self
            .core
            .layout
            .node(&r.key)
            .map(|n| n.h)
            .unwrap_or(r.orig_h);
        match self.core.save_sizes() {
            Ok(()) => self.set_status(format!("卡片大小已固定为 {label:.0} × {h:.0}"), false),
            Err(e) => self.set_status(e, true),
        }
        self.invalidate();
    }

    fn release_resize_capture(&mut self) {
        self.suppress_capture_lost = true;
        unsafe {
            let _ = ReleaseCapture();
        }
        self.suppress_capture_lost = false;
    }

    fn cancel_resize(&mut self, release_capture: bool) {
        let Some(r) = self.resize.take() else {
            return;
        };
        if release_capture {
            self.release_resize_capture();
        }
        if let Some(n) = self.core.layout.node_mut(&r.key) {
            n.w = r.orig_w;
            n.h = r.orig_h;
        }
        match r.orig_custom {
            Some((w, h)) => self.core.sizes.set(&r.key, w, h),
            None => self.core.sizes.remove(&r.key),
        }
        let _ = self.core.save_sizes();
        if r.started_manual {
            self.discard_first_manual(true);
        }
        self.set_status("已取消调整大小", false);
        self.invalidate();
    }

    fn effective_drop(
        &self,
        screen_x: f32,
        screen_y: f32,
        dragged_key: &str,
        kind: LayoutKind,
    ) -> (Option<String>, bool) {
        // Walk from the topmost painted node downward, skipping the dragged node (and its subtree
        // for a folder drag) so a folder underneath the moving card is still a valid target.
        let excluded: std::collections::HashSet<String> =
            if kind == LayoutKind::Folder && self.core.folders.contains(dragged_key) {
                let mut s = self.core.folders.descendants(dragged_key);
                s.insert(dragged_key.to_string());
                s
            } else {
                std::iter::once(dragged_key.to_string()).collect()
            };
        let z = self.core.camera.zoom.max(0.02);
        let camx = self.core.camera.x;
        let camy = self.core.camera.y;
        for ni in self.visual_order().into_iter().rev() {
            let n = &self.core.layout.nodes[ni];
            if excluded.contains(&n.key) {
                continue;
            }
            // Hit-test the LIVE rendered geometry. `node_screen` belongs to the last paint and is
            // deliberately not used for dropping, so fast input can never resolve a stale card.
            let (wx, wy) = if let Some(j) = self.core.jelly.as_ref() {
                let Some(p) = j.node_pos(&n.key) else {
                    // Still waiting to pop out of its parent: nothing visible to drop onto yet.
                    continue;
                };
                (p.x, p.y)
            } else {
                (n.x, n.y)
            };
            let (bx, by, bw, bh) = (wx * z + camx, wy * z + camy, n.w * z, n.h * z);
            if screen_x < bx - 2.0
                || screen_x > bx + bw + 2.0
                || screen_y < by - 2.0
                || screen_y > by + bh + 2.0
            {
                continue;
            }
            // Dropping onto an app leaf joins that leaf's branch/folder. The preview highlights
            // the destination folder card, never the leaf.
            let target = match n.kind {
                LayoutKind::Root | LayoutKind::Folder => n.key.clone(),
                LayoutKind::App => n.folder_id.clone(),
            };
            if target.is_empty() {
                return (Some(target), true);
            }
            if target == F_SYSTEM {
                return (Some(target), false);
            }
            if kind == LayoutKind::Folder
                && self.core.folders.contains(dragged_key)
                && (target == dragged_key || self.core.folders.is_in_subtree(dragged_key, &target))
            {
                return (Some(target), false);
            }
            return (Some(target), true);
        }
        (None, false)
    }

    fn outline_subtree_keys(&self, folder_id: &str) -> Vec<String> {
        let mut set = self.core.folders.descendants(folder_id);
        set.insert(folder_id.to_string());
        self.core
            .catalog
            .items
            .iter()
            .filter(|i| set.contains(&i.folder_id))
            .map(|i| i.id.clone())
            .collect()
    }

    fn node_subtree_keys(&self, folder_id: &str) -> Vec<String> {
        let mut folders = self.core.folders.descendants(folder_id);
        folders.insert(folder_id.to_string());
        // Anchor first, then every visible folder/app card that belongs to this branch.
        let mut out = vec![folder_id.to_string()];
        for n in &self.core.layout.nodes {
            if n.key != folder_id && (folders.contains(&n.key) || folders.contains(&n.folder_id)) {
                out.push(n.key.clone());
            }
        }
        out
    }

    // ---------------------------------------------------------------- mouse
    pub fn on_mouse_move(&mut self, hwnd: HWND, lparam: LPARAM) {
        let mx = (lparam.0 & 0xffff) as i16 as f32 / self.ui_scale;
        let my = ((lparam.0 >> 16) & 0xffff) as i16 as f32 / self.ui_scale;
        self.mouse = (mx, my);
        unsafe {
            let mut track = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            let _ = TrackMouseEvent(&mut track);
        }
        if let Some(stats) = self.frame_stats.as_mut() {
            stats.moves += 1;
        }
        if self.modal.is_some() {
            return;
        }
        if self.resize.is_some() {
            self.update_resize(mx, my);
            return;
        }
        if self.branch_slider_drag {
            self.sync_branch_slider(mx);
            return;
        }
        if let Some(offset) = self.dragging_scroll {
            if let (Some((_, track_y, _, track_h)), Some((_, _, _, thumb_h))) =
                (self.outline_track, self.outline_thumb)
            {
                let travel = (track_h - thumb_h).max(1.0);
                let top = (my - offset).clamp(track_y, track_y + travel);
                self.scroll = if travel > 1.0 {
                    ((top - track_y) / travel * self.outline_scroll_max)
                        .clamp(0.0, self.outline_scroll_max)
                } else {
                    0.0
                };
                self.invalidate();
                return;
            }
        }
        if let Some(pan) = self.pan.as_mut() {
            let dx = mx - pan.last.0;
            let dy = my - pan.last.1;
            pan.last = (mx, my);
            if dx.abs() + dy.abs() > 0.01 {
                pan.moved = true;
                self.auto_fit = false;
                let animate = self.core.settings.animation
                    && self.core.settings.canvas_mode == CanvasMode::Life;
                self.core.camera.pan_target_by(dx, dy);
                if animate {
                    if let Some(j) = self.core.jelly.as_mut() {
                        j.apply_pan_inertia(Vec2::new(dx, dy), self.core.camera.zoom);
                    }
                } else {
                    let (tx, ty, tz) = (
                        self.core.camera.tx,
                        self.core.camera.ty,
                        self.core.camera.tzoom,
                    );
                    self.core.camera.jump_to(tx, ty, tz);
                }
                self.request_animation_frame();
            }
            let _ = hwnd;
            return;
        }
        if self.drag.is_some() {
            self.update_drag(hwnd, mx, my);
            return;
        }
        // Hover only.
        if self.menu.is_some() {
            self.update_menu_hover(mx, my);
            return;
        }
        let mut changed = false;
        let old_hover_key = self.hover_key.clone();
        let old_hover_action = self.hover_action;
        let ha = self.toolbar_hit(mx, my);
        if self.hover_action != ha {
            self.hover_action = ha;
            changed = true;
        }
        let key = if ha.is_some() {
            None
        } else if self.core.settings.view == ViewMode::Outline {
            self.outline_row_at(mx, my)
                .and_then(|i| self.core.rows.get(i).map(|r| r.key.clone()))
        } else {
            self.canvas_node_at(mx, my).map(|x| x.0)
        };
        if self.hover_key != key {
            self.hover_key = key;
            changed = true;
        }
        if changed {
            let rows_only = self.core.settings.view == ViewMode::Outline
                && ha.is_none()
                && old_hover_action.is_none();
            if rows_only {
                let mut keys = Vec::new();
                if let Some(old) = old_hover_key.as_deref() {
                    keys.push(old);
                }
                if let Some(new) = self.hover_key.as_deref() {
                    keys.push(new);
                }
                self.invalidate_outline_rows(&keys);
            } else {
                self.invalidate();
            }
        }
    }

    fn update_drag(&mut self, _hwnd: HWND, mx: f32, my: f32) {
        let Some(mut drag) = self.drag.take() else {
            return;
        };
        drag.pointer = (mx, my);
        if !drag.active {
            let dx = mx - drag.start_screen.0;
            let dy = my - drag.start_screen.1;
            if dx * dx + dy * dy < 25.0 {
                self.drag = Some(drag);
                return;
            }
            drag.active = true;
            if drag.domain == DragDomain::Canvas {
                if self.core.settings.canvas_mode == CanvasMode::Life {
                    self.set_status(
                        format!(
                            "正在拖动「{}」 · 松手落在文件夹上即可归类，Esc 取消",
                            drag.label
                        ),
                        false,
                    );
                } else {
                    self.set_status(
                        format!(
                            "编辑排版「{}」 · 靠近其他节点会磁吸对齐，Alt 可临时关闭",
                            drag.label
                        ),
                        false,
                    );
                }
            }
            match drag.domain {
                DragDomain::Outline => {}
                DragDomain::Canvas => {
                    if self.core.settings.canvas_mode == CanvasMode::Life {
                        let world = self.screen_to_world(mx, my);
                        let group: Vec<String> = if drag.kind == LayoutKind::Folder {
                            self.node_subtree_keys(&drag.key)
                        } else {
                            vec![drag.key.clone()]
                        };
                        if let Some(j) = self.core.jelly.as_mut() {
                            j.begin_drag_group(
                                &group,
                                Vec2::new(world.0, world.1),
                                Vec2::new(drag.grab_world.0, drag.grab_world.1),
                            );
                        }
                        self.ensure_timer();
                    } else {
                        // Hard manual layout: materialise the current arrangement once.
                        if !self.core.manual_layout() {
                            if let Err(e) = self.core.snapshot_manual() {
                                self.set_status(e, true);
                                self.drag = None;
                                return;
                            }
                            drag.started_manual = true;
                        }
                        let keys: Vec<String> = if drag.kind == LayoutKind::Folder {
                            self.node_subtree_keys(&drag.key)
                        } else {
                            vec![drag.key.clone()]
                        };
                        drag.edit_orig.clear();
                        for k in &keys {
                            if let Some((x, y)) = self
                                .core
                                .manual
                                .get(k)
                                .or_else(|| self.core.layout.node(k).map(|n| (n.x, n.y)))
                            {
                                drag.edit_orig.push((k.clone(), x, y));
                                self.core.manual.set(k, x, y);
                            }
                        }
                    }
                }
            }
        }
        if drag.active {
            match drag.domain {
                DragDomain::Outline => {
                    drag.target = self.outline_target_at(my, &drag.key, &self.core.folders);
                    drag.target_valid = drag.target.is_some();
                }
                DragDomain::Canvas => {
                    if self.core.settings.canvas_mode == CanvasMode::Life {
                        let world = self.screen_to_world(mx, my);
                        if let Some(j) = self.core.jelly.as_mut() {
                            j.update_drag(
                                Vec2::new(world.0, world.1),
                                Vec2::new(drag.grab_world.0, drag.grab_world.1),
                            );
                        }
                        self.trace_drag("move");
                        // Cards are already at the pointer; frame-bound paint will advance the
                        // tether particles once, while drop testing uses the live positions now.
                        let (t, v) = self.effective_drop(mx, my, &drag.key, drag.kind);
                        drag.target = t;
                        drag.target_valid = v;
                        self.ensure_timer();
                    } else {
                        let z = self.core.camera.zoom.max(0.02);
                        let mut dxw = (mx - drag.start_screen.0) / z;
                        let mut dyw = (my - drag.start_screen.1) / z;
                        // Edit mode is deliberately crisp: magnetic guides first (other nodes'
                        // edges and centres within ~8 screen pixels), then an 8-unit grid fallback.
                        // Holding Alt temporarily releases both for free placement.
                        drag.guide_v = None;
                        drag.guide_h = None;
                        if !key_down(VK_MENU) {
                            let excluded: std::collections::HashSet<String> =
                                drag.edit_orig.iter().map(|(k, _, _)| k.clone()).collect();
                            if let (Some(node), Some((_, ox, oy))) = (
                                self.core.layout.node(&drag.key),
                                drag.edit_orig.iter().find(|(k, _, _)| k == &drag.key),
                            ) {
                                let snap = woodnote::ui::layout::magnetic_snap(
                                    &self.core.layout,
                                    (*ox, *oy, node.w, node.h),
                                    dxw,
                                    dyw,
                                    &excluded,
                                    8.0 / z,
                                );
                                drag.guide_v = snap.guide_x;
                                drag.guide_h = snap.guide_y;
                                dxw = if snap.guide_x.is_some() {
                                    snap.dx
                                } else {
                                    (snap.dx / 8.0).round() * 8.0
                                };
                                dyw = if snap.guide_y.is_some() {
                                    snap.dy
                                } else {
                                    (snap.dy / 8.0).round() * 8.0
                                };
                            } else {
                                dxw = (dxw / 8.0).round() * 8.0;
                                dyw = (dyw / 8.0).round() * 8.0;
                            }
                        }
                        for (k, ox, oy) in &drag.edit_orig {
                            let nx = ox + dxw;
                            let ny = oy + dyw;
                            self.core.manual.set(k, nx, ny);
                            if let Some(n) = self.core.layout.node_mut(k) {
                                n.x = nx;
                                n.y = ny;
                            }
                        }
                        // The screen cache from the last paint is stale for the dragged node;
                        // hit-test from live layout coordinates instead.
                        drag.target =
                            self.edit_drop_target(mx, my, &drag.key, drag.kind, &drag.edit_orig);
                        drag.target_valid = drag
                            .target
                            .as_ref()
                            .map(|t| !t.ends_with('\u{1f}'))
                            .unwrap_or(false);
                        if let Some(t) = drag.target.clone() {
                            if let Some(stripped) = t.strip_suffix('\u{1f}') {
                                drag.target = Some(stripped.to_string());
                            }
                        }
                        self.ensure_timer();
                    }
                }
            }
        }
        let life_drag =
            drag.domain == DragDomain::Canvas && self.core.settings.canvas_mode == CanvasMode::Life;
        self.drag = Some(drag);
        if life_drag {
            self.request_animation_frame();
        } else {
            self.invalidate();
        }
    }

    fn edit_drop_target(
        &self,
        sx: f32,
        sy: f32,
        dragged_key: &str,
        kind: LayoutKind,
        orig: &[(String, f32, f32)],
    ) -> Option<String> {
        let z = self.core.camera.zoom.max(0.02);
        let wx = (sx - self.core.camera.x) / z;
        let wy = (sy - self.core.camera.y) / z;
        let excluded: Vec<&str> = orig.iter().map(|(k, _, _)| k.as_str()).collect();
        for ni in self.visual_order().into_iter().rev() {
            let n = &self.core.layout.nodes[ni];
            if excluded.contains(&n.key.as_str()) || n.key == dragged_key {
                continue;
            }
            if !matches!(n.kind, LayoutKind::Folder | LayoutKind::Root) {
                continue;
            }
            if wx >= n.x && wx <= n.x + n.w && wy >= n.y && wy <= n.y + n.h {
                if kind == LayoutKind::Folder
                    && self.core.folders.contains(dragged_key)
                    && self.core.folders.is_in_subtree(dragged_key, &n.key)
                {
                    return Some(format!("{}\u{1f}", n.key));
                }
                return Some(n.key.clone());
            }
        }
        None
    }

    fn screen_to_world(&self, sx: f32, sy: f32) -> (f32, f32) {
        let z = self.core.camera.zoom.max(0.02);
        ((sx - self.core.camera.x) / z, (sy - self.core.camera.y) / z)
    }

    pub fn on_lbutton_down(&mut self, hwnd: HWND, _wparam: WPARAM, lparam: LPARAM) {
        let mx = (lparam.0 & 0xffff) as i16 as f32 / self.ui_scale;
        let my = ((lparam.0 >> 16) & 0xffff) as i16 as f32 / self.ui_scale;
        self.mouse = (mx, my);
        let inside =
            |r: (f32, f32, f32, f32)| mx >= r.0 && mx <= r.0 + r.2 && my >= r.1 && my <= r.1 + r.3;
        match self.modal {
            Some(Modal::CloseConfirm) => {
                let (_, _cancel, confirm) = self.close_confirm_layout();
                self.modal = None;
                if inside(confirm) {
                    self.finish_exit(false);
                } else {
                    self.invalidate();
                }
                return;
            }
            Some(Modal::ResetLayout) => {
                let (_, _cancel, confirm) = self.reset_layout_layout();
                self.modal = None;
                if inside(confirm) {
                    match self.core.reset_auto_layout() {
                        Ok(()) => {
                            self.set_status(
                                format!(
                                    "已重置「{}」为初始布局，其他布局的手工位置已保留",
                                    self.core.settings.canvas_preset.name()
                                ),
                                false,
                            );
                            if self.core.settings.canvas_mode == CanvasMode::Life {
                                if self.core.settings.animation {
                                    self.fit_overview_smooth();
                                    self.ensure_timer();
                                } else {
                                    self.fit_overview();
                                }
                            }
                        }
                        Err(e) => self.set_status(e, true),
                    }
                }
                self.invalidate();
                return;
            }
            Some(Modal::LocalOverwrite) => {
                let (_, cancel, confirm) = self.local_modal_layout();
                self.modal = None;
                if inside(confirm) {
                    self.export_and_open_local_groups();
                } else if !inside(cancel) {
                    self.invalidate();
                }
                self.invalidate();
                return;
            }
            Some(Modal::LocalResult) => {
                let (card, _, confirm) = self.local_modal_layout();
                if inside(confirm) || inside(card) {
                    self.modal = None;
                    self.invalidate();
                }
                return;
            }
            Some(Modal::Settings) => {
                let (card, close) = self.settings_layout();
                let row = (card.0 + 32.0, card.1 + 102.0, card.2 - 64.0, 48.0);
                if inside(row) {
                    let on = !self.core.settings.auto_update;
                    match self.core.set_auto_update(on) {
                        Ok(()) => {
                            if on {
                                self.ready_update = None;
                                self.exit_after_update_choice = false;
                                self.update_status = "正在启动更新检查…".into();
                                self.sync_updater();
                                self.ensure_timer();
                            } else {
                                self.update_service = None;
                                self.ready_update = None;
                                self.exit_after_update_choice = false;
                                self.update_status = "自动更新已关闭".into();
                            }
                        }
                        Err(e) => self.set_status(e, true),
                    }
                } else if inside(close) || !inside(card) {
                    self.modal = None;
                }
                self.invalidate();
                return;
            }
            Some(Modal::About) => {
                let (card, close) = self.about_layout();
                if inside(close) || !inside(card) {
                    self.modal = None;
                }
                self.invalidate();
                return;
            }
            None => {}
        }
        if self.menu.is_some() {
            self.menu_click(mx, my);
            return;
        }
        if let Some(ed) = self.editor.clone() {
            let (ex, ey, ew, eh) = ed.rect;
            if !(mx >= ex as f32
                && mx <= (ex + ew) as f32
                && my >= ey as f32
                && my <= (ey + eh) as f32)
            {
                self.commit_editor();
                if self.editor.is_some() {
                    return;
                }
            } else {
                return;
            }
        }
        let (sr_x, sr_y, sr_w, sr_h) = self.search_rect;
        if mx >= sr_x && mx <= sr_x + sr_w && my >= sr_y && my <= sr_y + sr_h {
            self.focus_search();
            return;
        }
        unsafe {
            let _ = SetFocus(Some(hwnd));
        }
        self.invalidate();
        if let Some(action) = self.toolbar_hit(mx, my) {
            if matches!(action, Action::GatherBranches | Action::ExpandBranches) {
                self.branch_slider_drag = true;
                unsafe {
                    let _ = SetCapture(hwnd);
                }
                self.sync_branch_slider(mx);
                return;
            }
            if self.layout_menu_open
                && !matches!(
                    action,
                    Action::ToggleLayoutMenu
                        | Action::LayoutDirection(_)
                        | Action::LayoutStyle(_)
                        | Action::ResetCurrentLayout
                )
            {
                self.layout_menu_open = false;
                self.layout_flyout = None;
            }
            self.menu = None;
            if self.local_menu_open
                && !matches!(
                    action,
                    Action::LocalGroupsMenu | Action::ExportLocalGroups | Action::ReadLocalGroups
                )
            {
                self.local_menu_open = false;
            }
            self.trigger_action(action);
            return;
        }
        if self.local_menu_open {
            self.local_menu_open = false;
            self.invalidate();
            return;
        }
        if self.layout_menu_open {
            self.layout_menu_open = false;
            self.layout_flyout = None;
            self.invalidate();
            return;
        }
        match self.core.settings.view {
            ViewMode::Outline => {
                if let (Some((tx, ty, _tw, th)), Some((thumb_x, thumb_y, thumb_w, thumb_h))) =
                    (self.outline_track, self.outline_thumb)
                {
                    if mx >= tx - 6.0 && mx <= thumb_x + thumb_w + 8.0 && my >= ty && my <= ty + th
                    {
                        if mx >= thumb_x - 3.0
                            && mx <= thumb_x + thumb_w + 3.0
                            && my >= thumb_y
                            && my <= thumb_y + thumb_h
                        {
                            self.dragging_scroll = Some(my - thumb_y);
                            unsafe {
                                let _ = SetCapture(hwnd);
                            }
                        } else {
                            let frac = if th > thumb_h {
                                ((my - ty - thumb_h * 0.5) / (th - thumb_h)).clamp(0.0, 1.0)
                            } else {
                                0.0
                            };
                            self.scroll = frac * self.outline_scroll_max;
                            self.invalidate();
                        }
                        return;
                    }
                }
                let Some(idx) = self.outline_row_at(mx, my) else {
                    self.selected = None;
                    self.invalidate();
                    return;
                };
                let row = self.core.rows[idx].clone();
                self.selected = Some(row.key.clone());
                let draggable = !self.core.is_initial_grouping()
                    && match row.kind {
                        RowKind::App => true,
                        RowKind::Folder => !FolderTree::protected(&row.key),
                        RowKind::Root => false,
                    };
                if draggable {
                    let kind = if row.kind == RowKind::Folder {
                        LayoutKind::Folder
                    } else {
                        LayoutKind::App
                    };
                    self.drag = Some(DragState {
                        domain: DragDomain::Outline,
                        key: row.key.clone(),
                        start_screen: (mx, my),
                        pointer: (mx, my),
                        active: false,
                        kind,
                        label: row.label.clone(),
                        color_idx: row.color_idx,
                        grab_world: (0.0, 0.0),
                        edit_orig: Vec::new(),
                        target: None,
                        target_valid: false,
                        ghost_w: 190.0,
                        ghost_h: 34.0,
                        guide_v: None,
                        guide_h: None,
                        started_manual: false,
                    });
                    unsafe {
                        let _ = SetCapture(hwnd);
                    }
                }
                self.invalidate();
            }
            ViewMode::Canvas => {
                let view_bottom = self.client_h as f32 - 30.0;
                if my < super::CANVAS_CLIP_TOP || my > view_bottom {
                    return;
                }
                if self.core.view.query_active {
                    self.selected = self.search_result_at(mx, my);
                    self.invalidate();
                    return;
                }
                if let Some((key, kind)) = self.canvas_node_at(mx, my) {
                    self.selected = Some(key.clone());
                    let is_top_folder = self
                        .core
                        .active_folders()
                        .get(&key)
                        .is_some_and(|f| f.parent_id == ROOT);
                    if kind == LayoutKind::Folder && is_top_folder {
                        match self.core.settings.canvas_render {
                            CanvasRender::PaperFolio if !self.core.canvas_is_expanded(&key) => {
                                if let Err(e) = self.core.open_folio_only(&key) {
                                    self.set_status(e, true);
                                }
                                self.folio_scroll = 0.0;
                                self.selected = Some(key);
                                self.last_fold_click = Some(std::time::Instant::now());
                                self.ensure_timer();
                                self.invalidate();
                                return;
                            }
                            CanvasRender::PaperColumns => {
                                if let Err(e) = self.core.toggle_canvas_expanded(&key) {
                                    self.set_status(e, true);
                                }
                                self.selected = Some(key);
                                self.last_fold_click = Some(std::time::Instant::now());
                                self.ensure_timer();
                                self.invalidate();
                                return;
                            }
                            _ => {}
                        }
                    }
                    if kind != LayoutKind::Root && !self.core.is_initial_grouping() {
                        self.reset_frame_stats();
                        if self.core.settings.canvas_mode == CanvasMode::Edit
                            && self.resize_handle_at(mx, my).as_deref() == Some(key.as_str())
                        {
                            self.begin_resize(hwnd, &key, mx, my);
                            self.invalidate();
                            return;
                        }
                        let (wx, wy) = self.screen_to_world(mx, my);
                        let (nx, ny) = self.current_node_pos(&key).unwrap_or((wx, wy));
                        let node = self.core.layout.node(&key);
                        let ghost_w = node.map(|n| n.w).unwrap_or(200.0);
                        let ghost_h = node.map(|n| n.h).unwrap_or(36.0);
                        let color_idx = node.map(|n| n.color_idx).unwrap_or(0);
                        let label = if kind == LayoutKind::Folder {
                            self.core.folder_name(&key).to_string()
                        } else {
                            self.core
                                .catalog
                                .items
                                .get(node.and_then(|n| n.item_index).unwrap_or(usize::MAX))
                                .map(|i| i.name.clone())
                                .unwrap_or_default()
                        };
                        self.drag = Some(DragState {
                            domain: DragDomain::Canvas,
                            key: key.clone(),
                            start_screen: (mx, my),
                            pointer: (mx, my),
                            active: false,
                            kind,
                            label,
                            color_idx,
                            grab_world: (wx - nx, wy - ny),
                            edit_orig: Vec::new(),
                            target: None,
                            target_valid: false,
                            ghost_w,
                            ghost_h,
                            guide_v: None,
                            guide_h: None,
                            started_manual: false,
                        });
                        unsafe {
                            let _ = SetCapture(hwnd);
                        }
                    }
                    self.invalidate();
                } else {
                    self.selected = None;
                    self.pan = Some(PanState {
                        last: (mx, my),
                        moved: false,
                    });
                    unsafe {
                        let _ = SetCapture(hwnd);
                    }
                    self.invalidate();
                }
            }
        }
    }

    pub fn on_lbutton_up(&mut self, _hwnd: HWND, _wparam: WPARAM, lparam: LPARAM) {
        let mx = (lparam.0 & 0xffff) as i16 as f32 / self.ui_scale;
        let my = ((lparam.0 >> 16) & 0xffff) as i16 as f32 / self.ui_scale;
        self.suppress_capture_lost = true;
        unsafe {
            let _ = ReleaseCapture();
        }
        self.suppress_capture_lost = false;
        if self.branch_slider_drag {
            self.branch_slider_drag = false;
            self.invalidate();
            return;
        }
        if self.resize.is_some() {
            self.finish_resize();
            return;
        }
        if self.dragging_scroll.take().is_some() {
            self.core.settings.outline_scroll = self.scroll.max(0.0) as i32;
            let _ = self.core.save_settings();
            self.invalidate();
            return;
        }
        if let Some(pan) = self.pan.take() {
            if pan.moved {
                let _ = self.core.save_settings();
            }
            self.invalidate();
            return;
        }
        let Some(drag) = self.drag.take() else { return };
        if !drag.active {
            self.invalidate();
            return;
        }
        match drag.domain {
            DragDomain::Outline => {
                if let Some(target) = drag.target.clone() {
                    let result = if drag.kind == LayoutKind::Folder {
                        self.core
                            .move_folder_to(&drag.key, &target, None)
                            .map(|_| ())
                    } else {
                        let dest = if target == ROOT {
                            F_INBOX
                        } else {
                            target.as_str()
                        };
                        self.core.move_item_to(&drag.key, dest).map(|_| ())
                    };
                    if let Err(e) = result {
                        self.set_status(e, true);
                    } else {
                        self.set_status(format!("已移动「{}」", drag.label), false);
                    }
                    self.ensure_timer();
                }
            }
            DragDomain::Canvas => {
                let life = self.core.settings.canvas_mode == CanvasMode::Life;
                if life {
                    if let Some(j) = self.core.jelly.as_mut() {
                        j.end_drag();
                        if !self.core.settings.animation {
                            j.snap(&self.core.layout);
                        }
                    }
                    // Always resolve the drop from where the user actually released. Cached
                    // drag.target is only a preview for painting the highlighted destination.
                    let (release_target, release_valid) =
                        self.effective_drop(mx, my, &drag.key, drag.kind);
                    let target = if release_valid { release_target } else { None };
                    let had_target = target.is_some();
                    let mut moved_ok = false;
                    if let Some(target) = target.clone() {
                        let reveal_folder = if drag.kind == LayoutKind::App {
                            if target == ROOT {
                                F_INBOX.to_string()
                            } else {
                                target.clone()
                            }
                        } else {
                            target.clone()
                        };
                        // In a manually arranged canvas a life-mode reparent sends the app to a fresh
                        // auto slot beside its new folder instead of leaving it visually detached.
                        let result: Result<bool, String> = if drag.kind == LayoutKind::Folder {
                            self.core.move_folder_to(&drag.key, &target, None)
                        } else {
                            self.core.move_item_to(&drag.key, &reveal_folder)
                        };
                        match result {
                            Ok(changed) => {
                                if changed {
                                    moved_ok = true;
                                    if drag.kind == LayoutKind::App
                                        && self.core.settings.canvas_render
                                            == CanvasRender::BranchTree
                                        && self.core.manual.coords.remove(&drag.key).is_some()
                                    {
                                        let _ = self.core.save_manual();
                                        self.core.rebuild(true);
                                    }
                                    match self.core.reveal_canvas_branch(&reveal_folder) {
                                        Err(e) => self.set_status(e, true),
                                        Ok(revealed) => {
                                            if revealed
                                                || (self.core.settings.canvas_mode
                                                    == CanvasMode::Life
                                                    && !self.core.manual_layout())
                                            {
                                                self.refit_canvas();
                                            }
                                            let shown_name = if reveal_folder == ROOT {
                                                "全部软件".to_string()
                                            } else {
                                                self.core
                                                    .folders
                                                    .name_of(&reveal_folder)
                                                    .to_string()
                                            };
                                            self.set_status(
                                                format!(
                                                    "「{}」已归入「{}」，目标分支已展开",
                                                    drag.label, shown_name
                                                ),
                                                false,
                                            );
                                        }
                                    }
                                } else {
                                    self.set_status(
                                        format!(
                                            "「{}」已经在「{}」里了",
                                            drag.label,
                                            self.core.folders.name_of(&reveal_folder)
                                        ),
                                        false,
                                    );
                                }
                            }
                            Err(e) => {
                                self.set_status(e, true);
                            }
                        }
                    }
                    if !moved_ok && !had_target {
                        self.set_status("没有落在文件夹上，已弹回原位", false);
                    }
                    self.ensure_timer();
                } else {
                    // Edit mode: positions were already applied live. Commit parenting if dropped on a folder.
                    let mut revert = false;
                    let mut had_error = false;
                    if let Some(target) = drag.target.clone() {
                        if drag.target_valid {
                            let result = if drag.kind == LayoutKind::Folder {
                                let parent = if target == ROOT {
                                    ROOT.to_string()
                                } else {
                                    target.clone()
                                };
                                self.core
                                    .move_folder_to(&drag.key, &parent, None)
                                    .map(|_| ())
                            } else {
                                let dest = if target == ROOT {
                                    F_INBOX
                                } else {
                                    target.as_str()
                                };
                                self.core.move_item_to(&drag.key, dest).map(|_| ())
                            };
                            if let Err(e) = result {
                                self.set_status(e, true);
                                revert = true;
                                had_error = true;
                            }
                        } else {
                            self.set_status("不能把文件夹放进它自己的分支里，位置已还原", true);
                            revert = true;
                            had_error = true;
                        }
                    }
                    if revert {
                        for (k, x, y) in &drag.edit_orig {
                            self.core.manual.set(k, *x, *y);
                            if let Some(n) = self.core.layout.node_mut(k) {
                                n.x = *x;
                                n.y = *y;
                            }
                        }
                        let _ = self.core.save_manual();
                        self.discard_first_manual(drag.started_manual);
                    } else {
                        if let Err(e) = self.core.mark_manual_changed() {
                            self.set_status(e, true);
                        } else if !had_error {
                            self.set_status(
                                format!(
                                    "「{}」位置已固定；切回生命模式也会围绕这里摆动",
                                    drag.label
                                ),
                                false,
                            );
                        }
                    }
                    self.invalidate();
                }
            }
        }
    }

    /// Alt+Tab, a system dialog, or any other window stealing mouse capture must leave no
    /// half-finished drag/pan state behind.
    pub fn on_capture_lost(&mut self) {
        if self.suppress_capture_lost {
            self.suppress_capture_lost = false;
            return;
        }
        self.dragging_scroll = None;
        self.branch_slider_drag = false;
        if self.resize.is_some() {
            self.cancel_resize(false);
            return;
        }
        if self.drag.is_some() {
            self.cancel_drag();
        }
        if let Some(p) = self.pan.take() {
            if p.moved {
                let _ = self.core.save_settings();
            }
            self.invalidate();
        }
    }

    fn cancel_drag(&mut self) {
        let Some(drag) = self.drag.take() else { return };
        if !drag.active {
            self.invalidate();
            return;
        }
        match drag.domain {
            DragDomain::Outline => self.set_status("已取消移动", false),
            DragDomain::Canvas => {
                if self.core.settings.canvas_mode == CanvasMode::Life {
                    if let Some(j) = self.core.jelly.as_mut() {
                        j.end_drag();
                        if !self.core.settings.animation {
                            j.snap(&self.core.layout);
                        }
                    }
                    self.set_status("已取消拖动，弹回原位", false);
                } else {
                    for (k, x, y) in &drag.edit_orig {
                        self.core.manual.set(k, *x, *y);
                        if let Some(n) = self.core.layout.node_mut(k) {
                            n.x = *x;
                            n.y = *y;
                        }
                    }
                    let _ = self.core.save_manual();
                    self.discard_first_manual(drag.started_manual);
                    self.set_status("已取消拖动，位置还原", false);
                }
            }
        }
        self.ensure_timer();
        self.invalidate();
    }

    /// A cancelled first edit gesture must not leave the canvas permanently in manual mode.
    fn discard_first_manual(&mut self, started_now: bool) {
        if !started_now {
            return;
        }
        self.core.manual.coords.clear();
        self.core
            .manuals
            .snapshots
            .remove(&self.core.settings.canvas_preset);
        let _ = self.core.save_manual();
        self.core.jelly = None;
    }

    pub fn on_dblclick(&mut self, _hwnd: HWND, _wparam: WPARAM, lparam: LPARAM) {
        let mx = (lparam.0 & 0xffff) as i16 as f32 / self.ui_scale;
        let my = ((lparam.0 >> 16) & 0xffff) as i16 as f32 / self.ui_scale;
        if self.toolbar_hit(mx, my).is_some() {
            return;
        }
        match self.core.settings.view {
            ViewMode::Outline => {
                if let Some(idx) = self.outline_row_at(mx, my) {
                    let row = self.core.rows[idx].clone();
                    match row.kind {
                        RowKind::Folder => {
                            if let Err(e) = self.core.toggle_expanded(&row.key) {
                                self.set_status(e, true);
                            }
                            self.invalidate();
                        }
                        RowKind::App => {
                            if let Some(id) = row
                                .item_index
                                .and_then(|i| self.core.catalog.items.get(i))
                                .map(|i| i.id.clone())
                            {
                                self.launch_item_by_id(&id);
                            }
                        }
                        RowKind::Root => {}
                    }
                }
            }
            ViewMode::Canvas => {
                if self.core.view.query_active {
                    if let Some(key) = self.search_result_at(mx, my) {
                        self.selected = Some(key);
                        self.activate_search_result();
                        self.invalidate();
                    }
                    return;
                }
                if let Some((key, kind)) = self.canvas_node_at(mx, my) {
                    if kind == LayoutKind::Folder {
                        if self.core.settings.canvas_render == CanvasRender::PaperColumns {
                            self.selected = Some(key);
                            self.invalidate();
                            return;
                        }
                        if self
                            .last_fold_click
                            .is_some_and(|t| t.elapsed().as_millis() < 450)
                        {
                            return;
                        }
                        self.folio_scroll = 0.0;
                        if let Err(e) = self.core.toggle_canvas_expanded(&key) {
                            self.set_status(e, true);
                        }
                        self.selected = Some(key);
                        self.refit_canvas();
                        self.ensure_timer();
                    } else if kind == LayoutKind::App {
                        self.selected = Some(key.clone());
                        self.launch_item_by_id(&key);
                    }
                    self.invalidate();
                }
            }
        }
    }

    pub fn on_mbutton_down(&mut self, hwnd: HWND, lparam: LPARAM) {
        if self.core.settings.view != ViewMode::Canvas {
            return;
        }
        let mx = (lparam.0 & 0xffff) as i16 as f32 / self.ui_scale;
        let my = ((lparam.0 >> 16) & 0xffff) as i16 as f32 / self.ui_scale;
        self.pan = Some(PanState {
            last: (mx, my),
            moved: false,
        });
        unsafe {
            let _ = SetCapture(hwnd);
        }
    }

    pub fn on_mbutton_up(&mut self, _hwnd: HWND) {
        self.suppress_capture_lost = true;
        unsafe {
            let _ = ReleaseCapture();
        }
        self.suppress_capture_lost = false;
        if let Some(p) = self.pan.take() {
            if p.moved {
                let _ = self.core.save_settings();
            }
        }
        self.invalidate();
    }

    pub fn on_wheel(&mut self, hwnd: HWND, wparam: WPARAM, lparam: LPARAM) {
        let delta = (((wparam.0 >> 16) & 0xffff) as i16) as f32;
        let mut pt = POINT {
            x: (lparam.0 & 0xffff) as i16 as i32,
            y: ((lparam.0 >> 16) & 0xffff) as i16 as i32,
        };
        unsafe {
            let _ = ScreenToClient(hwnd, &mut pt);
        }
        let mx = pt.x as f32 / self.ui_scale;
        let my = pt.y as f32 / self.ui_scale;
        if self.core.settings.view == ViewMode::Outline {
            self.scroll = (self.scroll - delta / 120.0 * 100.0).clamp(0.0, self.outline_scroll_max);
            self.invalidate();
            return;
        }
        if self.core.view.query_active {
            let page =
                woodnote::ui::search_results::sheet(self.client_w as f32, self.client_h as f32);
            self.search_scroll = woodnote::ui::search_results::scroll_by_rows(
                self.search_scroll,
                delta / 120.0,
                self.core.view.ranked_items.len(),
                page.rows_height(),
            );
            self.invalidate();
            return;
        }
        let ctrl = key_down(VK_CONTROL);
        let shift = key_down(VK_SHIFT);
        if self.core.settings.canvas_render == CanvasRender::PaperFolio && !ctrl && !shift {
            let folio_open = self
                .core
                .active_folders()
                .ordered_children(ROOT)
                .into_iter()
                .any(|id| self.core.canvas_is_expanded(&id));
            if folio_open {
                let rows = self
                    .core
                    .layout
                    .nodes
                    .iter()
                    .filter(|n| n.kind == LayoutKind::App && n.w > 0.0 && n.h > 0.0)
                    .count();
                let z = self.core.camera.zoom.clamp(0.5, 1.4);
                let max_s = super::paper_folio::folio_max_scroll(rows, z);
                self.folio_scroll =
                    (self.folio_scroll - delta / 120.0 * (52.0 * z * 1.5)).clamp(0.0, max_s);
                self.invalidate();
                return;
            }
        }
        self.auto_fit = false;
        let animate =
            self.core.settings.animation && self.core.settings.canvas_mode == CanvasMode::Life;
        if ctrl {
            // Anchor the cursor against the actual current target zoom; automated dense-fit
            // may sit slightly below the manual wheel's 0.4 floor.
            let old = self.core.camera.tzoom.max(0.02);
            let factor = if delta > 0.0 { 1.10 } else { 1.0 / 1.10 };
            let nz = (old * factor).clamp(0.02, 2.0);
            let (tx, ty) = (self.core.camera.tx, self.core.camera.ty);
            let wx = (mx - tx) / old;
            let wy = (my - ty) / old;
            let ntx = mx - wx * nz;
            let nty = my - wy * nz;
            self.core.camera.set_zoom_target(nz);
            self.core.camera.set_target(ntx, nty);
            if !animate {
                self.core.camera.jump_to(ntx, nty, nz);
            }
        } else {
            let step = delta / 120.0;
            let dx = if shift { step * 96.0 } else { 0.0 };
            let dy = if shift { 0.0 } else { step * 88.0 };
            self.core.camera.pan_target_by(dx, dy);
            if animate {
                if let Some(j) = self.core.jelly.as_mut() {
                    j.apply_pan_inertia(Vec2::new(dx, dy), self.core.camera.zoom);
                }
            } else {
                let (tx, ty, tz) = (
                    self.core.camera.tx,
                    self.core.camera.ty,
                    self.core.camera.tzoom,
                );
                self.core.camera.jump_to(tx, ty, tz);
            }
        }
        self.ensure_timer();
        self.invalidate();
    }

    pub fn set_cursor_for_hover(&mut self) -> bool {
        if self.modal.is_some() {
            return false;
        }
        unsafe {
            if self.resize.is_some() || self.resize_handle_at(self.mouse.0, self.mouse.1).is_some()
            {
                if let Ok(c) = LoadCursorW(None, IDC_SIZENWSE) {
                    SetCursor(Some(c));
                }
                return true;
            }
            if self.pan.is_some() || self.dragging_scroll.is_some() {
                if let Ok(c) = LoadCursorW(None, IDC_SIZEALL) {
                    SetCursor(Some(c));
                }
                return true;
            }
            if let Some(d) = &self.drag {
                if d.active {
                    if let Ok(c) = LoadCursorW(None, IDC_SIZEALL) {
                        SetCursor(Some(c));
                    }
                    return true;
                }
            }
            if self.hover_action.is_some() || self.hover_key.is_some() {
                if let Ok(c) = LoadCursorW(None, IDC_HAND) {
                    SetCursor(Some(c));
                }
                return true;
            }
        }
        false
    }

    // ---------------------------------------------------------------- popup menus
    fn open_menu(&mut self, items: Vec<super::menu::MenuItem>, origin: (f32, f32)) {
        self.layout_menu_open = false;
        self.layout_flyout = None;
        self.local_menu_open = false;
        self.menu = Some(super::menu::PopupMenu::new(items, origin));
        self.invalidate();
    }

    fn open_more_menu(&mut self) {
        let Some(hit) = self.toolbar_hits.iter().find(|h| h.action == Action::More) else {
            return;
        };
        let _ = hit;
        let items = self.more_menu_items();
        let origin = ((self.client_w as f32 - 20.0 - 278.0).max(8.0), 46.0);
        self.open_menu(items, origin);
        if let Some(menu) = self.menu.as_mut() {
            menu.from_more = true;
        }
    }

    /// The overflow menu. Everything that is not needed on every visit lives here, so the
    /// toolbar can stay quiet.
    fn more_menu_items(&self) -> Vec<super::menu::MenuItem> {
        let has_background =
            !self.core.settings.canvas_background.is_empty() || self.core.settings.canvas_wallpaper;
        build_more_menu_items(
            &self.core.settings,
            self.core.manual_layout(),
            has_background,
            self.deep_rx.is_some(),
            self.scanning || self.deep_rx.is_some(),
        )
    }

    fn context_menu_items(
        &self,
        key: &str,
        kind: LayoutKindOrRow,
    ) -> Option<Vec<super::menu::MenuItem>> {
        let item = self.core.item(key);
        let located = item.is_some_and(|it| woodnote::launch::file_location(it).is_some());
        let expanded = if self.core.settings.view == ViewMode::Canvas {
            self.core.canvas_is_expanded(key)
        } else {
            self.core
                .folders
                .get(key)
                .map(|f| f.expanded)
                .unwrap_or(true)
        };
        build_context_menu(
            key,
            kind,
            item,
            located,
            self.editable_move_targets(),
            expanded,
        )
    }

    fn menu_click(&mut self, mx: f32, my: f32) {
        let click = self.menu.as_mut().map(|menu| menu.click(mx, my));
        match click {
            Some(super::menu::MenuClick::Run(command)) => {
                self.menu = None;
                self.run_menu_command(command);
            }
            Some(super::menu::MenuClick::Outside) => {
                self.menu = None;
                self.invalidate();
            }
            _ => {}
        }
    }

    fn update_menu_hover(&mut self, mx: f32, my: f32) {
        let changed = self.menu.as_mut().is_some_and(|menu| menu.hover_at(mx, my));
        if changed {
            self.invalidate();
        }
    }

    fn run_menu_command(&mut self, command: super::menu::MenuCommand) {
        use super::menu::MenuCommand as C;
        match command {
            C::ToggleAnimation => {
                let on = !self.core.settings.animation;
                match self.core.set_animation(on) {
                    Err(e) => self.set_status(e, true),
                    Ok(()) => {
                        self.set_status(
                            if on {
                                "柔和动效已开启"
                            } else {
                                "柔和动效已关闭，静止更彻底"
                            },
                            false,
                        );
                        if on {
                            self.ensure_timer();
                        }
                    }
                }
            }
            C::ToggleSystem => {
                let on = !self.core.settings.show_system;
                match self.core.set_show_system(on) {
                    Err(e) => self.set_status(e, true),
                    Ok(()) => self.set_status(
                        if on {
                            "已显示系统组件"
                        } else {
                            "已隐藏系统组件"
                        },
                        false,
                    ),
                }
            }
            C::ToggleHidden => {
                let on = !self.core.settings.show_hidden;
                match self.core.set_show_hidden(on) {
                    Err(e) => self.set_status(e, true),
                    Ok(()) => self.set_status(
                        if on {
                            "已显示隐藏项"
                        } else {
                            "已隐藏被隐藏的条目"
                        },
                        false,
                    ),
                }
            }
            C::SelectBackground => self.choose_canvas_background(),
            C::ToggleWallpaper => {
                let on = !self.core.settings.canvas_wallpaper;
                match self.core.set_canvas_wallpaper(on) {
                    Err(e) => self.set_status(e, true),
                    Ok(_) => {
                        self.gdip.clear_background();
                        self.wallpaper_source = None;
                        self.background_generation = self.background_generation.wrapping_add(1);
                        self.sync_wallpaper_timer();
                        if on {
                            self.refresh_desktop_wallpaper(true);
                        } else {
                            self.set_status("已停止跟随桌面壁纸，恢复木案底色", false);
                        }
                    }
                }
            }
            C::ClearBackground => match self.core.clear_canvas_background() {
                Err(e) => self.set_status(e, true),
                Ok(()) => {
                    self.gdip.clear_background();
                    self.wallpaper_source = None;
                    self.background_generation = self.background_generation.wrapping_add(1);
                    self.sync_wallpaper_timer();
                    self.set_status("已清除画布背景", false);
                }
            },
            C::SetGrouping(mode) => match self.core.set_grouping(mode) {
                Err(e) => self.set_status(e, true),
                Ok(changed) => {
                    if changed && self.core.settings.view == ViewMode::Canvas {
                        self.refit_canvas();
                    }
                    self.set_status(
                        if mode == woodnote::settings::GroupingMode::Initial {
                            "已切换为首字母分组 · 仅用于浏览，不改动原分类和手工位置"
                        } else {
                            "已切回自分类"
                        },
                        false,
                    );
                }
            },
            C::SetCanvasDirection(direction) => {
                let preset = CanvasPreset::new(direction, self.core.settings.canvas_preset.style);
                self.apply_layout_from_more(preset);
            }
            C::SetCanvasStyle(style) => {
                let preset = CanvasPreset::new(self.core.settings.canvas_preset.direction, style);
                self.apply_layout_from_more(preset);
            }
            C::DeepScan => {
                if self.deep_rx.is_some() {
                    self.stop_deep_scan();
                } else if self.scanning {
                    self.set_status("正在刷新软件来源，稍等一下再开始全盘深挖", true);
                } else {
                    self.start_deep_scan();
                }
            }
            C::ResetLayout => {
                if self.core.manual_layout()
                    && self.core.settings.canvas_render == CanvasRender::BranchTree
                {
                    self.modal = Some(Modal::ResetLayout);
                }
            }
            C::Settings => self.show_settings_window(),
            C::About => {
                self.modal = Some(Modal::About);
                self.invalidate();
            }
            C::OpenDataDir => {
                let _ = std::process::Command::new("explorer.exe")
                    .arg(&self.core.paths.dir)
                    .spawn();
            }
            C::Exit => self.modal = Some(Modal::CloseConfirm),
            C::Launch(key) => {
                self.launch_item_by_id(&key);
            }
            C::ViewSystemApps(key) => self.view_system_apps(&key),
            C::CopyPath(key) => {
                if let Some(item) = self.core.item(&key).cloned() {
                    match woodnote::launch::copy_location_text(&item) {
                        Ok((kind, _)) => {
                            let noun = if kind == woodnote::launch::LocationKind::Directory {
                                "文件夹地址"
                            } else {
                                "文件地址"
                            };
                            self.set_status(format!("已复制 {} 的{noun}", item.name), false);
                        }
                        Err(e) => {
                            self.set_status(format!("无法复制 {} 的文件地址：{e}", item.name), true)
                        }
                    }
                }
            }
            C::OpenLocation(key) => {
                if let Some(item) = self.core.item(&key) {
                    match woodnote::launch::open_in_explorer(item) {
                        Ok(()) => self.set_status(format!("已打开 {} 所在位置", item.name), false),
                        Err(e) => self.set_status(e, true),
                    }
                }
            }
            C::EditNotes(key) => self.begin_edit_notes(&key),
            C::ToggleItemHidden(key) => match self.core.toggle_item_hidden(&key) {
                Ok(()) => self.set_status("已更新显示状态", false),
                Err(e) => self.set_status(e, true),
            },
            C::MoveItem { key, target } => match self.core.move_item_to(&key, &target) {
                Ok(_) => {
                    self.set_status(
                        format!("已移动到「{}」", self.core.folders.name_of(&target)),
                        false,
                    );
                    self.ensure_timer();
                }
                Err(e) => self.set_status(e, true),
            },
            C::NewSubfolder(parent) => match self.core.create_folder_auto(&parent) {
                Ok(id) => {
                    self.selected = Some(id.clone());
                    self.draw_all();
                    self.begin_rename_folder(&id);
                }
                Err(e) => self.set_status(e, true),
            },
            C::RenameFolder(key) => self.begin_rename_folder(&key),
            C::DeleteFolder(key) => {
                let ok = unsafe {
                    MessageBoxW(
                        Some(self.hwnd),
                        PCWSTR(wide("删除这个文件夹吗？\n\n里面的软件会退回「待分类」，不会删除任何软件或备注。").as_ptr()),
                        PCWSTR(wide("删除文件夹").as_ptr()),
                        MB_YESNO | MB_ICONQUESTION,
                    ) == IDYES
                };
                if ok {
                    match self.core.delete_folder(&key) {
                        Ok(()) => {
                            self.selected = None;
                            self.set_status("文件夹已删除，内容已退回待分类", false);
                        }
                        Err(e) => self.set_status(e, true),
                    }
                }
            }
            C::MoveFolderUp(key) => {
                if let Err(e) = self.core.move_sibling(&key, -1) {
                    self.set_status(e, true);
                }
            }
            C::MoveFolderDown(key) => {
                if let Err(e) = self.core.move_sibling(&key, 1) {
                    self.set_status(e, true);
                }
            }
            C::ToggleFolderExpanded(key) => {
                let result = if self.core.settings.view == ViewMode::Canvas {
                    self.core.toggle_canvas_expanded(&key)
                } else {
                    self.core.toggle_expanded(&key)
                };
                if let Err(e) = result {
                    self.set_status(e, true);
                }
                if self.core.settings.view == ViewMode::Canvas {
                    self.refit_canvas();
                }
            }
        }
        if self.core.settings.view == ViewMode::Canvas
            && self.core.settings.canvas_mode == CanvasMode::Life
            && self.core.settings.animation
        {
            self.ensure_timer();
        }
        self.stop_timer_if_idle();
        self.invalidate();
    }

    pub fn on_rbutton_up(&mut self, hwnd: HWND, lparam: LPARAM) {
        let mx = (lparam.0 & 0xffff) as i16 as f32 / self.ui_scale;
        let my = ((lparam.0 >> 16) & 0xffff) as i16 as f32 / self.ui_scale;
        self.mouse = (mx, my);
        if self.modal.is_some() {
            return;
        }
        if let Some(ed) = self.editor.clone() {
            let (ex, ey, ew, eh) = ed.rect;
            if !(mx >= ex as f32
                && mx <= (ex + ew) as f32
                && my >= ey as f32
                && my <= (ey + eh) as f32)
            {
                self.commit_editor();
            } else {
                return;
            }
        }
        if self.toolbar_hit(mx, my).is_some() {
            return;
        }
        // Select what was right-clicked.
        let hit: Option<(String, LayoutKindOrRow)> = match self.core.settings.view {
            ViewMode::Outline => {
                if let Some(i) = self.outline_row_at(mx, my) {
                    self.core.rows.get(i).map(|row| {
                        (
                            row.key.clone(),
                            if row.kind == RowKind::App {
                                LayoutKindOrRow::App
                            } else {
                                LayoutKindOrRow::Folder
                            },
                        )
                    })
                } else {
                    None
                }
            }
            ViewMode::Canvas => self.canvas_node_at(mx, my).map(|(k, kind)| {
                (
                    k,
                    if kind == LayoutKind::App {
                        LayoutKindOrRow::App
                    } else {
                        LayoutKindOrRow::Folder
                    },
                )
            }),
        };
        let Some((key, kind)) = hit else { return };
        self.selected = Some(key.clone());
        self.invalidate();
        let Some(items) = self.context_menu_items(&key, kind) else {
            return;
        };
        if kind == LayoutKindOrRow::App {
            if let Some(it) = self.core.item(&key) {
                if woodnote::launch::file_location(it).is_none() {
                    let reason = if it.kind == ItemKind::StoreApp {
                        "商店应用没有普通本地 exe 路径，复制/打开位置已禁用"
                    } else if it.kind == ItemKind::Other {
                        "仅保留安装记录，未找到现存的本地文件路径；可从菜单进入系统安装列表"
                    } else {
                        "目标文件当前不在磁盘上（可能已移动或卸载），复制/打开位置已禁用"
                    };
                    self.set_status(reason, false);
                }
            }
        }
        let _ = hwnd;
        self.open_menu(items, (mx + 2.0, my + 2.0));
        self.ensure_timer();
        self.invalidate();
    }

    fn editable_move_targets(&self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        fn rec(tree: &FolderTree, id: &str, depth: usize, out: &mut Vec<(String, String)>) {
            for c in tree.ordered_children(id) {
                if c == woodnote::folders::F_SYSTEM {
                    continue;
                }
                let name = tree.name_of(&c);
                out.push((c.clone(), format!("{}{}", "　".repeat(depth), name)));
                rec(tree, &c, depth + 1, out);
            }
        }
        rec(&self.core.folders, ROOT, 0, &mut out);
        out
    }

    // ---------------------------------------------------------------- keyboard
    pub fn on_keydown(&mut self, _hwnd: HWND, wparam: WPARAM, _lparam: LPARAM) {
        let vk = wparam.0 as u16;
        let ctrl = key_down(VK_CONTROL);
        if self.modal.is_some() {
            if vk == VK_ESCAPE.0 {
                self.modal = None;
                self.invalidate();
            }
            return;
        }
        if let Some(menu) = self.menu.as_mut() {
            use windows::Win32::UI::Input::KeyboardAndMouse::{
                VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_UP,
            };
            let keys = super::menu::MenuKeys {
                escape: VK_ESCAPE.0 as u32,
                up: VK_UP.0 as u32,
                down: VK_DOWN.0 as u32,
                left: VK_LEFT.0 as u32,
                right: VK_RIGHT.0 as u32,
                enter: VK_RETURN.0 as u32,
            };
            let key = menu.key(&keys, vk as u32);
            match key {
                super::menu::MenuKey::Close => self.menu = None,
                super::menu::MenuKey::None => {}
                super::menu::MenuKey::Run(command) => {
                    self.menu = None;
                    self.run_menu_command(command);
                    return;
                }
            }
            self.invalidate();
            return;
        }
        if ctrl && vk == 0xBC {
            self.show_settings_window();
            return;
        }
        if vk == VK_ESCAPE.0 && (self.layout_menu_open || self.local_menu_open) {
            self.layout_menu_open = false;
            self.layout_flyout = None;
            self.local_menu_open = false;
            self.invalidate();
            return;
        }
        if ctrl && vk == VK_F.0 {
            self.focus_search();
            unsafe {
                SendMessageW(
                    self.search_hwnd,
                    EM_SETSEL as u32,
                    Some(WPARAM(0)),
                    Some(LPARAM(-1)),
                );
            }
            return;
        }
        if vk == VK_ESCAPE.0 {
            if self.resize.is_some() {
                self.cancel_resize(true);
            } else if self.drag.is_some() {
                self.cancel_drag();
            } else if !self.core.query.is_empty() {
                set_text(self.search_hwnd, "");
                self.core.set_query("");
                self.selected = None;
                self.invalidate();
            } else {
                self.selected = None;
                self.invalidate();
            }
            return;
        }
        if vk == VK_F5.0 {
            self.start_standard_scan();
            return;
        }
        if vk == VK_F2.0 {
            if let Some(k) = self.selected.clone() {
                if self.core.folders.contains(&k) && !FolderTree::protected(&k) {
                    self.begin_rename_folder(&k);
                } else if self.core.item(&k).is_some() {
                    self.begin_edit_notes(&k);
                }
            }
            return;
        }
        if vk == VK_DELETE.0 {
            if let Some(k) = self.selected.clone() {
                if self.core.folders.contains(&k) && !FolderTree::protected(&k) {
                    let msg = wide("删除这个文件夹吗？\n\n里面的软件会退回「待分类」，不会删除任何软件或备注。");
                    let cap = wide("删除文件夹");
                    let ok = unsafe {
                        MessageBoxW(
                            Some(self.hwnd),
                            PCWSTR(msg.as_ptr()),
                            PCWSTR(cap.as_ptr()),
                            MB_YESNO | MB_ICONQUESTION,
                        ) == IDYES
                    };
                    if ok {
                        match self.core.delete_folder(&k) {
                            Ok(()) => {
                                self.selected = None;
                                self.set_status("文件夹已删除，内容已退回待分类", false);
                                self.invalidate();
                            }
                            Err(e) => self.set_status(e, true),
                        }
                    }
                }
            }
            return;
        }
        if vk == VK_E.0 && self.core.settings.view == ViewMode::Canvas {
            let target = if self.core.settings.canvas_mode == CanvasMode::Life {
                CanvasMode::Edit
            } else {
                CanvasMode::Life
            };
            self.trigger_action(if target == CanvasMode::Edit {
                Action::ModeEdit
            } else {
                Action::ModeLife
            });
            return;
        }
        if vk == VK_RETURN.0 {
            if self.core.view.query_active {
                self.activate_search_result();
                return;
            }
            if let Some(k) = self.selected.clone() {
                if let Some(it) = self.core.item(&k) {
                    if it.kind == ItemKind::Other {
                        self.open_selected_location(&k);
                    } else if it.launchable() {
                        self.launch_item_by_id(&k);
                    }
                } else if self.core.folders.contains(&k) {
                    let res = if self.core.settings.view == ViewMode::Canvas {
                        self.core.toggle_canvas_expanded(&k)
                    } else {
                        self.core.toggle_expanded(&k)
                    };
                    if let Err(e) = res {
                        self.set_status(e, true);
                    }
                    if self.core.settings.view == ViewMode::Canvas {
                        self.refit_canvas();
                    }
                    self.ensure_timer();
                    self.invalidate();
                }
            }
            return;
        }
        if vk == VK_DOWN.0 || vk == VK_UP.0 {
            let down = vk == VK_DOWN.0;
            if self.core.view.query_active {
                self.move_search_selection(down);
                return;
            }
            if self.core.settings.view == ViewMode::Outline {
                if !self.core.rows.is_empty() {
                    let cur = self
                        .selected
                        .as_ref()
                        .and_then(|k| self.core.rows.iter().position(|r| &r.key == k));
                    let next = match cur {
                        Some(i) => {
                            if down {
                                (i + 1).min(self.core.rows.len() - 1)
                            } else {
                                i.saturating_sub(1)
                            }
                        }
                        None => 0,
                    };
                    self.selected = Some(self.core.rows[next].key.clone());
                    self.ensure_visible_row(next);
                }
            } else if !self.core.layout.nodes.is_empty() {
                let cur = self
                    .selected
                    .as_ref()
                    .and_then(|k| self.core.layout.nodes.iter().position(|n| &n.key == k));
                let next = match cur {
                    Some(i) => {
                        if down {
                            (i + 1).min(self.core.layout.nodes.len() - 1)
                        } else {
                            i.saturating_sub(1)
                        }
                    }
                    None => 0,
                };
                self.selected = Some(self.core.layout.nodes[next].key.clone());
            }
            self.invalidate();
        }
    }

    fn ensure_visible_row(&mut self, row_idx: usize) {
        let inner_h = (self.outline_content.3 - 104.0).max(1.0);
        let height = |r: &woodnote::ui::outline::OutlineRow, selected: Option<&str>| match r.kind {
            RowKind::Root => 48.0,
            RowKind::App => 32.0,
            RowKind::Folder => {
                38.0 + if selected == Some(r.key.as_str()) {
                    8.0
                } else {
                    0.0
                }
            }
        };
        let mut top = 0.0f32;
        for r in self.core.rows.iter().take(row_idx) {
            top += height(r, self.selected.as_deref());
        }
        let rh = self
            .core
            .rows
            .get(row_idx)
            .map(|r| height(r, self.selected.as_deref()))
            .unwrap_or(32.0);
        if top < self.scroll + 4.0 {
            self.scroll = (top - 8.0).max(0.0);
        } else if top + rh > self.scroll + inner_h - 4.0 {
            self.scroll = (top + rh - inner_h + 8.0).min(self.outline_scroll_max);
        }
    }
}

fn hit_from_screens(
    order: &[usize],
    kinds: &[LayoutKind],
    rects: &[Option<(f32, f32, f32, f32)>],
    x: f32,
    y: f32,
    app_first: bool,
) -> Option<usize> {
    let inside = |r: Option<(f32, f32, f32, f32)>| {
        r.is_some_and(|(bx, by, bw, bh)| x >= bx && x <= bx + bw && y >= by && y <= by + bh)
    };
    if app_first {
        if let Some(&ni) = order
            .iter()
            .rev()
            .find(|&&ni| kinds[ni] == LayoutKind::App && inside(rects[ni]))
        {
            return Some(ni);
        }
    }
    order.iter().rev().find(|&&ni| inside(rects[ni])).copied()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LayoutKindOrRow {
    Folder,
    App,
}

pub(super) fn build_more_menu_items(
    settings: &woodnote::settings::Settings,
    manual_layout: bool,
    has_background: bool,
    deep_running: bool,
    scanning_busy: bool,
) -> Vec<super::menu::MenuItem> {
    use super::menu::{MenuCommand as C, MenuItem};
    use woodnote::settings::{CanvasDirection, CanvasStyle, GroupingMode};
    vec![
        MenuItem::check("柔和动效", C::ToggleAnimation, settings.animation),
        MenuItem::check("显示系统组件", C::ToggleSystem, settings.show_system),
        MenuItem::check("显示隐藏项", C::ToggleHidden, settings.show_hidden),
        MenuItem::separator(),
        MenuItem::submenu(
            "布局",
            vec![
                MenuItem::check(
                    "居中",
                    C::SetCanvasDirection(CanvasDirection::Center),
                    settings.canvas_preset.direction == CanvasDirection::Center,
                ),
                MenuItem::check(
                    "向左",
                    C::SetCanvasDirection(CanvasDirection::Left),
                    settings.canvas_preset.direction == CanvasDirection::Left,
                ),
                MenuItem::check(
                    "向右",
                    C::SetCanvasDirection(CanvasDirection::Right),
                    settings.canvas_preset.direction == CanvasDirection::Right,
                ),
                MenuItem::separator(),
                MenuItem::check(
                    "整齐",
                    C::SetCanvasStyle(CanvasStyle::Tidy),
                    settings.canvas_preset.style == CanvasStyle::Tidy,
                ),
                MenuItem::check(
                    "互斥",
                    C::SetCanvasStyle(CanvasStyle::Repel),
                    settings.canvas_preset.style == CanvasStyle::Repel,
                ),
                MenuItem::separator(),
                MenuItem::item("重置当前布局…", C::ResetLayout).enabled_if(
                    settings.canvas_render == CanvasRender::BranchTree && manual_layout,
                ),
            ],
        ),
        MenuItem::submenu(
            "画布背景",
            vec![
                MenuItem::item("选择本地图片…", C::SelectBackground),
                MenuItem::check(
                    "使用当前 Windows 桌面壁纸",
                    C::ToggleWallpaper,
                    settings.canvas_wallpaper,
                ),
                MenuItem::separator(),
                MenuItem::item("清除画布背景", C::ClearBackground).enabled_if(has_background),
            ],
        ),
        MenuItem::submenu(
            "分组方式",
            vec![
                MenuItem::check(
                    "自分类",
                    C::SetGrouping(GroupingMode::Category),
                    settings.grouping == GroupingMode::Category,
                ),
                MenuItem::check(
                    "首字母",
                    C::SetGrouping(GroupingMode::Initial),
                    settings.grouping == GroupingMode::Initial,
                ),
            ],
        ),
        MenuItem::item(
            if deep_running {
                "停止全盘深挖"
            } else {
                "全盘深挖…"
            },
            C::DeepScan,
        )
        .enabled_if(deep_running || !scanning_busy),
        MenuItem::separator(),
        MenuItem::item("设置…", C::Settings).shortcut("Ctrl+,"),
        MenuItem::item("打开数据目录", C::OpenDataDir),
        MenuItem::item("关于木笺", C::About),
        MenuItem::separator(),
        MenuItem::item("退出木笺", C::Exit),
    ]
}

fn build_context_menu(
    key: &str,
    kind: LayoutKindOrRow,
    item: Option<&woodnote::model::AppItem>,
    located: bool,
    move_targets: Vec<(String, String)>,
    expanded: bool,
) -> Option<Vec<super::menu::MenuItem>> {
    use super::menu::{MenuCommand as C, MenuItem};
    let key = key.to_string();
    if kind == LayoutKindOrRow::App {
        let item = item?;
        let mut items = Vec::new();
        if item.kind == ItemKind::Other && !located {
            items.push(MenuItem::item(
                "在系统安装列表中查看",
                C::ViewSystemApps(key.clone()),
            ));
        } else if item.launchable() {
            items.push(MenuItem::item("启动", C::Launch(key.clone())).shortcut("Enter"));
        }
        let copy_label = if located {
            "复制文件地址"
        } else {
            "复制文件地址（无本地路径）"
        };
        let open_label = if located {
            "打开文件所在位置"
        } else {
            "打开文件所在位置（无本地路径）"
        };
        items.push(MenuItem::item(copy_label, C::CopyPath(key.clone())).enabled_if(located));
        items.push(MenuItem::item(open_label, C::OpenLocation(key.clone())).enabled_if(located));
        items.push(MenuItem::separator());
        items.push(MenuItem::item("编辑备注…", C::EditNotes(key.clone())).shortcut("F2"));
        items.push(MenuItem::submenu(
            "移动到文件夹",
            move_targets
                .into_iter()
                .map(|(target, label)| {
                    MenuItem::item(
                        label,
                        C::MoveItem {
                            key: key.clone(),
                            target,
                        },
                    )
                })
                .collect(),
        ));
        items.push(MenuItem::separator());
        items.push(MenuItem::item(
            if item.hidden {
                "取消隐藏"
            } else {
                "隐藏此项"
            },
            C::ToggleItemHidden(key),
        ));
        return Some(items);
    }
    let is_root = key == ROOT;
    let editable = !FolderTree::protected(&key) && !is_root;
    let mut items = Vec::new();
    if is_root {
        items.push(MenuItem::item("新建顶层文件夹", C::NewSubfolder(key)));
        return Some(items);
    }
    items.push(MenuItem::item("新建子文件夹", C::NewSubfolder(key.clone())));
    items.push(
        MenuItem::item("重命名", C::RenameFolder(key.clone()))
            .shortcut("F2")
            .enabled_if(editable),
    );
    items.push(
        MenuItem::item("删除文件夹…", C::DeleteFolder(key.clone()))
            .shortcut("Delete")
            .enabled_if(editable),
    );
    items.push(MenuItem::separator());
    items.push(MenuItem::item("上移", C::MoveFolderUp(key.clone())).enabled_if(editable));
    items.push(MenuItem::item("下移", C::MoveFolderDown(key.clone())).enabled_if(editable));
    items.push(MenuItem::separator());
    items.push(MenuItem::item(
        if expanded { "折叠" } else { "展开" },
        C::ToggleFolderExpanded(key),
    ));
    Some(items)
}

// Keep constants used by menus visible to rust-analyzer and future edits.
const _USED: [i32; 0] = [];

#[cfg(test)]
mod tests {
    use super::*;
    use woodnote::catalog::Catalog;
    use woodnote::model::{AppItem, ItemKind};
    use woodnote::ui::outline::{build_outline, OutlineRow, RowKind};
    use woodnote::view::{build_view, ViewOptions};

    #[test]
    fn search_edit_consumes_up_down_and_forwards_them_to_main_window() {
        assert!(search_edit_key_consumed(VK_DOWN.0 as u32));
        assert!(search_edit_key_consumed(VK_UP.0 as u32));
        assert!(search_edit_key_consumed(VK_F2.0 as u32));
        assert!(search_edit_key_consumed(VK_F5.0 as u32));
        assert!(!search_edit_key_consumed(VK_RETURN.0 as u32));
        assert!(!search_edit_key_consumed(VK_ESCAPE.0 as u32));
    }

    #[test]
    fn folio_rows_win_hit_testing_over_selected_sheet_container() {
        // Node 0 is the selected folio folder (last in visual_order), node 1 its row.
        let order = [1usize, 0];
        let kinds = [LayoutKind::Folder, LayoutKind::App];
        let rects = [
            Some((780.0, 128.0, 416.0, 514.0)),
            Some((808.0, 208.0, 360.0, 52.0)),
        ];
        assert_eq!(
            hit_from_screens(&order, &kinds, &rects, 920.0, 230.0, true),
            Some(1)
        );
        assert_eq!(
            hit_from_screens(&order, &kinds, &rects, 920.0, 160.0, true),
            Some(0),
            "header area outside rows still belongs to the folio"
        );
    }

    #[test]
    fn context_menu_path_actions_have_honest_labels_and_commands() {
        use super::super::menu::MenuCommand as C;
        let make_item = |kind: ItemKind, target: &str| AppItem {
            id: "m".into(),
            kind,
            name: "M".into(),
            folder_id: "cat01".into(),
            target: target.into(),
            args: String::new(),
            notes: String::new(),
            hidden: false,
            pinned: false,
            folder_locked: false,
            status: "normal".into(),
            version: String::new(),
            publisher: String::new(),
            source: "test".into(),
        };
        let exe = make_item(ItemKind::Exe, "C:\\real\\app.exe");
        let m = build_context_menu(
            "app-1",
            LayoutKindOrRow::App,
            Some(&exe),
            true,
            vec![],
            false,
        )
        .unwrap();
        assert_eq!(m[0].label, "启动");
        assert!(m[0].enabled);
        assert_eq!(m[0].command, Some(C::Launch("app-1".into())));
        assert_eq!(m[1].label, "复制文件地址");
        assert!(m[1].enabled);
        assert_eq!(m[1].command, Some(C::CopyPath("app-1".into())));
        assert_eq!(m[2].label, "打开文件所在位置");
        assert!(m[2].enabled);
        assert_eq!(m[2].command, Some(C::OpenLocation("app-1".into())));

        let m_missing = build_context_menu(
            "app-1",
            LayoutKindOrRow::App,
            Some(&exe),
            false,
            vec![],
            false,
        )
        .unwrap();
        assert_eq!(m_missing[1].label, "复制文件地址（无本地路径）");
        assert!(!m_missing[1].enabled);
        assert_eq!(m_missing[2].label, "打开文件所在位置（无本地路径）");
        assert!(!m_missing[2].enabled);
        assert!(m_missing.iter().all(|i| i.label != "打开所在位置"));

        let other = make_item(ItemKind::Other, "ARP\\Uninstall");
        let mo = build_context_menu(
            "other-1",
            LayoutKindOrRow::App,
            Some(&other),
            false,
            vec![],
            false,
        )
        .unwrap();
        assert_eq!(mo[0].label, "在系统安装列表中查看");
        assert!(mo[0].enabled);
        assert_eq!(mo[0].command, Some(C::ViewSystemApps("other-1".into())));
        assert!(!mo[1].enabled && !mo[2].enabled);
        assert!(mo[0].label.contains("系统安装列表"));
        assert!(mo
            .iter()
            .all(|i| i.command != Some(C::Launch("other-1".into()))));
    }

    #[test]
    fn scrolled_outline_hits_resolve_real_rows_and_matching_context_menus() {
        let tree = FolderTree::default_tree();
        let mut catalog = Catalog::new();
        for (f_idx, folder) in ["cat01", "cat02", "cat03", "cat04", "cat05", "cat06"]
            .iter()
            .enumerate()
        {
            for a in 0..18 {
                let id = format!("app-{f_idx:02}-{a:02}");
                catalog.items.push(AppItem {
                    id: id.clone(),
                    kind: ItemKind::Exe,
                    name: format!("Tool {f_idx:02}-{a:02}"),
                    folder_id: folder.to_string(),
                    target: format!("C:\\Demo\\{id}.exe"),
                    args: String::new(),
                    notes: "note".into(),
                    hidden: false,
                    pinned: true,
                    folder_locked: false,
                    status: "normal".into(),
                    version: String::new(),
                    publisher: String::new(),
                    source: "test".into(),
                });
            }
        }
        let view = build_view(&catalog, &tree, &ViewOptions::default());
        let rows: Vec<OutlineRow> = build_outline(&catalog, &tree, &view);
        assert!(rows.len() > 100);
        let metrics = super::super::paper::outline_metrics(&rows, None);
        let content = (56.0, 86.0, 1128.0, 630.0);
        let rows_top = content.1 + 101.0;
        let rows_bottom = content.1 + content.3 - 22.0;
        let visible_h = rows_bottom - rows_top;
        let total: f32 = metrics.iter().map(|m| m.2).sum();
        let max_scroll = (total - visible_h).max(0.0);
        assert!(max_scroll > 500.0);

        // Test several scroll positions: near top, exact middle, and near bottom. Also put
        // the root row into the visible list explicitly to verify root-menu mapping.
        for frac in [0.35f32, 0.5, 0.85] {
            let scroll = max_scroll * frac;
            let mut hits: Vec<OutlineHit> = Vec::new();
            let mut y = rows_top - scroll;
            for (i, row) in rows.iter().enumerate() {
                let (rh, mt, advance) = metrics[i];
                let top = y + mt;
                let bottom = top + rh;
                y += advance;
                if top >= rows_top - 0.5 && bottom <= rows_bottom + 0.5 {
                    hits.push((
                        i,
                        row.key.clone(),
                        content.0 + 42.0,
                        top,
                        content.2 - 84.0,
                        rh,
                    ));
                }
            }
            assert!(hits.len() < rows.len() / 2);
            assert!(hits[0].0 > 1, "scroll must skip the leading rows");
            let mut saw_app = false;
            let mut saw_folder = false;
            for (_, hit_key, rx, ry, rw, rh) in &hits {
                let cx = rx + rw * 0.5;
                let cy = ry + rh * 0.5;
                let idx =
                    outline_row_hit(&hits, content, cx, cy).expect("painted row centre must hit");
                let row = &rows[idx];
                assert_eq!(&row.key, hit_key, "hit resolved the wrong core.rows row");
                let (kind, item, located) = match row.kind {
                    RowKind::App => {
                        saw_app = true;
                        (
                            LayoutKindOrRow::App,
                            row.item_index.and_then(|i| catalog.items.get(i)),
                            true,
                        )
                    }
                    _ => {
                        saw_folder |= row.kind == RowKind::Folder;
                        (LayoutKindOrRow::Folder, None, false)
                    }
                };
                let menu = build_context_menu(&row.key, kind, item, located, vec![], row.expanded)
                    .unwrap();
                let labels: Vec<&str> = menu.iter().map(|m| m.label.as_str()).collect();
                match row.kind {
                    RowKind::App => {
                        assert!(
                            labels.contains(&"编辑备注…"),
                            "app row {idx} got menu {labels:?}"
                        );
                        assert!(!labels.contains(&"新建顶层文件夹"));
                    }
                    RowKind::Folder => {
                        assert!(
                            labels.contains(&"重命名"),
                            "folder row {idx} got menu {labels:?}"
                        );
                        assert!(!labels.contains(&"编辑备注…"));
                    }
                    RowKind::Root => {
                        assert!(labels.contains(&"新建顶层文件夹"));
                    }
                }
                if row.kind == RowKind::Folder {
                    assert_eq!(
                        outline_target_from_hits(&hits, cy, "some-other-folder", &tree).as_deref(),
                        Some(row.key.as_str()),
                        "drop target must use the visible folder's real key"
                    );
                }
            }
            assert!(saw_app && saw_folder);
            // Header / outside-page points must not hit any row.
            assert_eq!(
                outline_row_hit(&hits, content, 40.0, rows_top + 100.0),
                None
            );
        }

        // Root row mapping when root is part of painted geometry.
        let root = &rows[0];
        assert_eq!(root.kind, RowKind::Root);
        let root_hits: Vec<OutlineHit> = vec![(0, root.key.clone(), 98.0, 187.0, 1044.0, 48.0)];
        let idx = outline_row_hit(&root_hits, content, 200.0, 210.0).unwrap();
        assert_eq!(idx, 0);
        let root_menu = build_context_menu(
            &root.key,
            LayoutKindOrRow::Folder,
            None,
            false,
            vec![],
            true,
        )
        .unwrap();
        assert_eq!(root_menu[0].label, "新建顶层文件夹");
        assert!(!root_menu.iter().any(|m| m.label == "编辑备注…"));
    }
    #[test]
    fn more_menu_has_single_branch_layout_entry_and_no_style_submenu() {
        use super::super::menu::MenuCommand as C;
        for mode in [
            CanvasRender::PaperFolio,
            CanvasRender::PaperColumns,
            CanvasRender::BranchTree,
        ] {
            let settings = woodnote::settings::Settings {
                canvas_render: mode,
                ..Default::default()
            };
            let items = build_more_menu_items(&settings, true, false, false, false);
            assert!(items.iter().all(|i| i.label != "画布样式"));
            let labels: Vec<&str> = items.iter().map(|i| i.label.as_str()).collect();
            assert!(
                !labels.contains(&"重置当前布局…"),
                "top-level reset duplicate"
            );
            let layout_item = items.iter().find(|i| i.label == "布局").unwrap();
            let sub_labels: Vec<&str> = layout_item
                .children
                .iter()
                .map(|c| c.label.as_str())
                .collect();
            for expected in ["居中", "向左", "向右", "整齐", "互斥", "重置当前布局…"]
            {
                assert!(sub_labels.contains(&expected), "missing {expected}");
            }
            let reset = layout_item
                .children
                .iter()
                .find(|c| c.label == "重置当前布局…")
                .unwrap();
            assert_eq!(reset.command, Some(C::ResetLayout));
            assert_eq!(reset.enabled, mode == CanvasRender::BranchTree);
        }
    }

    #[test]
    fn second_row_mode_selector_hits_match_visual_segments_without_overlap() {
        use super::super::paper::paper_mode_switch_layout;
        let fold_right = 158.0f32;
        let (track, segs) = paper_mode_switch_layout(fold_right, 52.0);
        assert!(track.right() < 800.0);
        assert!(track.y >= 56.0);
        let hits: Vec<super::super::HitRegion> = segs
            .iter()
            .map(|(mode, r)| super::super::HitRegion {
                x: r.x,
                y: r.y,
                w: r.w,
                h: r.h,
                action: super::super::Action::SelectCanvasRender(*mode),
            })
            .collect();
        for i in 0..hits.len() {
            for j in (i + 1)..hits.len() {
                assert!(
                    hits[i].x + hits[i].w <= hits[j].x,
                    "selector hit rects overlap"
                );
            }
        }
        for (i, (mode, r)) in segs.iter().enumerate() {
            let cx = r.x + r.w * 0.5;
            let cy = r.y + r.h * 0.5;
            let matched: Vec<_> = hits.iter().filter(|h| h.contains(cx, cy)).collect();
            assert_eq!(
                matched.len(),
                1,
                "segment centre must hit exactly one control"
            );
            assert_eq!(
                matched[0].action,
                super::super::Action::SelectCanvasRender(*mode)
            );
            assert!((matched[0].x - r.x).abs() < 0.01 && i < 3);
        }
        assert_eq!(segs[0].0, woodnote::settings::CanvasRender::PaperFolio);
        assert_eq!(segs[1].0, woodnote::settings::CanvasRender::PaperColumns);
        assert_eq!(segs[2].0, woodnote::settings::CanvasRender::BranchTree);
    }
}
