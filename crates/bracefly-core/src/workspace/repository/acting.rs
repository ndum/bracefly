//! What the window does with the repository. One act goes on at a time, on a thread, and
//! says how far it is; it can be stopped. It belongs to the repository that the window
//! showed when it began, whatever that shows meanwhile. An act that reads or writes the
//! files of the folder begins once the texts of the window are in their files.
//!
//! The configuration of a repository and its scripts can have `git` run programs. The
//! user is asked once whether they may, as for the other programs of a folder.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::super::Workspace;
use super::super::closing::Goes;
use super::super::document::Shared;
use super::super::slot::Slot;
use super::accounts::Then;
use super::told;
use crate::frame::Viewport;
use crate::git::acts::{Act, Done};
use crate::git::config::agreement;
use crate::git::credentials::lacks_sign_in;
use crate::git::look::Known;
use crate::git::{Failure, Task};
use crate::programs::command::brief;
use crate::ui::{Event, Language, Platform};

/// How often the window looks how far an act is, and how long it waits at most for the end
/// of one before it closes.
const OFTEN: Duration = Duration::from_millis(150);
const FAREWELL: Duration = Duration::from_secs(3);
/// The most lines of a question about programs, and the most signs of each.
const LINES: usize = 24;
const SIGNS: usize = 160;

/// What follows an act.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::workspace) enum Next {
    Act(Act),
    /// The address of a server is asked for, which gets the branch then.
    Address,
    /// This page opens in the browser.
    Page(String),
}

/// An act, and what follows when it comes to a good end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::workspace) struct Plan {
    pub(in crate::workspace) act: Act,
    pub(in crate::workspace) next: Option<Next>,
}

/// An act that goes on in the repository `known`.
#[derive(Debug)]
struct Going {
    plan: Plan,
    known: Known,
    task: Arc<Task>,
    done: Slot<Result<Done, Failure>>,
    /// How much of it is done, as the window shows it.
    percent: Option<u8>,
}

/// What the window does with its repository.
#[derive(Debug, Default)]
pub(in crate::workspace) struct Acting {
    /// What waits until the texts are in their files.
    waiting: Option<(Plan, Known)>,
    going: Option<Going>,
}

/// The number before the sign for percent in `line`, what `git` says of its progress.
pub(super) fn percent_in(line: &str) -> Option<u8> {
    let (before, _) = line.split_once('%')?;
    let digits = before.len()
        - before
            .trim_end_matches(|sign: char| sign.is_ascii_digit())
            .len();
    before[before.len() - digits..].parse().ok()
}

/// Whether it means that the server has commits that are not here.
fn is_behind(text: &str) -> bool {
    text.contains("[rejected]")
        && (text.contains("fetch first") || text.contains("non-fast-forward"))
}

/// What the user has to know although all went well: commits that belong to no branch any
/// more, and changes that wait in the stash.
fn worth_telling(done: &Done, language: Language) -> Option<String> {
    if done.said.contains("safe in the stash") {
        let text = language.pick(
            "The pull is complete, but uncommitted changes conflict with it. Git has kept them \
             in the stash: git stash pop",
            "Der Pull ist abgeschlossen, aber nicht committete Änderungen stehen damit in \
             Konflikt. Git hat sie im Stash aufbewahrt: git stash pop",
        );
        return Some(text.into_owned());
    }
    let last = done.left.first()?.split(' ').next()?;
    let list: Vec<String> = done.left.iter().map(|line| brief(line, SIGNS)).collect();
    let list = list.join("\n");
    let english = format!(
        "These commits are no longer part of any branch:\n\
         \n\
         {list}\n\
         \n\
         To keep them, create a branch: git branch <name> {last}"
    );
    let german = format!(
        "Diese Commits gehören zu keinem Branch mehr:\n\
         \n\
         {list}\n\
         \n\
         Zum Behalten einen Branch erstellen: git branch <Name> {last}"
    );
    Some(language.pick(&english, &german).into_owned())
}

