//! What the sequences do, one by one, and what recorded programs show.

use super::super::row::Paint;
use super::*;

const TONES: Tones = Tones {
    front: [1, 2, 3],
    back: [0xFF, 0xFE, 0xFD],
    cursor: [7, 8, 9],
    named: [[0x10; 3]; 16],
};

const fn size(columns: u16, rows: u16) -> Size {
    Size { columns, rows }
}

/// A terminal of ten columns and four lines that got `text`.
fn after(text: &str) -> Emulator {
    let mut terminal = Emulator::new(size(10, 4), TONES, Between::Nothing);
    terminal.feed(text.as_bytes());
    terminal
}

#[test]
fn an_erased_character_takes_its_marks_with_it() {
    // A mark that comes later is alone on the empty cell.
    let terminal = after("e\u{301}\r\x1B[K\x1B[C\u{308}");
    let marked: String = terminal.screen.rows[0].text(0).collect();
    assert_eq!(marked, " \u{308}");
}

/// The lines `numbers` as texts without the spaces at their ends.
fn texts(screen: &Screen, numbers: Range<u64>) -> Vec<String> {
    let line = |number| {
        let row = screen.line(number).expect("a line");
        let cells = 0..row.cells().len();
        let cells = cells.filter(|column| row.cells()[*column].kind != Kind::Rest);
        let text: String = cells.flat_map(|column| row.text(column)).collect();
        text.trim_end().to_owned()
    };
    numbers.map(line).collect()
}

/// What the screen shows.
fn shown(terminal: &Emulator) -> Vec<String> {
    let screen = &terminal.screen;
    texts(screen, screen.top()..screen.lines().end)
}

/// What has left it upwards.
fn past(terminal: &Emulator) -> Vec<String> {
    let screen = &terminal.screen;
    texts(screen, screen.past.first()..screen.top())
}

/// The row and the column of the cursor.
fn cursor(terminal: &Emulator) -> (usize, usize) {
    let cursor = &terminal.screen.cursor;
    (cursor.row, cursor.column)
}

/// A program can keep the place of the cursor, and take another region before it wants the
/// cursor back.
#[test]
fn a_cursor_that_comes_back_stands_in_the_region() {
    let mut terminal = after("\x1B[?6h\x1B7\x1B[3;4r\x1B8");
    assert_eq!(cursor(&terminal), (2, 0));
    assert_eq!(terminal.feed(b"\x1B[6n"), b"\x1B[1;1R");
    terminal.feed(b"\x1B[?6l\x1B7\x1B[4;4H\x1B8");
    assert_eq!(cursor(&terminal), (0, 0));
}

/// The looks of the cells of the first line.
fn styles(terminal: &Emulator) -> Vec<Style> {
    let cells = terminal.screen.rows[0].cells().iter();
    cells.map(|cell| cell.style).collect()
}

#[test]
fn text_fills_the_lines_and_leaves_the_screen_upwards() {
    let terminal = after("one\r\ntwo\r\nthree\r\nfour\r\nfive");
    assert_eq!(shown(&terminal), ["two", "three", "four", "five"]);
    assert_eq!(past(&terminal), ["one"]);
    assert_eq!(cursor(&terminal), (3, 4));
    assert_eq!(terminal.screen.lines(), 0..5);
    // A long one goes on in the next line, but only once more comes.
    let terminal = after("0123456789");
    assert_eq!(cursor(&terminal), (0, 9));
    assert!(!terminal.screen.rows[0].wraps);
    let terminal = after("0123456789ab\r\nc");
    assert_eq!(shown(&terminal), ["0123456789", "ab", "c", ""]);
    assert!(terminal.screen.rows[0].wraps && !terminal.screen.rows[1].wraps);
    // A line feed after a full line leaves no empty one.
    assert_eq!(shown(&after("0123456789\r\na"))[..2], ["0123456789", "a"]);
    // Without going on, the last cell takes everything.
    let terminal = after("\x1B[?7l0123456789ab");
    assert_eq!(shown(&terminal)[..2], ["012345678b", ""]);
    // A line feed alone stays in its column.
    assert_eq!(shown(&after("ab\ncd"))[..2], ["ab", "  cd"]);
    assert_eq!(shown(&after("\x1B[20hab\ncd"))[..2], ["ab", "cd"]);
}

