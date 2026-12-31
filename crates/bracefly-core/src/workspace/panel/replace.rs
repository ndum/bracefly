//! Replace in the folder, after IntelliJ: Ctrl+Shift+R (⇧ ⌘ R) opens the panel
//! with the row of Replace below the query. Replace replaces the matches of the
//! chosen line and goes on to the next one, Replace All those of all listed
//! lines, after a question when more than one file changes, and Exclude leaves
//! the chosen line out. Nothing is replaced before the list shows what the
//! fields ask for.
//!
//! What happens to the files is in [`crate::workspace::replacings`]. After
//! it the panel says what was done and searches again; after a single line
//! only its file is searched again.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use super::results::At;
use super::{Asked, Panel};
use crate::editorconfig::Conventions;
use crate::encoding;
use crate::file::{file_key, name_key};
use crate::folder_search::replace::{Failure, Order, Step, TextChange, Way};
use crate::folder_search::{LIMIT, Line};
use crate::frame::Viewport;
use crate::regex::{Replacement, ReplacementError};
use crate::ui::{Command, Language, Platform};
use crate::workspace::Workspace;
use crate::workspace::quick_open::below;
use crate::workspace::replacings::{
    Action, Report, Texts, ask, either, files_in, limit_text, matches_in, question,
};

/// What the line below the fields says after a replacing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Note {
    /// It was done, taken back or brought back.
    Done {
        action: Action,
        matches: usize,
        files: usize,
    },
    /// The file of the chosen line had changed since the search, so that
    /// its lines were listed anew instead.
    Listed,
}

impl Note {
    /// What to say of `report`, unless nothing was done.
    fn of(report: &Report) -> Option<Self> {
        (report.files > 0).then_some(Self::Done {
            action: report.action,
            matches: report.matches,
            files: report.files,
        })
    }

    /// The note in `language`.
    pub(super) fn text(self, language: Language) -> String {
        let (english, german) = match self {
            Self::Done {
                action,
                matches,
                files,
            } => {
                let (files_en, files_de) = files_in(files);
                let (matches_en, matches_de) = matches_in(matches);
                match action {
                    Action::Replace => (
                        format!("{matches_en} replaced in {files_en}."),
                        format!("{matches_de} in {files_de} ersetzt."),
                    ),
                    Action::Undo => (
                        format!("Replacement undone in {files_en}."),
                        format!("Ersetzen in {files_de} rückgängig gemacht."),
                    ),
                    Action::Redo => (
                        format!("Replaced again in {files_en}."),
                        format!("In {files_de} erneut ersetzt."),
                    ),
                }
            }
            Self::Listed => (
                "The file has changed since the search. Its results have been updated.".to_owned(),
                "Die Datei hat sich seit der Suche geändert. Ihre Treffer wurden aktualisiert."
                    .to_owned(),
            ),
        };
        either(language, english, german)
    }
}

impl Asked {
    /// Whether a replacing with `texts` in its fields was one in the results
    /// of this search.
    fn is_of(&self, texts: &Texts) -> bool {
        self.text == texts.query && self.patterns == texts.patterns
    }
}

/// Where the line is on which a replacing goes on after `change`, in the
/// text that it left; `is_cut` tells whether the file has more matches than
/// were listed.
fn place_after(change: &TextChange, is_cut: bool) -> At {
    match (change.next(), change.places(Way::Back).last()) {
        (Some(next), _) => At::Byte(next),
        (None, Some(last)) if is_cut => At::After(last.end),
        _ => At::Past,
    }
}

impl Panel {
    /// What stands in the fields of the query and the replacement.
    fn texts(&self) -> Texts {
        Texts {
            query: self.query.text(),
            replacement: self.replacement.text(),
            patterns: self.patterns.text(),
        }
    }

