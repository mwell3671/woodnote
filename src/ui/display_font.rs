//! 品牌字与固定标题使用的宋体子集。只覆盖 `Display` 里列出的固定文字；
//! 用户的文件夹名、软件名等动态文字一律使用黑体。
use std::sync::OnceLock;

use windows::Win32::Graphics::Gdi::AddFontMemResourceEx;

pub const FONT_FAMILY: &str = "Woodnote Serif";
pub const FONT_DATA: &[u8] = include_bytes!("../../assets/fonts/woodnote-serif.ttf");
#[cfg(test)]
const COVERED: &str = include_str!("../../assets/fonts/display_chars.txt");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Display {
    Brand,
    Seal,
    Root,
    RootLabel,
    OutlineHeading,
    Settings,
    Close,
    ResetLayout,
    LocalExport,
    LocalRead,
    LocalOverwrite,
    LocalMissing,
    LocalOpenFailed,
    LocalReadFailed,
    LocalCheckFailed,
    Update,
    DeleteFolder,
    EmptySearch,
}

impl Display {
    pub const ALL: [Display; 18] = [
        Display::Brand,
        Display::Seal,
        Display::Root,
        Display::RootLabel,
        Display::OutlineHeading,
        Display::Settings,
        Display::Close,
        Display::ResetLayout,
        Display::LocalExport,
        Display::LocalRead,
        Display::LocalOverwrite,
        Display::LocalMissing,
        Display::LocalOpenFailed,
        Display::LocalReadFailed,
        Display::LocalCheckFailed,
        Display::Update,
        Display::DeleteFolder,
        Display::EmptySearch,
    ];

    pub fn text(self) -> &'static str {
        match self {
            Display::Brand => "木笺",
            Display::Seal => "笺",
            Display::Root => "木笺",
            Display::RootLabel => "全部软件",
            Display::OutlineHeading => "文件夹",
            Display::Settings => "设置",
            Display::Close => "关闭木笺？",
            Display::ResetLayout => "重置当前布局？",
            Display::LocalExport => "本地分类导出结果",
            Display::LocalRead => "本地分类读取结果",
            Display::LocalOverwrite => "覆盖外部未读改动？",
            Display::LocalMissing => "还没有本地分类文件夹",
            Display::LocalOpenFailed => "无法打开本地分类文件夹",
            Display::LocalReadFailed => "无法读取本地分类",
            Display::LocalCheckFailed => "无法检查外部改动",
            Display::Update => "木笺自动更新",
            Display::DeleteFolder => "删除文件夹",
            Display::EmptySearch => "没有找到匹配的软件",
        }
    }
}

static REGISTERED: OnceLock<bool> = OnceLock::new();

/// 把内嵌的宋体子集注册为当前进程的私有字体，重复调用只注册一次。
pub fn register() -> bool {
    *REGISTERED.get_or_init(|| {
        let count: u32 = 0;
        let handle = unsafe {
            AddFontMemResourceEx(
                FONT_DATA.as_ptr() as *const std::ffi::c_void,
                FONT_DATA.len() as u32,
                None,
                &count,
            )
        };
        !handle.is_invalid() && count > 0
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_display_string_is_covered_by_the_embedded_subset() {
        for display in Display::ALL {
            for ch in display.text().chars() {
                assert!(
                    COVERED.contains(ch),
                    "{} is missing from the display font subset ({display:?})",
                    ch
                );
            }
        }
        assert_eq!(
            &FONT_DATA[..4],
            &[0, 1, 0, 0],
            "subset must be a TrueType font"
        );
    }

    #[test]
    fn subset_registers_as_a_private_process_font() {
        assert!(
            register(),
            "AddFontMemResourceEx rejected the embedded subset"
        );
    }
}
