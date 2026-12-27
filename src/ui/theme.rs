//! 木笺设计规范的 token。概念取自名字：木（木案）、笺（纸笺与栏线）、墨（文字与连线）、
//! 朱（印章与状态）。数值的依据和用法见 `docs/DESIGN_SYSTEM.md`。

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self(r, g, b)
    }

    pub fn argb(self, alpha: u8) -> u32 {
        ((alpha as u32) << 24) | ((self.0 as u32) << 16) | ((self.1 as u32) << 8) | self.2 as u32
    }

    pub fn opaque(self) -> u32 {
        self.argb(255)
    }

    pub fn blend(self, other: Rgb, t: f32) -> Rgb {
        let t = t.clamp(0.0, 1.0);
        let f = |a: u8, b: u8| -> u8 {
            (a as f32 + (b as f32 - a as f32) * t)
                .round()
                .clamp(0.0, 255.0) as u8
        };
        Rgb(f(self.0, other.0), f(self.1, other.1), f(self.2, other.2))
    }

    pub fn lighten(self, t: f32) -> Rgb {
        self.blend(Rgb::new(255, 255, 255), t)
    }

    pub fn darken(self, t: f32) -> Rgb {
        self.blend(Rgb::new(0, 0, 0), t)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Theme {
    /// 木案：画布底色与木纹。
    pub desk_top: Rgb,
    pub desk_bottom: Rgb,
    pub desk_light: Rgb,
    pub desk_grain: Rgb,
    /// 纸：笺纸、顶栏、面板，以及内嵌的凹槽。
    pub paper: Rgb,
    pub paper_hi: Rgb,
    pub paper_lo: Rgb,
    /// 墨：正文、次级、辅助、仅禁用。
    pub ink: Rgb,
    pub ink_2: Rgb,
    pub ink_3: Rgb,
    pub ink_4: Rgb,
    /// 线：发丝描边与分隔线。
    pub hairline: Rgb,
    pub rule: Rgb,
    /// 朱砂：印章、选中态、落点、朱丝栏。
    pub cinnabar: Rgb,
    pub cinnabar_hi: Rgb,
    pub cinnabar_lo: Rgb,
    pub cinnabar_tint: Rgb,
    /// 胭脂：只用于破坏性操作。
    pub rouge: Rgb,
    /// 石绿：只用于极少数成功状态。
    pub success: Rgb,
    pub shadow: Rgb,
    /// 墨印：根节点与主按钮的底色。
    pub seal: Rgb,
    pub seal_hi: Rgb,
    /// 墨印、朱砂、胭脂等深色底上的文字。
    pub inverse: Rgb,
}

pub const WARM: Theme = Theme {
    desk_top: Rgb::new(223, 209, 187),
    desk_bottom: Rgb::new(205, 188, 160),
    desk_light: Rgb::new(246, 240, 230),
    desk_grain: Rgb::new(104, 82, 56),
    paper: Rgb::new(251, 249, 244),
    paper_hi: Rgb::new(255, 255, 255),
    paper_lo: Rgb::new(241, 236, 225),
    ink: Rgb::new(28, 25, 22),
    ink_2: Rgb::new(69, 62, 54),
    ink_3: Rgb::new(110, 102, 90),
    ink_4: Rgb::new(154, 145, 132),
    hairline: Rgb::new(218, 210, 195),
    rule: Rgb::new(201, 191, 172),
    cinnabar: Rgb::new(178, 48, 38),
    cinnabar_hi: Rgb::new(196, 66, 52),
    cinnabar_lo: Rgb::new(150, 38, 30),
    cinnabar_tint: Rgb::new(247, 228, 222),
    rouge: Rgb::new(140, 35, 56),
    success: Rgb::new(63, 125, 106),
    shadow: Rgb::new(28, 25, 22),
    seal: Rgb::new(33, 28, 24),
    seal_hi: Rgb::new(54, 46, 40),
    inverse: Rgb::new(251, 249, 244),
};

/// 八种传统颜料，按一级分支的位置分配。朱砂留给品牌与选中态，不进分类色。
pub const BRANCHES: [Rgb; 8] = [
    Rgb::new(162, 90, 46),  // 赭石
    Rgb::new(179, 134, 42), // 藤黄
    Rgb::new(112, 126, 60), // 汁绿
    Rgb::new(63, 125, 106), // 石绿
    Rgb::new(58, 118, 160), // 石青
    Rgb::new(54, 64, 102),  // 黛蓝
    Rgb::new(115, 64, 107), // 紫檀
    Rgb::new(163, 54, 86),  // 胭脂
];

pub const PIGMENT_NAMES: [&str; 8] = [
    "赭石", "藤黄", "汁绿", "石绿", "石青", "黛蓝", "紫檀", "胭脂",
];

/// 样稿里的深色颜料，用于枝线、数字和箭头。前八色对应八个一级分类；
/// 第九、第十个位置沿用赭石与藤黄的深色，保持十列语义色的节奏。
pub const BRANCH_DEEP: [Rgb; 10] = [
    Rgb::new(124, 67, 33), // 赭石深
    Rgb::new(135, 99, 29), // 藤黄深
    Rgb::new(85, 97, 45),  // 汁绿深
    Rgb::new(47, 98, 81),  // 石绿深
    Rgb::new(46, 88, 120), // 石青深
    Rgb::new(41, 52, 84),  // 黛蓝深
    Rgb::new(90, 51, 83),  // 紫檀深
    Rgb::new(124, 42, 68), // 胭脂深
    Rgb::new(124, 67, 33),
    Rgb::new(135, 99, 29),
];

impl Theme {
    pub fn branch(&self, idx: usize) -> Rgb {
        BRANCHES[idx % BRANCHES.len()]
    }

    /// 笺纸本体永远是纸色；颜料只出现在色条、圆点和连线上。
    pub fn branch_fill(&self, _idx: usize) -> Rgb {
        self.paper
    }

    pub fn branch_fill_hover(&self, _idx: usize) -> Rgb {
        self.paper_hi
    }

    pub fn branch_line(&self, idx: usize) -> Rgb {
        self.branch_deep(idx)
    }

    pub fn branch_deep(&self, idx: usize) -> Rgb {
        BRANCH_DEEP[idx % BRANCH_DEEP.len()]
    }
}

pub mod radius {
    pub const CARD: f32 = 4.0;
    pub const FOLDER: f32 = 6.0;
    pub const CONTROL: f32 = 6.0;
    pub const MENU: f32 = 8.0;
    pub const PANEL: f32 = 10.0;
}

pub const FONT_UI: &str = "Microsoft YaHei UI";
pub const FONT_DISPLAY: &str = "Woodnote Serif";

/// 黑体阶梯。信息文字不小于 12。
pub mod type_scale {
    pub const CAPTION: f32 = 12.0;
    pub const BODY: f32 = 13.0;
    pub const TITLE: f32 = 15.0;
    pub const HEADLINE: f32 = 17.0;
}

/// 宋体阶梯，只用于固定的品牌字与标题。
pub mod display_scale {
    pub const SMALL: f32 = 14.0;
    pub const MEDIUM: f32 = 18.0;
    pub const LARGE: f32 = 22.0;
}

fn linear(channel: u8) -> f32 {
    let c = channel as f32 / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

pub fn relative_luminance(c: Rgb) -> f32 {
    0.2126 * linear(c.0) + 0.7152 * linear(c.1) + 0.0722 * linear(c.2)
}

/// WCAG 对比度。
pub fn contrast(a: Rgb, b: Rgb) -> f32 {
    let (la, lb) = (relative_luminance(a), relative_luminance(b));
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// sRGB 转 CIE L*a*b*（D65），用于判断颜料之间能否区分。
pub fn lab(c: Rgb) -> (f32, f32, f32) {
    let r = linear(c.0);
    let g = linear(c.1);
    let b = linear(c.2);
    let f = |t: f32| -> f32 {
        if t > 0.008856 {
            t.cbrt()
        } else {
            7.787 * t + 16.0 / 116.0
        }
    };
    let x = f((0.4124 * r + 0.3576 * g + 0.1805 * b) / 0.95047);
    let y = f(0.2126 * r + 0.7152 * g + 0.0722 * b);
    let z = f((0.0193 * r + 0.1192 * g + 0.9505 * b) / 1.08883);
    (116.0 * y - 16.0, 500.0 * (x - y), 200.0 * (y - z))
}

pub fn delta_e(a: Rgb, b: Rgb) -> f32 {
    let pa = lab(a);
    let pb = lab(b);
    ((pa.0 - pb.0).powi(2) + (pa.1 - pb.1).powi(2) + (pa.2 - pb.2).powi(2)).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn argb_layout_and_blend_are_stable() {
        let c = Rgb::new(0x12, 0x34, 0x56);
        assert_eq!(c.opaque(), 0xFF123456);
        assert_eq!(c.argb(0x80), 0x80123456);
        let mid = Rgb::new(0, 100, 200).blend(Rgb::new(100, 100, 100), 0.5);
        assert_eq!(mid, Rgb::new(50, 100, 150));
        assert_eq!(BRANCHES.len(), 8);
    }

    #[test]
    fn text_on_paper_is_readable_and_auxiliary_text_is_not_washed_out() {
        let t = WARM;
        for (name, color, min) in [
            ("ink", t.ink, 7.0),
            ("ink_2", t.ink_2, 7.0),
            ("ink_3", t.ink_3, 4.5),
            ("cinnabar", t.cinnabar, 4.5),
            ("rouge", t.rouge, 4.5),
        ] {
            let ratio = contrast(color, t.paper);
            assert!(ratio >= min, "{name} on paper {ratio:.2} < {min}");
        }
        let disabled = contrast(t.ink_4, t.paper);
        assert!(
            (2.4..=3.4).contains(&disabled),
            "ink_4 is for disabled states only: {disabled:.2}"
        );
    }

    #[test]
    fn inverse_text_stays_legible_on_every_dark_fill() {
        let t = WARM;
        for (name, fill, min) in [
            ("seal", t.seal, 7.0),
            ("ink", t.ink, 7.0),
            ("cinnabar", t.cinnabar, 4.5),
            ("rouge", t.rouge, 4.5),
        ] {
            let ratio = contrast(t.inverse, fill);
            assert!(ratio >= min, "inverse on {name} {ratio:.2} < {min}");
        }
    }

    #[test]
    fn paper_slips_separate_from_the_desk_without_turning_dark() {
        let ratio = contrast(WARM.paper, WARM.desk_bottom);
        assert!((1.25..=1.9).contains(&ratio), "paper on desk {ratio:.2}");
    }

    #[test]
    fn pigments_are_distinct_including_for_red_green_confusion() {
        for i in 0..BRANCHES.len() {
            for j in i + 1..BRANCHES.len() {
                let (a, b) = (BRANCHES[i], BRANCHES[j]);
                let de = delta_e(a, b);
                assert!(
                    de >= 12.0,
                    "{} vs {}: dE {de:.1}",
                    PIGMENT_NAMES[i],
                    PIGMENT_NAMES[j]
                );
                let lightness_gap = (lab(a).0 - lab(b).0).abs();
                if lightness_gap < 8.0 {
                    assert!(
                        de >= 22.0,
                        "{} vs {} differ too little: dE {de:.1}",
                        PIGMENT_NAMES[i],
                        PIGMENT_NAMES[j]
                    );
                }
            }
        }
    }

    #[test]
    fn cinnabar_is_not_mistaken_for_a_category_pigment() {
        for (i, pigment) in BRANCHES.iter().enumerate() {
            let de = delta_e(WARM.cinnabar, *pigment);
            let lightness_gap = (lab(WARM.cinnabar).0 - lab(*pigment).0).abs();
            assert!(
                de >= 14.0 || lightness_gap >= 10.0,
                "cinnabar vs {} too close: dE {de:.1}",
                PIGMENT_NAMES[i]
            );
        }
    }
}
