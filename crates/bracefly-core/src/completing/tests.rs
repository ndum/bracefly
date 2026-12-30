use super::{Asked, Suggestion, Word, fitting, is_in_name, words_around, words_beside, words_in};
use crate::names::{Kind, Offer, Offers};
use crate::rope::Rope;

fn texts(words: &[Word]) -> Vec<&str> {
    let mut texts: Vec<&str> = words.iter().map(|word| &*word.text).collect();
    texts.sort_unstable();
    texts
}

/// What fits `typed` in `text` with the cursor at its end, behind a dot when
/// `is_member`.
fn fits(typed: &str, is_member: bool, text: &str) -> Vec<String> {
    let own = words_in(text, text.len(), b"$");
    let asked = Asked { typed, is_member };
    texts_of(fitting(
        asked,
        &own,
        ([].into_iter(), false),
        &[],
        &Offers::default(),
    ))
}

fn texts_of(words: Vec<Suggestion>) -> Vec<String> {
    words.into_iter().map(|word| word.text).collect()
}

#[test]
fn a_text_has_its_names_once_and_no_numbers() {
    let text =
        "let größe = tide.hours + 0x1F_u32; // größe of ab\ntide.hours(größe_2, 12px, ___, _id)";
    let words = words_in(text, 0, b"");
    assert_eq!(
        texts(&words),
        ["_id", "größe", "größe_2", "hours", "let", "tide"]
    );
    let hours = words.iter().find(|word| &*word.text == "hours");
    let hours = hours.expect("a word");
    assert!(hours.is_member && !hours.is_other);
    assert_eq!(hours.far, text.find("hours").expect("a place"));
    // What is just being typed is no word of the text, but elsewhere it is.
    let text = "tide = 1; ti = tid";
    assert_eq!(texts(&words_in(text, text.len(), b"")), ["tide"]);
    assert_eq!(texts(&words_in("tid tid", 7, b"")), ["tid"]);
    // Signs that a language has in its names.
    let css = ".tide-table { margin-left: 1px }";
    assert_eq!(
        texts(&words_in(css, 0, b"-")),
        ["margin-left", "tide-table"]
    );
    assert_eq!(
        texts(&words_in(css, 0, b"")),
        ["left", "margin", "table", "tide"]
    );
    // Long data is no name.
    let long = "x".repeat(81);
    assert!(words_in(&long, 0, b"").is_empty());
    assert_eq!(words_in(&long[1..], 0, b"").len(), 1);
}

#[test]
fn a_dot_or_what_does_the_same_leads_to_a_member() {
    let text = "a.one b->two C::three x..four ...five six";
    let words = words_in(text, 0, b"");
    let mut members: Vec<&str> = Vec::new();
    for word in &words {
        assert_ne!(word.is_member, word.is_other);
        if word.is_member {
            members.push(&word.text);
        }
    }
    members.sort_unstable();
    assert_eq!(members, ["one", "three", "two"]);
    // One that stands in both ways is both, whichever comes last.
    for text in ["tide a.tide", "a.tide tide"] {
        let words = words_in(text, 0, b"");
        assert!(words[0].is_member && words[0].is_other, "{text}");
    }
}

#[test]
fn only_what_lies_around_the_cursor_is_read_of_a_large_text() {
    let line = "some words of a line\n";
    let mut text = String::from("erste größe\n");
    text.push_str(&line.repeat((2 << 20) / line.len()));
    text.push_str("mitte\n");
    text.push_str(&line.repeat((2 << 20) / line.len()));
    text.push_str("letzte\n");
    let rope = Rope::from(text.as_str());
    let at = |word: &str| text.find(word).expect("a place");
    let words = |at: usize| words_around(&rope, at, b"");
    assert!(texts(&words(0)).contains(&"erste"));
    assert!(!texts(&words(0)).contains(&"mitte"));
    let middle = words(at("mitte") + 100);
    assert!(texts(&middle).contains(&"mitte"));
    assert!(!texts(&middle).contains(&"erste") && !texts(&middle).contains(&"letzte"));
    let last = words(text.len());
    assert!(texts(&last).contains(&"letzte"));
    let beside = words_beside(&rope, b"");
    assert!(texts(&beside).contains(&"erste") && !texts(&beside).contains(&"mitte"));
    // The piece begins and ends on boundaries, wherever the cursor is.
    let wide = "größe ".repeat(400_000);
    let rope = Rope::from(wide.as_str());
    for at in 1_000_000..1_000_009 {
        let at = rope.floor_char_boundary(at);
        assert!(texts(&words_around(&rope, at, b"")).contains(&"größe"));
    }
}