#[test]
fn wide_characters_and_marks_have_their_room() {
    let terminal = after("a\u{65E5}e\u{301}\u{1F600}b");
    assert_eq!(shown(&terminal)[0], "a\u{65E5}e\u{301}\u{1F600}b");
    assert_eq!(cursor(&terminal), (0, 7));
    // One that has no room at the end of a line goes to the next one, and
    // copied they are one text.
    let terminal = after("012345678\u{65E5}x");
    assert_eq!(shown(&terminal)[..2], ["012345678", "\u{65E5}x"]);
    let whole = terminal.screen.text(
        Place::default(),
        Place {
            line: 1,
            column: 10,
        },
    );
    assert_eq!(whole, "012345678\u{65E5}x");
    // A mark behind the last cell belongs to it.
    let terminal = after("012345678e\u{301}x");
    assert_eq!(shown(&terminal)[..2], ["012345678e\u{301}", "x"]);
    // What only selects a look, and what steers, leaves nothing.
    let terminal = after("\u{2764}\u{FE0F}a\u{85}\u{200B}b\u{301}");
    assert_eq!(cursor(&terminal), (0, 3));
    assert_eq!(after("\u{301}a").screen.rows[0].text(0).count(), 1);
}

#[test]
fn the_console_of_windows_gives_a_mark_a_cell() {
    let after = |text: &str| {
        let mut terminal = Emulator::new(size(10, 4), TONES, Between::Console);
        terminal.feed(text.as_bytes());
        terminal
    };
    let copied = |terminal: &Emulator| terminal.screen.text(place_of(0, 0), place_of(1, 10));
    // The columns are those that the console counts.
    for (text, column) in [
        ("e\u{301}", 2),
        ("e\u{301}\u{302}", 3),
        ("\u{26A0}\u{FE0F}", 2),
        ("\u{1F44D}\u{1F3FD}", 4),
        ("\u{1F468}\u{200D}\u{1F469}", 5),
        ("\u{1F1E8}\u{1F1ED}", 4),
        ("x\u{200B}", 2),
        ("\u{1100}\u{1161}\u{11A8}", 4),
        ("\u{65E5}\u{301}", 3),
    ] {
        let terminal = after(text);
        assert_eq!(cursor(&terminal), (0, column), "{text:?}");
        // The marks stay with their character, and the empty cell is no space.
        assert_eq!(copied(&terminal).trim_end(), text);
    }
    let terminal = after("e\u{301}x");
    let row = &terminal.screen.rows[0];
    assert_eq!(row.text(0).collect::<String>(), "e\u{301}");
    assert_eq!(
        (row.cells()[1].kind, row.cells()[2].character),
        (Kind::Gap, 'x')
    );
    // At the end of a line the cell for the mark is the first of the next one.
    let terminal = after("012345678e\u{301}x");
    assert_eq!(cursor(&terminal), (1, 2));
    assert_eq!(copied(&terminal), "012345678e\u{301}x");
}

/// A line looks in the past as it did on the screen, also where the console gave a mark a
/// cell of its own: each character keeps its place and its colour.
#[test]
fn a_line_with_marks_stays_as_it_is_when_it_leaves_the_screen() {
    for between in [Between::Nothing, Between::Console] {
        for text in [
            "\u{26A0}\u{FE0F} \x1B[33mwarning\x1B[0m",
            "e\u{301}\x1B[7m \x1B[0mx\u{308}\x1B[4my",
            "\u{6F22}\u{301}\x1B[1mab\u{301}\u{302}c",
        ] {
            let mut terminal = Emulator::new(size(12, 2), TONES, between);
            terminal.feed(text.as_bytes());
            let own = terminal.screen.rows[0].clone();
            terminal.feed(b"\r\n\r\n");
            let kept = terminal.screen.line(0).expect("a line");
            let cells = own.text_length();
            assert_eq!(
                kept.cells()[..cells],
                own.cells()[..cells],
                "{text:?}, {between:?}"
            );
            for column in 0..cells {
                let (kept, own): (String, String) =
                    (kept.text(column).collect(), own.text(column).collect());
                assert_eq!(kept, own, "{text:?}, {between:?}");
            }
        }
    }
}

#[test]
fn the_cursor_goes_where_it_is_told() {
    for (text, expected) in [
        ("\x1B[2;3H", (1, 2)),
        ("\x1B[3H", (2, 0)),
        ("\x1B[;4H", (0, 3)),
        ("\x1B[99;99H", (3, 9)),
        ("\x1B[3;3f\x1B[A", (1, 2)),
        ("\x1B[3;3H\x1B[9A", (0, 2)),
        ("\x1B[3;3H\x1B[B", (3, 2)),
        ("\x1B[3;3H\x1B[2C", (2, 4)),
        ("\x1B[3;3H\x1B[0D", (2, 1)),
        ("\x1B[3;3H\x1B[9D", (2, 0)),
        ("\x1B[3;3H\x1B[E", (3, 0)),
        ("\x1B[3;3H\x1B[2F", (0, 0)),
        ("\x1B[3;3H\x1B[7G", (2, 6)),
        ("\x1B[3;3H\x1B[7`", (2, 6)),
        ("\x1B[3;3H\x1B[d", (0, 2)),
        ("\x1B[3;3H\x08\x08\x08", (2, 0)),
        ("\x1B[3;3H\r", (2, 0)),
        ("a\t", (0, 8)),
        ("a\t\t\t", (0, 9)),
        ("\x1B[1;10H\x1B[Z", (0, 8)),
        ("\x1B[1;10H\x1B[2Z", (0, 0)),
        ("\x1B[2I", (0, 9)),
        // Places of its own for the tab.
        ("\x1B[3G\x1BH\r\t", (0, 2)),
        ("\x1B[9G\x1B[g\r\t", (0, 9)),
        ("\x1B[3g\r\t", (0, 9)),
        // Kept and given back, in two ways.
        ("\x1B[2;3H\x1B7\x1B[H\x1B8", (1, 2)),
        ("\x1B[2;3H\x1B[s\x1B[H\x1B[u", (1, 2)),
        // Line feeds of three kinds.
        ("ab\x1BD", (1, 2)),
        ("ab\x1BE", (1, 0)),
        ("\x1B[3;3H\x1BM", (1, 2)),
    ] {
        assert_eq!(cursor(&after(text)), expected, "{text:?}");
    }
    // A move ends the waiting behind the last cell.
    assert_eq!(shown(&after("0123456789\x1B[Dx"))[0], "01234567x9");
    assert_eq!(shown(&after("0123456789\rx"))[0], "x123456789");
}

