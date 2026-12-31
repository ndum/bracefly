//! The branches in the box at the top of the window: to switch to one, to merge or to
//! delete one, and the name that a new branch needs. What the box has of servers comes
//! from [`super::accounts`]. Also what the menu Git does without a box, Push, Pull and
//! Fetch, and the clone that its dialog begins.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::super::Workspace;
use super::super::chooser::{Kind, Row};
use super::super::installing::Absent;
use super::super::slot::Slot;
use super::accounts::Then;
use super::acting::{Plan, name_of, percent_in};
use super::told;
use crate::chronicle::calendar::Moment;
use crate::chronicle::seconds_now;
use crate::completing::rank;
use crate::frame::Viewport;
use crate::git::acts::{self, Act};
use crate::git::branches::{self, Branch, Remote};
use crate::git::credentials::lacks_sign_in;
use crate::git::{Failure, State, Task};
use crate::programs::sources::Source;
use crate::ui::{Event, Language, Platform};

/// What the box is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::workspace) enum Purpose {
    /// To check out a branch, or to begin one with the typed name.
    Switch,
    Merge,
    Delete,
    /// To name a new branch, or the present one.
    Create,
    Rename,
}

/// The branches of a repository, as they were read last.
#[derive(Debug, Default)]
pub(in crate::workspace) struct Branches {
    /// The folder of that repository.
    of: PathBuf,
    pub(in crate::workspace) all: Vec<Branch>,
    reading: Option<Slot<Result<Vec<Branch>, Failure>>>,
}

/// A repository that is on its way.
#[derive(Debug)]
pub(in crate::workspace) struct Cloning {
    /// Where it comes from and its new folder; `None` for a new one in the folder of the
    /// window.
    clone: Option<(String, PathBuf)>,
    task: Arc<Task>,
    done: Slot<Result<(), Failure>>,
}

impl Workspace {
    /// The branch that is checked out.
    fn branch(&self) -> Option<String> {
        self.versions.status()?.branch.clone()
    }

    /// Reads the branches on a thread.
    fn read_branches(&mut self, platform: &mut dyn Platform) {
        let Some(known) = self.known_repository() else {
            return;
        };
        if self.branches.of != known.repository.root {
            self.branches.all.clear();
            self.branches.of.clone_from(&known.repository.root);
        }
        self.branches.reading = Some(Slot::of(Event::Repository, platform, move || {
            branches::all(&known.git, &known.repository, &known.own.remotes)
        }));
    }

    /// Takes the branches that are there; returns whether the window changed.
    pub(super) fn follow_branches(
        &mut self,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        let mut changed = self.follow_clone(viewport, platform);
        let Some(read) = self.branches.reading.as_ref().and_then(Slot::take) else {
            return changed;
        };
        self.branches.reading = None;
        match read {
            Ok(all) => {
                let before = std::mem::replace(&mut self.branches.all, all);
                self.renumber_branches(&before);
            }
            Err(failure) => platform.show_error(&told(&failure, self.language)),
        }
        if self.lists_branches() {
            self.refill_chooser(viewport);
            changed = true;
        }
        changed
    }

    /// The list of the open box has the branches by their numbers among those that were
    /// known `before`, and they have others now. The one that the user chose stays the
    /// chosen one as long as it is there.
    fn renumber_branches(&mut self, before: &[Branch]) {
        let all = &self.branches.all;
        if let Some(chooser) = &mut self.chooser {
            chooser.renumber_branches(|index| {
                let name = before.get(index)?.whole_name();
                all.iter().position(|own| own.whole_name() == name)
            });
        }
    }