#[test]
fn a_word_fits_by_its_start_and_by_those_of_its_parts() {
    let text = "getElementById get_element GetEl gebiet HTMLElement _getter $gem ";
    assert_eq!(
        fits("get", false, text),
        ["get_element", "getElementById", "GetEl", "_getter"]
    );
    assert_eq!(fits("gebi", false, text), ["gebiet", "getElementById"]);
    assert_eq!(fits("gEB", false, text), ["getElementById"]);
    assert_eq!(fits("ge_el", false, text), ["get_element"]);
    assert_eq!(fits("he", false, text), ["HTMLElement"]);
    assert_eq!(fits("$g", false, text), ["$gem"]);
    // Not from the middle of a part, and not what is there already.
    assert!(fits("lement", false, text).is_empty());
    assert_eq!(fits("gee", false, text).len(), 3);
    assert!(fits("gebiet", false, text).is_empty());
    // A capital is one, and a small letter can be either.
    assert!(fits("GEBI", false, text).is_empty());
    assert_eq!(fits("GE", false, text), ["GetEl"]);
    assert_eq!(fits("ht", false, text), ["HTMLElement"]);
    // Many ways through a name take no longer than one.
    let long = "aA".repeat(40);
    let typed = "a".repeat(41);
    assert_eq!(fits(&typed, false, &format!("{long} x")).len(), 1);
}

#[test]
fn near_words_come_first_and_members_behind_a_dot() {
    let far = " ".repeat(9000);
    let text = format!("tidal {far} tides one.tidy tide tidings");
    // The order of the text, from the cursor back; the member and what is far
    // away come last.
    assert_eq!(fits("ti", false, &text), ["tide", "tides", "tidal", "tidy"]);
    assert_eq!(fits("ti", true, &text)[0], "tidy");
    let own = words_in(&text, text.len(), b"");
    let other = words_in("tidemark time.tick", 0, b"");
    let keywords = ["time", "tiny"];
    let all = |typed: &str, is_member: bool| {
        let asked = Asked { typed, is_member };
        let keywords = (keywords.into_iter(), false);
        texts_of(fitting(
            asked,
            &own,
            keywords,
            &[&other],
            &Offers::default(),
        ))
    };
    assert_eq!(
        all("ti", false),
        [
            "tide", "tides", "time", "tiny", "tidal", "tidy", "tidemark", "tick"
        ]
    );
    // Behind a dot there are no keywords.
    assert_eq!(
        all("ti", true),
        ["tidy", "tide", "tides", "tidal", "tick", "tidemark", "time"]
    );
    // Without a letter all of them are there, but no more than a list can
    // have.
    assert_eq!(all("", false).len(), 9);
    let many: String = (0..200).map(|number| format!("word{number} ")).collect();
    assert_eq!(fits("", false, &many).len(), 50);
}

#[test]
fn keywords_follow_the_case_where_they_have_none() {
    let asked = |typed| Asked {
        typed,
        is_member: false,
    };
    let of = |typed, any_case| {
        let keywords = (["select", "self", "set"].into_iter(), any_case);
        texts_of(fitting(
            asked(typed),
            &[],
            keywords,
            &[],
            &Offers::default(),
        ))
    };
    assert_eq!(of("SEL", true), ["SELECT", "SELF"]);
    assert_eq!(of("sel", true), ["select", "self"]);
    assert_eq!(of("Sel", true), ["select", "self"]);
    assert!(of("SEL", false).is_empty());
}

#[test]
fn a_name_has_letters_digits_and_the_signs_of_its_language() {
    for (character, signs, is_it) in [
        ('a', &b""[..], true),
        ('ß', b"", true),
        ('日', b"", true),
        ('_', b"", true),
        ('7', b"", true),
        ('-', b"", false),
        ('-', b"-:", true),
        ('$', b"$", true),
        (' ', b"-", false),
        ('\u{20AC}', b"\xAC", false),
    ] {
        assert_eq!(is_in_name(character, signs), is_it, "{character}");
    }
}