    /// What is wrong with the replacement for the pattern that was searched
    /// for, while the row of Replace is open.
    pub(super) fn replacement_error(&self) -> Option<ReplacementError> {
        let running = self.running.as_ref().map(|running| &running.asked);
        let asked = running
            .or(self.results.asked.as_ref())
            .filter(|asked| self.replacing && asked.options.regex)?;
        let regex = &asked.run.query().regex;
        Replacement::parse(&self.replacement.text(), regex, "\n").err()
    }

    /// The replacement for the matches of the list; `None` when it is not
    /// valid or nothing was searched for.
    fn order(&self) -> Option<Arc<Order>> {
        let asked = self.results.asked.as_ref()?;
        let text = self.replacement.text();
        let run = Arc::clone(&asked.run);
        let order = Order::new(run, &text, asked.options.regex, self.preserve_case);
        order.ok().map(Arc::new)
    }
}

impl Workspace {
    /// Replace, Replace All or Exclude in the panel, from a key or a button.
    /// Returns whether anything changed.
    pub(super) fn replace_in_panel(
        &mut self,
        command: Command,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        let panel = &mut self.panel;
        // What is typed after this is a step of undo of its own.
        panel.query.seal();
        panel.replacement.seal();
        panel.patterns.seal();
        if panel.due.is_some() {
            // The list is still that of the text before.
            return self.start_search(platform);
        }
        let runs = panel.running.as_ref().map(|running| running.begun);
        let shown = self.panel_places(viewport).map_or(0, |places| places.rows);
        match command {
            Command::ExcludeMatch if runs != Some(false) => self.exclude_chosen_line(shown),
            Command::ReplaceMatch | Command::ReplaceAll
                if runs.is_none() && self.replacing_now().is_none() =>
            {
                self.remember_open_panel();
                if command == Command::ReplaceAll {
                    self.replace_listed(platform)
                } else {
                    self.replace_chosen_line(shown, platform)
                }
            }
            _ => false,
        }
    }

    /// Exclude (Alt+L): leaves the chosen line out of Replace, or takes it
    /// in again, and goes on to the next one, in a list of `shown` rows.
    fn exclude_chosen_line(&mut self, shown: usize) -> bool {
        let results = &mut self.panel.results;
        let Some((file, line)) = results.chosen_line() else {
            return false;
        };
        results.toggle_excluded(file, line);
        match results.neighbour(true, 1) {
            Some(next) => results.choose(next, shown),
            // Replace is about this line again.
            None => results.ended = false,
        }
        self.panel.note = None;
        true
    }

    /// Replace (Alt+P, Enter in the field of the replacement): replaces the
    /// matches of the chosen line and goes on to the next one, in a list of
    /// `shown` rows. A line that is excluded is only passed. After the last
    /// line the next press goes to the top, as in the search bar.
    fn replace_chosen_line(&mut self, shown: usize, platform: &mut dyn Platform) -> bool {
        let Some(order) = self.panel.order() else {
            return false;
        };
        let results = &mut self.panel.results;
        let (Some(asked), Some((file, line))) = (results.asked.clone(), results.chosen_line())
        else {
            return false;
        };
        self.panel.note = None;
        if results.ended {
            // Over the last line, whose new text may match as well, it goes
            // to the top. A list that stopped at the limit has room by now.
            results.choose(1, shown);
            if results.more {
                self.start_search(platform);
            }
            return true;
        }
        if results.is_excluded(file, line) {
            results.pass(shown);
            return true;
        }
        let listed = Arc::clone(results.file(file));
        let others = (0..listed.lines.len()).filter(|other| *other != line);
        let step = Step::Replace {
            order,
            listed: Arc::clone(&listed),
            excluded: others.collect(),
            from: results.from,
        };
        let root = asked.run.query().root.clone();
        let steps = vec![(listed.path.clone(), step)];
        // A single file is done at once.
        let Some(report) = self.start_replacing(root, steps, platform) else {
            return true;
        };
        self.list_again(&asked, (file, line), &report, shown);
        let nothing_left = self.panel.results.matches == 0;
        if nothing_left && self.panel.results.more {
            self.start_search(platform);
        }
        if matches!(&report.left_out[..], [(_, Failure::Changed)]) {
            self.panel.note = Some(Note::Listed);
        } else {
            self.panel.note = Note::of(&report).filter(|_| nothing_left);
            self.tell_left_out(&report, platform);
        }
        true
    }