    /// The branches that fit what is `typed` for `purpose`, by their numbers: those of
    /// the repository before those of servers, and none twice. The one that is checked
    /// out comes first where one switches, and is none to merge or to delete.
    pub(in crate::workspace) fn branches_for(&self, purpose: Purpose, typed: &str) -> Vec<usize> {
        let all = &self.branches.all;
        let mut found: Vec<(bool, bool, u8, usize)> = Vec::new();
        for (index, branch) in all.iter().enumerate() {
            let is_of_server = branch.remote.is_some();
            let is_meant = match purpose {
                Purpose::Switch => {
                    // Its own branch stands for it.
                    let name = branch.whole_name();
                    let has_own = |own: &Branch| {
                        own.remote.is_none() && own.upstream.as_deref() == Some(&*name)
                    };
                    !(is_of_server && all.iter().any(has_own))
                }
                Purpose::Merge => !branch.is_current,
                Purpose::Delete => !branch.is_current && !is_of_server,
                _ => false,
            };
            if !is_meant {
                continue;
            }
            let name = branch.whole_name();
            let mut worst = 0;
            let fits = typed.split_whitespace().all(|part| {
                rank(part, &name).is_some_and(|rank| {
                    worst = worst.max(rank);
                    true
                })
            });
            if fits {
                found.push((!branch.is_current, is_of_server, worst, index));
            }
        }
        found.sort_unstable();
        found.into_iter().map(|(.., index)| index).collect()
    }

    /// The rows of the box for `purpose` and what is `typed`.
    pub(in crate::workspace) fn rows_for(&self, purpose: Purpose, typed: &str) -> Vec<Row> {
        match purpose {
            Purpose::Create | Purpose::Rename => vec![Row::Typed],
            Purpose::Switch | Purpose::Merge | Purpose::Delete => {
                let found = self.branches_for(purpose, typed).into_iter();
                let can_begin = purpose == Purpose::Switch && self.can_create(typed);
                let new = can_begin.then_some(Row::Typed);
                found.map(Row::Branch).chain(new).collect()
            }
        }
    }

    /// Opens the box for `purpose`; the branches come as soon as they are read. Returns
    /// whether the window changed.
    pub(in crate::workspace) fn open_branches(
        &mut self,
        purpose: Purpose,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        let can_open = match purpose {
            Purpose::Merge | Purpose::Delete => self.can_change_branches(),
            _ => self.has_repository() && !self.is_acting(),
        };
        if !can_open {
            return false;
        }
        self.changes.look_at_clock(platform);
        self.read_branches(platform);
        self.open_chooser(Kind::Branches(purpose), viewport, platform)
    }

    /// The name of the branch that Rename begins with.
    pub(in crate::workspace) fn branch_to_rename(&self) -> Option<String> {
        self.branch()
    }

    /// The name of the branch at `index`, with that of its server.
    pub(in crate::workspace) fn name_of_branch(&self, index: usize) -> String {
        let branch = self.branches.all.get(index);
        branch.map_or_default(Branch::whole_name)
    }

    /// Whether a branch can begin with the name that is `typed`.
    pub(in crate::workspace) fn can_create(&self, typed: &str) -> bool {
        let name = typed.trim();
        let is_known = |branch: &Branch| branch.remote.is_none() && branch.name == name;
        branches::is_name(name) && !self.branches.all.iter().any(is_known)
    }

    /// What stands beside the branch at `index`: how far it is from the one on the
    /// server, and when its last commit was made.
    pub(in crate::workspace) fn mark_of_branch(&self, index: usize, language: Language) -> String {
        let Some(branch) = self.branches.all.get(index) else {
            return String::new();
        };
        let mut parts = Vec::new();
        if branch.is_current {
            parts.push(language.pick("current", "aktuell").into_owned());
        }
        for (sign, count) in [('\u{2191}', branch.ahead), ('\u{2193}', branch.behind)] {
            if count > 0 {
                parts.push(format!("{sign}{count}"));
            }
        }
        if branch.is_gone {
            let text = language.pick("deleted on the server", "auf dem Server gelöscht");
            parts.push(text.into_owned());
        }
        let now = seconds_now();
        let ahead = self.changes.ahead();
        let moment = |at: i64| Moment::of(at, ahead);
        parts.push(moment(branch.at).ago(moment(now), now - branch.at, language));
        parts.join("  ")
    }