/// A name that is known, such as `tides(days) Tide`.
fn known(kind: Kind, text: &str) -> Offer {
    let end = text.find(['(', ' ']).unwrap_or(text.len());
    let (name, rest) = text.split_at(end);
    let close = rest.find(')').map_or(0, |close| close + 1);
    Offer {
        name: name.into(),
        kind,
        takes: rest[..close].to_owned(),
        gives: rest[close..].trim().to_owned(),
    }
}

fn rows(words: &[Suggestion]) -> Vec<String> {
    let row = |own: &Suggestion| {
        let is_known = if own.kind.is_some() { "+" } else { "" };
        let row = format!("{is_known}{}{} {}", own.text, own.takes, own.gives);
        row.trim_end().to_owned()
    };
    words.iter().map(row).collect()
}

#[test]
fn a_name_that_is_defined_says_what_it_is_and_comes_before_other_words() {
    let text = "tidal tidy tide_at(3); harbor.tides ".to_owned() + &" ".repeat(9000) + "tick ";
    let own = words_in(&text, text.len(), b"");
    let other = words_beside(&Rope::from("tiger"), b"");
    let names = Offers {
        members: None,
        names: vec![
            known(Kind::Function, "tide_at(hour) u32"),
            known(Kind::Function, "tickle(it)"),
            known(Kind::Type, "Tide"),
            known(Kind::Function, "tidy!(format)"),
            known(Kind::Function, "draw()"),
        ],
    };
    let asked = |typed, is_member| Asked { typed, is_member };
    let keywords = ["till"].into_iter();
    let found = fitting(
        asked("ti", false),
        &own,
        (keywords, false),
        &[&other],
        &names,
    );
    // Near words, keywords, words that are far, names, what stands only behind a dot,
    // and the words of other texts.
    let expected = [
        "tick",
        "till",
        "+tide_at(hour) u32",
        "+tidy!(format)",
        "tidal",
        "+tickle(it)",
        "tides",
        "tiger",
        "+Tide",
    ];
    assert_eq!(rows(&found), expected);
    // The words behind a dot are offered as before where nothing is known of it.
    let found = fitting(
        asked("ti", true),
        &own,
        ([].into_iter(), false),
        &[],
        &Offers::default(),
    );
    assert_eq!(rows(&found)[0], "tides");
}

#[test]
fn what_belongs_to_a_value_comes_first_and_all_of_it() {
    let own = words_in("harbor.tidal harbor.tidy tide", 29, b"");
    let members = |count: usize| Offers {
        members: Some(
            { 0..count }
                .map(|at| known(Kind::Field, &format!("tide{at} u32")))
                .collect(),
        ),
        names: Vec::new(),
    };
    let asked = |typed| Asked {
        typed,
        is_member: true,
    };
    let none = || ([].into_iter(), false);
    // Nothing is typed: no word is offered beside them, and none is left out.
    let found = fitting(asked(""), &own, none(), &[], &members(120));
    assert_eq!(found.len(), 120);
    assert_eq!(rows(&found)[..2], ["+tide0 u32", "+tide1 u32"]);
    // The words that stand behind another dot follow, and `tide` stands behind none.
    let found = fitting(asked("tid"), &own, none(), &[], &members(1));
    assert_eq!(rows(&found), ["+tide0 u32", "tidy", "tidal"]);
    assert_eq!(
        fitting(asked(""), &own, none(), &[], &members(400)).len(),
        300
    );
    // A field and a function with one name are two.
    let both = Offers {
        members: Some(vec![
            known(Kind::Field, "tides Vec"),
            known(Kind::Function, "tides(days) Tide"),
            known(Kind::Function, "tides(all) Tide"),
        ]),
        names: Vec::new(),
    };
    let found = fitting(asked(""), &[], none(), &[], &both);
    assert_eq!(rows(&found), ["+tides Vec", "+tides(days) Tide"]);
}

#[test]
fn a_word_with_other_capitals_is_another_one() {
    let known = Offers {
        members: None,
        names: vec![
            known(Kind::Type, "String"),
            known(Kind::Function, "string()"),
        ],
    };
    let asked = Asked {
        typed: "string",
        is_member: false,
    };
    let found = fitting(asked, &[], ([].into_iter(), false), &[], &known);
    assert_eq!(rows(&found), ["+String"]);
}
