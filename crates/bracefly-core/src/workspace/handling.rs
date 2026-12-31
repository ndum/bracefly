//! The way of an event through a window: who gets it first, what follows every one of them, and
//! when the window is to wake up again. What the commands of the window do is in
//! [`super::commanding`].

use super::pointer::Held;
use super::preview::Mode;
use super::search;
use super::sides::Island;
use crate::access::Span;
use crate::composition::Composition;
use crate::frame::Viewport;
use crate::ui::{App, Command, Event, Key, MouseAction, Platform};
use std::rc::Rc;
use std::time::{Duration, Instant};

use super::{Keys, Look, Workspace};

impl Workspace {
    /// Tells the other windows when a text that they may show changed, or how
    /// it shows. Returns whether a text of any window did.
    pub(super) fn tell_others(&self, platform: &mut dyn Platform) -> bool {
        let (changed, others) = self.editor.borrow().texts_changed(self.id, |document| {
            let closing = self.closing.iter().map(|closing| &closing.tab);
            let tabs = self.tabs.iter().chain(closing);
            tabs.filter(|tab| Rc::ptr_eq(&tab.doc, document)).count()
        });
        for window in others {
            platform.post_to_window(window, Event::TextsChanged);
        }
        changed
    }

    /// What shows besides the texts and the lists.
    pub(super) fn look(&self) -> Look {
        let tab = self.tabs.active();
        Look {
            boxes: [
                self.chooser.is_some() || self.dialog.is_some(),
                self.recall.is_some(),
                self.field.is_some(),
                self.is_typing_number(),
            ],
            waits: self.waits_for_shortcut(),
            lands: matches!(self.pointer.held, Some(Held::Tab(held)) if held.over.is_some()),
            keys: self.keys,
            side: self.tabs.side(),
            bar: tab.and_then(|tab| tab.bar.as_ref()).map(search::Bar::look),
            scrolled: self.scrolled(),
        }
    }

    /// Handles `event`, and what was typed ahead for a text that is there by
    /// now: before it, because a frame can have brought the text, and behind
    /// it. `viewport` is the part of the window that the islands have, from
    /// whose corner all places count.
    pub(super) fn handle_above(
        &mut self,
        event: &Event,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        let mut changed = self.hand_on_typed(viewport, platform);
        changed |= self.handle_one(event, viewport, platform);
        changed | self.hand_on_typed(viewport, platform)
    }