    /// What Enter does with what is `typed` for `purpose`, or what is wrong with it; and
    /// whether it can be done.
    pub(in crate::workspace) fn said_of(
        &self,
        purpose: Purpose,
        typed: &str,
        language: Language,
    ) -> (String, bool) {
        let typed = typed.trim();
        let name = language.quoted(typed);
        let branch = self.branch().unwrap_or_default();
        let is_name = self.can_create(typed);
        let (english, german, can_run) = match purpose {
            Purpose::Create | Purpose::Switch if is_name => (
                format!("Create branch {name} from {branch}"),
                format!("Branch {name} ab {branch} erstellen"),
                true,
            ),
            Purpose::Rename if is_name => (
                format!("Rename {branch} to {name}"),
                format!("{branch} in {name} umbenennen"),
                true,
            ),
            Purpose::Create | Purpose::Rename | Purpose::Switch if typed.is_empty() => (
                "Enter a branch name".into(),
                "Branchnamen eingeben".into(),
                false,
            ),
            Purpose::Create | Purpose::Rename | Purpose::Switch => {
                let is_known = branches::is_name(typed);
                if is_known {
                    (
                        format!("{name} already exists"),
                        format!("{name} ist bereits vorhanden"),
                        false,
                    )
                } else {
                    (
                        format!("{name} is not a valid branch name"),
                        format!("{name} ist kein gültiger Branchname"),
                        false,
                    )
                }
            }
            _ => (String::new(), String::new(), false),
        };
        (language.pick(&english, &german).into_owned(), can_run)
    }

    /// Does with the branch at `index` what `purpose` says.
    pub(in crate::workspace) fn take_branch(
        &mut self,
        purpose: Purpose,
        index: usize,
        platform: &mut dyn Platform,
    ) {
        let Some(branch) = self.branches.all.get(index).cloned() else {
            return;
        };
        let act = match purpose {
            Purpose::Switch if branch.is_current => return,
            Purpose::Switch => Act::Switch(branch),
            Purpose::Merge => Act::Merge(branch),
            Purpose::Delete => Act::Delete(branch.name, false),
            _ => return,
        };
        self.begin_act(Plan::of(act), platform);
    }

    /// Does what `purpose` says with what is `typed`; returns whether it can be done.
    pub(in crate::workspace) fn take_typed_for(
        &mut self,
        purpose: Purpose,
        typed: &str,
        platform: &mut dyn Platform,
    ) -> bool {
        if !self.said_of(purpose, typed, self.language).1 {
            return false;
        }
        let typed = typed.trim().to_owned();
        let plan = match purpose {
            Purpose::Create | Purpose::Switch => Plan::of(Act::Create(typed)),
            Purpose::Rename => Plan::of(Act::Rename(typed)),
            _ => return false,
        };
        self.begin_act(plan, platform);
        true
    }

    /// Whether the commands for branches and for the server can do something now.
    pub(in crate::workspace) fn can_use_server(&self) -> bool {
        let status = self.versions.status();
        !self.is_acting() && status.is_some_and(|status| status.commit.is_some())
    }

    /// Hands the branch to the server. Without one the dialog for a new repository comes.
    pub(in crate::workspace) fn push(&mut self, platform: &mut dyn Platform) -> bool {
        if !self.can_use_server() {
            return false;
        }
        if let Some(act) = self.push_act() {
            return self.begin_act(Plan::of(act), platform);
        }
        self.open_create(None, None, platform)
    }

    /// Whether the branch goes with one of a server that is still there.
    fn has_upstream(&self) -> bool {
        let status = self.versions.status();
        let upstream = status.and_then(|status| status.upstream.as_ref());
        upstream.is_some_and(|upstream| upstream.apart.is_some())
    }

    /// What pushes the branch; `None` when no server is known.
    pub(in crate::workspace) fn push_act(&self) -> Option<Act> {
        if self.has_upstream() {
            return Some(Act::Push(None));
        }
        let branch = self.branch()?;
        let known = self.known_repository()?;
        let server = known.own.server_for(&branch)?.to_owned();
        Some(Act::Push(Some((server, branch))))
    }