#[test]
fn parts_of_the_screen_can_be_erased() {
    let begin = "abc\r\ndefg\r\nhij\r\nklm\x1B[2;3H";
    for (sequence, expected) in [
        ("\x1B[K", ["abc", "de", "hij", "klm"]),
        ("\x1B[1K", ["abc", "   g", "hij", "klm"]),
        ("\x1B[2K", ["abc", "", "hij", "klm"]),
        ("\x1B[J", ["abc", "de", "", ""]),
        ("\x1B[1J", ["", "   g", "hij", "klm"]),
        ("\x1B[2J", ["", "", "", ""]),
        ("\x1B[X", ["abc", "de g", "hij", "klm"]),
        ("\x1B[9X", ["abc", "de", "hij", "klm"]),
        ("\x1B[P", ["abc", "deg", "hij", "klm"]),
        ("\x1B[9P", ["abc", "de", "hij", "klm"]),
        ("\x1B[2@", ["abc", "de  fg", "hij", "klm"]),
        ("\x1B[L", ["abc", "", "defg", "hij"]),
        ("\x1B[2M", ["abc", "klm", "", ""]),
        ("\x1B[S", ["defg", "hij", "klm", ""]),
        ("\x1B[2T", ["", "", "abc", "defg"]),
        ("\x1B[4hxy\x1B[4l", ["abc", "dexyfg", "hij", "klm"]),
        ("xy\x1B[3b", ["abc", "dexyyyy", "hij", "klm"]),
    ] {
        let terminal = after(&format!("{begin}{sequence}"));
        assert_eq!(shown(&terminal), expected, "{sequence:?}");
    }
    // What is erased takes the ground of the moment and no other look.
    let terminal = after("ab\x1B[1;44;31m\x1B[K");
    let ground = Style {
        back: Paint::Numbered(4),
        ..Style::default()
    };
    assert_eq!(styles(&terminal)[1..3], [Style::default(), ground]);
    // Only one sequence reaches the past.
    let mut terminal = after("1\r\n2\r\n3\r\n4\r\n5\x1B[2J");
    assert_eq!(past(&terminal), ["1"]);
    terminal.feed(b"\x1B[3J");
    assert!(past(&terminal).is_empty());
    assert_eq!(terminal.screen.lines(), 1..5);
}

#[test]
fn a_region_scrolls_by_itself() {
    // The second and the third line scroll, and the others stay.
    let begin = "a\r\nb\r\nc\r\nd\x1B[2;3r";
    let terminal = after(&format!("{begin}\x1B[3;1H\nx\ny"));
    assert_eq!(shown(&terminal), ["a", "x", " y", "d"]);
    assert!(past(&terminal).is_empty());
    let terminal = after(&format!("{begin}\x1B[2;1H\x1BMx"));
    assert_eq!(shown(&terminal), ["a", "x", "b", "d"]);
    // Below the region a line feed ends at the last line.
    let terminal = after(&format!("{begin}\x1B[4;1H\n\nx"));
    assert_eq!(shown(&terminal), ["a", "b", "c", "x"]);
    // Lines go in and out up to its end only, and from outside not at all.
    let terminal = after(&format!("{begin}\x1B[2;1H\x1B[L"));
    assert_eq!(shown(&terminal), ["a", "", "b", "d"]);
    let terminal = after(&format!("{begin}\x1B[2;1H\x1B[M"));
    assert_eq!(shown(&terminal), ["a", "c", "", "d"]);
    let terminal = after(&format!("{begin}\x1B[1;1H\x1B[L\x1B[M"));
    assert_eq!(shown(&terminal), ["a", "b", "c", "d"]);
    // Its edges stop the cursor inside of it.
    assert_eq!(cursor(&after(&format!("{begin}\x1B[2;1H\x1B[9B"))), (2, 0));
    assert_eq!(cursor(&after(&format!("{begin}\x1B[3;1H\x1B[9A"))), (1, 0));
    // Places can count from it.
    let terminal = after(&format!("{begin}\x1B[?6h\x1B[9;1Hx\x1B[6n"));
    assert_eq!(shown(&terminal), ["a", "b", "x", "d"]);
    // One that begins at the top hands its lines to the past, as below a line
    // for the state of a program.
    let terminal = after("a\r\nb\r\nc\r\nd\x1B[1;3r\x1B[3;1H\n\nx");
    assert_eq!(shown(&terminal), ["c", "", "x", "d"]);
    assert_eq!(past(&terminal), ["a", "b"]);
    // A region of one line is none.
    let terminal = after(&format!("{begin}\x1B[3;3r\x1B[3;1H\n"));
    assert_eq!(shown(&terminal), ["a", "c", "", "d"]);
}