    /// Searches the file `file` of the list again after the matches of its
    /// line `line`, the chosen one, were replaced, or not, as `report` says.
    /// Then the next line of the list is chosen; what matches in the new
    /// text is only listed.
    fn list_again(
        &mut self,
        asked: &Rc<Asked>,
        (file, line): (usize, usize),
        report: &Report,
        shown: usize,
    ) {
        let results = &self.panel.results;
        let listed = Arc::clone(results.file(file));
        let room = LIMIT - (results.matches - listed.count());
        let open = self.open_text(&asked.run.query().root, &listed.path);
        let lines = asked.run.search_again(&listed.path, open.as_ref(), room);
        let change = report.changes.first().map(|(_, change)| &**change);
        let is_cut = results.is_cut_in(&listed.path);
        let chosen = &listed.lines[line];
        let at = match (change, listed.lines.get(line + 1)) {
            _ if report.files == 0 => At::line(chosen),
            (Some(change), _) => place_after(change, is_cut),
            // The matches were replaced by themselves.
            (None, Some(next)) => At::Byte(next.matches[0].start),
            (None, None) if is_cut => At::After(chosen.matches[chosen.matches.len() - 1].end),
            (None, None) => At::Past,
        };
        let places = change.map(|change| change.places(Way::Forth));
        let results = &mut self.panel.results;
        results.renew(file, lines, places, &at, shown);
    }

    /// Replaces in files of the folder `root` with what stands in the
    /// fields, as [`Self::replace_in_files`] does. Undo in a field takes it
    /// back from now on, and Redo brings it back.
    fn start_replacing(
        &mut self,
        root: PathBuf,
        steps: Vec<(String, Step)>,
        platform: &mut dyn Platform,
    ) -> Option<Report> {
        let panel = &mut self.panel;
        for field in [
            &mut panel.query,
            &mut panel.replacement,
            &mut panel.patterns,
        ] {
            field.note_replacing();
        }
        let texts = panel.texts();
        self.replace_in_files(root, texts, steps, platform)
    }

    /// The text of the file `path` of the folder `root` in its tab, when a
    /// window shows it.
    fn open_text(&self, root: &Path, path: &str) -> Option<crate::Rope> {
        let open = self.editor.borrow().documents_below(root);
        let document = open.get(&name_key(path))?.borrow();
        document.is_text().then(|| document.view.text.clone())
    }

    /// Replace All (Alt+A): replaces the matches of all listed lines that
    /// are not excluded, after a question when more than one file changes.
    fn replace_listed(&mut self, platform: &mut dyn Platform) -> bool {
        let results = &self.panel.results;
        let (Some(order), Some(asked)) = (self.panel.order(), results.asked.clone()) else {
            return false;
        };
        let mut matches = 0;
        let mut steps = Vec::new();
        for (listed, excluded) in results.files_with_excluded() {
            let step = Step::Replace {
                order: Arc::clone(&order),
                listed: Arc::clone(listed),
                excluded: excluded.to_vec(),
                from: 0,
            };
            let places = step.places();
            if places > 0 {
                matches += places;
                steps.push((listed.path.clone(), step));
            }
        }
        if steps.is_empty() {
            return false;
        }
        if steps.len() > 1 {
            let (language, texts) = (self.language, self.panel.texts());
            let mut text = question(Action::Replace, &texts, matches, steps.len(), language);
            if results.more {
                text.push_str("\n\n");
                text.push_str(&limit_text(results.matches, language));
            }
            if !ask(&text, Action::Replace, language, platform) {
                return false;
            }
        }
        let root = asked.run.query().root.clone();
        if let Some(report) = self.start_replacing(root, steps, platform) {
            self.tell(&report, platform);
        }
        true
    }