    /// Pull, and Fetch.
    pub(in crate::workspace) fn pull(&mut self, platform: &mut dyn Platform) -> bool {
        let act = Act::Pull(self.merges_at_pull());
        self.can_use_server() && self.begin_act(Plan::of(act), platform)
    }

    pub(in crate::workspace) fn fetch(&mut self, platform: &mut dyn Platform) -> bool {
        let act = Act::Fetch;
        self.can_use_server() && self.begin_act(Plan::of(act), platform)
    }

    /// Whether branches can be merged and deleted now: not in the middle of something.
    pub(in crate::workspace) fn can_change_branches(&self) -> bool {
        let status = self.versions.status();
        let is_usual = status.is_some_and(|status| status.state == State::Usual);
        is_usual && self.can_use_server()
    }

    /// Whether a new repository can begin in the folder of the window.
    pub(in crate::workspace) fn can_create_repository(&self) -> bool {
        let is_free = self.tree.is_some() && !self.has_repository();
        is_free && self.cloning.is_none() && self.uses_git()
    }

    /// Creates a repository in the folder of the window.
    pub(in crate::workspace) fn create_repository(&mut self, platform: &mut dyn Platform) -> bool {
        let folder = self.folder().map(Path::to_path_buf);
        let Some(folder) = folder.filter(|_| self.can_create_repository()) else {
            return false;
        };
        let git = self.git(platform);
        let done = Slot::of(Event::Repository, platform, move || {
            acts::create(&git()?, &folder)
        });
        self.cloning = Some(Cloning {
            clone: None,
            task: Arc::default(),
            done,
        });
        false
    }

    /// Whether another repository can come now.
    pub(in crate::workspace) fn can_clone(&self) -> bool {
        self.cloning.is_none() && self.uses_git()
    }

    /// Clones the repository at `address` into the folder `folder`, which is not there yet.
    pub(in crate::workspace) fn clone_into(
        &mut self,
        address: String,
        folder: PathBuf,
        platform: &mut dyn Platform,
    ) {
        if self.cloning.is_some() {
            return;
        }
        let git = self.git(platform);
        let task = Arc::new(Task::default());
        let (from, place, own) = (address.clone(), folder.clone(), Arc::clone(&task));
        let done = Slot::of(Event::Repository, platform, move || {
            acts::clone(&git()?, &from, &place, &own)
        });
        self.cloning = Some(Cloning {
            clone: Some((address, folder)),
            task,
            done,
        });
    }

    /// Whether a clone goes on.
    pub(in crate::workspace) fn is_cloning(&self) -> bool {
        let cloning = self.cloning.as_ref();
        cloning.is_some_and(|cloning| cloning.clone.is_some())
    }

    /// Asks whether what goes on is to be stopped: the clone, or what the window does
    /// with its repository. Returns whether the window changed.
    pub(in crate::workspace) fn ask_to_stop(&mut self, platform: &mut dyn Platform) -> bool {
        let language = self.language;
        let Some(name) = self.name_of_what_goes_on() else {
            return false;
        };
        let name = language.quoted(&name);
        let (english, german) = (format!("Stop {name}?"), format!("{name} abbrechen?"));
        let question = language.pick(&english, &german);
        let action = language.pick("Stop", "Abbrechen");
        let back = language.pick("Go Back", "Zurück");
        if !platform.confirm(&question, &action, &back) {
            return false;
        }
        if self.is_cloning() {
            self.stop_cloning();
            return false;
        }
        if self.is_signing_in() {
            return self.stop_signing();
        }
        self.stop_acting()
    }

    /// What Git or a server does for the window at the moment, by its name.
    pub(in crate::workspace) fn name_of_what_goes_on(&self) -> Option<String> {
        if self.is_cloning() {
            return Some(self.language.pick("Clone", "Klonen").into_owned());
        }
        self.name_of_what_goes_on_here()
    }