#[test]
fn characters_have_colours_and_marks() {
    let look = |text: &str| styles(&after(&format!("{text}x")))[0];
    let front = |front| Style {
        front,
        ..Style::default()
    };
    let back = |back| Style {
        back,
        ..Style::default()
    };
    for (text, expected) in [
        ("\x1B[31m", front(Paint::Numbered(1))),
        ("\x1B[97m", front(Paint::Numbered(15))),
        ("\x1B[42m", back(Paint::Numbered(2))),
        ("\x1B[103m", back(Paint::Numbered(11))),
        ("\x1B[38;5;200m", front(Paint::Numbered(200))),
        ("\x1B[48;2;1;2;3m", back(Paint::Mixed(1, 2, 3))),
        ("\x1B[38:5:200m", front(Paint::Numbered(200))),
        ("\x1B[38:2:1:2:3m", front(Paint::Mixed(1, 2, 3))),
        ("\x1B[38:2::1:2:3m", front(Paint::Mixed(1, 2, 3))),
        ("\x1B[31;42m\x1B[39;49m", Style::default()),
        ("\x1B[1;31m\x1B[m", Style::default()),
        // The colour of an underline takes its numbers with it.
        ("\x1B[58;5;1;31m", front(Paint::Numbered(1))),
        ("\x1B[58:2::1:2:3;31m", front(Paint::Numbered(1))),
        // One that is none stops there.
        ("\x1B[31;38;5;999m", front(Paint::Numbered(1))),
        ("\x1B[31;38m", front(Paint::Numbered(1))),
        ("\x1B[38;7;31m", Style::default()),
    ] {
        assert_eq!(look(text), expected, "{text:?}");
    }
    for (on, off, mark) in [
        ("1", "22", Marks::BOLD),
        ("2", "22", Marks::FAINT),
        ("4", "24", Marks::UNDERLINED),
        ("4:3", "4:0", Marks::UNDERLINED),
        ("21", "24", Marks::UNDERLINED),
        ("7", "27", Marks::REVERSED),
        ("8", "28", Marks::HIDDEN),
        ("9", "29", Marks::STRUCK),
    ] {
        assert!(look(&format!("\x1B[{on}m")).marks.has(mark), "{on}");
        let both = look(&format!("\x1B[{on}m\x1B[{off}m"));
        assert_eq!(both, Style::default(), "{on} {off}");
    }
}

#[test]
fn older_programs_draw_with_letters() {
    let terminal = after("\x1B(0lqk\x1B(Bq\x0E\x1B)0q\x0Fq");
    assert_eq!(shown(&terminal)[0], "\u{250C}\u{2500}\u{2510}q\u{2500}q");
}

#[test]
fn a_program_can_fill_a_screen_of_its_own() {
    let mut terminal = after("1\r\n2\r\n3\r\n4\r\n5\x1B[31m");
    let before = shown(&terminal);
    terminal.feed(b"\x1B[?1049h");
    assert!(terminal.screen.is_second());
    assert_eq!(shown(&terminal), ["", "", "", ""]);
    // Nothing of it goes into the past, which cannot be seen from there.
    terminal.feed(b"\x1B[Ha\r\nb\r\nc\r\nd\r\ne\x1B[2;2H\x1B[m");
    assert_eq!(shown(&terminal), ["b", "c", "d", "e"]);
    assert_eq!(terminal.screen.lines(), 1..5);
    terminal.feed(b"\x1B[?1049l");
    assert_eq!(shown(&terminal), before);
    assert_eq!((cursor(&terminal), past(&terminal).len()), ((3, 1), 1));
    // The look comes back with the cursor.
    assert_eq!(terminal.screen.cursor.style.front, Paint::Numbered(1));
    // Twice is once, and the older numbers do the same without the cursor.
    terminal.feed(b"\x1B[?1049l\x1B[?47hx\x1B[?47h\x1B[?47l");
    assert_eq!(shown(&terminal), before);
}

