//! Tests of the page of the settings. The window without a folder is 1000 pixels
//! wide and high enough for every section but that of the keys. The settings have
//! the names of the file here.

use super::{Focus, Page, Part, Row, Target};
use crate::frame::{Color, Fill, FontUse, Frame, Quad, Rect, TextFont, Viewport};
use crate::settings::{SETTINGS, Section};
use crate::testing::{Place, quads_of};
use crate::ui::{App, Command, Event, Key, Language, Modifiers};
use crate::workspace::driven::{self, Driven, empty_window, folder, read};
use crate::workspace::fields::contains;

mod about;
mod changes;
mod fonts;
mod languages;
mod look;
mod search;
mod shortcuts;
mod sight;
mod tab;
mod typing;

/// The signs of the page.
const LESS: &str = "\u{2212}";
const BACK: &str = "\u{21A9}";

/// The window without its status bar, and the whole of it.
fn window() -> Viewport {
    Viewport {
        height: 1000,
        ..driven::window()
    }
}

fn whole_window() -> Viewport {
    Viewport {
        height: 1024,
        ..driven::whole_window()
    }
}

/// A window without a folder on a system in `language`, with the settings in
/// a file of `place`, that shows the page.
fn page(place: &Place, language: Language) -> Driven {
    let mut driven = empty_window(place, language);
    driven.window = Some(whole_window());
    driven.run(Command::Settings);
    driven
}

/// The lines of the settings file of `place` that set something.
fn set(place: &Place) -> Vec<String> {
    let text = crate::workspace::driven::saved(place);
    let lines = text.lines().filter(|line| line.contains('='));
    lines.map(str::to_owned).collect()
}

/// The place of the setting `name` in the table.
fn index_of(name: &str) -> usize {
    let place = SETTINGS.iter().position(|setting| setting.name() == name);
    place.unwrap_or_else(|| panic!("a setting {name}"))
}

/// The part `part` of the row of the setting `name`.
fn on(name: &str, part: Part) -> Target {
    Target::Row(Row::Setting(index_of(name)), part)
}

/// The middle of `area`.
fn middle(area: Rect) -> (f32, f32) {
    (area.x + area.width / 2.0, area.y + area.height / 2.0)
}

impl Driven {
    fn the_page(&self) -> &Page {
        self.workspace.page().expect("the page")
    }