    /// Handles `event` and does what follows every event.
    pub(super) fn handle_one(
        &mut self,
        event: &Event,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        let mut entered = false;
        if let Event::Pointer(at) = event {
            self.pointer.at = *at;
            self.tell_moved(viewport);
            // Most moves change nothing, and what waits for its time goes on
            // waiting. The others go the way of every event, which sees to
            // that time again, as does the first one after a rest.
            let waits = self.tip.is_waiting();
            entered = self.tip.follow(*at, Instant::now());
            entered |= self.follow_pointer(viewport) || self.has_stale_preview(viewport);
            if !entered && (waits || !self.tip.is_waiting()) {
                return false;
            }
        } else if event.is_input() || matches!(event, Event::Focus(_)) {
            entered = self.tip.hide(Instant::now());
        }
        if self.hints.is_empty() {
            self.learn_hints(platform);
        }
        if let Event::Focus(true) = event {
            self.editor.borrow_mut().used(self.id);
        }
        self.follow_moves();
        self.before_event(event);
        self.end_deletions(event);
        self.is_decided &= !event.is_input();
        if let (Event::Command(_), Some(tab)) = (event, self.tabs.active()) {
            tab.doc_mut().view.seal();
        }
        let look = self.look();
        let mut changed = self.stay(event) | entered;
        changed |= self.handle_event(event, viewport, platform);
        changed |= self.follow_closing(Some(Instant::now()), platform);
        // What was asked for in the files of folders goes on, and a window or a
        // folder that waited for them closes.
        changed |= self.follow_replacings(viewport, platform);
        changed |= self.follow_leaving(platform);
        // The texts that are there by now, above all that of a file that the
        // event opened.
        changed |= self.follow_readings() | self.follow_wanted(viewport);
        changed |= self.editor.borrow_mut().follow_breakpoints();
        changed |= self.follow_renewals(platform);
        // The settings count at once in every window.
        changed |= self.follow_settings(viewport, platform);
        // A program that was started goes on.
        changed |= self.follow_run(viewport, platform);
        // A text that was formatted takes the place of the one before.
        changed |= self.follow_formatting(viewport, platform);
        // What the languages need shows on the page of the settings, and so does what
        // is known of a newer version and what the program takes at the moment.
        changed |= self.follow_needs(event, platform);
        changed |= self.follow_updates(platform);
        changed |= self.follow_facts(viewport.scale, platform);
        // The outline of a file comes into its box.
        changed |= self.follow_outline(viewport, platform);
        // What was typed gets the words that complete it.
        changed |= self.follow_completion(event, platform);
        // And above a call stands what the function takes.
        changed |= self.follow_parameters(event, platform);
        changed |= self.follow_terminals();
        // What was asked of the search, and the matches of a large text, which
        // are found again once the typing pauses.
        changed |= self.follow_search(viewport, platform);
        // What the repository says of the files.
        changed |= self.follow_repository(event, viewport, platform);
        // What a file had before stands against what it has now.
        changed |= self.follow_choice(viewport);
        changed |= self.follow_histories(viewport, platform);
        changed |= self.follow_choice(viewport);
        self.follow_history(event, platform);
        self.after_event(event);
        self.follow_field(viewport);
        self.follow_rows(viewport);
        self.settle_tree(viewport);
        self.follow_page(viewport);
        // The previews go by what the texts say now.
        changed |= self.follow_previews(viewport, Some(platform));
        let looks = self.look();
        changed |= look != looks;
        // Where one press opens a box or a list, the second one of a double
        // click would close it.
        let mut boxes = looks.boxes.iter().zip(look.boxes);
        self.pressed_in_box |= boxes.any(|(is_open, was_open)| *is_open && !was_open);
        // The bars of what was scrolled show for a while, and what lies below
        // the pointer can be something else now.
        let now = Instant::now();
        self.bars.scrolled(&look.scrolled, &looks.scrolled, now);
        changed |= self.bars.expire(now);
        changed |= self.follow_pointer(viewport);
        // The folder search starts once the typing in its panel pauses.
        let (started, panel) = self.schedule_panel(platform);
        changed |= started;
        // Saving follows every event. It comes before the windows are told of
        // the texts, because a save can tidy its text first.
        let (tidied, saves) = self.schedule_saves(platform);
        changed |= tidied;
        // What no save writes is copied.
        let copies = self.schedule_copies(platform);
        if self.tell_others(platform) || matches!(event, Event::TextsChanged) {
            self.keep_up();
        }
        // Watching and the session follow every event, too.
        self.update_watches(platform);
        if changed || matches!(event, Event::Focus(_)) {
            self.update_record(platform);
        }
        self.release_waits(platform);
        let session = self.editor.borrow_mut().write_session_when_due(platform);
        let search = self.search_wait();
        let now = Instant::now();
        let bars = self.bars.wait(now);
        let drag = self.drag_wait(now);
        let drag = drag.into_iter().chain(self.terminal_wait(now)).min();
        let reading = self.reading_wait();
        let replacing = self.replacing_wait();
        let run = self.run_wait(now);
        let repository = self.repository_wait(now);
        let tip = self.tip.wait(now);
        let formatting = self.formatting.wait(now);
        let waits = [
            reading, replacing, saves, copies, session, search, panel, bars, drag, run, repository,
            tip, formatting,
        ];
        if let Some(wait) = waits.into_iter().flatten().min() {
            platform.wake_after(wait);
        }
        changed
    }

    /// Ends the command line tools that waited for files whose tabs all closed.
    pub(super) fn release_waits(&self, platform: &mut dyn Platform) {
        let released = self.editor.borrow_mut().released_waits();
        for wait in released {
            platform.release_wait(wait);
        }
    }

    /// A press on something beside the text ends the name field of the tree,
    /// which can bring another file, and closes the list of a search field.
    pub(super) fn press_elsewhere(&mut self, viewport: &Viewport, platform: &mut dyn Platform) {
        self.end_field(true, viewport, platform);
        self.recall = None;
    }