#[test]
fn a_program_gets_answers() {
    for (text, expected) in [
        ("\x1B[c", "\x1B[?62;22c"),
        ("\x1BZ", "\x1B[?62;22c"),
        ("\x1B[>c", "\x1B[>0;276;0c"),
        ("\x1B[5n", "\x1B[0n"),
        ("\x1B[2;3H\x1B[6n", "\x1B[2;3R"),
        ("\x1B[2;3H\x1B[?6n", "\x1B[?2;3R"),
        ("\x1B[2;4r\x1B[?6h\x1B[2;3H\x1B[6n", "\x1B[2;3R"),
        ("\x1B[18t", "\x1B[8;4;10t"),
        ("\x1B[?2004$p", "\x1B[?2004;2$y"),
        ("\x1B[?2004h\x1B[?2004$p", "\x1B[?2004;1$y"),
        ("\x1B[?9999$p", "\x1B[?9999;0$y"),
        ("\x1B]11;?\x07", "\x1B]11;rgb:ffff/fefe/fdfd\x1B\\"),
        ("\x1B]10;?\x1B\\", "\x1B]10;rgb:0101/0202/0303\x1B\\"),
        ("\x1B]12;?\x1B\\", "\x1B]12;rgb:0707/0808/0909\x1B\\"),
        (
            "\x1B]4;1;?;21;?\x07",
            "\x1B]4;1;rgb:1010/1010/1010\x1B\\\x1B]4;21;rgb:0000/0000/ffff\x1B\\",
        ),
        // A colour that is set stays the terminal's.
        ("\x1B]11;#000000\x07\x1B]4;300;?\x07\x1B]0;title\x07", ""),
        ("\x1B[1c\x1B[9n\x1B[14t", ""),
    ] {
        let mut terminal = after("");
        let answer = String::from_utf8(terminal.feed(text.as_bytes()));
        assert_eq!(answer.as_deref(), Ok(expected), "{text:?}");
    }
    let mut terminal = after("");
    let version = String::from_utf8(terminal.feed(b"\x1B[>q")).expect("a text");
    assert!(version.starts_with("\x1BP>|Bracefly "), "{version:?}");
}

#[test]
fn modes_are_switched_and_everything_can_begin_anew() {
    let mut terminal = after("\x1B[?1;1000;1006;1004;2004h\x1B[?25l\x1B[?1007l\x1B[4 q");
    let modes = *terminal.screen.modes();
    assert!(modes.has_own_arrows && modes.marks_pasted && modes.wants_focus);
    assert!(modes.has_wide_mouse && !modes.wheel_is_arrows);
    assert_eq!(modes.mouse, MouseUse::Buttons);
    assert_eq!(terminal.screen.cursor(), None);
    terminal.feed(b"\x1B[?25h\x1B[?1003h\x1B[?1l");
    let (place, shape) = terminal.screen.cursor().expect("a cursor");
    assert_eq!((place, shape), (Place::default(), Shape::Underline));
    assert_eq!(terminal.screen.modes().mouse, MouseUse::Moves);
    assert!(!terminal.screen.modes().has_own_arrows);
    // The end of the soft kind leaves the text, that of the hard one nothing
    // but the past.
    terminal.feed(b"a\r\nb\r\nc\r\nd\r\ne\x1B[2;3r\x1B[31m\x1B[!p");
    assert_eq!(terminal.screen.region, 0..4);
    assert_eq!(terminal.screen.cursor.style, Style::default());
    assert_eq!(shown(&terminal), ["b", "c", "d", "e"]);
    terminal.feed(b"\x1B[?1049h\x1Bc");
    assert_eq!(*terminal.screen.modes(), Modes::default());
    assert_eq!(
        terminal.screen.cursor(),
        Some((place_of(1, 0), Shape::Usual))
    );
    assert_eq!(shown(&terminal), ["", "", "", ""]);
    assert_eq!(past(&terminal), ["a"]);
}

const fn place_of(line: u64, column: usize) -> Place {
    Place { line, column }
}

#[test]
fn a_frame_can_be_held_back_for_a_while() {
    let mut terminal = after("\x1B[?2026h");
    assert!(terminal.screen.is_held());
    terminal.feed(b"a\x1B[?2026l");
    assert!(!terminal.screen.is_held());
    terminal.screen.held = Instant::now().checked_sub(LONGEST_HOLD);
    assert!(!terminal.screen.is_held());
}