    /// The name of the setting that is chosen; nothing while the keys are
    /// somewhere else on the page.
    fn setting(&self) -> &'static str {
        let chosen = self.the_page().chosen();
        chosen.map_or("", |index| SETTINGS[index].name())
    }

    /// What is typed as a number and what is selected of it.
    fn typed_number(&self) -> Option<(String, String)> {
        let typed = self.the_page().typed.as_ref()?;
        Some((typed.text(), typed.selected()))
    }

    /// Where the page lies in the window `above` its status bar.
    fn page_area(&self, above: &Viewport) -> (Rect, Viewport) {
        let island = self.workspace.active_island(above);
        self.workspace.page_area_on(&island).expect("the page")
    }

    /// Where `target` lies in the window, whether it shows or not.
    fn place_in(&self, target: Target, above: &Viewport) -> Option<Rect> {
        let (area, view) = self.page_area(above);
        let around = self.workspace.around(self.workspace.tabs.side());
        let own = self.the_page().laid(&view, &around).area_of(target)?;
        Some(Rect {
            x: own.x + area.x,
            y: own.y + area.y,
            ..own
        })
    }

    /// The window that the tests of the page see, without its status bar.
    fn above(&self) -> Viewport {
        self.workspace
            .islands(&self.window.unwrap_or_else(whole_window))
    }

    fn place_of(&self, target: Target) -> Rect {
        let place = self.place_in(target, &self.above());
        place.unwrap_or_else(|| panic!("{target:?}"))
    }

    /// Clicks on `target`.
    fn press_target(&mut self, target: Target) {
        let (x, y) = middle(self.place_of(target));
        self.click(x, y);
    }

    /// Shows the section of the setting `name`, unless it shows.
    fn show(&mut self, name: &str) {
        if self
            .place_in(on(name, Part::Itself), &self.above())
            .is_none()
        {
            let section = SETTINGS[index_of(name)].group().section();
            self.press_target(Target::Section(section));
        }
    }

    /// Clicks on `part` of the row of the setting `name`, whose section it shows
    /// first.
    fn press_on(&mut self, name: &str, part: Part) {
        self.show(name);
        self.press_target(on(name, part));
    }

    /// Clicks on the name of the setting `name`.
    fn press_name(&mut self, name: &str) {
        self.show(name);
        let area = self.place_of(on(name, Part::Itself));
        self.click(area.x + 20.0, area.y + 20.0);
    }

    /// Goes with the keys to the setting `name`: from the search to the sections and
    /// on to its row.
    fn go(&mut self, name: &str) {
        self.run(Command::Find);
        self.key(Key::Escape);
        self.key(Key::Down);
        self.key(Key::Home);
        let section = SETTINGS[index_of(name)].group().section();
        while self.the_page().section != section {
            self.key(Key::Down);
        }
        self.key(Key::Right);
        while self.setting() != name {
            assert!(self.key(Key::Down), "{name}");
        }
    }

    fn drawn(&mut self) -> Frame {
        let window = self.window.unwrap_or_else(whole_window);
        self.workspace.frame(&window)
    }

    /// What stands beside the sections, row by row.
    pub(in crate::workspace) fn rows_of_page(&mut self) -> Vec<String> {
        let (area, _) = self.page_area(&self.above());
        let list = 217.0;
        let beside = Rect {
            x: area.x + list,
            width: area.width - list,
            ..area
        };
        read(&self.drawn(), beside)
    }

    /// Where the controls of the setting `name` begin.
    fn controls(&self, name: &str) -> f32 {
        let words = (0..3).map(Part::Word);
        let parts = [Part::Back, Part::Less, Part::Main]
            .into_iter()
            .chain(words);
        let areas = parts.filter_map(|part| self.place_in(on(name, part), &self.above()));
        areas.map(|area| area.x).fold(f32::MAX, f32::min)
    }

    /// What the row of the setting `name` says below that name.
    fn about(&mut self, name: &str) -> String {
        self.show(name);
        let area = self.place_of(on(name, Part::Itself));
        let texts = Rect {
            width: self.controls(name) - area.x,
            ..area
        };
        read(&self.drawn(), texts).split_off(1).join(" ")
    }

    /// What its controls say, with the arrow of one that was changed.
    fn control(&mut self, name: &str) -> String {
        self.show(name);
        let area = self.place_of(on(name, Part::Itself));
        let left = self.controls(name);
        let controls = Rect {
            x: left,
            width: area.x + area.width - left,
            ..area
        };
        read(&self.drawn(), controls).join(" ")
    }

    /// The shapes in exactly the place of `target`, from the lowest one on.
    fn shapes(&mut self, target: Target) -> Vec<Quad> {
        let area = self.place_of(target);
        let mut quads = quads_of(&self.drawn());
        quads.retain(|quad| quad.rect == area);
        quads
    }

    /// Whether the switch of the setting `name` is on.
    fn is_on(&mut self, name: &str) -> bool {
        self.show(name);
        let ground = self.shapes(on(name, Part::Main))[0].color;
        ground == window().palette().accent
    }

    /// The word of the setting `name` that is marked as chosen.
    fn marked(&mut self, name: &str) -> String {
        self.show(name);
        let chosen = window().palette().chosen;
        let mut marked = Vec::new();
        for number in 0..3 {
            let target = on(name, Part::Word(number));
            if self.place_in(target, &self.above()).is_none() {
                continue;
            }
            if self.shapes(target).iter().any(|quad| quad.color == chosen) {
                let area = self.place_of(target);
                marked.extend(read(&self.drawn(), area));
            }
        }
        marked.join(" ")
    }

    /// The colour of the line around the number of the setting `name`.
    fn edge(&mut self, name: &str) -> Color {
        self.show(name);
        let (less, more) = (
            self.place_of(on(name, Part::Less)),
            self.place_of(on(name, Part::More)),
        );
        let quads = quads_of(&self.drawn());
        let edge = quads.iter().find(|quad| {
            let rect = quad.rect;
            let is_around = rect.x == less.x && rect.x + rect.width == more.x + more.width;
            is_around && rect.y == less.y && matches!(quad.fill, Fill::Edge(_))
        });
        edge.expect("an edge").color
    }

    fn with_shift(&mut self, key: Key) -> bool {
        let modifiers = Modifiers {
            shift: true,
            ..Modifiers::default()
        };
        self.send(&Event::Key { key, modifiers })
    }

    /// Which section shows, and how far it is scrolled.
    fn section(&self) -> (Section, usize) {
        (self.the_page().section, self.the_page().down.whole)
    }
}
