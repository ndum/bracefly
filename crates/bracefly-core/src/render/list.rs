//! The fonts of a window by their numbers: that of the interface, the one that the
//! text is set in, that of the terminals, the cuts of all of them, and those for
//! what they lack. A platform layer loads a font and measures it; which one is for
//! what is found here.

use std::ops::{Index, IndexMut};

use super::Face;
use crate::fonts::{CODE_FONT, DesignMetrics, Widths, rank_for_signs};
use crate::frame::{Family, FontMetrics, FontUse, TextFont};
use crate::ui::Style;

/// How many fonts are looked at for the signs of prompts: the first one has them all
/// but for a few.
const MOST_FOR_SIGNS: usize = 4;

/// A font that a platform layer has loaded.
pub trait LoadedFont: Sized {
    /// Whether it is the same font as `other`.
    fn is_same(&self, other: &Self) -> bool;

    /// Its measures. Only those of a font of the text have an advance.
    fn design(&self) -> &DesignMetrics;

    /// Gives it other measures.
    fn set_design(&mut self, design: DesignMetrics);

    /// The glyph for `character`, or the one for what the font lacks, which is
    /// zero, and how far it reaches, in em.
    fn glyph(&self, character: char) -> (u16, f32);

    /// The cut of it that `font` asks for, bold, slanted or both; `None` where the
    /// system has none.
    fn cut(&self, font: FontUse) -> Option<Self>;

    /// Its measures as a font of a text; `None` when its characters have
    /// different widths.
    fn of_one_width(&self) -> Option<DesignMetrics> {
        self.design()
            .with_one_width(|character| match self.glyph(character) {
                (0, _) => None,
                (_, advance) => Some(advance),
            })
    }
}

/// Those fonts.
#[derive(Debug)]
pub struct FontList<L> {
    /// By their numbers.
    loaded: Vec<L>,
    interface: Face,
    /// The widths of its letters; none while that is the font of the text.
    widths: Option<&'static Widths>,
    /// The font of the text and of the terminals while the settings name none that
    /// counts.
    usual: Face,
    /// The font of the text and that of the terminals, each with whether it is the one
    /// that the settings name.
    text: (Face, TextFont),
    terminal: (Face, TextFont),
    /// The cuts of all of them that a frame has shown, by [`FontUse::number`].
    cuts: [Option<Face>; FontUse::COUNT],
    /// The fonts with the signs of prompts, once a frame has shown one of those.
    signs: Option<Signs>,
}

/// The installed fonts that are made for the signs of prompts.
#[derive(Debug)]
struct Signs {
    /// Those that a sign has opened, the best one first.
    opened: Vec<Face>,
    /// The names of the others, the best one last.
    others: Vec<String>,
}

impl<L> Index<Face> for FontList<L> {
    type Output = L;

    fn index(&self, face: Face) -> &L {
        &self.loaded[usize::from(face.0)]
    }
}

impl<L> IndexMut<Face> for FontList<L> {
    fn index_mut(&mut self, face: Face) -> &mut L {
        &mut self.loaded[usize::from(face.0)]
    }
}

impl<L: LoadedFont> FontList<L> {
    /// A list in which everything shows in `usual`: the text until
    /// [`choose`](Self::choose) names another font, and the interface until
    /// [`set_interface`](Self::set_interface).
    pub fn new(usual: L) -> Self {
        let first = Face::default();
        Self {
            loaded: vec![usual],
            interface: first,
            widths: None,
            usual: first,
            text: (first, TextFont::Chosen),
            terminal: (first, TextFont::Chosen),
            cuts: [None; FontUse::COUNT],
            signs: None,
        }
    }

    /// Has the interface show in `font`, whose letters are as wide as `widths` says.
    pub fn set_interface(&mut self, font: L, widths: &'static Widths) {
        if let Some(face) = self.load(font) {
            (self.interface, self.widths) = (face, Some(widths));
        }
    }

    /// The number of the font that `is_it` knows, if one is there.
    pub fn find(&self, is_it: impl Fn(&L) -> bool) -> Option<Face> {
        let known = self.loaded.iter().position(is_it)?;
        u16::try_from(known).ok().map(Face)
    }

    /// The number of `font`, which it gets when it shows for the first time.
    pub fn load(&mut self, font: L) -> Option<Face> {
        let known = self.find(|known| known.is_same(&font));
        known.or_else(|| {
            let face = u16::try_from(self.loaded.len()).ok()?;
            self.loaded.push(font);
            Some(Face(face))
        })
    }

