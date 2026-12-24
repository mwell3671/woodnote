//! Create a small fictional ledger for screenshots / UI experiments.
//! Usage: cargo run --example seed_demo -- <empty-data-dir>

use std::path::PathBuf;

use woodnote::catalog::Catalog;
use woodnote::folders::FolderTree;
use woodnote::model::{AppItem, ItemKind};

fn main() {
    let dir = PathBuf::from(
        std::env::args()
            .nth(1)
            .expect("usage: seed_demo <empty-data-dir>"),
    );
    std::fs::create_dir_all(&dir).unwrap();
    let tree = FolderTree::default_tree();
    tree.save(&dir.join("folders.tsv")).unwrap();

    type DemoEntry = (&'static str, &'static str, &'static str);
    type DemoFolder = (&'static str, &'static [DemoEntry]);
    let data: &[DemoFolder] = &[
        (
            "cat01",
            &[
                (
                    "Obsidian",
                    "Markdown 笔记库放在 D 盘；每周日备份到移动硬盘",
                    "应用",
                ),
                ("Notion", "", "商店应用"),
                ("Zotero", "论文文献库；PDF 附件按月归档", "应用"),
                ("Anki", "背单词牌组每天 20 张", "应用"),
                ("LibreOffice", "", "应用"),
                ("Logseq", "日志和项目大纲", "应用"),
                ("Typora", "纯文本写作", "应用"),
            ],
        ),
        (
            "cat02",
            &[
                (
                    "Visual Studio Code",
                    "工作区配置已同步；常用扩展清单在 README",
                    "应用",
                ),
                ("RustRover", "", "应用"),
                ("Git", "", "开发工具"),
                ("DBeaver", "连接配置在密码管理器里另存", "应用"),
                ("Postman", "", "商店应用"),
                ("Neovim", "配置目录跟随 dotfiles 仓库", "应用"),
                ("Docker Desktop", "", "应用"),
                ("JupyterLab", "实验环境使用独立 conda env", "应用"),
            ],
        ),
        (
            "cat03",
            &[
                ("Blender", "建模与渲染；插件在 E 盘", "应用"),
                ("Krita", "", "应用"),
                ("Inkscape", "", "应用"),
                ("GIMP", "", "应用"),
                ("Figma", "", "商店应用"),
                ("Affinity Photo", "", "应用"),
            ],
        ),
        (
            "cat04",
            &[
                ("Firefox", "开发配置单独一份", "应用"),
                ("Thunderbird", "", "应用"),
                ("Discord", "", "应用"),
                ("Slack", "", "商店应用"),
                ("Telegram", "", "应用"),
                ("Zoom", "", "应用"),
            ],
        ),
        (
            "cat05",
            &[
                ("VLC media player", "", "应用"),
                ("Spotify", "", "商店应用"),
                ("OBS Studio", "录制场景一套；虚拟摄像头默认关闭", "应用"),
                ("Audacity", "", "应用"),
                ("Kdenlive", "", "应用"),
                ("MPC-HC", "", "应用"),
            ],
        ),
        (
            "cat06",
            &[
                ("Steam", "游戏库位于 D:\\Games", "游戏平台"),
                ("Epic Games Launcher", "", "游戏平台"),
                ("GOG GALAXY", "", "游戏平台"),
                ("itch.io", "", "应用"),
                ("Hollow Knight", "", "Steam 游戏"),
                ("Hades", "", "Steam 游戏"),
            ],
        ),
        (
            "cat07",
            &[
                ("PowerToys", "FancyZones 布局已导出备份", "应用"),
                ("Everything", "", "应用"),
                ("7-Zip", "", "应用"),
                ("Rufus", "", "应用"),
                ("CrystalDiskInfo", "监控系统盘健康度", "应用"),
                ("HWiNFO64", "", "应用"),
            ],
        ),
        (
            "cat08",
            &[
                ("KeePassXC", "数据库文件离线保存，不放云盘", "应用"),
                ("Bitwarden", "", "商店应用"),
                ("VeraCrypt", "", "应用"),
                ("Malwarebytes", "", "应用"),
            ],
        ),
        (
            "cat09",
            &[
                ("Notepad", "", "系统自带"),
                ("Calculator", "", "系统自带"),
                ("Paint", "", "系统自带"),
                ("Snipping Tool", "", "系统自带"),
                ("Terminal", "", "系统自带"),
            ],
        ),
    ];
    let mut cat = Catalog::new();
    let mut n = 0;
    for (folder, apps) in data {
        for (name, notes, old_kind) in *apps {
            n += 1;
            cat.items.push(AppItem {
                id: format!("demo:{n:04}"),
                kind: match *old_kind {
                    "商店应用" => ItemKind::StoreApp,
                    "Steam 游戏" => ItemKind::Steam,
                    _ => ItemKind::Exe,
                },
                name: (*name).to_string(),
                folder_id: (*folder).to_string(),
                target: if *old_kind == "商店应用" {
                    format!("Example.{}.App", name.replace(' ', ""))
                } else {
                    format!(
                        "C:\\Program Files\\Demo\\{}\\app.exe",
                        name.replace(' ', "")
                    )
                },
                args: String::new(),
                notes: (*notes).to_string(),
                hidden: false,
                pinned: true,
                folder_locked: false,
                status: "normal".into(),
                version: String::new(),
                publisher: String::new(),
                source: "demo seed".into(),
            });
        }
    }
    cat.save(&dir.join("catalog.tsv")).unwrap();
    println!(
        "seeded {} demo apps into {}",
        cat.items.len(),
        dir.display()
    );
}