/// What `act` is called while it goes on and when it fails.
pub(super) fn name_of(act: &Act, language: Language) -> String {
    let (english, german) = match act {
        Act::Commit(_) => ("Commit", "Commit"),
        Act::Discard(_) | Act::Forget(_) => ("Discard Changes", "Änderungen verwerfen"),
        Act::Push(_) => ("Push", "Push"),
        Act::Pull(_) => ("Pull", "Pull"),
        Act::Fetch => ("Fetch", "Fetch"),
        Act::Switch(_) => ("Switch Branch", "Branch wechseln"),
        Act::CheckOut(_) => ("Check Out", "Auschecken"),
        Act::Create(_) => ("New Branch", "Neuer Branch"),
        Act::Rename(_) => ("Rename Branch", "Branch umbenennen"),
        Act::Delete(..) => ("Delete Branch", "Branch löschen"),
        Act::Merge(_) => ("Merge", "Merge"),
        Act::Abort(_) => ("Abort", "Abbrechen"),
        Act::Continue(..) => ("Continue", "Fortsetzen"),
        Act::AddRemote(_) => ("Add Remote", "Remote hinzufügen"),
    };
    language.pick(english, german).into_owned()
}

impl Workspace {
    /// Whether an act goes on or waits for the texts.
    pub(in crate::workspace) const fn is_acting(&self) -> bool {
        self.acting.going.is_some() || self.acting.waiting.is_some()
    }

    /// What goes on, or waits for the texts.
    pub(super) fn act_that_goes_on(&self) -> Option<&Act> {
        let plan = self.acting.waiting.as_ref().map(|(plan, _)| plan);
        let going = self.acting.going.as_ref().map(|going| &going.plan);
        plan.or(going).map(|plan| &plan.act)
    }

    /// What goes on, and how much of it is done.
    pub(in crate::workspace) fn acting_text(&self) -> Option<String> {
        let language = self.language;
        let name = language.going_on(&name_of(self.act_that_goes_on()?, language));
        let going = self.acting.going.as_ref();
        Some(match going.and_then(|going| going.percent) {
            Some(percent) => format!("{name} {}", language.percent(percent)),
            None => name,
        })
    }

    /// Ends what goes on.
    pub(in crate::workspace) fn stop_acting(&mut self) -> bool {
        let had = self.acting.waiting.take().is_some();
        if let Some(going) = &self.acting.going {
            going.task.stop();
        }
        had
    }

    /// Asks before the window or its folder closes over something that Git does for it;
    /// returns whether it may.
    pub(in crate::workspace) fn may_end_git(
        &self,
        goes: Goes,
        platform: &mut dyn Platform,
    ) -> bool {
        let language = self.language;
        let name = match goes {
            Goes::Window => self.name_of_what_goes_on(),
            // A clone goes into another folder, and goes on.
            Goes::Folder => self.name_of_what_goes_on_here(),
        };
        let Some(name) = name else {
            return true;
        };
        let what = goes.name(language);
        let english = format!(
            "Close the {what} while a Git operation is running?\n\
             \n\
             {name} will be cancelled."
        );
        let german = format!(
            "{what} schließen, obwohl ein Git-Vorgang läuft?\n\
             \n\
             {name} wird abgebrochen."
        );
        let question = language.pick(&english, &german);
        let action = language.pick("Close", "Schließen");
        let cancel = language.pick("Cancel", "Abbrechen");
        platform.confirm(&question, &action, &cancel)
    }

