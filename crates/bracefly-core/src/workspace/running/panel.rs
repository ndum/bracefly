//! The panel of the program that runs or is debugged: its head with the two
//! pages, the steps and what the program does, and on the page of the debugger
//! the calls at the left and the variables at the right. The other page is the
//! terminal of the program.

use super::session::{Row, Stand};
use super::{Page, Stage};
use crate::access::{Part, Role, around};
use crate::frame::{FontMetrics, FontUse, Frame, Glyph, Layer, Mark, Quad, Rect, Viewport};
use crate::icons::Icon;
use crate::scroll::{Extent, Rest};
use crate::ui::{Command, Event, Key, Modifiers, MouseAction, Platform, Wheel};
use crate::workspace::bars::{List, strip_width};
use crate::workspace::describing::joined;
use crate::workspace::fields::contains;
use crate::workspace::lower::Lower;
use crate::workspace::overlay::{icon_in, row_height, text_in_row};
use crate::workspace::pointer::Spot;
use crate::workspace::{Keys, Workspace, label};

/// The width of the calls, in cells of the interface, and the part of the
/// panel that they have at the most.
const CALLS: f32 = 30.0;
const CALLS_PART: f32 = 0.4;

/// The buttons in the head, with their pictures.
const STEPS: [(Command, Icon); 5] = [
    (Command::Resume, Icon::Resume),
    (Command::StepOver, Icon::StepOver),
    (Command::StepInto, Icon::StepInto),
    (Command::StepOut, Icon::StepOut),
    (Command::Stop, Icon::Stop),
];

/// What lies at a point of the panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::workspace) enum Target {
    /// The name of a page.
    Page(Page),
    /// The button for this command.
    Step(Command),
    /// The one that hides the panel.
    Hide,
    /// A call, by its place.
    Call(usize),
    /// A variable, by its place.
    Variable(usize),
    /// Nothing that answers.
    Empty,
}

/// The step that a function key stands for.
const fn step_of(key: Key, modifiers: Modifiers) -> Option<Command> {
    let Modifiers {
        shift,
        control,
        alt,
    } = modifiers;
    if control || alt {
        return None;
    }
    match (key, shift) {
        (Key::Function(7), false) => Some(Command::StepInto),
        (Key::Function(8), false) => Some(Command::StepOver),
        (Key::Function(8), true) => Some(Command::StepOut),
        _ => None,
    }
}

/// Which list has the keys.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Focus {
    #[default]
    Calls,
    Variables,
}

/// Where the lists stand.
#[derive(Debug, Default)]
pub(super) struct Lists {
    focus: Focus,
    /// The chosen variable.
    row: usize,
    /// The first call and the first variable that show, with what the wheel
    /// turned beyond them.
    first_call: usize,
    first: usize,
    rests: [Rest; 2],
}

#[cfg(test)]
impl Lists {
    pub(super) const fn row(&self) -> usize {
        self.row
    }
}

/// Where the parts of the panel are, in physical pixels from the corner of the
/// islands.
struct Places {
    area: Rect,
    /// The names of the pages.
    pages: [(Page, Rect, String); 2],
    steps: Vec<(Command, Icon, Rect)>,
    /// Where the text begins that says what the program does.
    text: f32,
    hide: Rect,
    /// The lists, below their titles.
    calls: Rect,
    variables: Rect,
    /// How many rows they show.
    rows: usize,
}

impl Places {
    fn target(&self, (x, y): (f32, f32), page: Page, viewport: &Viewport) -> Target {
        let page_at = self.pages.iter().find(|(_, area, _)| contains(area, x, y));
        if let Some((page, ..)) = page_at {
            return Target::Page(*page);
        }
        let step_at = self.steps.iter().find(|(_, _, area)| contains(area, x, y));
        if let Some((command, ..)) = step_at {
            return Target::Step(*command);
        }
        if contains(&self.hide, x, y) {
            return Target::Hide;
        }
        let row = |list: &Rect| {
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "a row of the list, not below zero"
            )]
            let row = ((y - list.y) / row_height(viewport)) as usize;
            Some(row).filter(|row| contains(list, x, y) && *row < self.rows)
        };
        if page == Page::Output {
            return Target::Empty;
        }
        let call = row(&self.calls).map(Target::Call);
        call.or_else(|| row(&self.variables).map(Target::Variable))
            .unwrap_or(Target::Empty)
    }
}