#[test]
fn text_comes_out_as_it_was_written() {
    let terminal = after("one  two\r\n0123456789abc\r\n\r\nend");
    let text = |from: (u64, usize), to: (u64, usize)| {
        let screen = &terminal.screen;
        screen.text(place_of(from.0, from.1), place_of(to.0, to.1))
    };
    assert_eq!(text((0, 0), (4, 10)), "one  two\n0123456789abc\n\nend");
    assert_eq!(text((0, 5), (0, 8)), "two");
    assert_eq!(text((0, 3), (1, 2)), "  two\n01");
    // The spaces in the middle of a line are as good as its letters.
    assert_eq!(text((0, 0), (0, 5)), "one  ");
    assert_eq!(text((1, 8), (2, 2)), "89ab");
    // The spaces at the end of a line are none of the program's.
    assert_eq!(text((0, 0), (0, 10)), "one  two");
    assert_eq!(text((4, 9), (4, 10)), "");
}

/// Somebody could hide a command in what the user copies.
#[test]
fn hidden_text_is_not_copied() {
    let terminal = after("a\x1B[8mrm \u{65E5}\x1B[28mb");
    let text = terminal.screen.text(place_of(0, 0), place_of(0, 10));
    assert_eq!(text, "a     b");
}

/// A program asks for a line of dashes with it, and one that asks for more would hold up
/// the window.
#[test]
fn a_character_is_repeated_for_a_line_at_the_most() {
    let terminal = after("-\x1B[4b\r\na\x1B[65535b");
    assert_eq!(shown(&terminal), ["-----", "aaaaaaaaaa", "a", ""]);
}

/// A terminal of ten columns and four lines that got `text` and then another
/// size.
fn resized(text: &str, columns: u16, rows: u16, between: Between) -> Emulator {
    let mut terminal = Emulator::new(size(10, 4), TONES, between);
    terminal.feed(text.as_bytes());
    terminal.screen.resize(size(columns, rows));
    terminal
}

#[test]
fn another_width_breaks_the_lines_anew() {
    let text = "0123456789abc\r\nde\r\n> f";
    let terminal = resized(text, 6, 4, Between::Console);
    assert_eq!(past(&terminal), ["012345"]);
    assert_eq!(shown(&terminal), ["6789ab", "c", "de", "> f"]);
    assert_eq!(cursor(&terminal), (3, 3));
    // Back in the old width the past has the first half of the line.
    let mut terminal = terminal;
    terminal.screen.resize(size(10, 4));
    assert_eq!(shown(&terminal), ["6789abc", "de", "> f", ""]);
    assert_eq!(past(&terminal), ["012345"]);
    let first = terminal.screen.lines().start;
    let whole = terminal
        .screen
        .text(place_of(first, 0), place_of(first + 1, 9));
    assert_eq!(whole, "0123456789abc");
    // Wider lines leave empty ones at the end.
    let terminal = resized(text, 20, 4, Between::Console);
    assert_eq!(shown(&terminal), ["0123456789abc", "de", "> f", ""]);
    assert_eq!(cursor(&terminal), (2, 3));
}

/// The old console of Windows writes a line that is too long as several ones, and at another
/// width it leaves them where they are.
#[test]
fn the_old_console_breaks_long_lines_itself() {
    let text = "0123456789\r\nabc\r\nde\r\n> f";
    let copied = |terminal: &Emulator| {
        let lines = terminal.screen.lines();
        let (first, last) = (place_of(lines.start, 0), place_of(lines.end - 1, 9));
        terminal.screen.text(first, last)
    };
    let of = |between, columns, rows| resized(text, columns, rows, between);
    assert_eq!(
        copied(&of(Between::Console, 10, 4)),
        "0123456789\nabc\nde\n> f"
    );
    let old = of(Between::OldConsole, 10, 4);
    assert_eq!(copied(&old), "0123456789abc\nde\n> f");
    // The cells that a wider line gains are none of its text.
    let wider = of(Between::OldConsole, 14, 4);
    assert_eq!(shown(&wider), ["0123456789", "abc", "de", "> f"]);
    assert_eq!(copied(&wider), "0123456789abc\nde\n> f");
    assert_eq!(cursor(&wider), (3, 3));
    let narrower = of(Between::OldConsole, 6, 3);
    assert_eq!(past(&narrower), ["012345"]);
    assert_eq!(shown(&narrower), ["abc", "de", "> f"]);
    // Only a line that is full to its last cell goes on, and only by the next line feed.
    let after = |text: &str| {
        let mut terminal = Emulator::new(size(10, 4), TONES, Between::OldConsole);
        terminal.feed(text.as_bytes());
        copied(&terminal).trim_end().to_owned()
    };
    assert_eq!(after("012345678\r\nabc"), "012345678\nabc");
    assert_eq!(after("0123456789\rab\r\nc"), "ab23456789\nc");
    assert_eq!(after("0123456789\r\n\r\nc"), "0123456789\n\nc");
}