    /// The same without a clone, which has nothing to do with the folder of the window.
    pub(super) fn name_of_what_goes_on_here(&self) -> Option<String> {
        if self.is_signing_in() {
            return Some(self.name_of_signing());
        }
        let act = self.act_that_goes_on();
        act.map(|act| name_of(act, self.language))
    }

    /// Ends the clone that goes on, if there is one.
    pub(super) fn stop_cloning(&self) {
        if let Some(cloning) = self.cloning.as_ref().filter(|own| own.clone.is_some()) {
            cloning.task.stop();
        }
    }

    /// Whether a thread is still at a clone.
    pub(super) fn is_being_cloned(&self) -> bool {
        let cloning = self.cloning.as_ref();
        cloning.is_some_and(|own| own.clone.is_some() && !own.done.is_filled())
    }

    /// What the status bar says of a clone that goes on.
    pub(in crate::workspace) fn cloning_text(&self) -> Option<String> {
        let cloning = self.cloning.as_ref()?;
        let (_, folder) = cloning.clone.as_ref()?;
        let name = folder.file_name()?.to_string_lossy().into_owned();
        let language = self.language;
        let (english, german) = (format!("Cloning {name}"), format!("{name} wird geklont"));
        let mut text = language.going_on(&language.pick(&english, &german));
        let percent = percent_in(&cloning.task.progress());
        text.extend(percent.map(|percent| format!(" {}", language.percent(percent))));
        Some(text)
    }

    /// Takes the end of a clone or of a new repository; returns whether the window
    /// changed.
    fn follow_clone(&mut self, viewport: &Viewport, platform: &mut dyn Platform) -> bool {
        let Some(cloning) = &self.cloning else {
            return false;
        };
        let Some(outcome) = cloning.done.take() else {
            // How far it is shows in the status bar.
            return true;
        };
        let Some(Cloning { clone, .. }) = self.cloning.take() else {
            return false;
        };
        self.repository_changed();
        match (outcome, clone) {
            (Ok(()), None) | (Err(Failure::Stopped), _) => {}
            (Ok(()), Some((_, folder))) => {
                self.open_folder_window(&folder, platform);
            }
            (Err(Failure::Missing(source)), _) => self.offer_git(source, viewport, platform),
            (Err(failure), clone) => {
                let (english, german) = if clone.is_some() {
                    ("Clone failed", "Klonen fehlgeschlagen")
                } else {
                    (
                        "The repository could not be created:",
                        "Das Repository konnte nicht erstellt werden:",
                    )
                };
                let failed = self.language.pick(english, german);
                let text = told(&failure, self.language);
                let told = format!("{failed}\n\n{text}");
                let folder = clone.filter(|_| lacks_sign_in(&text));
                let Some((address, folder)) = folder else {
                    platform.show_error(&told);
                    return true;
                };
                let then = Then::Clone(address.clone(), folder.clone());
                if self.offers_sign_in(&text, then) {
                    return true;
                }
                if self.wants_terminal(&told, platform) {
                    let name = folder.file_name().unwrap_or_default().to_string_lossy();
                    let words = ["git", "clone", "--", &*address, &*name].map(str::to_owned);
                    let parent = folder.parent().map_or_default(Path::to_path_buf);
                    self.type_in_terminal(&words, parent, viewport, platform);
                }
            }
        }
        true
    }

    /// Tells that Git is missing, and offers what installs it.
    pub(in crate::workspace) fn offer_git(
        &mut self,
        source: Source,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) {
        let absent = Absent {
            told: told(&Failure::Missing(Source::default()), self.language),
            source,
        };
        let folder = self.near_folder().unwrap_or_else(std::env::temp_dir);
        self.offer_absent(absent, folder, viewport, platform);
    }

    /// The servers of the repository.
    pub(in crate::workspace) fn remotes(&self) -> &[Remote] {
        let look = self.versions.look();
        look.map_or(&[], |look| &look.known.own.remotes)
    }
}