    /// Sets the text and the terminals in the fonts of the families that `style` names,
    /// when `find` has them and they have one width for all characters, and otherwise
    /// in the one that they have without a choice, which the name of the usual font
    /// means as well.
    pub fn choose(&mut self, style: &Style, find: impl Fn(&str) -> Option<L>) {
        self.text = self.chosen(&style.font, &find);
        self.terminal = if style.terminal_font == style.font {
            self.text
        } else {
            self.chosen(&style.terminal_font, &find)
        };
        self.cuts = [None; FontUse::COUNT];
        // Whoever chooses a font may have installed one before.
        self.signs = None;
    }

    /// The font of the family `name`, or the usual one and why it is not that.
    fn chosen(&mut self, name: &str, find: impl Fn(&str) -> Option<L>) -> (Face, TextFont) {
        if name.eq_ignore_ascii_case(CODE_FONT) {
            return (self.usual, TextFont::Chosen);
        }
        match self.installed(find(name)) {
            Ok(face) => (face, TextFont::Chosen),
            Err(reason) => (self.usual, reason),
        }
    }

    /// The number of `font` as one of the text, or why the text cannot show in it.
    fn installed(&mut self, font: Option<L>) -> Result<Face, TextFont> {
        let face = font.and_then(|font| self.load(font));
        let face = face.ok_or(TextFont::Missing)?;
        let design = self[face].of_one_width().ok_or(TextFont::Uneven)?;
        self[face].set_design(design);
        Ok(face)
    }

    /// The font for `font`. One without the cut that is asked for stands for it.
    pub fn face(&mut self, font: FontUse) -> Face {
        let plain = match font.family {
            Family::Interface => self.interface,
            Family::Text => self.text.0,
            Family::Terminal => self.terminal.0,
        };
        if !(font.is_bold || font.is_italic) {
            return plain;
        }
        if let Some(face) = self.cuts[font.number()] {
            return face;
        }
        let cut = self[plain].cut(font).and_then(|cut| self.load(cut));
        *self.cuts[font.number()].insert(cut.unwrap_or(plain))
    }

    /// The font for `character`, a sign that only some fonts have and each of them where
    /// it wants: one of the families `names` that is made for such signs and has it. A
    /// prompt can show them in every line, and most editors never do, so `names` is asked
    /// for the first one, and `find` opens a font when no other has the sign.
    pub fn for_sign(
        &mut self,
        character: char,
        names: impl FnOnce() -> Vec<String>,
        find: impl Fn(&str) -> Option<L>,
    ) -> Option<Face> {
        let mut signs = self.signs.take().unwrap_or_else(|| Signs::among(names()));
        let has = |list: &Self, face: Face| list[face].glyph(character).0 != 0;
        let mut opened = signs.opened.iter().copied();
        let mut found = opened.find(|face| has(self, *face));
        while found.is_none()
            && let Some(name) = signs.others.pop()
        {
            if let Some(face) = find(&name).and_then(|font| self.load(font)) {
                signs.opened.push(face);
                found = Some(face).filter(|face| has(self, *face));
            }
        }
        self.signs = Some(signs);
        found
    }

    /// What became of the font chosen last for the text, and of that for the terminals.
    #[must_use]
    pub const fn chosen_fonts(&self) -> [TextFont; 2] {
        [self.text.1, self.terminal.1]
    }

    /// The measures of the font of the interface, of that of the text and of that of the
    /// terminals in `style`, for a window of `scale`.
    #[must_use]
    pub fn metrics(&self, style: &Style, scale: f32) -> [FontMetrics; 3] {
        let design = |face: Face| self[face].design();
        [
            design(self.interface).of_interface(style, scale, self.widths),
            design(self.text.0).of_text(style, scale),
            design(self.terminal.0).of_terminal(style, scale),
        ]
    }
}

