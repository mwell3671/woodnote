#![allow(dead_code)]
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use softquick::folders::{FolderTree, F_INBOX, F_SYSTEM, ROOT};
use softquick::model::ItemKind;
use softquick::settings::{CanvasMode, ViewMode};
use softquick::ui::layout::LayoutKind;
use softquick::ui::outline::RowKind;
use softquick::ui::physics::Vec2;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::UI::Controls::EM_SETSEL;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, SetFocus, VK_CONTROL, VK_DELETE, VK_DOWN, VK_E,
    VK_ESCAPE, VK_F, VK_F2, VK_F5, VK_MENU, VK_RETURN, VK_SHIFT, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::*;

use super::{
    Action, DragDomain, DragState, EditorKind, EditorState, PanState, WinApp, IDC_EDITOR,
    IDC_SEARCH, WM_APP_EDIT_ENTER, WM_APP_EDIT_ESC,
};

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
            if id == IDC_SEARCH
                && matches!(vk, v if v == VK_F5.0 as u32 || v == VK_F2.0 as u32 || v == VK_DOWN.0 as u32 || v == VK_UP.0 as u32)
            {
                if let Ok(parent) = GetParent(hwnd) {
                    let _ = PostMessageW(Some(parent), WM_KEYDOWN, wparam, lparam);
                }
                if vk == VK_F5.0 as u32 || vk == VK_F2.0 as u32 {
                    return LRESULT(0);
                }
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
        self.selected = None;
        self.ensure_timer();
        self.invalidate();
    }

    pub fn on_editor_enter(&mut self, id: i32) {
        if id == IDC_EDITOR {
            self.commit_editor();
        } else if id == IDC_SEARCH {
            if let Some(key) = self.selected.clone() {
                if let Some(it) = self.core.item(&key) {
                    if it.launchable() {
                        self.launch_item_by_id(&key);
                    }
                }
            }
        }
    }

    pub fn on_editor_escape(&mut self, id: i32) {
        if id == IDC_EDITOR {
            self.cancel_editor();
        } else if id == IDC_SEARCH {
            set_text(self.search_hwnd, "");
            self.core.set_query("");
            unsafe {
                let _ = SetFocus(Some(self.hwnd));
            }
            self.invalidate();
        }
    }

    fn begin_editor(&mut self, kind: EditorKind, rect: (i32, i32, i32, i32)) {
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
            let font = self.hfont;
            SendMessageW(
                h,
                WM_SETFONT,
                Some(WPARAM(font.0 as usize)),
                Some(LPARAM(1)),
            );
            let wt = wide(&text);
            let _ = SetWindowTextW(h, PCWSTR(wt.as_ptr()));
            subclass_child_edit(h);
            self.editor = Some(EditorState { kind, rect });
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
        let rect = if self.core.settings.view == ViewMode::Outline {
            if let Some((_, x, y, w, h)) = self.outline_hits.iter().find(|(k, _, _, _, _)| k == id)
            {
                let ex = (*x + 58.0).round() as i32;
                let ey = (*y + 3.0).round() as i32;
                let ew = ((*w - 86.0).max(160.0).min(360.0)).round() as i32;
                let eh = ((*h - 6.0).max(24.0)).round() as i32;
                (ex, ey, ew, eh)
            } else {
                self.fallback_rename_rect()
            }
        } else if let Some((x, y, w, h)) = self.node_screen.get(id).copied() {
            let ex = (x + 30.0).round() as i32;
            let ey = (y + 9.0).round() as i32;
            let ew = ((w - 64.0).max(160.0).min(380.0)).round() as i32;
            let eh = (h - 12.0).clamp(26.0, 36.0).round() as i32;
            (ex, ey, ew, eh)
        } else {
            self.fallback_rename_rect()
        };
        self.begin_editor(EditorKind::RenameFolder(id.to_string()), rect);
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
        self.begin_editor(EditorKind::EditNotes(id.to_string()), (ex, ey, ew, eh));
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
                match self.core.set_canvas_mode(CanvasMode::Edit) {
                    Ok(()) => {
                        self.set_status(
                            "编辑模式 · 直接拖动排版；拖到文件夹卡片改分支；Alt 可暂时关闭吸附",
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
            Action::More => self.show_more_menu(),
        }
        if self.core.settings.view == ViewMode::Canvas
            && self.core.settings.canvas_mode == CanvasMode::Life
            && self.core.settings.animation
        {
            self.ensure_timer();
        }
        self.invalidate();
    }

    fn launch_item_by_id(&mut self, key: &str) {
        let Some(it) = self.core.item(key).cloned() else {
            return;
        };
        let result = if it.kind == ItemKind::Other {
            softquick::launch::open_location(&it)
        } else {
            softquick::launch::launch(&it)
        };
        match result {
            Ok(()) => self.set_status(format!("已启动 {}", it.name), false),
            Err(e) => {
                self.set_status(format!("无法启动 {}：{e}", it.name), true);
                let msg = wide(&format!("无法启动「{}」。\n\n{}", it.name, e));
                let cap = wide("软件速查");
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

    fn open_selected_location(&mut self, key: &str) {
        let Some(it) = self.core.item(key).cloned() else {
            return;
        };
        match softquick::launch::open_location(&it) {
            Ok(()) => self.set_status(format!("已打开 {} 的位置", it.name), false),
            Err(e) => self.set_status(e, true),
        }
        self.invalidate();
    }

    // ---------------------------------------------------------------- hit helpers
    fn toolbar_hit(&self, x: f32, y: f32) -> Option<Action> {
        self.toolbar_hits
            .iter()
            .find(|h| h.contains(x, y))
            .map(|h| h.action)
    }

    fn outline_row_at(&self, x: f32, y: f32) -> Option<usize> {
        let (cx, cy, cw, ch) = self.outline_content;
        if x < cx || x > cx + cw || y < cy + 4.0 || y > cy + ch - 2.0 {
            return None;
        }
        self.outline_hits
            .iter()
            .position(|(_, rx, ry, rw, rh)| x >= *rx && x <= rx + rw && y >= *ry && y <= ry + rh)
    }

    fn outline_target_at(&self, y: f32, dragged_key: &str, tree: &FolderTree) -> Option<String> {
        let (_, _, _, _, rh) = self
            .outline_hits
            .iter()
            .find(|(_, _, ry, _, rh)| y >= *ry && y <= ry + rh)?;
        let _ = rh;
        let key = self
            .outline_hits
            .iter()
            .find(|(_, _, ry, _, rh)| y >= *ry && y <= ry + rh)
            .map(|(k, _, _, _, _)| k.clone())?;
        if key == dragged_key {
            return None;
        }
        if tree.contains(&key) {
            if tree.is_in_subtree(dragged_key, &key) {
                return None;
            }
            Some(key)
        } else {
            None
        }
    }

    fn canvas_node_at(&self, x: f32, y: f32) -> Option<(String, LayoutKind)> {
        for ni in self.visual_order().into_iter().rev() {
            let n = &self.core.layout.nodes[ni];
            if let Some((bx, by, bw, bh)) = self.node_screen.get(&n.key) {
                if x >= *bx && x <= bx + bw && y >= *by && y <= by + bh {
                    return Some((n.key.clone(), n.kind));
                }
            }
        }
        None
    }

    fn current_node_pos(&self, key: &str) -> Option<(f32, f32)> {
        if let Some(j) = self.core.jelly.as_ref() {
            return j.node_pos(key).map(|p| (p.x, p.y));
        }
        self.core.layout.node(key).map(|n| (n.x, n.y))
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
        let z = self.core.camera.zoom.max(0.05);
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
        if let Some(offset) = self.dragging_scroll {
            if let Some((_, track_y, _, track_h)) = self.outline_thumb {
                let inner_h = (self.outline_content.3 - 22.0).max(1.0);
                let total = self.outline_scroll_max + inner_h - 6.0;
                let frac = (inner_h / (total + 12.0)).clamp(0.08, 1.0);
                let thumb_h = (track_h * frac).max(34.0);
                let travel = (track_h - thumb_h).max(1.0);
                let top = (my - offset).clamp(track_y, track_y + travel);
                self.scroll = ((top - track_y) / travel * self.outline_scroll_max)
                    .clamp(0.0, self.outline_scroll_max);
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
                self.ensure_timer();
                self.pump_motion();
                self.invalidate();
            }
            let _ = hwnd;
            return;
        }
        if self.drag.is_some() {
            self.update_drag(hwnd, mx, my);
            return;
        }
        // Hover only.
        let mut changed = false;
        let ha = self.toolbar_hit(mx, my);
        if self.hover_action != ha {
            self.hover_action = ha;
            changed = true;
        }
        let key = if ha.is_some() {
            None
        } else if self.core.settings.view == ViewMode::Outline {
            self.outline_row_at(mx, my)
                .and_then(|i| self.outline_hits.get(i).map(|x| x.0.clone()))
        } else {
            self.canvas_node_at(mx, my).map(|x| x.0)
        };
        if self.hover_key != key {
            self.hover_key = key;
            changed = true;
        }
        if changed {
            self.invalidate();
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
                        self.pump_motion();
                    } else {
                        // Hard manual layout: materialise the current arrangement once.
                        if !self.core.settings.manual_layout {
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
                        // Cards are already at the pointer now; advance the edge particles for
                        // this event before evaluating the live drop geometry.
                        self.pump_motion();
                        let (t, v) = self.effective_drop(mx, my, &drag.key, drag.kind);
                        drag.target = t;
                        drag.target_valid = v;
                        self.ensure_timer();
                    } else {
                        let z = self.core.camera.zoom.max(0.05);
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
                                let snap = softquick::ui::layout::magnetic_snap(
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
        self.drag = Some(drag);
        self.invalidate();
    }

    fn edit_drop_target(
        &self,
        sx: f32,
        sy: f32,
        dragged_key: &str,
        kind: LayoutKind,
        orig: &[(String, f32, f32)],
    ) -> Option<String> {
        let z = self.core.camera.zoom.max(0.05);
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
        let z = self.core.camera.zoom.max(0.05);
        ((sx - self.core.camera.x) / z, (sy - self.core.camera.y) / z)
    }

    pub fn on_lbutton_down(&mut self, hwnd: HWND, _wparam: WPARAM, lparam: LPARAM) {
        let mx = (lparam.0 & 0xffff) as i16 as f32 / self.ui_scale;
        let my = ((lparam.0 >> 16) & 0xffff) as i16 as f32 / self.ui_scale;
        self.mouse = (mx, my);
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
            self.trigger_action(action);
            return;
        }
        match self.core.settings.view {
            ViewMode::Outline => {
                if let Some((_, ty, _, th)) = self.outline_thumb {
                    if mx >= self.outline_content.0 + self.outline_content.2 - 30.0
                        && my >= ty
                        && my <= ty + th
                    {
                        // Thumb top is recomputed from scroll; approximate by using the visible thumb region via ratio.
                        let inner_h = (self.outline_content.3 - 22.0).max(1.0);
                        let total = self.outline_scroll_max + inner_h - 6.0;
                        let frac = (inner_h / (total + 12.0)).clamp(0.08, 1.0);
                        let thumb_h = (th * frac).max(34.0);
                        let thumb_y = ty
                            + (th - thumb_h)
                                * if self.outline_scroll_max > 0.0 {
                                    self.scroll / self.outline_scroll_max
                                } else {
                                    0.0
                                };
                        if my >= thumb_y && my <= thumb_y + thumb_h {
                            self.dragging_scroll = Some(my - thumb_y);
                            unsafe {
                                let _ = SetCapture(hwnd);
                            }
                        } else {
                            self.scroll = ((my - ty) / th * self.outline_scroll_max)
                                .clamp(0.0, self.outline_scroll_max);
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
                let draggable = match row.kind {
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
                if my < 68.0 || my > view_bottom {
                    return;
                }
                if let Some((key, kind)) = self.canvas_node_at(mx, my) {
                    self.selected = Some(key.clone());
                    if kind != LayoutKind::Root {
                        let (wx, wy) = self.screen_to_world(mx, my);
                        let (nx, ny) = self.current_node_pos(&key).unwrap_or((wx, wy));
                        let node = self.core.layout.node(&key);
                        let ghost_w = node.map(|n| n.w).unwrap_or(200.0);
                        let ghost_h = node.map(|n| n.h).unwrap_or(36.0);
                        let color_idx = node.map(|n| n.color_idx).unwrap_or(0);
                        let label = if kind == LayoutKind::Folder {
                            self.core.folders.name_of(&key).to_string()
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
                                                    && !self.core.settings.manual_layout)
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
        let _ = self.core.manual.save(&self.core.paths.layout);
        self.core.settings.manual_layout = false;
        let _ = self.core.save_settings();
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
                if let Some((key, kind)) = self.canvas_node_at(mx, my) {
                    if kind == LayoutKind::Folder {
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
        let ctrl = key_down(VK_CONTROL);
        let shift = key_down(VK_SHIFT);
        self.auto_fit = false;
        let animate =
            self.core.settings.animation && self.core.settings.canvas_mode == CanvasMode::Life;
        if ctrl {
            // Anchor the cursor against the actual current target zoom; automated dense-fit
            // may sit slightly below the manual wheel's 0.4 floor.
            let old = self.core.camera.tzoom.max(0.05);
            let factor = if delta > 0.0 { 1.10 } else { 1.0 / 1.10 };
            let nz = (old * factor).clamp(0.4, 2.0);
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
        unsafe {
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

    // ---------------------------------------------------------------- right-click / more menus
    fn append_menu(menu: HMENU, flags: MENU_ITEM_FLAGS, id: usize, label: &str) {
        let w = wide(label);
        unsafe {
            let _ = AppendMenuW(menu, flags, id, PCWSTR(w.as_ptr()));
        }
    }

    fn popup_at_cursor(&self, menu: HMENU) -> i32 {
        unsafe {
            // `self.mouse` is in logical units for hit-testing. Menus must open in physical
            // screen space, so ask Windows for the real cursor rather than mixing the two.
            let mut pt = POINT::default();
            if GetCursorPos(&mut pt).is_err() {
                pt = POINT {
                    x: (self.mouse.0 * self.ui_scale).round() as i32,
                    y: (self.mouse.1 * self.ui_scale).round() as i32,
                };
                let _ = windows::Win32::Graphics::Gdi::ClientToScreen(self.hwnd, &mut pt);
            }
            let _ = SetForegroundWindow(self.hwnd);
            let r = TrackPopupMenuEx(
                menu,
                (TPM_RETURNCMD | TPM_RIGHTBUTTON).0 as u32,
                pt.x,
                pt.y,
                self.hwnd,
                None,
            );
            r.0
        }
    }

    pub fn show_more_menu(&mut self) {
        unsafe {
            let Ok(menu) = CreatePopupMenu() else { return };
            let chk = |b: bool| if b { MF_CHECKED } else { MF_UNCHECKED };
            let mut id = 1000usize;
            let id_anim = id;
            id += 1;
            let id_sys = id;
            id += 1;
            let id_hidden = id;
            id += 1;
            let id_auto = id;
            id += 1;
            let id_open = id;
            id += 1;
            let id_exit = id;
            Self::append_menu(
                menu,
                MF_STRING | chk(self.core.settings.animation),
                id_anim,
                "柔和果冻动效",
            );
            Self::append_menu(
                menu,
                MF_STRING | chk(self.core.settings.show_system),
                id_sys,
                "显示系统组件",
            );
            Self::append_menu(
                menu,
                MF_STRING | chk(self.core.settings.show_hidden),
                id_hidden,
                "显示隐藏项",
            );
            Self::append_menu(menu, MF_SEPARATOR, 0, "");
            if self.core.settings.manual_layout {
                Self::append_menu(menu, MF_STRING, id_auto, "自动排列（清除手工位置）…");
            } else {
                Self::append_menu(
                    menu,
                    MF_STRING | MF_GRAYED,
                    id_auto,
                    "自动排列（当前已是自动）",
                );
            }
            Self::append_menu(menu, MF_SEPARATOR, 0, "");
            Self::append_menu(menu, MF_STRING, id_open, "打开数据目录");
            Self::append_menu(menu, MF_STRING, id_exit, "退出");
            let cmd = self.popup_at_cursor(menu);
            let _ = DestroyMenu(menu);
            match cmd as usize {
                x if x == id_anim => {
                    let newv = !self.core.settings.animation;
                    if let Err(e) = self.core.set_animation(newv) {
                        self.set_status(e, true);
                    } else {
                        self.set_status(
                            if newv {
                                "柔和果冻动效已开启"
                            } else {
                                "柔和果冻动效已关闭，静止更彻底"
                            },
                            false,
                        );
                        if newv {
                            self.ensure_timer();
                        }
                    }
                }
                x if x == id_sys => {
                    let newv = !self.core.settings.show_system;
                    if let Err(e) = self.core.set_show_system(newv) {
                        self.set_status(e, true);
                    } else {
                        self.set_status(
                            if newv {
                                "已显示系统组件"
                            } else {
                                "已隐藏系统组件"
                            },
                            false,
                        );
                    }
                }
                x if x == id_hidden => {
                    let newv = !self.core.settings.show_hidden;
                    if let Err(e) = self.core.set_show_hidden(newv) {
                        self.set_status(e, true);
                    } else {
                        self.set_status(
                            if newv {
                                "已显示隐藏项"
                            } else {
                                "已隐藏被隐藏的条目"
                            },
                            false,
                        );
                    }
                }
                x if x == id_auto => {
                    if self.core.settings.manual_layout {
                        let msg = wide("确定清除所有手工摆放的位置，恢复自动整齐布局吗？\n分类、备注不会受影响。");
                        let cap = wide("恢复自动排列");
                        let res = MessageBoxW(
                            Some(self.hwnd),
                            PCWSTR(msg.as_ptr()),
                            PCWSTR(cap.as_ptr()),
                            MB_YESNO | MB_ICONQUESTION,
                        ) == IDYES;
                        if res {
                            match self.core.reset_auto_layout() {
                                Ok(()) => {
                                    self.set_status("已恢复自动排列，手工坐标已清除", false);
                                    self.ensure_timer();
                                }
                                Err(e) => self.set_status(e, true),
                            }
                        }
                    }
                }
                x if x == id_open => {
                    let _ = std::process::Command::new("explorer.exe")
                        .arg(&self.core.paths.dir)
                        .spawn();
                }
                x if x == id_exit => {
                    self.save_window_state();
                    let _ = DestroyWindow(self.hwnd);
                }
                _ => {}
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
    }

    pub fn on_rbutton_up(&mut self, hwnd: HWND, lparam: LPARAM) {
        let mx = (lparam.0 & 0xffff) as i16 as f32 / self.ui_scale;
        let my = ((lparam.0 >> 16) & 0xffff) as i16 as f32 / self.ui_scale;
        self.mouse = (mx, my);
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
        unsafe {
            let Ok(menu) = CreatePopupMenu() else { return };
            let cmd: i32;
            let mut move_targets: Vec<String> = Vec::new();
            if kind == LayoutKindOrRow::App {
                if let Some(it) = self.core.item(&key).cloned() {
                    let mut id = 2000usize;
                    let id_launch = id;
                    id += 1;
                    let id_loc = id;
                    id += 1;
                    let id_notes = id;
                    id += 1;
                    let id_move_base = id;
                    id += 1;
                    let id_hide = id;
                    if it.kind == ItemKind::Other {
                        Self::append_menu(menu, MF_STRING, id_launch, "打开所在位置");
                    } else if it.launchable() {
                        Self::append_menu(menu, MF_STRING, id_launch, "启动");
                    }
                    let _ = id_loc;
                    Self::append_menu(menu, MF_SEPARATOR, 0, "");
                    Self::append_menu(menu, MF_STRING, id_notes, "编辑备注…");
                    // 移动到文件夹 submenu.
                    let Ok(sub) = CreatePopupMenu() else {
                        let _ = DestroyMenu(menu);
                        return;
                    };
                    let mut mid = id_move_base;
                    for f in self.editable_move_targets() {
                        move_targets.push(f.0.clone());
                        Self::append_menu(sub, MF_STRING, mid, &f.1);
                        mid += 1;
                    }
                    Self::append_menu(menu, MF_POPUP, sub.0 as usize, "移动到文件夹");
                    Self::append_menu(menu, MF_SEPARATOR, 0, "");
                    Self::append_menu(
                        menu,
                        MF_STRING,
                        id_hide,
                        if it.hidden {
                            "取消隐藏"
                        } else {
                            "隐藏此项"
                        },
                    );
                    cmd = self.popup_at_cursor(menu);
                    let _ = DestroyMenu(menu);
                    if cmd as usize == id_launch {
                        if it.kind == ItemKind::Other {
                            self.open_selected_location(&key);
                        } else {
                            self.launch_item_by_id(&key);
                        }
                    } else if cmd as usize == id_notes {
                        self.begin_edit_notes(&key);
                    } else if cmd as usize == id_hide {
                        match self.core.toggle_item_hidden(&key) {
                            Ok(()) => self.set_status("已更新显示状态", false),
                            Err(e) => self.set_status(e, true),
                        }
                    } else if (cmd as usize) >= id_move_base && (cmd as usize) < mid {
                        if let Some(target) = move_targets.get(cmd as usize - id_move_base).cloned()
                        {
                            match self.core.move_item_to(&key, &target) {
                                Ok(_) => {
                                    self.set_status(
                                        format!(
                                            "已移动到「{}」",
                                            self.core.folders.name_of(&target)
                                        ),
                                        false,
                                    );
                                    self.ensure_timer();
                                }
                                Err(e) => self.set_status(e, true),
                            }
                        }
                    }
                }
            } else {
                let is_root = key == ROOT;
                let protected = FolderTree::protected(&key) || is_root;
                let mut id = 3000usize;
                let id_new = id;
                id += 1;
                let id_rename = id;
                id += 1;
                let id_delete = id;
                id += 1;
                let id_up = id;
                id += 1;
                let id_down = id;
                id += 1;
                let id_collapse = id;
                if !is_root {
                    Self::append_menu(menu, MF_STRING, id_new, "新建子文件夹");
                    Self::append_menu(
                        menu,
                        MF_STRING | if protected { MF_GRAYED } else { MF_STRING },
                        id_rename,
                        "重命名\tF2",
                    );
                    Self::append_menu(
                        menu,
                        MF_STRING | if protected { MF_GRAYED } else { MF_STRING },
                        id_delete,
                        "删除文件夹…\tDelete",
                    );
                    Self::append_menu(menu, MF_SEPARATOR, 0, "");
                    Self::append_menu(
                        menu,
                        MF_STRING | if protected { MF_GRAYED } else { MF_STRING },
                        id_up,
                        "上移",
                    );
                    Self::append_menu(
                        menu,
                        MF_STRING | if protected { MF_GRAYED } else { MF_STRING },
                        id_down,
                        "下移",
                    );
                    Self::append_menu(menu, MF_SEPARATOR, 0, "");
                    let expanded = if self.core.settings.view == ViewMode::Canvas {
                        self.core.canvas_is_expanded(&key)
                    } else {
                        self.core
                            .folders
                            .get(&key)
                            .map(|f| f.expanded)
                            .unwrap_or(true)
                    };
                    Self::append_menu(
                        menu,
                        MF_STRING,
                        id_collapse,
                        if expanded { "折叠" } else { "展开" },
                    );
                } else {
                    Self::append_menu(menu, MF_STRING, id_new, "新建顶层文件夹");
                }
                cmd = self.popup_at_cursor(menu);
                let _ = DestroyMenu(menu);
                if cmd as usize == id_new {
                    match self.core.create_folder_auto(&key) {
                        Ok(fid) => {
                            self.selected = Some(fid.clone());
                            self.draw_all();
                            self.begin_rename_folder(&fid);
                        }
                        Err(e) => self.set_status(e, true),
                    }
                } else if cmd as usize == id_rename && !protected {
                    self.begin_rename_folder(&key);
                } else if cmd as usize == id_delete && !protected {
                    let ok = MessageBoxW(Some(self.hwnd), PCWSTR(wide("删除这个文件夹吗？\n\n里面的软件会退回「待分类」，不会删除任何软件或备注。").as_ptr()), PCWSTR(wide("删除文件夹").as_ptr()), MB_YESNO | MB_ICONQUESTION) == IDYES;
                    if ok {
                        match self.core.delete_folder(&key) {
                            Ok(()) => {
                                self.selected = None;
                                self.set_status("文件夹已删除，内容已退回待分类", false);
                            }
                            Err(e) => self.set_status(e, true),
                        }
                    }
                } else if cmd as usize == id_up {
                    if let Err(e) = self.core.move_sibling(&key, -1) {
                        self.set_status(e, true);
                    }
                } else if cmd as usize == id_down {
                    if let Err(e) = self.core.move_sibling(&key, 1) {
                        self.set_status(e, true);
                    }
                } else if cmd as usize == id_collapse {
                    let res = if self.core.settings.view == ViewMode::Canvas {
                        self.core.toggle_canvas_expanded(&key)
                    } else {
                        self.core.toggle_expanded(&key)
                    };
                    if let Err(e) = res {
                        self.set_status(e, true);
                    }
                    if self.core.settings.view == ViewMode::Canvas {
                        self.refit_canvas();
                    }
                }
            }
            let _ = hwnd;
            self.ensure_timer();
            self.invalidate();
        }
    }

    fn editable_move_targets(&self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        fn rec(tree: &FolderTree, id: &str, depth: usize, out: &mut Vec<(String, String)>) {
            for c in tree.ordered_children(id) {
                if c == softquick::folders::F_SYSTEM {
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
            if self.drag.is_some() {
                self.cancel_drag();
            } else if !self.core.query.is_empty() {
                set_text(self.search_hwnd, "");
                self.core.set_query("");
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
        let inner_h = (self.outline_content.3 - 22.0).max(1.0);
        let mut top = 0.0f32;
        for r in self.core.rows.iter().take(row_idx) {
            top += if r.kind == RowKind::App { 34.0 } else { 42.0 };
        }
        let rh = self
            .core
            .rows
            .get(row_idx)
            .map(|r| if r.kind == RowKind::App { 34.0 } else { 42.0 })
            .unwrap_or(34.0);
        if top < self.scroll + 4.0 {
            self.scroll = (top - 8.0).max(0.0);
        } else if top + rh > self.scroll + inner_h - 4.0 {
            self.scroll = (top + rh - inner_h + 8.0).min(self.outline_scroll_max);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LayoutKindOrRow {
    Folder,
    App,
}

// Keep constants used by menus visible to rust-analyzer and future edits.
const _USED: [i32; 0] = [];