impl Workspace {
    fn run_places(&self, viewport: &Viewport) -> Option<Places> {
        if !self.shows(Lower::Run) {
            return None;
        }
        let (head, area) = self.lower_island(viewport)?;
        let (chrome, font) = (viewport.chrome, &viewport.interface);
        let inset = chrome.inset.max((4.0 * viewport.scale).round());
        let side = (head - inset).round();
        let top = area.y + ((head - side) / 2.0).round();
        let gap = (chrome.gap / 4.0).round();
        let mut x = area.x + inset;
        let mut page = |page: Page, english: &str, german: &str| {
            let name = self.language.pick(english, german).into_owned();
            let width = ((label::width(font, &name) + 2.4) * font.cell_width).ceil();
            let area = Rect {
                x,
                y: top,
                width,
                height: side,
            };
            x += width + gap;
            (page, area, name)
        };
        let pages = [
            page(Page::Debugger, "Debugger", "Debugger"),
            page(Page::Output, "Output", "Ausgabe"),
        ];
        x += font.cell_width.round();
        let mut steps = Vec::new();
        let hide = Rect {
            x: area.x + area.width - inset - side,
            y: top,
            width: side,
            height: side,
        };
        for (command, icon) in STEPS {
            if x + side > hide.x {
                break;
            }
            steps.push((command, icon, Rect { x, ..hide }));
            x += side;
        }
        let row = row_height(viewport);
        // A title stands above each list.
        let list_top = area.y + head + row;
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "the rows of a window, not below zero"
        )]
        let rows = ((area.y + area.height - inset - list_top) / row).max(0.0) as usize;
        let width = (CALLS * font.cell_width)
            .min(area.width * CALLS_PART)
            .round();
        #[expect(clippy::cast_precision_loss, reason = "a few rows")]
        let calls = Rect {
            x: area.x,
            y: list_top,
            width,
            height: rows as f32 * row,
        };
        Some(Places {
            area,
            pages,
            steps,
            text: x + font.cell_width.round(),
            hide,
            calls,
            variables: Rect {
                x: area.x + width,
                width: area.width - width,
                ..calls
            },
            rows,
        })
    }

    /// Whether the calls or the variables have the keys.
    pub(in crate::workspace) fn has_list_keys(&self) -> bool {
        self.is_in(Lower::Run) && !self.shows_output()
    }

    /// The rows of the variables.
    fn variable_rows(&self) -> Vec<Row> {
        let stand = self.running.session().and_then(super::Session::stand);
        stand
            .map(|stand| stand.variables.rows())
            .unwrap_or_default()
    }

    /// What in the panel shows that the pointer is there.
    pub(in crate::workspace) fn run_spot_at(
        &self,
        x: f32,
        y: f32,
        viewport: &Viewport,
    ) -> Option<Spot> {
        let places = self.run_places(viewport)?;
        if !contains(&places.area, x, y) {
            return None;
        }
        let target = places.target((x, y), self.running.page, viewport);
        let is_there = match target {
            Target::Empty => false,
            Target::Step(command) => self.can_run_command(command),
            Target::Call(row) => row + self.running.lists.first_call < self.call_count(),
            Target::Variable(row) => row + self.running.lists.first < self.variable_rows().len(),
            Target::Page(_) | Target::Hide => true,
        };
        is_there.then_some(Spot::Run(target))
    }

    fn call_count(&self) -> usize {
        let stand = self.running.session().and_then(super::Session::stand);
        stand.map_or(0, |stand| stand.calls.len())
    }

    /// Hands `event` to what runs: its commands always, the mouse over its
    /// panel, and the keys while its lists have them; `None` when the event goes
    /// on as usual, otherwise whether anything changed.
    pub(in crate::workspace) fn run_event(
        &mut self,
        event: &Event,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> Option<bool> {
        if let Event::Command(command) = event
            && let Some(changed) = self.run_command(*command, viewport, platform)
        {
            return Some(changed);
        }
        if let Event::Mouse {
            action: MouseAction::Press { .. },
            x,
            y,
            ..
        } = event
            && let Some(part) = self.start_part_beside_tabs(*x, *y, viewport)
        {
            return Some(self.press_starter(part, viewport, platform));
        }
        // The menu bar of macOS does not get the keys of a terminal, and the
        // program that stands reads none.
        if let Event::Key { key, modifiers } = event
            && platform.has_keys_of_macos()
            && self.is_in_terminal()
            && self.is_standing()
            && let Some(command) = step_of(*key, *modifiers)
        {
            return self.run_command(command, viewport, platform);
        }
        let places = self.run_places(viewport)?;
        let has_keys = self.has_list_keys();
        match event {
            Event::Mouse {
                action: MouseAction::Press { .. },
                x,
                y,
                ..
            } if contains(&places.area, *x, *y) => {
                let target = places.target((*x, *y), self.running.page, viewport);
                // The lines of the terminal are its own.
                if target == Target::Empty && self.shows_output() && *y >= places.calls.y {
                    return None;
                }
                self.press_in_run(target, viewport, platform)
            }
            Event::Scroll { wheel, x, y }
                if contains(&places.area, *x, *y) && !self.shows_output() =>
            {
                Some(self.scroll_run(wheel, *x, &places, viewport))
            }
            Event::Key { key, modifiers } if has_keys => {
                Some(self.run_key(*key, *modifiers, &places, viewport, platform))
            }
            Event::Command(command) if has_keys => {
                let key = command.list_key()?;
                Some(self.run_key(key, Modifiers::default(), &places, viewport, platform))
            }
            // Nothing is typed there.
            Event::Text(_) if has_keys => Some(false),
            _ => None,
        }
    }

    fn press_in_run(
        &mut self,
        target: Target,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> Option<bool> {
        match target {
            Target::Page(page) => {
                self.show_run(page);
                self.enter_lower();
            }
            // The keys stay where they are, so that the next step can come from
            // there.
            Target::Step(command) => return self.run_command(command, viewport, platform),
            Target::Hide => return Some(self.hide_lower()),
            Target::Call(row) => {
                self.enter_lower();
                self.running.lists.focus = Focus::Calls;
                self.choose_call(row + self.running.lists.first_call, viewport, platform);
            }
            Target::Variable(row) => {
                self.enter_lower();
                let row = row + self.running.lists.first;
                let count = self.variable_rows().len();
                self.running.lists.focus = Focus::Variables;
                if row < count {
                    self.running.lists.row = row;
                    self.toggle_variable(row);
                }
            }
            Target::Empty => self.enter_lower(),
        }
        Some(true)
    }

    /// Opens the variable in `row` or closes it; returns whether it has parts.
    fn toggle_variable(&mut self, row: usize) -> bool {
        let run = self.running.run.as_mut();
        let session = run.and_then(super::Run::session_mut);
        session.is_some_and(|session| session.toggle(row))
    }

    /// Shows the place and the variables of call `index`.
    fn choose_call(&mut self, index: usize, viewport: &Viewport, platform: &mut dyn Platform) {
        let run = self.running.run.as_mut();
        let session = run.and_then(super::Run::session_mut);
        let place = session.and_then(|session| {
            session.choose_call(index).then_some(())?;
            let call = session.stand()?.calls.get(index)?;
            Some((call.path.clone()?, call.line))
        });
        self.running.lists.row = 0;
        self.running.lists.first = 0;
        if let Some((path, line)) = place {
            self.show_place(&path, line, viewport, platform);
        }
    }

    /// A key while the lists have the keys.
    fn run_key(
        &mut self,
        key: Key,
        modifiers: Modifiers,
        places: &Places,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        if key == Key::Escape {
            self.keys = Keys::Text;
            return true;
        }
        if modifiers != Modifiers::default() {
            return false;
        }
        if key == Key::Tab {
            let focus = &mut self.running.lists.focus;
            *focus = match focus {
                Focus::Calls => Focus::Variables,
                Focus::Variables => Focus::Calls,
            };
            return true;
        }
        let rows = self.variable_rows();
        let stand = self.running.session().and_then(super::Session::stand);
        let Some((calls, chosen)) = stand.map(|stand| (stand.calls.len(), stand.chosen)) else {
            return false;
        };
        // A panel can be too low for a row.
        let shown = places.rows.max(1);
        let page = shown.max(2) - 1;
        let moved = |row: usize, count: usize| {
            let last = count.saturating_sub(1);
            Some(
                match key {
                    Key::Up => row.saturating_sub(1),
                    Key::Down => row + 1,
                    Key::PageUp => row.saturating_sub(page),
                    Key::PageDown => row + page,
                    Key::Home => 0,
                    Key::End => last,
                    _ => return None,
                }
                .min(last),
            )
        };
        match self.running.lists.focus {
            Focus::Calls => {
                let Some(next) = moved(chosen, calls) else {
                    // Enter leads to the text of the call that shows.
                    if key == Key::Enter {
                        self.keys = Keys::Text;
                    }
                    return key == Key::Enter;
                };
                let first = &mut self.running.lists.first_call;
                *first = (*first).clamp((next + 1).saturating_sub(shown), next);
                self.choose_call(next, viewport, platform);
                next != chosen
            }
            Focus::Variables => {
                let row = self.running.lists.row.min(rows.len().saturating_sub(1));
                let Some(own) = rows.get(row) else {
                    return false;
                };
                let next = moved(row, rows.len()).or_else(|| match key {
                    // To what it is a part of.
                    Key::Left if !own.is_open => rows[..row]
                        .iter()
                        .rposition(|above| above.depth < own.depth),
                    Key::Right if own.is_open => Some((row + 1).min(rows.len() - 1)),
                    _ => None,
                });
                if let Some(next) = next {
                    let lists = &mut self.running.lists;
                    lists.row = next;
                    lists.first = lists.first.clamp((next + 1).saturating_sub(shown), next);
                    return next != row;
                }
                matches!(key, Key::Left | Key::Right | Key::Enter) && self.toggle_variable(row)
            }
        }
    }

    /// The wheel over the list at `x`.
    fn scroll_run(&mut self, wheel: &Wheel, x: f32, places: &Places, viewport: &Viewport) -> bool {
        let turned = wheel.rows(places.rows, row_height(viewport));
        let counts = [self.call_count(), self.variable_rows().len()];
        let lists = &mut self.running.lists;
        let index = usize::from(x >= places.variables.x);
        let first = [&mut lists.first_call, &mut lists.first];
        let [calls, variables] = first;
        let first = if index == 0 { calls } else { variables };
        let last = counts[index].saturating_sub(places.rows);
        lists.rests[index].scroll(first, turned, last)
    }

    /// The variables as a list with a scroll bar, or the lines of the terminal.
    pub(in crate::workspace) fn run_list(&self, viewport: &Viewport) -> Option<List> {
        if self.shows_output() {
            return self.terminal_list(viewport);
        }
        let places = self.run_places(viewport)?;
        let count = self.variable_rows().len();
        Some(List {
            rows: places.variables,
            extent: Extent::of_rows(self.running.lists.first, places.rows, count),
        })
    }

    /// How far the panel is scrolled, for the scroll bars.
    pub(in crate::workspace) fn run_scroll(&self) -> Option<(u64, usize)> {
        if self.shows_output() {
            return self.terminal_scroll();
        }
        Some((0, self.running.lists.first))
    }

    /// Scrolls the variables or the terminal to the row nearest to `place`.
    pub(in crate::workspace) fn scroll_run_to(&mut self, place: f64, viewport: &Viewport) -> bool {
        if self.shows_output() {
            return self.scroll_terminal_to(place);
        }
        let Some(places) = self.run_places(viewport) else {
            return false;
        };
        let last = self.variable_rows().len().saturating_sub(places.rows);
        let lists = &mut self.running.lists;
        lists.rests[1].go(&mut lists.first, place, last)
    }

    /// Draws the panel into `frame`, whose places count from the edge of the
    /// tree.
    pub(in crate::workspace) fn draw_run(&mut self, viewport: &Viewport, frame: &mut Frame) {
        let Some(places) = self.run_places(viewport) else {
            return;
        };
        let left = self.beside_tree(viewport);
        self.draw_run_head(&places, left, viewport, frame);
        if self.shows_output() {
            self.draw_terminal(viewport, frame);
            return;
        }
        // What went away can have been what showed last.
        let counts = [self.call_count(), self.variable_rows().len()];
        let lists = &mut self.running.lists;
        lists.first_call = lists.first_call.min(counts[0].saturating_sub(places.rows));
        lists.first = lists.first.min(counts[1].saturating_sub(places.rows));
        lists.row = lists.row.min(counts[1].saturating_sub(1));
        self.draw_lists(&places, left, viewport, frame);
    }

    fn draw_run_head(&self, places: &Places, left: f32, viewport: &Viewport, frame: &mut Frame) {
        let (palette, font) = (viewport.palette(), viewport.interface);
        let corner = viewport.chrome.corner;
        let moved = |area: &Rect| Rect {
            x: area.x - left,
            ..*area
        };
        let has_keys = self.is_in(Lower::Run);
        let on = |target: Target| self.pointer.is_on(Spot::Run(target));
        if viewport.describes {
            self.describe_run_head(places, left, viewport, frame);
        }
        for (page, area, name) in &places.pages {
            let area = moved(area);
            let is_active = *page == self.running.page;
            let ground = if is_active {
                Some(palette.tab)
            } else {
                on(Target::Page(*page)).then_some(palette.hover)
            };
            if let Some(color) = ground {
                frame.quads.push(Quad::round(area, color, corner));
            }
            let color = if is_active && has_keys {
                palette.name
            } else {
                palette.secondary
            };
            let baseline = label::baseline_in(&font, area.y, area.height);
            let start = area.x + 1.2 * font.cell_width;
            label::put(
                &mut frame.glyphs,
                &viewport.interface,
                name,
                start,
                baseline,
                color,
                f32::MAX,
            );
        }
        for (command, icon, area) in &places.steps {
            let area = moved(area);
            let can_run = self.can_run_command(*command);
            if can_run && on(Target::Step(*command)) {
                frame.quads.push(Quad::round(area, palette.hover, corner));
            }
            let color = match command {
                Command::Resume => palette.start,
                Command::Stop => palette.point,
                _ => palette.secondary,
            };
            let color = if can_run {
                color
            } else {
                color.with_alpha(FADED)
            };
            let size = (area.width * 0.62).round();
            frame.icons.push(icon_in(&area, *icon, size, color));
        }
        let hide = moved(&places.hide);
        if on(Target::Hide) {
            frame.quads.push(Quad::round(hide, palette.hover, corner));
        }
        let size = (hide.width * 0.62).round();
        frame
            .icons
            .push(icon_in(&hide, Icon::Hide, size, palette.secondary));
        let text = self.run_text();
        let room = (places.hide.x - places.text) / font.cell_width - 1.0;
        if room > 4.0 {
            let has_failed = self.running.run.as_ref().is_some_and(|run| {
                matches!(
                    run.stage,
                    Stage::Ended(super::End::Failed(_) | super::End::NotBuilt)
                )
            });
            let color = if has_failed {
                palette.failed
            } else {
                palette.dim
            };
            let line = text.lines().next().unwrap_or_default();
            let line = label::fitted(&font, line, room);
            let baseline = label::baseline_in(&font, hide.y, hide.height);
            let start = places.text - left;
            label::put(
                &mut frame.glyphs,
                &viewport.interface,
                &line,
                start,
                baseline,
                color,
                f32::MAX,
            );
        }
    }

    /// The pages of the panel, its buttons and what it says of the program, for whoever
    /// reads them aloud.
    fn describe_run_head(
        &self,
        places: &Places,
        left: f32,
        viewport: &Viewport,
        frame: &mut Frame,
    ) {
        let moved = |area: &Rect| Rect {
            x: area.x - left,
            ..*area
        };
        let areas = places.pages.iter().map(|(_, area, _)| *area);
        if let Some(area) = areas.reduce(around) {
            let count = places.pages.len();
            let tabs = places.pages.iter().enumerate();
            let tabs = tabs.map(|(index, (page, area, name))| {
                let own = Part::new(Role::Tab, name.as_str(), moved(area));
                let own = own.keyed(index).placed(index, count);
                own.selected(*page == self.running.page)
            });
            let name = self.word("Run and Debug", "Ausführen und Debuggen");
            let list = Part::new(Role::TabList, name, moved(&area)).keyed("run");
            frame.parts.push(list.with(tabs));
        }
        let steps = places.steps.iter().map(|(command, _, area)| {
            let own = Part::new(Role::Button, self.name_of(*command), moved(area));
            let own = own.unnamed(self.keys_of(*command));
            own.enabled(self.can_run_command(*command))
        });
        let hide = self.word("Hide", "Ausblenden");
        let hide = Part::new(Role::Button, hide, moved(&places.hide)).keyed("hide run");
        let hide = hide.unnamed(self.keys_of(Command::ToggleDebugger));
        let line = Rect {
            x: places.text - left,
            width: (places.hide.x - places.text).max(viewport.interface.cell_width),
            ..moved(&places.hide)
        };
        let text = self.run_text();
        let said = text.lines().next().unwrap_or_default();
        let said = Part::new(Role::Label, said, line).keyed("run text").live();
        frame.parts.extend(steps.chain([hide, said]));
    }

    /// The calls and the variables beside each other, with their titles.
    fn draw_lists(&self, places: &Places, left: f32, viewport: &Viewport, frame: &mut Frame) {
        let palette = viewport.palette();
        let inset = viewport.chrome.inset.max((4.0 * viewport.scale).round());
        let row_height = row_height(viewport);
        let thin = viewport.scale.round().max(1.0);
        let title_top = places.calls.y - row_height;
        // The lines between the head, the calls and the variables.
        for line in [
            Rect {
                x: places.area.x - left,
                y: title_top,
                width: places.area.width,
                height: thin,
            },
            Rect {
                x: places.variables.x - left,
                y: title_top,
                width: thin,
                height: places.area.y + places.area.height - title_top,
            },
        ] {
            frame.quads.push(Quad::new(line, palette.border));
        }
        for (area, english, german) in [
            (&places.calls, "Call stack", "Aufrufliste"),
            (&places.variables, "Variables", "Variablen"),
        ] {
            let title = self.language.pick(english, german);
            let start = area.x - left + 2.0 * inset;
            let baseline = title_top + text_in_row(viewport);
            let glyphs = &mut frame.glyphs;
            label::put(
                glyphs,
                &viewport.interface,
                &title,
                start,
                baseline,
                palette.dim,
                f32::MAX,
            );
        }
        let list = |role, english: &str, german: &str, area: &Rect| {
            let area = Rect {
                x: area.x - left,
                ..*area
            };
            Part::new(role, self.word(english, german), area)
        };
        let mut told_calls = list(Role::List, "Call stack", "Aufrufliste", &places.calls);
        let mut told_values = list(Role::Tree, "Variables", "Variablen", &places.variables);
        let Some(stand) = self.running.session().and_then(super::Session::stand) else {
            if viewport.describes {
                frame.parts.extend([told_calls, told_values]);
            }
            return;
        };
        let mut lines = Lines::new(viewport, left, inset);
        let onto = (places, &mut lines);
        self.draw_calls(stand, onto, &mut told_calls, (viewport, frame));
        let onto = (places, &mut lines);
        self.draw_variables(stand, onto, &mut told_values, (viewport, frame));
        if viewport.describes {
            frame.parts.extend([told_calls, told_values]);
        }
        frame.layers.push(lines.layer);
    }

    /// Whether the row of one of the lists has the keys, which is the one that `is_chosen`
    /// in the list `focus`.
    fn has_run_keys(&self, is_chosen: bool, focus: Focus) -> bool {
        let has_keys = self.is_in(Lower::Run) && !self.is_covered();
        is_chosen && has_keys && self.running.lists.focus == focus
    }

    /// The ground of a row in the list `focus`, which is `spot` for the mouse.
    fn draw_ground_of_run(
        &self,
        (is_chosen, focus): (bool, Focus),
        spot: Target,
        area: Rect,
        (viewport, lines): (&Viewport, &mut Lines),
    ) {
        let palette = viewport.palette();
        let color = if self.has_run_keys(is_chosen, focus) {
            Some(palette.chosen)
        } else if is_chosen && focus == Focus::Calls {
            Some(palette.open_file)
        } else {
            self.pointer.is_on(Spot::Run(spot)).then_some(palette.hover)
        };
        if let Some(color) = color {
            let ground = Quad::round(area, color, viewport.chrome.corner);
            lines.layer.quads.push(ground);
        }
    }

    /// The calls that led to where the program stands, each with its place.
    fn draw_calls(
        &self,
        stand: &Stand,
        (places, lines): (&Places, &mut Lines),
        told: &mut Part,
        (viewport, frame): (&Viewport, &mut Frame),
    ) {
        let palette = viewport.palette();
        let lists = &self.running.lists;
        let own_file = { stand.calls.get(stand.own) }.and_then(|call| call.path.as_deref());
        let calls = stand.calls.iter().enumerate().skip(lists.first_call);
        for (row, (index, call)) in calls.take(places.rows).enumerate() {
            let area = lines.row(&places.calls, row);
            let is_chosen = index == stand.chosen;
            let list = (is_chosen, Focus::Calls);
            self.draw_ground_of_run(list, Target::Call(row), area, (viewport, lines));
            let path = call.path.as_deref();
            let place = match path.and_then(|path| path.file_name()) {
                Some(name) if path != own_file => {
                    format!("{}:{}", name.to_string_lossy(), call.line)
                }
                Some(_) => {
                    let word = self.language.pick("Line", "Zeile");
                    format!("{word} {}", call.line)
                }
                None => String::new(),
            };
            if viewport.describes {
                let own = Part::new(Role::ListItem, call.name.as_str(), area).keyed(index);
                let own = own.about(place.as_str()).placed(index, stand.calls.len());
                let is_focused = self.has_run_keys(is_chosen, Focus::Calls);
                told.parts.push(own.selected(is_chosen).focused(is_focused));
            }
            let end = lines.right(&place, &area, viewport, frame);
            let color = if call.is_foreign || path.is_none() {
                palette.dim
            } else {
                palette.name
            };
            let start = area.x + lines.inset;
            lines.code(&call.name, start, end, &area, color);
        }
    }

    /// The variables of the chosen call as a tree, with their values.
    fn draw_variables(
        &self,
        stand: &Stand,
        (places, lines): (&Places, &mut Lines),
        told: &mut Part,
        (viewport, frame): (&Viewport, &mut Frame),
    ) {
        let (palette, font) = (viewport.palette(), viewport.interface);
        let lists = &self.running.lists;
        let step = (font.cell_width * 1.8).round();
        let rows = stand.variables.rows();
        let shown = rows.iter().enumerate().skip(lists.first).take(places.rows);
        for (row, (index, variable)) in shown.enumerate() {
            let mut area = lines.row(&places.variables, row);
            area.width -= strip_width(viewport) / 2.0;
            let is_chosen = index == lists.row;
            let list = (is_chosen, Focus::Variables);
            self.draw_ground_of_run(list, Target::Variable(row), area, (viewport, lines));
            if viewport.describes {
                let fresh = self.word("changed", "geändert");
                let fresh = if variable.is_fresh {
                    fresh.as_str()
                } else {
                    ""
                };
                let value = variable.value.replace(['\n', '\r', '\t'], " ");
                let mut own = Part::new(Role::TreeItem, variable.name.as_str(), area);
                if variable.has_parts() {
                    own = own.open(variable.is_open);
                }
                let own = own.keyed(index).valued(value).deep(variable.depth);
                let own = own.about(joined([&variable.kind, fresh]));
                let is_focused = self.has_run_keys(is_chosen, Focus::Variables);
                told.parts.push(own.selected(is_chosen).focused(is_focused));
            }
            #[expect(clippy::cast_precision_loss, reason = "a few levels")]
            let start = area.x + lines.inset + variable.depth as f32 * step;
            if variable.has_parts() {
                let icon = if variable.is_open {
                    Icon::Opened
                } else {
                    Icon::Closed
                };
                frame.icons.push(Mark {
                    icon,
                    x: start,
                    y: area.y + ((area.height - step) / 2.0).round(),
                    size: step,
                    color: palette.dim,
                });
            }
            let end = lines.right(&variable.kind, &area, viewport, frame);
            let start = start + step + font.cell_width / 2.0;
            let after = lines.code(&variable.name, start, end, &area, palette.name);
            if variable.value.is_empty() {
                continue;
            }
            let after = lines.code("=", after + lines.font.cell_width, end, &area, palette.dim);
            let value = variable.value.replace(['\n', '\r', '\t'], " ");
            let start = after + lines.font.cell_width;
            let after = lines.code(&value, start, end, &area, palette.text);
            if variable.is_fresh && after > start {
                let over = (2.0 * viewport.scale).round();
                let fresh = Rect {
                    x: start - over,
                    y: area.y + over,
                    width: after - start + 2.0 * over,
                    height: area.height - 2.0 * over,
                };
                lines
                    .layer
                    .quads
                    .push(Quad::round(fresh, palette.fresh, over));
            }
        }
    }
}

/// How much a button shows that can do nothing now, out of 255.
pub(super) const FADED: u8 = 0x59;

/// The rows of the lists, whose names and values are in the font of the text,
/// as far as that fits into a row. They are a layer, which lies below what the
/// frame itself has, so the grounds of the rows belong into it.
struct Lines {
    layer: Layer,
    /// The measures of that font.
    font: FontMetrics,
    height: f32,
    left: f32,
    inset: f32,
}

impl Lines {
    fn new(viewport: &Viewport, left: f32, inset: f32) -> Self {
        let height = row_height(viewport);
        let is_low = viewport.text.height <= height && viewport.text.cell_width > 0.0;
        let (font, metrics) = if is_low {
            (FontUse::TEXT, viewport.text)
        } else {
            (FontUse::INTERFACE, viewport.interface)
        };
        Self {
            layer: Layer {
                font,
                ..Layer::default()
            },
            font: metrics,
            height,
            left,
            inset,
        }
    }

    /// The area of row `row` of those that show of `list`.
    fn row(&self, list: &Rect, row: usize) -> Rect {
        #[expect(clippy::cast_precision_loss, reason = "a few rows")]
        let top = list.y + row as f32 * self.height;
        let inset = (self.inset / 2.0).round();
        Rect {
            x: list.x - self.left + inset,
            y: top,
            width: list.width - 2.0 * inset,
            height: self.height,
        }
    }

    /// Draws `text` at the right end of `area` in the font of the interface;
    /// returns where the room before it ends.
    fn right(&self, text: &str, area: &Rect, viewport: &Viewport, frame: &mut Frame) -> f32 {
        let font = &viewport.interface;
        let end = area.x + area.width - self.inset;
        let text = label::fitted(font, text, area.width * 0.4 / font.cell_width);
        if text.is_empty() {
            return end;
        }
        let start = end - label::width(font, &text) * font.cell_width;
        let baseline = area.y + text_in_row(viewport);
        let color = viewport.palette().dim;
        label::put(
            &mut frame.glyphs,
            &viewport.interface,
            &text,
            start,
            baseline,
            color,
            f32::MAX,
        );
        start - font.cell_width
    }

    /// Draws `text` from `start` on in the font of the text, cut at `end`;
    /// returns where it ends.
    fn code(
        &mut self,
        text: &str,
        start: f32,
        end: f32,
        area: &Rect,
        color: crate::frame::Color,
    ) -> f32 {
        let font = self.font;
        // In the middle of the row, whatever its own height is.
        let baseline = label::baseline_in(&font, area.y, area.height);
        let room = (end - start) / font.cell_width;
        if room < 1.0 {
            return start;
        }
        let text = label::fitted(&font, text, room);
        let glyphs: &mut Vec<Glyph> = &mut self.layer.glyphs;
        label::put(glyphs, &font, &text, start, baseline, color, f32::MAX)
    }
}