    /// Handles `event`, which comes from the system, from another window or from
    /// work in the background. It goes past everything that is open; what the
    /// user does in the window goes the way of [`Self::handle_event`].
    pub(super) fn take_news(
        &mut self,
        event: &Event,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        match event {
            Event::Tick => {
                let now = Instant::now();
                self.drag_on(now, viewport) | self.drag_terminal_on(now, viewport)
            }
            // What it changes is done around this function.
            Event::Pointer(_) => false,
            Event::Focus(focused) => {
                // A window that loses the focus saves its files, and no keys come to it
                // any more.
                if !focused {
                    for index in 0..self.tabs.len() {
                        self.save_soon(index);
                    }
                    self.stop_waiting();
                }
                let had = std::mem::replace(&mut self.has_focus, *focused);
                // Only the title bar shows it.
                had != *focused && viewport.chrome.title > 0.0
            }
            Event::MenuOpen(open) => std::mem::replace(&mut self.open_menu, *open) != *open,
            Event::Saved { number } => {
                self.running.starts.files_changed();
                self.saved(*number, platform)
            }
            Event::FilesChanged => {
                self.running.starts.files_changed();
                self.pictures_changed();
                self.files_changed(viewport)
            }
            Event::Watched => {
                let changed = self.look_again(viewport);
                if changed {
                    self.running.starts.files_changed();
                    self.pictures_changed();
                    self.versions.note_change();
                }
                changed
            }
            // The files gathered for quick open and for a list.
            Event::Listed(listing) => self.listed(listing, viewport),
            Event::LookedUp(files) => self.looked_up(files, viewport),
            Event::Fonts(names) => self.fonts_gathered(names, viewport),
            // The results of the folder search.
            Event::Found { number, portion } => self.found(*number, portion, viewport, platform),
            Event::Terminal(number) => self.terminal_told(*number, viewport),
            // The run goes on after every event, too, and so do an outline, the
            // words that complete what is typed and what is being formatted.
            Event::Run(_)
            | Event::Gathered
            | Event::Formatted
            | Event::Programs
            | Event::Counted
            | Event::Previewed
            | Event::Repository => false,
            Event::RepositoryChanged => {
                self.repository_changed();
                false
            }
            // What another window did to a text, which is drawn again and
            // saved, or what it learned of a newer version.
            Event::TextsChanged | Event::Updates => true,
            // The window goes on with the replacings after every event.
            Event::Replaced => false,
            // It follows the settings after every event, too.
            Event::SettingsChanged => {
                self.editor.borrow_mut().settings.follow();
                false
            }
            Event::SettingsWritten { number, outcome } => {
                let mut editor = self.editor.borrow_mut();
                editor.settings_written(*number, outcome.clone(), platform);
                false
            }
            Event::OpenPaths {
                paths,
                wait,
                routed,
            } => {
                // Another file comes to the front.
                self.take_typed(platform);
                self.open_paths(paths, *wait, *routed, platform)
            }
            Event::Composition(composed) => self.compose(composed.as_ref(), viewport),
            Event::Select(span) => self.select_span(*span, viewport),
            Event::Key { .. }
            | Event::Text(_)
            | Event::Pressed { .. }
            | Event::Scroll { .. }
            | Event::Mouse { .. }
            | Event::MiddlePress { .. }
            | Event::Command(_)
            | Event::ContextMenu(_)
            | Event::MenuKey
            | Event::Dropped(_) => false,
        }
    }

    /// Selects `span` in the text or the field that has the keys, as a screen reader
    /// asks for; returns whether the window changed.
    pub(super) fn select_span(&mut self, span: Span, viewport: &Viewport) -> bool {
        if let Some(dialog) = &mut self.dialog {
            dialog.select_shown(span);
            return true;
        }
        if let Some(chooser) = &mut self.chooser {
            chooser.select_shown(span);
            return true;
        }
        if let Some(field) = self.field_of_the_keys() {
            field.select_bytes(span);
            return true;
        }
        if self.keys == Keys::Changes {
            return self.select_in_message(span, viewport);
        }
        let island = self.active_island(viewport);
        let area = self.text_area_on(&island).filter(|_| self.types_in_text());
        let Some(((_, text), tab)) = area.zip(self.tabs.active()) else {
            return false;
        };
        tab.doc_mut().view_of(tab.id).select_span(span, &text)
    }

    /// Shows what an input method composes now, or nothing any more, at the
    /// cursor that typing goes to; returns whether the window changed.
    pub(super) fn compose(&mut self, composed: Option<&Composition>, viewport: &Viewport) -> bool {
        if self.composition.as_ref() == composed {
            return false;
        }
        // The first letter shows where it goes, as a typed one does. In a text that
        // cannot be changed nothing shows, and the bar tells why.
        if self.composition.is_none() && self.types_in_text() && !self.refuses_changes() {
            self.completing.end();
            let island = self.active_island(viewport);
            if let (Some((_, text)), Some(tab)) = (self.text_area_on(&island), self.tabs.active()) {
                tab.doc_mut().view_of(tab.id).reveal(&text);
            }
        }
        self.composition = composed.cloned();
        true
    }