impl Signs {
    /// Those of the families `names` that are made for signs.
    fn among(names: Vec<String>) -> Self {
        let ranked = names.into_iter();
        let ranked = ranked.filter_map(|name| Some((rank_for_signs(&name)?, name)));
        let mut ranked: Vec<(u8, String)> = ranked.collect();
        ranked.sort_unstable();
        ranked.truncate(MOST_FOR_SIGNS);
        Self {
            opened: Vec::new(),
            others: ranked.into_iter().rev().map(|(_, name)| name).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::sync::Arc;

    use super::{FontList, LoadedFont};
    use crate::fonts::DesignMetrics;
    use crate::frame::{Family, FontUse, TextFont};
    use crate::render::Face;
    use crate::testing::uneven;
    use crate::ui::Style;

    /// A font by its name, whose letters are as wide as `wide` says of each, and which
    /// lacks those without a width.
    #[derive(Clone, Debug)]
    struct Font {
        name: &'static str,
        design: DesignMetrics,
        wide: fn(char) -> f32,
        /// The names of its cuts, by what is asked for.
        cuts: fn(FontUse) -> Option<&'static str>,
    }

    fn font(name: &'static str, wide: fn(char) -> f32) -> Font {
        let design = DesignMetrics {
            units_per_em: 10.0,
            ascent: 8.0,
            descent: 2.0,
            advance: 0.0,
        };
        Font {
            name,
            design,
            wide,
            cuts: |_| None,
        }
    }

    impl LoadedFont for Font {
        fn is_same(&self, other: &Self) -> bool {
            self.name == other.name
        }
        fn design(&self) -> &DesignMetrics {
            &self.design
        }
        fn set_design(&mut self, design: DesignMetrics) {
            self.design = design;
        }
        fn glyph(&self, character: char) -> (u16, f32) {
            let wide = (self.wide)(character);
            (u16::from(wide > 0.0), wide)
        }
        fn cut(&self, font: FontUse) -> Option<Self> {
            let name = (self.cuts)(font)?;
            Some(Self {
                name,
                ..self.clone()
            })
        }
    }

    /// The usual font of the text, and one for the interface with a bold cut.
    fn list() -> FontList<Font> {
        let mut usual = font("usual", |_| 0.5);
        usual.design.advance = 5.0;
        usual.cuts = |font| (!font.is_italic).then_some("usual bold");
        let mut fonts = FontList::new(usual);
        let own = font("own", |character| if character == 'i' { 0.2 } else { 0.7 });
        let cuts = |font: FontUse| match (font.is_bold, font.is_italic) {
            (true, false) => Some("own bold"),
            (false, _) => Some("own slanted"),
            (true, true) => None,
        };
        fonts.set_interface(Font { cuts, ..own }, uneven());
        fonts
    }

    /// A look with the text in the font `text` and the terminals in `terminal`.
    fn style(text: &str, terminal: &str) -> Style {
        Style {
            font: Arc::from(text),
            terminal_font: Arc::from(terminal),
            terminal_font_size: 20.0,
            ..Style::default()
        }
    }

    #[test]
    fn the_text_shows_in_the_chosen_font_when_that_fits() {
        let mut fonts = list();
        let shown = |fonts: &mut FontList<Font>| {
            let face = fonts.face(FontUse::TEXT);
            (fonts[face].name, fonts.chosen_fonts()[0])
        };
        assert_eq!(shown(&mut fonts), ("usual", TextFont::Chosen));
        let find = |name: &str| match name {
            "narrow" => Some(font("narrow", |_| 0.4)),
            "own" => Some(font(
                "own",
                |character| if character == 'i' { 0.2 } else { 0.7 },
            )),
            _ => None,
        };
        fonts.choose(&style("narrow", "narrow"), find);
        assert_eq!(shown(&mut fonts), ("narrow", TextFont::Chosen));
        let [interface, text, _] = fonts.metrics(&Style::default(), 2.0);
        assert!((text.cell_width - 0.4 * text.size).abs() < 1e-4);
        assert!(interface.widths.is_some() && text.widths.is_none());
        for (name, reason) in [("own", TextFont::Uneven), ("none", TextFont::Missing)] {
            fonts.choose(&style(name, "narrow"), find);
            assert_eq!(shown(&mut fonts), ("usual", reason), "{name}");
        }
        // The name of the usual one needs nobody to find it.
        let usual = style("cascadia CODE", "Cascadia Code");
        fonts.choose(&usual, |_| unreachable!("it is there"));
        assert_eq!(shown(&mut fonts), ("usual", TextFont::Chosen));
        assert_eq!(fonts.loaded.len(), 3);
    }

    #[test]
    fn a_terminal_can_show_in_another_font_and_size_than_the_text() {
        let mut fonts = list();
        let find = |name: &str| match name {
            "narrow" => Some(font("narrow", |_| 0.4)),
            "wide" => Some(font("wide", |_| 0.6)),
            _ => None,
        };
        let shown = |fonts: &mut FontList<Font>| {
            let faces = [FontUse::TEXT, FontUse::TERMINAL].map(|font| fonts.face(font));
            (faces.map(|face| fonts[face].name), fonts.chosen_fonts())
        };
        let (good, bad) = (TextFont::Chosen, TextFont::Missing);
        for (text, terminal, expected) in [
            ("narrow", "wide", (["narrow", "wide"], [good, good])),
            ("wide", "wide", (["wide", "wide"], [good, good])),
            ("narrow", "none", (["narrow", "usual"], [good, bad])),
            ("none", "narrow", (["usual", "narrow"], [bad, good])),
            ("none", "none", (["usual", "usual"], [bad, bad])),
        ] {
            fonts.choose(&style(text, terminal), find);
            assert_eq!(shown(&mut fonts), expected, "{text} {terminal}");
        }
        let both = style("narrow", "wide");
        fonts.choose(&both, find);
        let [_, text, terminal] = fonts.metrics(&both, 2.0);
        assert_eq!((text.size, terminal.size), (28.0, 40.0));
        assert!((terminal.cell_width - 24.0).abs() < 1e-4);
        // The letters of this font need no more than its size.
        assert_eq!(terminal.line_height, 48.0);
    }

    #[test]
    fn the_signs_of_prompts_come_from_the_best_font_that_is_made_for_them() {
        const BRANCH: char = '\u{E0A0}';
        const RARE: char = '\u{F500}';
        const NOWHERE: char = '\u{F8FE}';
        let few = |sign: char| if sign == BRANCH { 0.6 } else { 0.0 };
        let more = |sign: char| if sign == RARE { 0.6 } else { 0.0 };
        let mut fonts = list();
        let names = || {
            let names = [
                "Other",
                "B Nerd Font Mono",
                "Z NF",
                "A NF",
                "Gone NF",
                "C PL",
                "D PL",
            ];
            names.map(str::to_owned).to_vec()
        };
        let opened = RefCell::new(Vec::new());
        let find = |name: &str| {
            opened.borrow_mut().push(name.to_owned());
            match name {
                "A NF" => Some(font("A NF", few)),
                "Z NF" => Some(font("Z NF", few)),
                "B Nerd Font Mono" => Some(font("B Nerd Font Mono", more)),
                _ => None,
            }
        };
        let mut name = |sign: char| {
            let face = fonts.for_sign(sign, names, find)?;
            Some(fonts[face].name)
        };
        // Of two that are as good the first one by its name, and no other is opened.
        assert_eq!(name(BRANCH), Some("A NF"));
        assert_eq!(*opened.borrow(), ["A NF"]);
        // What that one lacks is looked for in the next ones, of which one is gone.
        assert_eq!(name(RARE), Some("B Nerd Font Mono"));
        let all = ["A NF", "Gone NF", "Z NF", "B Nerd Font Mono"];
        assert_eq!(*opened.borrow(), all);
        assert_eq!(name(NOWHERE), None);
        assert_eq!(name(BRANCH), Some("A NF"));
        // More than four are not looked at, and none is opened twice.
        assert_eq!(*opened.borrow(), all);
        // After a choice they are looked for anew.
        fonts.choose(&style("usual", "usual"), |_| None);
        assert!(fonts.for_sign(BRANCH, Vec::new, find).is_none());
        assert!(fonts.for_sign(BRANCH, names, find).is_none());
        fonts.choose(&style("usual", "usual"), |_| None);
        assert!(fonts.for_sign(BRANCH, names, find).is_some());
    }

    #[test]
    fn each_cut_is_loaded_once_and_the_font_itself_stands_for_one_that_lacks() {
        let mut fonts = list();
        let slanted = FontUse {
            is_italic: true,
            ..FontUse::INTERFACE
        };
        let both = FontUse {
            is_bold: true,
            ..slanted
        };
        let text = FontUse {
            family: Family::Text,
            ..slanted
        };
        let mut name = |font: FontUse| {
            let face = fonts.face(font);
            assert_eq!(fonts.face(font), face);
            fonts[face].name
        };
        assert_eq!(name(FontUse::INTERFACE), "own");
        assert_eq!(name(FontUse::HEADING), "own bold");
        assert_eq!(name(slanted), "own slanted");
        assert_eq!(name(both), "own");
        assert_eq!(name(FontUse::STRONG), "usual bold");
        assert_eq!(name(text), "usual");
        assert_eq!(fonts.loaded.len(), 5);
        // Another font has cuts of its own.
        let narrow = |_: &str| Some(font("narrow", |_| 0.4));
        fonts.choose(&style("narrow", "narrow"), narrow);
        let face = fonts.face(FontUse::STRONG);
        assert_eq!(fonts[face].name, "narrow");
        assert_ne!(face, Face(0));
    }
}