    /// Ends what Git does for the window or the folder that closes, and waits a moment
    /// until nothing of it is left in the repository.
    pub(in crate::workspace) fn end_git(&mut self, goes: Goes) {
        self.stop_acting();
        self.stop_signing();
        let ends_clones = goes == Goes::Window;
        if ends_clones {
            self.stop_cloning();
        }
        let until = Instant::now() + FAREWELL;
        let goes_on = |workspace: &Self| {
            let going = workspace.acting.going.as_ref();
            going.is_some_and(|going| !going.done.is_filled())
                || ends_clones && workspace.is_being_cloned()
        };
        while goes_on(self) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Does `plan` in the repository of the window. While something goes on nothing else
    /// begins. Returns whether the window changed.
    pub(in crate::workspace) fn begin_act(
        &mut self,
        plan: Plan,
        platform: &mut dyn Platform,
    ) -> bool {
        let known = self.known_repository();
        known.is_some_and(|known| self.begin_in(known, plan, platform))
    }

    /// The same in the repository `known`. Whether the user has agreed to what it can run
    /// shows once it begins.
    pub(super) fn begin_in(
        &mut self,
        known: Known,
        plan: Plan,
        platform: &mut dyn Platform,
    ) -> bool {
        if self.is_acting() {
            return false;
        }
        if plan.act.needs_files() {
            self.save_for_act(&known.repository.root, platform);
        }
        self.acting.waiting = Some((plan, known));
        self.begin_waiting(platform);
        true
    }

    /// Whether the repository in `root` may have `git` run `programs`: the user is asked
    /// once for each repository and each set of them.
    pub(in crate::workspace) fn agrees(
        &self,
        root: &Path,
        programs: &[String],
        platform: &mut dyn Platform,
    ) -> bool {
        let agreed = agreement(root, programs);
        if self.editor.borrow().approved.contains(&agreed) {
            return true;
        }
        let list: Vec<String> = programs
            .iter()
            .take(LINES)
            .map(|line| brief(line, SIGNS))
            .collect();
        let mut list = list.join("\n");
        if let Some(more) = programs.len().checked_sub(LINES).filter(|more| *more > 0) {
            // Nobody hides the one that counts behind the others.
            let english = format!(
                "\n\n{more} more are not shown here. The complete list is in the file \
                 .git/config of the repository."
            );
            let german = format!(
                "\n\n{more} weitere sind hier nicht aufgeführt. Die vollständige Liste steht \
                 in der Datei .git/config des Repositorys."
            );
            list.push_str(&self.language.pick(&english, &german));
        }
        let folder = brief(&root.to_string_lossy(), SIGNS);
        let english = format!(
            "Allow the programs in the configuration of this repository?\n\
             \n\
             {folder}\n\
             \n\
             The configuration can make Git run these programs:\n\
             {list}\n\
             \n\
             Only allow this if you trust the source of the repository."
        );
        let german = format!(
            "Programme aus der Konfiguration dieses Repositorys zulassen?\n\
             \n\
             {folder}\n\
             \n\
             Die Konfiguration kann Git veranlassen, diese Programme auszuführen:\n\
             {list}\n\
             \n\
             Nur zulassen, wenn die Herkunft des Repositorys vertrauenswürdig ist."
        );
        let question = self.language.pick(&english, &german);
        let action = self.language.pick("Allow", "Zulassen");
        let cancel = self.language.pick("Cancel", "Abbrechen");
        let is_agreed = platform.confirm_with_care(&question, &action, &cancel);
        if is_agreed {
            self.editor.borrow_mut().approve(agreed);
        }
        is_agreed
    }

    /// Writes the texts of the repository in `root` with changes into their files, those
    /// of other windows as well. One whose file another program changed is left to the
    /// user.
    fn save_for_act(&self, root: &Path, platform: &mut dyn Platform) {
        let is_meant = |document: &Shared| {
            let document = document.borrow();
            let path = document.view.path.as_ref();
            let is_inside = path.is_some_and(|path| path.starts_with(root));
            is_inside && document.view.modified && document.outside.is_none()
        };
        let documents: Vec<Shared> = self.editor.borrow().documents().filter(is_meant).collect();
        for document in documents {
            self.write_soon(&document, platform);
        }
    }

    /// Whether a text of the repository in `root` is still on the way into its file;
    /// `None` when something keeps one from getting there.
    fn has_unsaved(&self, root: &Path) -> Option<bool> {
        let mut has_any = false;
        for document in self.editor.borrow().documents() {
            let document = document.borrow();
            let path = document.view.path.as_ref();
            if !path.is_some_and(|path| path.starts_with(root)) {
                continue;
            }
            if document.view.modified && (document.outside.is_some() || document.is_stuck()) {
                return None;
            }
            has_any |= document.view.modified || document.saving.is_some();
        }
        Some(has_any)
    }

    /// Begins what waits once every text is in its file.
    fn begin_waiting(&mut self, platform: &mut dyn Platform) -> bool {
        let Some((plan, known)) = &self.acting.waiting else {
            return false;
        };
        let has_unsaved = if plan.act.needs_files() {
            self.has_unsaved(&known.repository.root)
        } else {
            Some(false)
        };
        match has_unsaved {
            Some(false) => {}
            Some(true) => return false,
            None => {
                self.acting.waiting = None;
                platform.show_error(&self.language.pick(
                    "Some files contain changes that could not be saved. The reason is shown \
                     above each file.",
                    "Einige Dateien enthalten Änderungen, die nicht gespeichert werden konnten. \
                     Der Grund steht jeweils über der Datei.",
                ));
                return true;
            }
        }
        let Some((plan, known)) = self.acting.waiting.take() else {
            return false;
        };
        let task = Arc::new(Task::default());
        let (act, own) = (plan.act.clone(), Arc::clone(&task));
        let git = known.git.unasked(known.own.ssh.as_deref());
        let (place, agreed) = (known.clone(), self.editor.borrow().approved.clone());
        let done = Slot::of(Event::Repository, platform, move || {
            act.run(&git, &place, &agreed, &own)
        });
        self.acting.going = Some(Going {
            plan,
            known,
            task,
            done,
            percent: None,
        });
        true
    }

    /// After an event: begins what waits, takes how far it is, and what came of it.
    /// Returns whether the window changed.
    pub(super) fn follow_acting(
        &mut self,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        let mut changed = self.begin_waiting(platform);
        let Some(going) = &mut self.acting.going else {
            return changed;
        };
        let percent = percent_in(&going.task.progress());
        changed |= std::mem::replace(&mut going.percent, percent) != percent;
        let Some(outcome) = going.done.take() else {
            return changed;
        };
        let Some(Going { plan, known, .. }) = self.acting.going.take() else {
            return changed;
        };
        // What it did shows at once.
        self.versions.is_stale = true;
        self.versions.rests = None;
        match outcome {
            Ok(done) => self.acted(plan, known, &done, platform),
            Err(Failure::Stopped) => {}
            // Nothing was done yet.
            Err(Failure::Distrusted(root, programs)) => {
                if self.agrees(&root, &programs, platform) {
                    self.begin_in(known, plan, platform);
                }
            }
            Err(failure) => self.failed(plan, known, &failure, viewport, platform),
        }
        true
    }

    /// `plan` came to a good end; what follows it begins.
    fn acted(&mut self, plan: Plan, known: Known, done: &Done, platform: &mut dyn Platform) {
        let root = &known.repository.root;
        match &plan.act {
            Act::Commit(order) => self.committed(root, order),
            // The server can have other requests by now, and other checks of them.
            Act::Fetch | Act::Pull(_) | Act::Push(_) => self.requests_changed(),
            _ => {}
        }
        if let Some(text) = worth_telling(done, self.language) {
            platform.show_info(&text);
        }
        match plan.next {
            None => {}
            Some(Next::Page(page)) => self.open_page(&page, platform),
            Some(Next::Act(next)) => {
                self.begin_in(known, Plan::of(next), platform);
            }
            // The box is about the repository that the window shows.
            Some(Next::Address) => {
                let own = self.known_repository();
                if own.is_some_and(|own| own.repository == known.repository) {
                    self.open_create(None, None, platform);
                }
            }
        }
    }

    /// `plan` failed: the user hears why, and can do what helps.
    fn failed(
        &mut self,
        plan: Plan,
        known: Known,
        failure: &Failure,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) {
        let language = self.language;
        let text = told(failure, language);
        let pick = |english: &str, german: &str| language.pick(english, german).into_owned();
        let cancel = pick("Cancel", "Abbrechen");
        match &plan.act {
            Act::Push(_) if is_behind(&text) => {
                let question = pick(
                    "Pull and push again?\n\
                     \n\
                     The push was rejected because the server has newer commits.",
                    "Pull ausführen und erneut pushen?\n\
                     \n\
                     Der Push wurde abgelehnt, weil der Server neuere Commits hat.",
                );
                let action = pick("Pull and Push", "Pull und Push");
                if platform.confirm(&question, &action, &cancel) {
                    let pull = Plan {
                        act: Act::Pull(!known.own.says_how_to_pull),
                        next: Some(Next::Act(plan.act)),
                    };
                    self.begin_in(known, pull, platform);
                }
                return;
            }
            Act::Delete(name, false) if text.contains("not fully merged") => {
                let question = pick(
                    &format!(
                        "Delete the branch {name} anyway?\n\
                         \n\
                         It is not fully merged. Its commits will be lost."
                    ),
                    &format!(
                        "Branch {name} trotzdem löschen?\n\
                         \n\
                         Er ist nicht vollständig gemergt. Seine Commits gehen verloren."
                    ),
                );
                let action = pick("Delete", "Löschen");
                if platform.confirm_with_care(&question, &action, &cancel) {
                    let act = Act::Delete(name.clone(), true);
                    self.begin_in(known, Plan::of(act), platform);
                }
                return;
            }
            _ => {}
        }
        let name = name_of(&plan.act, language);
        let head = pick(&format!("{name} failed"), &format!("{name} fehlgeschlagen"));
        let told = format!("{head}\n\n{text}");
        if plan.act.is_remote() && lacks_sign_in(&text) {
            let then = Then::Act(Box::new((known.clone(), plan.clone())));
            if self.offers_sign_in(&text, then) {
                return;
            }
            if self.wants_terminal(&told, platform) {
                self.type_act(&plan.act, known.repository.root, viewport, platform);
            }
            return;
        }
        platform.show_error(&told);
        // Files in conflict show in the view of the changes.
        if matches!(plan.act, Act::Merge(_) | Act::Pull(_)) && text.contains("CONFLICT") {
            self.open_changes();
        }
    }

    /// Asks whether a command goes into the terminal, where Git can ask for the sign-in
    /// that it lacks, as `told` says.
    pub(super) fn wants_terminal(&self, told: &str, platform: &mut dyn Platform) -> bool {
        let language = self.language;
        let english = format!(
            "Insert the command into the terminal?\n\
             \n\
             Git can ask for the credentials there.\n\
             \n\
             {told}"
        );
        let german = format!(
            "Befehl ins Terminal einfügen?\n\
             \n\
             Dort kann Git die Anmeldedaten abfragen.\n\
             \n\
             {told}"
        );
        let question = language.pick(&english, &german);
        let action = language.pick("Insert into Terminal", "In Terminal einfügen");
        let cancel = language.pick("Cancel", "Abbrechen");
        platform.confirm(&question, &action, &cancel)
    }

    /// Types the command for `act` into a terminal in the folder `root`.
    fn type_act(
        &mut self,
        act: &Act,
        root: PathBuf,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) {
        let words: Vec<String> = match act {
            Act::Push(Some((server, branch))) => {
                let words = ["git", "push", "--set-upstream", "--", server, branch];
                words.map(str::to_owned).to_vec()
            }
            Act::Push(None) => ["git", "push"].map(str::to_owned).to_vec(),
            Act::Pull(_) => ["git", "pull"].map(str::to_owned).to_vec(),
            Act::CheckOut(wanted) => {
                let words = ["git", "fetch", "--", &wanted.remote];
                words.map(str::to_owned).to_vec()
            }
            _ => ["git", "fetch", "--all"].map(str::to_owned).to_vec(),
        };
        self.type_in_terminal(&words, root, viewport, platform);
    }

    /// Whether Pull merges, because the configuration says nothing of how the commits of
    /// both sides come together.
    pub(in crate::workspace) fn merges_at_pull(&self) -> bool {
        let known = self.known_repository();
        known.is_some_and(|known| !known.own.says_how_to_pull)
    }

    /// How long until the window looks again how far an act is.
    pub(super) fn acting_wait(&self) -> Option<Duration> {
        let goes_on = self.acting.going.is_some() || self.is_cloning();
        goes_on.then_some(OFTEN)
    }
}

#[cfg(test)]
mod tests {
    use super::{Done, is_behind, percent_in, worth_telling};
    use crate::ui::Language;

