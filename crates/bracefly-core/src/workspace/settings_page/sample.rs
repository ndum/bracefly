//! What shows on the page of the settings of what they do. Lines of code have the
//! font of the text, its size, the height of its lines and its ligatures, and are
//! coloured as in a file. The lines of a shell have the font, the size and the
//! colours of the terminals.

use super::Target;
use crate::frame::{Color, FontUse, Layer, Rect, Viewport};
use crate::lang::Language;
use crate::lex::{self, State, Token};
use crate::scroll::count;
use crate::theme::TokenKind;
use crate::theme::schemes::Scheme;
use crate::workspace::sheet::Sheet;
use crate::workspace::{label, terminals};

/// Signs that some fonts draw alike or not at all, and signs that can join.
const TEXT: [&str; 4] = [
    "// 0O 1lI| 5S 8B {} [] () äöü ÄÖÜ éèà ß €",
    "fn fits(width: u32, name: &str) -> bool {",
    "    width >= 10 && name != \"Zürich\" // => true",
    "}",
];
/// A prompt with a folder and a branch, what a program answers, and the sixteen
/// colours; the line below without what only colours it.
const SHELL: [&str; 4] = [
    "\x1B[44;30m ~/bracefly \x1B[42;34m\u{E0B0}\x1B[30m main \x1B[0;32m\u{E0B0}\x1B[0m git status \
     --short",
    "\x1B[32mA\x1B[0m  src/look.rs",
    "\x1B[31m M\x1B[0m src/main.rs",
    "\x1B[30m██\x1B[31m██\x1B[32m██\x1B[33m██\x1B[34m██\x1B[35m██\x1B[36m██\x1B[37m██\
     \x1B[90m██\x1B[91m██\x1B[92m██\x1B[93m██\x1B[94m██\x1B[95m██\x1B[96m██\x1B[97m██",
];
const SAID: &str = "~/bracefly main git status --short\nA  src/look.rs\n M src/main.rs";
/// The most that the lines take, in pixels at 100 %.
const MOST: f32 = 330.0;
/// The room beside the lines, above and below them.
const BESIDE: f32 = 16.0;
const ABOVE: f32 = 12.0;
const BELOW: f32 = 14.0;
/// The radius of the corners that lie inside those of the card.
const CORNER: f32 = 10.0;

/// How many of `all` lines of the height `line` show, which are fewer with a very large
/// text; `unit` is a pixel of the measures.
fn lines(all: usize, line: f32, unit: f32) -> usize {
    count(MOST * unit / line).clamp(1, all)
}

/// How high `all` lines are with the room around them.
fn height_of(all: usize, line: f32, unit: f32) -> f32 {
    #[expect(clippy::cast_precision_loss, reason = "a few lines")]
    let text = lines(all, line, unit) as f32 * line;
    text + ((ABOVE + BELOW) * unit).round()
}

/// How high the lines of code are.
pub(super) fn height(viewport: &Viewport, unit: f32) -> f32 {
    height_of(TEXT.len(), viewport.text.line_height, unit)
}

/// How high the lines of the shell are.
pub(super) fn shell_height(viewport: &Viewport, unit: f32) -> f32 {
    height_of(SHELL.len(), viewport.terminal.line_height, unit)
}

/// Fills `area`, the first or the last row of a card, with `color`; returns what that
/// fills.
fn fill(sheet: &mut Sheet<'_, Target>, area: Rect, color: Color, is_first: bool) -> Rect {
    let thin = sheet.thin();
    let ground = Rect {
        x: area.x + thin,
        width: area.width - 2.0 * thin,
        ..area
    };
    // Only the corners in those of the card are round.
    let half = (ground.height / 2.0).round();
    let square = Rect {
        y: if is_first { ground.y + half } else { ground.y },
        height: if is_first { ground.height - half } else { half },
        ..ground
    };
    sheet.fill(ground, color, CORNER);
    sheet.fill(square, color, 0.0);
    ground
}

/// Draws the lines of the shell in the colours of `scheme` into `area`, the first row of
/// a card: it shows while one goes through the schemes below it.
pub(super) fn draw_shell(sheet: &mut Sheet<'_, Target>, area: Rect, scheme: Scheme) {
    if !sheet.shows(area.y, area.height) {
        return;
    }
    let ground = fill(sheet, area, scheme.ground, true);
    let (viewport, unit) = (sheet.viewport, sheet.px(1.0));
    let line = viewport.terminal.line_height;
    let count = lines(SHELL.len(), line, unit);
    let text = Rect {
        x: area.x + sheet.px(BESIDE),
        y: area.y + sheet.px(ABOVE),
        width: (area.width - 2.0 * sheet.px(BESIDE)).max(0.0),
        #[expect(clippy::cast_precision_loss, reason = "a few lines")]
        height: count as f32 * line,
    };
    sheet.say(SAID, ground);
    for layer in terminals::shown(&SHELL[..count].join("\r\n"), text, scheme, viewport) {
        sheet.add(layer, text);
    }
}

/// Draws the lines of code into `area`, the last row of a card.
pub(super) fn draw(sheet: &mut Sheet<'_, Target>, area: Rect) {
    if !sheet.shows(area.y, area.height) {
        return;
    }
    let viewport = sheet.viewport;
    let (palette, unit) = (viewport.palette(), sheet.px(1.0));
    let ground = fill(sheet, area, palette.background, false);
    let lines = lines(TEXT.len(), viewport.text.line_height, unit);
    let mut layer = Layer {
        font: FontUse::TEXT,
        has_ligatures: viewport.has_ligatures,
        ..Layer::default()
    };
    let mut state = State::default();
    let mut baseline = area.y + sheet.px(ABOVE) + viewport.text.ascent;
    for line in &TEXT[..lines] {
        // The lexer marks what is more than plain text.
        let mut tokens = vec![Token {
            start: 0,
            kind: TokenKind::Text,
        }];
        lex::lex_line(Language::Rust, line, &mut state, &mut tokens);
        let ends = tokens.iter().skip(1).map(|token| token.start);
        let ends: Vec<usize> = ends.chain([line.len()]).collect();
        let mut x = area.x + sheet.px(BESIDE);
        for (token, end) in tokens.iter().zip(ends) {
            let (part, color) = (&line[token.start..end], palette.token(token.kind));
            // Its characters stand in the cells of the text.
            let glyphs = &mut layer.glyphs;
            x = label::put(glyphs, &viewport.text, part, x, baseline, color, f32::MAX);
        }
        baseline += viewport.text.line_height;
    }
    sheet.say(&TEXT[..lines].join("\n"), ground);
    sheet.add(layer, ground);
}