/// It drops the marks around a text that is pasted, so the text would run line by line, and
/// what it does not know as an answer it takes for keys.
#[test]
fn the_old_console_gets_no_marks_and_no_answer_in_words() {
    for (between, marks, answers) in [
        (Between::Console, true, true),
        (Between::OldConsole, false, false),
    ] {
        let mut terminal = Emulator::new(size(10, 4), TONES, between);
        let answer = terminal.feed(b"\x1B[?2004h\x1B[>q");
        assert_eq!(terminal.screen.modes().marks_pasted, marks, "{between:?}");
        assert_eq!(!answer.is_empty(), answers, "{between:?}");
        // Where the cursor is it does know.
        assert_eq!(terminal.feed(b"\x1B[6n"), b"\x1B[1;1R");
    }
}

/// A character with a mark of its own, at the start, in the middle and at the end of what
/// becomes a line, also behind the last one that goes on.
#[test]
fn marks_stay_with_their_characters_in_another_width() {
    let text = "a\u{301}bcde\u{302}f\u{303}ghi\u{304}j\u{305}k\u{306}\r\nend";
    let lines = |columns: u16| {
        let terminal = resized(text, columns, 4, Between::Nothing);
        [past(&terminal), shown(&terminal)].concat()
    };
    let expected = [
        "a\u{301}bcde\u{302}",
        "f\u{303}ghi\u{304}j\u{305}",
        "k\u{306}",
        "end",
    ];
    assert_eq!(lines(5), expected);
    let whole = "a\u{301}bcde\u{302}f\u{303}ghi\u{304}j\u{305}k\u{306}";
    assert_eq!(lines(20)[..2], [whole, "end"]);
}

/// Each line looked through the marks of all.
#[test]
fn a_line_of_any_length_with_marks_is_broken_anew_in_no_time() {
    let mut terminal = Emulator::new(size(200, 4), TONES, Between::Nothing);
    terminal.feed("a\u{301}".repeat(200_000).as_bytes());
    let began = std::time::Instant::now();
    terminal.screen.resize(size(100, 4));
    assert!(began.elapsed() < std::time::Duration::from_secs(5));
    assert_eq!(shown(&terminal)[0], "a\u{301}".repeat(100));
}

#[test]
fn the_cursor_stays_at_its_character() {
    for (text, columns, expected) in [
        // In the middle of a line that is broken, and at its end.
        ("0123456789\x1B[1;8H", 5, (1, 2)),
        ("0123456789", 5, (1, 4)),
        ("01234567", 5, (1, 3)),
        ("01234", 5, (0, 4)),
        // Behind a text that has spaces before it.
        ("> \x1B[1;9H", 5, (1, 3)),
        ("\u{65E5}\u{65E5}\u{65E5}x", 5, (1, 3)),
    ] {
        let terminal = resized(text, columns, 4, Between::Console);
        assert_eq!(cursor(&terminal), expected, "{text:?}");
    }
    // Where it stood behind the last cell it does again, or no longer.
    assert!(
        resized("0123456789", 5, 4, Between::Console)
            .screen
            .cursor
            .is_behind
    );
    let mut wider = resized("0123456789", 12, 4, Between::Console);
    wider.feed(b"x");
    assert_eq!(shown(&wider)[0], "0123456789x");
    // With text below it the screen does not go beyond it.
    let terminal = resized("aaaaaaaaaa\r\nb\r\nc\r\nd\x1B[H", 5, 2, Between::Console);
    assert_eq!((cursor(&terminal), past(&terminal).len()), ((0, 0), 0));
    assert_eq!(shown(&terminal), ["aaaaa", "aaaaa"]);
}

/// Text can stand below the cursor, such as the words that a shell offers.
#[test]
fn the_cursor_stays_at_its_character_above_more_text() {
    for (columns, row) in [(5, 2), (20, 1), (3, 4)] {
        let terminal = resized(
            "0123456789\r\nabc\r\ndef\x1B[A\x1B[2D",
            columns,
            8,
            Between::Nothing,
        );
        let (at, column) = cursor(&terminal);
        assert_eq!((at, column), (row, 1), "{columns}");
        assert_eq!(shown(&terminal)[row], "abc", "{columns}");
    }
}

#[test]
fn another_height_moves_lines_into_the_past_and_back() {
    let text = "1\r\n2\r\n3\r\n4\r\n5";
    let mut terminal = resized(text, 10, 2, Between::Nothing);
    assert_eq!(
        (shown(&terminal), past(&terminal).len()),
        (vec!["4".into(), "5".into()], 3)
    );
    terminal.screen.resize(size(10, 4));
    assert_eq!(shown(&terminal), ["2", "3", "4", "5"]);
    assert_eq!(
        (cursor(&terminal), past(&terminal)),
        ((3, 1), vec!["1".into()])
    );
    terminal.screen.resize(size(10, 7));
    assert_eq!(shown(&terminal), ["1", "2", "3", "4", "5", "", ""]);
    // Windows wants the new lines empty.
    let terminal = resized(text, 10, 6, Between::Console);
    assert_eq!(shown(&terminal), ["2", "3", "4", "5", "", ""]);
    assert_eq!(past(&terminal), ["1"]);
    // Below a screen that was emptied nothing comes back either.
    let terminal = resized(&format!("{text}\x1B[2J\x1B[H> "), 10, 6, Between::Nothing);
    assert_eq!(shown(&terminal), [">", "", "", "", "", ""]);
    // Lines that nobody wrote on take no room in the past.
    let terminal = resized("a", 10, 2, Between::Nothing);
    assert_eq!(
        (shown(&terminal), past(&terminal).len()),
        (vec!["a".into(), String::new()], 0)
    );
}