    #[test]
    fn what_nobody_should_miss_is_told_although_all_went_well() {
        let told = |said: &str| {
            let said = said.to_owned();
            let done = Done {
                said,
                ..Done::default()
            };
            worth_telling(&done, Language::English)
        };
        let left = ["abc1234 Third", "def5678 a \u{202E}text"].map(str::to_owned);
        let done = Done {
            left: left.to_vec(),
            ..Done::default()
        };
        let text = worth_telling(&done, Language::English).expect("a text");
        assert!(
            text.contains("abc1234 Third\ndef5678 a \\u{202e}text\n"),
            "{text}"
        );
        assert!(text.ends_with("git branch <name> abc1234"), "{text}");
        let stash = "Applying autostash resulted in conflicts.\nYour changes are safe in the \
                     stash.\n";
        assert!(told(stash).is_some_and(|text| text.contains("git stash pop")));
        for said in [
            "",
            "Switched to branch 'main'\n",
            "Previous HEAD position was abc\n",
        ] {
            assert_eq!(told(said), None, "{said}");
        }
    }

    #[test]
    fn the_progress_of_a_call_is_read_as_a_part_of_a_hundred() {
        for (line, percent) in [
            (
                "Writing objects:  45% (9/20), 1.20 MiB | 3.00 MiB/s",
                Some(45),
            ),
            ("Receiving objects: 100% (20/20), done.", Some(100)),
            ("Enumerating objects: 5, done.", None),
            ("%", None),
            ("a 1000% b", None),
            ("", None),
        ] {
            assert_eq!(percent_in(line), percent, "{line}");
        }
    }

    #[test]
    fn what_the_server_refuses_is_told_apart() {
        let behind = " ! [rejected]        main -> main (fetch first)\nfailed to push some refs";
        let diverged = " ! [rejected]        main -> main (non-fast-forward)";
        let hook = " ! [remote rejected] main -> main (pre-receive hook declined)";
        assert_eq!([behind, diverged, hook].map(is_behind), [true, true, false]);
    }
}
