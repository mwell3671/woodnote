/// Colour tokens for the warm-paper / muted-Morandi visual language.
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
    pub canvas_top: Rgb,
    pub canvas_bottom: Rgb,
    pub canvas_glow: Rgb,
    pub paper: Rgb,
    pub paper_soft: Rgb,
    pub panel: Rgb,
    pub panel_alt: Rgb,
    pub ink: Rgb,
    pub ink_soft: Rgb,
    pub muted: Rgb,
    pub faint: Rgb,
    pub border: Rgb,
    pub border_strong: Rgb,
    pub accent: Rgb,
    pub accent_soft: Rgb,
    pub danger: Rgb,
    pub success: Rgb,
    pub shadow: Rgb,
    pub root_fill: Rgb,
    pub root_fill_2: Rgb,
    pub root_text: Rgb,
    pub on_accent: Rgb,
}

pub const WARM: Theme = Theme {
    canvas_top: Rgb::new(250, 244, 232),
    canvas_bottom: Rgb::new(240, 227, 207),
    canvas_glow: Rgb::new(255, 250, 242),
    paper: Rgb::new(255, 253, 248),
    paper_soft: Rgb::new(255, 251, 243),
    panel: Rgb::new(255, 252, 246),
    panel_alt: Rgb::new(245, 238, 227),
    ink: Rgb::new(45, 39, 34),
    ink_soft: Rgb::new(104, 90, 76),
    muted: Rgb::new(121, 105, 90),
    faint: Rgb::new(184, 168, 148),
    border: Rgb::new(231, 216, 194),
    border_strong: Rgb::new(205, 186, 163),
    accent: Rgb::new(168, 91, 69),
    accent_soft: Rgb::new(242, 222, 210),
    danger: Rgb::new(184, 84, 72),
    success: Rgb::new(111, 148, 128),
    shadow: Rgb::new(87, 66, 44),
    root_fill: Rgb::new(47, 41, 36),
    root_fill_2: Rgb::new(70, 59, 49),
    root_text: Rgb::new(255, 248, 236),
    on_accent: Rgb::new(255, 250, 243),
};

/// Eight muted Morandi branch hues, assigned by top-level branch position (stable per folder id).
pub const BRANCHES: [Rgb; 8] = [
    Rgb::new(185, 111, 91),  // terracotta
    Rgb::new(193, 154, 91),  // ochre
    Rgb::new(143, 155, 107), // olive
    Rgb::new(127, 156, 136), // sage
    Rgb::new(95, 148, 145),  // teal
    Rgb::new(120, 151, 179), // dusty blue
    Rgb::new(154, 129, 159), // plum
    Rgb::new(169, 111, 131), // rose
];

impl Theme {
    pub fn branch(&self, idx: usize) -> Rgb {
        BRANCHES[idx % BRANCHES.len()]
    }

    pub fn branch_fill(&self, idx: usize) -> Rgb {
        self.branch(idx).blend(self.paper, 0.78)
    }

    pub fn branch_fill_hover(&self, idx: usize) -> Rgb {
        self.branch(idx).blend(self.paper, 0.68)
    }

    pub fn branch_line(&self, idx: usize) -> Rgb {
        self.branch(idx).blend(self.paper, 0.05)
    }

    pub fn branch_deep(&self, idx: usize) -> Rgb {
        self.branch(idx).darken(0.30)
    }
}

pub const RADIUS_SM: f32 = 8.0;
pub const RADIUS_MD: f32 = 12.0;
pub const RADIUS_LG: f32 = 18.0;
pub const RADIUS_PILL: f32 = 999.0;

pub const FONT_UI: &str = "Microsoft YaHei UI";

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
    fn branch_colors_are_all_distinct() {
        let t = WARM;
        for i in 0..BRANCHES.len() {
            for j in i + 1..BRANCHES.len() {
                assert_ne!(
                    t.branch(i),
                    t.branch(j),
                    "branch colours {i} and {j} collide"
                );
            }
        }
    }
}
