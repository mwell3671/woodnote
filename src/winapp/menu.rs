//! 自绘弹出菜单：数据、排版和落点。顶栏的「更多」和各处右键菜单共用这一套。
use woodnote::settings::{CanvasDirection, CanvasRender, GroupingMode};

use super::chrome::Rect;

#[derive(Clone, Debug, PartialEq)]
pub enum MenuCommand {
    ToggleAnimation,
    ToggleSystem,
    ToggleHidden,
    SelectBackground,
    ToggleWallpaper,
    ClearBackground,
    SetGrouping(GroupingMode),
    SetCanvasDirection(CanvasDirection),
    SetCanvasRender(CanvasRender),
    DeepScan,
    ResetLayout,
    Settings,
    About,
    OpenDataDir,
    Exit,
    Launch(String),
    OpenLocation(String),
    ViewSystemApps(String),
    CopyPath(String),
    EditNotes(String),
    ToggleItemHidden(String),
    MoveItem { key: String, target: String },
    NewSubfolder(String),
    RenameFolder(String),
    DeleteFolder(String),
    MoveFolderUp(String),
    MoveFolderDown(String),
    ToggleFolderExpanded(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct MenuItem {
    pub label: String,
    pub shortcut: &'static str,
    pub command: Option<MenuCommand>,
    pub checked: bool,
    pub enabled: bool,
    pub separator: bool,
    pub children: Vec<MenuItem>,
}

impl MenuItem {
    pub fn separator() -> Self {
        Self {
            label: String::new(),
            shortcut: "",
            command: None,
            checked: false,
            enabled: false,
            separator: true,
            children: Vec::new(),
        }
    }

    pub fn item(label: impl Into<String>, command: MenuCommand) -> Self {
        Self {
            label: label.into(),
            shortcut: "",
            command: Some(command),
            checked: false,
            enabled: true,
            separator: false,
            children: Vec::new(),
        }
    }

    pub fn check(label: impl Into<String>, command: MenuCommand, checked: bool) -> Self {
        Self {
            checked,
            ..Self::item(label, command)
        }
    }

    pub fn submenu(label: impl Into<String>, children: Vec<MenuItem>) -> Self {
        Self {
            label: label.into(),
            shortcut: "",
            command: None,
            checked: false,
            enabled: true,
            separator: false,
            children,
        }
    }

    /// Greyed-out rows keep their place so the menu never reflows when a state changes.
    pub fn disabled(mut self) -> Self {
        self.enabled = false;
        self
    }

    pub fn enabled_if(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn shortcut(mut self, keys: &'static str) -> Self {
        self.shortcut = keys;
        self
    }

    pub fn has_children(&self) -> bool {
        !self.children.is_empty()
    }

    /// Rows that respond to Enter or a click.
    pub fn activatable(&self) -> bool {
        !self.separator && self.enabled && self.command.is_some()
    }
}

pub const ROW_H: f32 = 32.0;
pub const PAD: f32 = 6.0;
const SEPARATOR_H: f32 = 9.0;
pub const CHECK_COLUMN: f32 = 30.0;
pub const ARROW_COLUMN: f32 = 26.0;
pub const PAD_X: f32 = 12.0;
const MIN_W: f32 = 160.0;
const VIEWPORT_MARGIN: f32 = 8.0;

#[derive(Clone, Debug, PartialEq)]
pub struct MenuGeometry {
    pub panel: Rect,
    pub rows: Vec<Rect>,
}

/// A menu that is currently open: its model, where the pointer is, and the geometry of the
/// last painted frame (used for hit-testing).
#[derive(Clone, Debug, PartialEq)]
pub struct PopupMenu {
    pub items: Vec<MenuItem>,
    pub origin: (f32, f32),
    /// Main row under the pointer.
    pub hover: Option<usize>,
    /// Main row whose submenu is open.
    pub sub: Option<usize>,
    /// Row under the pointer inside the open submenu.
    pub sub_hover: Option<usize>,
    pub main: Option<MenuGeometry>,
    pub submenu: Option<MenuGeometry>,
    pub from_more: bool,
}

impl PopupMenu {
    pub fn new(items: Vec<MenuItem>, origin: (f32, f32)) -> Self {
        Self {
            items,
            origin,
            hover: None,
            sub: None,
            sub_hover: None,
            main: None,
            submenu: None,
            from_more: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuHit {
    Main(usize),
    Sub(usize),
}

impl PopupMenu {
    pub fn hit(&self, x: f32, y: f32) -> Option<MenuHit> {
        if let (Some(sub), Some(_)) = (self.submenu.as_ref(), self.sub) {
            if sub.panel.contains(x, y) {
                return sub
                    .rows
                    .iter()
                    .position(|r| r.contains(x, y))
                    .map(MenuHit::Sub);
            }
        }
        let main = self.main.as_ref()?;
        for (i, row) in main.rows.iter().enumerate() {
            if row.contains(x, y) && !self.items[i].separator {
                return Some(MenuHit::Main(i));
            }
        }
        None
    }

    /// What a click on the open menu means.
    pub fn click(&mut self, x: f32, y: f32) -> MenuClick {
        match self.hit(x, y) {
            Some(hit) => match self.command_at(hit) {
                Some(command) => MenuClick::Run(command),
                None => {
                    if let MenuHit::Main(i) = hit {
                        if self.items[i].has_children() {
                            self.sub = Some(i);
                            self.sub_hover = None;
                        }
                    }
                    MenuClick::Ignore
                }
            },
            None => MenuClick::Outside,
        }
    }

    /// Whether a point without its own actionable row still belongs to the open menu. This
    /// includes panel chrome, the gap between main and submenu, and the submenu's padding.
    fn in_open_menu_region(&self, x: f32, y: f32) -> bool {
        let Some(main) = self.main.as_ref() else {
            return false;
        };
        if main.panel.contains(x, y) {
            return true;
        }
        let (Some(_), Some(sub)) = (self.sub, self.submenu.as_ref()) else {
            return false;
        };
        if sub.panel.contains(x, y) {
            return true;
        }
        let main_l = main.panel.x;
        let main_r = main.panel.x + main.panel.w;
        let sub_l = sub.panel.x;
        let sub_r = sub.panel.x + sub.panel.w;
        let gap = if sub_l >= main_r {
            Some((main_r, sub_l))
        } else if sub_r <= main_l {
            Some((sub_r, main_l))
        } else {
            None
        };
        if let Some((left, right)) = gap {
            let top = main.panel.y.min(sub.panel.y);
            let bottom = (main.panel.y + main.panel.h).max(sub.panel.y + sub.panel.h);
            return x >= left && x <= right && y >= top && y <= bottom;
        }
        false
    }

    /// Follow the pointer. Returns whether anything changed and needs repainting. An open
    /// submenu stays open while the pointer crosses the main panel's chrome, the gap, or the
    /// submenu's border/padding; only another main row or leaving the whole region changes it.
    pub fn hover_at(&mut self, x: f32, y: f32) -> bool {
        let next = match self.hit(x, y) {
            Some(MenuHit::Sub(j)) => (self.hover, self.sub, Some(j)),
            Some(MenuHit::Main(i)) => {
                let sub = if self.items[i].has_children() {
                    Some(i)
                } else {
                    None
                };
                (Some(i), sub, None)
            }
            None if self.sub.is_some() && self.in_open_menu_region(x, y) => {
                (self.hover, self.sub, None)
            }
            None => (None, None, None),
        };
        let changed = next != (self.hover, self.sub, self.sub_hover);
        self.hover = next.0;
        self.sub = next.1;
        self.sub_hover = next.2;
        changed
    }

    /// The command a hit would run, if the row is enabled.
    pub fn command_at(&self, hit: MenuHit) -> Option<MenuCommand> {
        let item = match hit {
            MenuHit::Main(i) => self.items.get(i)?,
            MenuHit::Sub(j) => self.items.get(self.sub?)?.children.get(j)?,
        };
        if item.enabled {
            item.command.clone()
        } else {
            None
        }
    }

    /// Next enabled row in arrow-key order.
    fn step(items: &[MenuItem], current: Option<usize>, forward: bool) -> Option<usize> {
        let steps: Vec<usize> = items
            .iter()
            .enumerate()
            .filter(|(_, item)| item.enabled && !item.separator)
            .map(|(index, _)| index)
            .collect();
        if steps.is_empty() {
            return None;
        }
        let next = match current.and_then(|c| steps.iter().position(|&s| s == c)) {
            Some(pos) if forward => (pos + 1) % steps.len(),
            Some(pos) => (pos + steps.len() - 1) % steps.len(),
            None if forward => 0,
            None => steps.len() - 1,
        };
        steps.get(next).copied()
    }

    /// Keyboard navigation over an open menu.
    pub fn key(&mut self, keys: &MenuKeys, key: u32) -> MenuKey {
        if key == keys.escape {
            return MenuKey::Close;
        }
        if key == keys.up || key == keys.down {
            let forward = key == keys.down;
            if self.sub_hover.is_some() {
                let next = self
                    .sub
                    .and_then(|i| self.items.get(i))
                    .map(|item| Self::step(&item.children, self.sub_hover, forward))
                    .unwrap_or(None);
                self.sub_hover = next;
            } else {
                self.hover = Self::step(&self.items, self.hover, forward);
                if self.hover.is_some_and(|i| !self.items[i].has_children()) {
                    self.sub = None;
                }
            }
            return MenuKey::None;
        }
        if key == keys.right {
            if let Some(i) = self.hover.filter(|&i| self.items[i].has_children()) {
                self.sub = Some(i);
                self.sub_hover = Some(0);
            }
            return MenuKey::None;
        }
        if key == keys.left {
            self.sub = None;
            self.sub_hover = None;
            return MenuKey::None;
        }
        if key == keys.enter {
            let hit = self
                .sub_hover
                .map(MenuHit::Sub)
                .or_else(|| self.hover.map(MenuHit::Main));
            return match hit.and_then(|h| self.command_at(h)) {
                Some(command) => MenuKey::Run(command),
                None => MenuKey::None,
            };
        }
        MenuKey::None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MenuKeys {
    pub escape: u32,
    pub up: u32,
    pub down: u32,
    pub left: u32,
    pub right: u32,
    pub enter: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MenuKey {
    Close,
    None,
    Run(MenuCommand),
}

#[derive(Clone, Debug, PartialEq)]
pub enum MenuClick {
    Outside,
    Ignore,
    Run(MenuCommand),
}

fn menu_height(items: &[MenuItem]) -> f32 {
    PAD * 2.0
        + items
            .iter()
            .map(|i| if i.separator { SEPARATOR_H } else { ROW_H })
            .sum::<f32>()
}

fn menu_width(items: &[MenuItem], label_width: &mut impl FnMut(&str, bool) -> f32) -> f32 {
    let text = items
        .iter()
        .filter(|i| !i.separator)
        .map(|i| label_width(&i.label, false) + label_width(i.shortcut, false))
        .fold(0.0f32, f32::max);
    let columns = CHECK_COLUMN
        + if items.iter().any(MenuItem::has_children) {
            ARROW_COLUMN
        } else {
            0.0
        };
    (PAD_X + columns + text + PAD_X).max(MIN_W)
}

/// Lay a menu out at `origin`, shifting it so the whole panel stays inside the viewport.
pub fn layout_menu(
    items: &[MenuItem],
    origin: (f32, f32),
    viewport: (f32, f32),
    label_width: &mut impl FnMut(&str, bool) -> f32,
) -> MenuGeometry {
    let width = menu_width(items, label_width).min(viewport.0 - VIEWPORT_MARGIN * 2.0);
    let height = menu_height(items).min(viewport.1 - VIEWPORT_MARGIN * 2.0);
    let x = origin
        .0
        .min(viewport.0 - VIEWPORT_MARGIN - width)
        .max(VIEWPORT_MARGIN);
    let y = origin
        .1
        .min(viewport.1 - VIEWPORT_MARGIN - height)
        .max(VIEWPORT_MARGIN);
    let mut rows = Vec::with_capacity(items.len());
    let mut cursor = y + PAD;
    for item in items {
        let h = if item.separator { SEPARATOR_H } else { ROW_H };
        rows.push(Rect::new(x, cursor, width, h));
        cursor += h;
    }
    MenuGeometry {
        panel: Rect::new(x, y, width, height),
        rows,
    }
}

/// Where a submenu opens: beside its parent row, flipped to the left when it would leave the
/// viewport, and never hanging off the bottom.
pub fn submenu_origin(
    parent_row: Rect,
    main: Rect,
    submenu_size: (f32, f32),
    viewport: (f32, f32),
) -> (f32, f32) {
    let fits_right = main.x + main.w + submenu_size.0 <= viewport.0 - VIEWPORT_MARGIN;
    let x = if fits_right {
        main.x + main.w
    } else {
        main.x - submenu_size.0
    };
    let y = parent_row
        .y
        .min(viewport.1 - VIEWPORT_MARGIN - submenu_size.1)
        .max(VIEWPORT_MARGIN);
    (x.max(VIEWPORT_MARGIN), y)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn width(text: &str, bold: bool) -> f32 {
        text.chars().count() as f32 * 13.0 + if bold { 1.0 } else { 0.0 }
    }

    fn measured() -> impl FnMut(&str, bool) -> f32 {
        width
    }

    fn sample() -> Vec<MenuItem> {
        vec![
            MenuItem::check("柔和动效", MenuCommand::ToggleAnimation, true),
            MenuItem::separator(),
            MenuItem::submenu(
                "画布背景",
                vec![MenuItem::item(
                    "选择本地图片",
                    MenuCommand::SelectBackground,
                )],
            ),
            MenuItem::item("设置", MenuCommand::Settings).shortcut("Ctrl+,"),
        ]
    }

    #[test]
    fn menu_rows_fill_the_panel_and_stay_inside_the_viewport() {
        let items = sample();
        let g = layout_menu(&items, (1180.0, 700.0), (1240.0, 760.0), &mut measured());
        assert!(g.panel.x >= 8.0 && g.panel.y >= 8.0);
        assert!(
            g.panel.x + g.panel.w <= 1240.0 - 8.0 + 0.01,
            "{:?}",
            g.panel
        );
        assert!(g.panel.y + g.panel.h <= 760.0 - 8.0 + 0.01, "{:?}", g.panel);
        let first = g.rows[0];
        let last = g.rows.last().unwrap();
        assert_eq!(first.y, g.panel.y + PAD);
        assert!((last.y + last.h - (g.panel.y + g.panel.h - PAD)).abs() < 0.01);
        assert_eq!(g.rows[1].h, SEPARATOR_H);
        assert_eq!(first.h, ROW_H);
        assert!(g.panel.w >= MIN_W);
    }

    #[test]
    fn a_menu_opened_near_the_right_edge_moves_left() {
        let items = sample();
        let g = layout_menu(&items, (1230.0, 40.0), (1240.0, 760.0), &mut measured());
        assert!(g.panel.x + g.panel.w <= 1240.0 - 8.0 + 0.01);
        assert!(
            g.panel.x > 1000.0,
            "menu should stay next to its anchor: {:?}",
            g.panel
        );
    }

    #[test]
    fn submenu_flips_to_the_left_of_a_menu_that_touches_the_right_edge() {
        let main = Rect::new(1000.0, 60.0, 200.0, 120.0);
        let parent = Rect::new(1000.0, 60.0 + PAD + ROW_H + SEPARATOR_H, 200.0, ROW_H);
        let size = (180.0, 90.0);
        let right = submenu_origin(parent, main, size, (1600.0, 760.0));
        assert_eq!(right, (1200.0, parent.y));
        let left = submenu_origin(parent, main, size, (1200.0, 100.0));
        assert_eq!(left, (820.0, VIEWPORT_MARGIN));
    }

    #[test]
    fn only_enabled_command_rows_are_activatable() {
        assert!(MenuItem::item("设置", MenuCommand::Settings).activatable());
        assert!(!MenuItem::item("设置", MenuCommand::Settings)
            .disabled()
            .activatable());
        assert!(!MenuItem::separator().activatable());
        assert!(!MenuItem::submenu("画布背景", vec![]).activatable());
    }

    #[test]
    fn keyboard_steps_through_enabled_rows_and_into_the_submenu() {
        let keys = MenuKeys {
            escape: 1,
            up: 2,
            down: 3,
            left: 4,
            right: 5,
            enter: 6,
        };
        let mut menu = PopupMenu::new(
            vec![
                MenuItem::check("动效", MenuCommand::ToggleAnimation, true),
                MenuItem::separator(),
                MenuItem::item("灰掉的", MenuCommand::Settings).disabled(),
                MenuItem::submenu(
                    "画布背景",
                    vec![MenuItem::item("清除", MenuCommand::ClearBackground)],
                ),
                MenuItem::item("设置", MenuCommand::Settings),
            ],
            (0.0, 0.0),
        );
        assert_eq!(menu.key(&keys, 3), MenuKey::None);
        assert_eq!(menu.hover, Some(0));
        menu.key(&keys, 3);
        assert_eq!(
            menu.hover,
            Some(3),
            "skips the separator and the disabled row"
        );
        menu.key(&keys, 5);
        assert_eq!((menu.sub, menu.sub_hover), (Some(3), Some(0)));
        assert_eq!(
            menu.key(&keys, 6),
            MenuKey::Run(MenuCommand::ClearBackground)
        );
        menu.key(&keys, 4);
        assert_eq!((menu.sub, menu.sub_hover), (None, None));
        assert_eq!(
            menu.key(&keys, 6),
            MenuKey::None,
            "a submenu row is not a command"
        );
        menu.key(&keys, 3);
        assert_eq!(menu.hover, Some(4));
        assert_eq!(menu.key(&keys, 6), MenuKey::Run(MenuCommand::Settings));
        assert_eq!(menu.key(&keys, 1), MenuKey::Close);
    }

    #[test]
    fn hit_testing_uses_painted_geometry_and_skips_disabled_rows() {
        let mut menu = PopupMenu::new(
            vec![
                MenuItem::item("设置", MenuCommand::Settings),
                MenuItem::item("灰", MenuCommand::Exit).disabled(),
            ],
            (10.0, 10.0),
        );
        menu.main = Some(MenuGeometry {
            panel: Rect::new(10.0, 10.0, 200.0, 76.0),
            rows: vec![
                Rect::new(10.0, 16.0, 200.0, 32.0),
                Rect::new(10.0, 48.0, 200.0, 32.0),
            ],
        });
        assert_eq!(menu.hit(20.0, 30.0), Some(MenuHit::Main(0)));
        assert_eq!(
            menu.hit(20.0, 30.0).and_then(|h| menu.command_at(h)),
            Some(MenuCommand::Settings)
        );
        assert_eq!(menu.hit(20.0, 60.0).and_then(|h| menu.command_at(h)), None);
        assert_eq!(menu.hit(400.0, 400.0), None);
    }

    fn two_row_menu() -> PopupMenu {
        let mut menu = PopupMenu::new(
            vec![
                MenuItem::item("设置", MenuCommand::Settings),
                MenuItem::submenu(
                    "画布背景",
                    vec![MenuItem::item("清除", MenuCommand::ClearBackground)],
                ),
            ],
            (0.0, 0.0),
        );
        menu.main = Some(MenuGeometry {
            panel: Rect::new(0.0, 0.0, 200.0, 76.0),
            rows: vec![
                Rect::new(0.0, 6.0, 200.0, 32.0),
                Rect::new(0.0, 38.0, 200.0, 32.0),
            ],
        });
        menu.submenu = Some(MenuGeometry {
            panel: Rect::new(200.0, 38.0, 180.0, 44.0),
            rows: vec![Rect::new(200.0, 44.0, 180.0, 32.0)],
        });
        menu
    }

    #[test]
    fn clicking_opens_a_submenu_runs_a_command_or_closes_outside() {
        let mut menu = two_row_menu();
        assert_eq!(menu.click(50.0, 50.0), MenuClick::Ignore);
        assert_eq!(menu.sub, Some(1));
        assert_eq!(
            menu.click(50.0, 20.0),
            MenuClick::Run(MenuCommand::Settings)
        );
        menu.sub = Some(1);
        assert_eq!(
            menu.click(250.0, 60.0),
            MenuClick::Run(MenuCommand::ClearBackground)
        );
        assert_eq!(menu.click(900.0, 900.0), MenuClick::Outside);
    }

    #[test]
    fn hovering_a_parent_row_opens_its_submenu_and_leaving_closes_it() {
        let mut menu = two_row_menu();
        assert!(menu.hover_at(50.0, 50.0));
        assert_eq!((menu.hover, menu.sub), (Some(1), Some(1)));
        assert!(
            !menu.hover_at(52.0, 50.0),
            "staying on the same row changes nothing"
        );
        assert!(menu.hover_at(50.0, 20.0));
        assert_eq!((menu.hover, menu.sub), (Some(0), None));
    }

    fn grouping_menu(submenu_on_left: bool) -> PopupMenu {
        let mut menu = PopupMenu::new(
            vec![
                MenuItem::check("柔和动效", MenuCommand::ToggleAnimation, true),
                MenuItem::submenu(
                    "分组方式",
                    vec![
                        MenuItem::check(
                            "自分类",
                            MenuCommand::SetGrouping(GroupingMode::Category),
                            true,
                        ),
                        MenuItem::check(
                            "首字母",
                            MenuCommand::SetGrouping(GroupingMode::Initial),
                            false,
                        ),
                    ],
                ),
            ],
            (0.0, 0.0),
        );
        let main = Rect::new(942.0, 46.0, 278.0, 6.0 + 34.0 * 2.0 + 6.0);
        let parent_row = Rect::new(main.x, main.y + 6.0 + 34.0, main.w, 34.0);
        let sub_x = if submenu_on_left {
            main.x - 7.0 - 248.0
        } else {
            main.x + main.w + 7.0
        };
        let sub_panel = Rect::new(sub_x, parent_row.y - 6.0, 248.0, 6.0 + 34.0 * 2.0 + 6.0);
        let sub_rows = vec![
            Rect::new(sub_panel.x, sub_panel.y + 6.0, 248.0, 34.0),
            Rect::new(sub_panel.x, sub_panel.y + 6.0 + 34.0, 248.0, 34.0),
        ];
        menu.main = Some(MenuGeometry {
            panel: main,
            rows: vec![Rect::new(main.x, main.y + 6.0, main.w, 34.0), parent_row],
        });
        menu.submenu = Some(MenuGeometry {
            panel: sub_panel,
            rows: sub_rows,
        });
        menu
    }

    #[test]
    fn crossing_the_gap_keeps_the_grouping_submenu_open_and_its_first_item_clickable() {
        for submenu_on_left in [false, true] {
            let mut menu = grouping_menu(submenu_on_left);
            let main = menu.main.clone().unwrap();
            let parent = main.rows[1];
            let sub = menu.submenu.clone().unwrap();
            let y = parent.y + parent.h * 0.5;
            let start_x = parent.x + parent.w * 0.5;
            let target_x = sub.rows[0].x + sub.rows[0].w * 0.5;
            assert!(menu.hover_at(start_x, y));
            assert_eq!((menu.hover, menu.sub), (Some(1), Some(1)));
            // Chrome inside both panels and the entire bridge gap are part of the open menu.
            let gap_mid_x = if sub.panel.x >= main.panel.x + main.panel.w {
                (main.panel.x + main.panel.w + sub.panel.x) * 0.5
            } else {
                (sub.panel.x + sub.panel.w + main.panel.x) * 0.5
            };
            for (x, y2) in [
                (main.panel.x + 3.0, main.panel.y + 2.0),
                (gap_mid_x, y),
                (sub.panel.x + 1.0, sub.panel.y + 2.0),
            ] {
                menu.hover_at(x, y2);
                assert_eq!(menu.sub, Some(1), "chrome/gap closed submenu at ({x},{y2})");
            }
            menu.hover_at(start_x, y);
            let steps = (target_x - start_x).abs().ceil() as i32;
            for i in 0..=steps {
                let x = start_x + (target_x - start_x) * i as f32 / steps as f32;
                menu.hover_at(x, y);
                assert_eq!(
                    menu.sub,
                    Some(1),
                    "submenu closed mid-crossing at x={x} ({i}/{steps})"
                );
            }
            assert_eq!(menu.sub_hover, Some(0));
            assert_eq!(
                menu.click(target_x, y),
                MenuClick::Run(MenuCommand::SetGrouping(GroupingMode::Category))
            );
            // Another main row switches/closes; leaving the whole region closes as well.
            menu.hover_at(start_x, y);
            assert!(menu.hover_at(main.rows[0].x + 30.0, main.rows[0].y + 17.0));
            assert_eq!((menu.hover, menu.sub), (Some(0), None));
            menu.hover_at(start_x, y);
            menu.hover_at(600.0, 600.0);
            assert_eq!((menu.hover, menu.sub, menu.sub_hover), (None, None, None));
        }
    }
}