    /// Undo or, with `undo` false, Redo while the panel has the keys and its
    /// row of Replace is open: takes back the last replacing in the folder
    /// that was done with what stands in the fields, or brings back the one
    /// taken back last. What was typed in the field after it goes first: its
    /// own undo takes that back. Returns whether there was one.
    pub(super) fn undo_in_panel(&mut self, undo: bool, platform: &mut dyn Platform) -> bool {
        if !self.panel.replacing || undo && self.panel.field_mut().is_edited_since() {
            return false;
        }
        let Some(root) = self.tree.as_ref().map(|tree| tree.root.clone()) else {
            return false;
        };
        let action = if undo { Action::Undo } else { Action::Redo };
        let texts = self.panel.texts();
        let Some(number) = self.replacing_with(action, &root, &texts) else {
            return false;
        };
        self.put(number, action, None, platform);
        true
    }

    /// Says in the panel what came of a replacing in files, and searches
    /// again when the panel is open.
    pub(in crate::workspace) fn note_replaced(
        &mut self,
        report: &Report,
        platform: &mut dyn Platform,
    ) {
        // Undo in a tab can concern the folder of another window.
        let is_listed = |asked: &Rc<Asked>| {
            let root = &asked.run.query().root;
            !self.leads_away(root) && file_key(root).as_ref() == Some(&report.folder)
        };
        if let Some(asked) = self.panel.results.asked.clone().filter(is_listed) {
            self.follow_changes(&asked, report);
        }
        self.search_folder_again(platform);
        self.panel.note = Note::of(report);
    }

    /// The files of the list of `asked` changed as `report` says: the lines
    /// left out stay so. Undo of a replacing in a single file goes back to
    /// its line, and Redo goes on after it, as the replacing did.
    fn follow_changes(&mut self, asked: &Asked, report: &Report) {
        let way = report.action.way();
        for (path, change) in &report.changes {
            if self.panel.results.leaves_out_in(path)
                && let Some((before, after)) = self.lines_around(asked, path, change, way)
            {
                let results = &mut self.panel.results;
                results.follow(path, &before, change.places(way), &after);
            }
        }
        let results = &mut self.panel.results;
        if let [(path, change)] = &report.changes[..]
            && asked.is_of(&report.texts)
        {
            let at = match report.action {
                Action::Replace => return,
                Action::Undo => change.places(Way::Forth).first().map_or(At::Past, At::Byte),
                Action::Redo => place_after(change, results.is_cut_in(path)),
            };
            results.keep_line(path, at);
        }
    }

    /// The lines of the file `path` with matches of the search `asked`: in
    /// the text from which `change` led `way`, and in the one to which it
    /// led; `None` when the file has another text by now.
    fn lines_around(
        &self,
        asked: &Asked,
        path: &str,
        change: &TextChange,
        way: Way,
    ) -> Option<(Vec<Line>, Vec<Line>)> {
        let root = &asked.run.query().root;
        let after = match self.open_text(root, path) {
            Some(open) => open.to_string(),
            None => {
                let path = below(root, path);
                if self.leads_away(&path) {
                    return None;
                }
                let bytes = std::fs::read(&path).ok()?;
                let single_byte = || Conventions::default().of(&path).single_byte();
                encoding::decode(&bytes, single_byte)?.text.into_owned()
            }
        };
        if !change.starts_at(way.turned(), [after.as_str()]) {
            return None;
        }
        let mut before = String::new();
        change.places(way.turned()).apply(&after, &mut before);
        Some((asked.run.lines_of(&before), asked.run.lines_of(&after)))
    }
}

#[cfg(test)]
#[path = "replace_tests.rs"]
mod tests;