#[test]
fn the_first_screen_follows_the_size_behind_the_second_one() {
    let mut terminal = after("0123456789abc\r\n> \x1B[?1049h\x1B[4;10Hx");
    terminal.screen.resize(size(6, 3));
    assert_eq!(cursor(&terminal), (2, 5));
    assert_eq!(terminal.screen.rows.len(), 3);
    terminal.feed(b"\x1B[?1049l");
    assert_eq!(shown(&terminal), ["6789ab", "c", ">"]);
    assert_eq!((cursor(&terminal), past(&terminal).len()), ((2, 2), 1));
    // The smallest one has room for a wide character.
    terminal.screen.resize(size(0, 0));
    terminal.feed("\u{65E5}\u{65E5}".as_bytes());
    assert_eq!(terminal.screen.columns, 2);
    assert_eq!(shown(&terminal), ["\u{65E5}"]);
}

#[test]
fn nothing_that_a_program_writes_stops_the_terminal() {
    // Pieces of sequences in every order that a simple count gives, on small
    // screens that change their size.
    let pieces: [&[u8]; 24] = [
        b"\x1B[",
        b"9",
        b";",
        b"?",
        b"H",
        b"r",
        b"@",
        b"P",
        b"L",
        b"M",
        b"X",
        b"S",
        b"T",
        b"J",
        b"K",
        b"A",
        b"C",
        b"\n",
        b"\x1BM",
        b"abc",
        "\u{65E5}".as_bytes(),
        "\u{301}".as_bytes(),
        b"\x1B[?1049h",
        b"\x1B[?1049l",
    ];
    for between in [Between::Nothing, Between::Console, Between::OldConsole] {
        let mut terminal = Emulator::new(size(3, 2), TONES, between);
        let mut seed = 1_u32;
        for step in 0..30_000_u32 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let piece = pieces[(seed >> 16) as usize % pieces.len()];
            terminal.feed(piece);
            if step % 50 == 0 {
                let part = |shift: u32| u16::try_from((seed >> shift) % 7).expect("small");
                terminal.screen.resize(size(part(8), part(12)));
            }
            is_whole(&terminal.screen);
        }
    }
}

/// Everything about the screen fits together: its size, its cursor, its region
/// and the two halves of each wide character.
fn is_whole(screen: &Screen) {
    let cursor = &screen.cursor;
    assert!(cursor.row < screen.rows.len() && cursor.column < screen.columns);
    assert!(screen.region.end <= screen.rows.len() && !screen.region.is_empty());
    for row in screen.rows.iter().chain(&screen.others) {
        let cells = row.cells();
        assert_eq!(cells.len(), screen.columns);
        for (at, cell) in cells.iter().enumerate() {
            let next = cells.get(at + 1).map(|cell| cell.kind);
            assert_eq!(cell.kind == Kind::Wide, next == Some(Kind::Rest), "{at}");
        }
    }
}

/// Whatever runs in a terminal writes what it wants, and so does a file that is shown there.
#[test]
fn damaged_output_ends_soon() {
    let sample = "one\x1B[1;31mtwo\x1B[0m\r\n\x1B[?1049h\x1B[2J\x1B[3;5Hx\x1B]0;title\x07\x1B]8;;https://a.ch\x1B\\\
                  link\x1B]8;;\x1B\\\x1B[5L\x1B[2M\x1B[10@\x1B[3P\x1B[4X\x1B[2;8r\x1B[S\x1B[T\x1B[?6h\x1B[?1000h\x1B[c\
                  \x1BP+q544e\x1B\\\u{1F469}\u{200D}\u{1F4BB}\x1B[38;2;1;2;3m\x1B[48:5:200m\t\x08\x1B7\x1B8\x1B[?1049l";
    crate::testing::outlives(&[sample], 0x07E2, |text| {
        let mut random = crate::testing::Random(text.len() as u64 + 1);
        let mut terminal = Emulator::new(size(12, 5), TONES, Between::Nothing);
        for part in text.chunks(1 + random.below(4000)) {
            let _ = terminal.feed(part);
            if random.below(6) == 0 {
                let (columns, rows) = (1 + random.below(40) as u16, 1 + random.below(20) as u16);
                terminal.screen.resize(size(columns, rows));
            }
        }
    });
}