    /// Handles `event`, which the user made in the window, without the saving
    /// that follows every event.
    pub(super) fn handle_event(
        &mut self,
        event: &Event,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        if !event.is_input() {
            return self.take_news(event, viewport, platform);
        }
        // The page of the settings can wait for the keys of a shortcut.
        if let Some(changed) = self.event_while_waiting(event, viewport) {
            return changed;
        }
        if let Event::Mouse { action, .. } = event {
            // A double click on a box over the window counts once, but for the text of a
            // field, where the second press selects.
            if let MouseAction::Press { clicks } = action {
                let was_in_field = std::mem::take(&mut self.pointer.is_in_field);
                if self.pressed_in_box && !was_in_field && *clicks > 1 {
                    return false;
                }
                self.pressed_in_box = false;
            }
        } else if let Some(Held::Field(_)) = self.pointer.held {
            // What is typed in a field ends the drag in it.
            self.pointer.held = None;
        }
        // The title bar lies above all of the window, and its menus open
        // whatever else is open.
        if let Some(changed) = self.title_event(event, viewport, platform) {
            return changed;
        }
        // The scroll bars lie above everything else.
        if let Some(changed) = self.pointer_event(event, viewport, platform) {
            return changed;
        }
        // A field has the menu of the text, whatever it belongs to, and the main
        // button selects in it.
        if let Some(changed) = self.field_menu(event, viewport, platform) {
            return changed;
        }
        if let Some(changed) = self.press_in_field(event, viewport, platform) {
            return changed;
        }
        self.hand_on(event, viewport, platform)
    }

    /// Hands `event` to what it is for, from the boxes over the window down to the text.
    pub(super) fn hand_on(
        &mut self,
        event: &Event,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        self.settle_typed(event, viewport, platform);
        // What is typed behind something that still waits for the text does not
        // overtake it.
        let waits = self.is_behind_typed(event);
        self.event_in_a_box(event, waits, viewport, platform)
            .or_else(|| self.event_in_an_island(event, viewport, platform))
            .or_else(|| self.event_beside_the_text(event, waits, viewport, platform))
            .or_else(|| self.event_for_the_window(event, waits, viewport, platform))
            .unwrap_or_else(|| self.event_in_the_text(event, viewport, platform))
    }

    /// Whether the tree has the keys, and whether something below the text has them: a
    /// terminal, a list of the debugger or the view of the changes.
    fn has_keys_elsewhere(&self) -> (bool, bool) {
        let in_tree = self.keys == Keys::Tree && self.tree.is_some();
        let is_below =
            self.has_terminal_keys() || self.has_list_keys() || self.keys == Keys::Changes;
        (in_tree, is_below)
    }

    /// Handles `event` for a box, a list or a field over the window, and for the rail and the
    /// bar at its edges; `None` when it is not for them. With `waits`, it is behind something
    /// typed that waits for the text.
    fn event_in_a_box(
        &mut self,
        event: &Event,
        waits: bool,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> Option<bool> {
        // A field knows the key bindings of macOS as well.
        if !waits && let Some(changed) = self.binding_in_field(event, viewport, platform) {
            return Some(changed);
        }
        // An open dialog takes the keys and the mouse.
        if self.dialog.is_some()
            && let Some(changed) = self.dialog_event(event, viewport, platform)
        {
            return Some(changed);
        }
        // The open box at the top takes the keys, the typing and the mouse.
        if self.chooser.is_some()
            && let Some(changed) = self.chooser_event(event, viewport, platform)
        {
            return Some(changed);
        }
        // The list of words beside the cursor takes a few keys and the mouse
        // over it.
        if !waits && let Some(changed) = self.completion_event(event, viewport, platform) {
            return Some(changed);
        }
        // The rail runs beside everything that takes the mouse from here on,
        // and the status bar below it.
        if let Some(changed) = self.rail_event(event, viewport, platform) {
            return Some(changed);
        }
        if let Some(changed) = self.status_event(event, viewport, platform) {
            return Some(changed);
        }
        // The name field of the tree takes the typing and its keys.
        if self.field.is_some()
            && let Some(changed) = self.field_event(event, viewport, platform)
        {
            return Some(changed);
        }
        // The list of what a search field had before is above the bar and the
        // panel.
        if self.recall.is_some()
            && let Some(changed) = self.recall_event(event, viewport, platform)
        {
            return Some(changed);
        }
        None
    }

    /// The same for the islands around the text.
    fn event_in_an_island(
        &mut self,
        event: &Event,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> Option<bool> {
        // The view of the changes takes its commands, the mouse over it and, while it
        // has them, the keys.
        if let Some(changed) = self.changes_event(event, viewport, platform) {
            return Some(changed);
        }
        // The program that runs takes its commands, the mouse over its panel and,
        // while the variables have them, the keys.
        if let Some(changed) = self.run_event(event, viewport, platform) {
            return Some(changed);
        }
        // The terminals take their commands, the mouse over them and, while
        // they have them, the keys.
        if let Some(changed) = self.terminal_event(event, viewport, platform) {
            return Some(changed);
        }
        // The panel of the folder search takes its commands, the mouse over it
        // and, while it has them, the keys.
        if let Some(changed) = self.panel_event(event, viewport, platform) {
            return Some(changed);
        }
        None
    }

    /// The same for what lies on the side of the text where the event is: the bar of the
    /// search, a preview, a page, and the bars and numbers beside the lines.
    fn event_beside_the_text(
        &mut self,
        event: &Event,
        waits: bool,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> Option<bool> {
        self.follow_press(event, viewport);
        // What opens a field, a list or a dialog for the text waits for the
        // text, and so does what is typed after it.
        if self.keep_opening(event) {
            return Some(false);
        }
        // The search bar takes its commands, its presses and, while its field
        // has the keys, the typing.
        if !waits && let Some(changed) = self.search_event(event, viewport, platform) {
            return Some(changed);
        }
        // A preview takes the mouse over it and, while it shows alone, what would be
        // for its text.
        if let Some(changed) = self.preview_event(event, viewport, platform) {
            return Some(changed);
        }
        // A page takes the keys and the mouse as a text would, and so does what
        // shows in the place of a text that is not there.
        if let Some(changed) = self.page_event(event, viewport, platform) {
            return Some(changed);
        }
        if let Some(changed) = self.missing_event(event, viewport) {
            return Some(changed);
        }
        // The bars beside the lines show what was there before.
        if let Some(changed) = self.press_change(event, viewport, platform) {
            return Some(changed);
        }
        // The numbers of the lines take breakpoints.
        if let Some(changed) = self.press_number(event, viewport) {
            return Some(changed);
        }
        None
    }

    /// The same for what concerns the file or the window and not the text alone.
    fn event_for_the_window(
        &mut self,
        event: &Event,
        waits: bool,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> Option<bool> {
        let (in_tree, is_below) = self.has_keys_elsewhere();
        // The bar about the file goes before the text does what Escape is
        // for in it.
        if let Event::Key {
            key: Key::Escape, ..
        } = event
            && !in_tree
            && self.close_notice()
        {
            return Some(true);
        }
        // Undo and Redo of a replacing in files concern all of them.
        if let Event::Command(command @ (Command::Undo | Command::Redo)) = event
            && !in_tree
            && !is_below
            && !waits
            && let Some(changed) = self.undo_in_files(*command == Command::Undo, viewport, platform)
        {
            return Some(changed);
        }
        if let Event::Command(command) = event
            && let Some(changed) = self.window_command(*command, viewport, platform)
        {
            return Some(changed);
        }
        None
    }

    /// Handles what is left: it is for the text on one of the sides, for the tree or for the
    /// tabs.
    fn event_in_the_text(
        &mut self,
        event: &Event,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        let (in_tree, is_below) = self.has_keys_elsewhere();
        let island = self.active_island(viewport);
        match event {
            Event::Dropped(paths) => self.dropped(paths, platform),
            Event::ContextMenu(at) => self.context_menu(*at, viewport, platform),
            Event::MiddlePress { x, y } => self.close_tab_at((*x, *y), viewport, platform),
            // ⌘ ⌫ deletes a line in the text and an entry in the tree.
            Event::Command(Command::DeleteLine) if in_tree && platform.has_keys_of_macos() => {
                self.trash_chosen(viewport, platform)
            }
            // Typing and the commands of the text wait for the text while
            // the tree has the focus.
            Event::Command(command) if in_tree => command
                .list_key()
                .is_some_and(|key| self.tree_key(key, viewport, platform)),
            Event::Text(_) if in_tree => false,
            // They wait while a terminal or a list of the debugger has them, too,
            // whose own ones these took before.
            Event::Command(_) | Event::Text(_) | Event::Key { .. } if is_below => false,
            Event::Key { key, .. } if in_tree => self.tree_key(*key, viewport, platform),
            Event::Mouse {
                action,
                x,
                y,
                modifiers,
            } => {
                let bar = Self::bar_height(viewport);
                let top = self.text_top(&island);
                if let MouseAction::Press { clicks } = action {
                    if *x < self.beside_tree(viewport) {
                        return self.click_tree(*y, *clicks, viewport, platform);
                    }
                    if *y < bar {
                        return self.click_tabs((*x, *y), viewport, platform);
                    }
                    if *y < top {
                        return self.click_notice((*x - island.left, *y - bar), viewport, platform);
                    }
                    self.keys = Keys::Text;
                    if self.tabs.is_empty() {
                        let page = Self::text_viewport(&island.viewport, top);
                        return self.click_start(*y - top, &page, platform);
                    }
                }
                let shifted = Event::Mouse {
                    action: *action,
                    x: *x - island.left,
                    y: *y - top,
                    modifiers: *modifiers,
                };
                self.forward_to(&island, &shifted, platform)
            }
            Event::Scroll { wheel, x, y } => {
                if *x < self.beside_tree(viewport) {
                    return self.scroll_tree(wheel, viewport);
                }
                let island = self.island_at(*x, viewport);
                if *y < Self::bar_height(viewport) {
                    return self.scroll_tabs(wheel, &island);
                }
                if let Some(moved) = self.scroll_page(wheel, (*x, *y), &island) {
                    return moved;
                }
                if let Some(moved) = self.scroll_preview(wheel, (*x, *y), &island, viewport) {
                    return moved;
                }
                let shifted = Event::Scroll {
                    wheel: *wheel,
                    x: *x - island.left,
                    y: *y - self.text_top(&island),
                };
                self.forward_to(&island, &shifted, platform)
            }
            _ => self.forward_to(&island, event, platform),
        }
    }

    /// Goes on with a tab or a selection that the mouse drags beyond the edge
    /// of its part, when it is time for that. The view does not get the tick as
    /// an event, which would end the repeating of a command such as Add Next
    /// Occurrence.
    pub(super) fn drag_on(&mut self, now: Instant, viewport: &Viewport) -> bool {
        match self.pointer.held {
            Some(Held::Tab(held)) => return self.drag_tab_on(held, now),
            Some(Held::Field(held)) => return self.drag_field_on(held, now, viewport),
            _ => {}
        }
        let text = self.text_area(viewport).zip(self.tabs.active());
        text.is_some_and(|((_, text), tab)| {
            let mut doc = tab.doc_mut();
            doc.view_of(tab.id).drag_on(now, &text)
        })
    }

    /// How long it takes from `now` until such a drag goes on.
    pub(super) fn drag_wait(&self, now: Instant) -> Option<Duration> {
        match self.pointer.held {
            Some(Held::Tab(held)) => return held.wait(now),
            Some(Held::Field(held)) => return held.wait(now),
            _ => {}
        }
        let tab = self.tabs.active()?;
        tab.doc_mut().view_of(tab.id).drag_wait(now)
    }

    /// Hands `event` to the text on `island`, in the coordinates of that text,
    /// and notes when it changed it. What is typed is always for the active
    /// one.
    pub(super) fn forward_to(
        &mut self,
        island: &Island,
        event: &Event,
        platform: &mut dyn Platform,
    ) -> bool {
        // Nothing changes a text that does not show, and nothing waits for it.
        if self.mode_on(island.side) == Mode::Preview
            || self.keep_for_text(event)
            || self.text_on(island.side).is_none()
        {
            return false;
        }
        if self.refuses(event) {
            return true;
        }
        let (_, text) = self.parts_of(island).text;
        let Some(tab) = self.tab_on(island.side) else {
            return false;
        };
        let mut doc = tab.doc_mut();
        let view = doc.view_of(tab.id);
        let before = view.history_state();
        let changed = view.handle(event, &text, platform);
        if view.history_state() != before {
            doc.edited();
        }
        changed
    }
}
