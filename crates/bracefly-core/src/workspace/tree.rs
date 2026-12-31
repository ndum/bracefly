//! The file tree of the window's folder: an island of its own, with folders
//! that open and close and files by name, folders first, each with the icon of
//! its kind; the names that every folder feature skips do not show, and what
//! Git's ignore rules exclude shows dimmed, as do the folders `node_modules`
//! and `target` and everything in them, unless the settings leave them out. A
//! click on a folder opens or closes it, a double click or Enter on a file
//! opens it as a tab; with the keyboard the arrows choose a row. The tree reads
//! a folder and its rules when it opens.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::bars::List;
use super::edges::Edge;
use super::editor::spelled;
use super::naming::Naming;
use super::overlay::{beside_icon, row_height, text_in_row};
use super::pointer::Spot;
use super::repository::color_of;
use super::{Keys, Workspace, describing, label};
use crate::access::{Part, Role};
use crate::frame::{Frame, Mark, Quad, Rect, Viewport};
use crate::icons::Icon;
use crate::ignore::{ALWAYS_SKIPPED, HEAVY, Rules};
use crate::near::{self, Followed};
use crate::scroll::{Extent, Rest};
use crate::spelling::composed;
use crate::ui::{Key, Platform, Wheel};
use crate::walk::rank;

/// The widest the tree is by itself, in cells.
const WIDTH: f32 = 32.0;
/// The least width that the user can give it, and what it then leaves for
/// the text, in cells.
const LEAST: f32 = 10.0;
const KEPT: f32 = 20.0;

/// A row of the tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Row {
    pub(super) path: PathBuf,
    /// How deep below the root the entry lies; the root is 0.
    pub(super) depth: usize,
    pub(super) folder: bool,
    pub(super) name: String,
    /// Whether the ignore rules exclude the entry, or it lies in `node_modules`
    /// or `target`.
    pub(super) ignored: bool,
}

/// The folder of a window and how its tree shows.
#[derive(Clone, Debug, Default)]
pub(super) struct Tree {
    pub(super) root: PathBuf,
    /// The final path of the root, with links followed.
    real_root: PathBuf,
    /// The open folders.
    expanded: HashSet<PathBuf>,
    /// The links to other computers that the user has agreed to.
    pub(super) followed: Followed,
    /// Whether the way to the root leads by another such link by now: a pull can put one in
    /// the place of the folder. Nothing goes there until the user agrees.
    pub(super) is_away: bool,
    /// The rows as shown, rebuilt when a folder opens or closes.
    pub(super) rows: Vec<Row>,
    /// The open folders among them that a link leads to or into: the watch of
    /// the root does not see what happens there.
    pub(super) behind_links: Vec<PathBuf>,
    /// The chosen row.
    pub(super) chosen: usize,
    /// The first row shown.
    pub(super) first: usize,
    /// What the wheel scrolled besides whole rows.
    rest: Rest,
    /// Whether the tree shows (Alt+1, ⌘ 1).
    pub(super) visible: bool,
    /// Whether the ignored entries are left out.
    hides_ignored: bool,
    /// The entry that was looked for last, whose row shows all the same.
    revealed: Option<PathBuf>,
}

/// An entry of a folder as the tree shows it.
struct Entry {
    path: PathBuf,
    name: String,
    /// Whether it opens as a folder; a link does where it leads to one.
    folder: bool,
    link: bool,
}

/// What the look through the open folders finds of links.
#[derive(Default)]
struct Links {
    /// The open folders that one leads to or into.
    open: Vec<PathBuf>,
    /// The folders that were open and that one leads to another computer now.
    away: Vec<PathBuf>,
}

/// The entries of `folder` that the tree shows, in the order of [`rank`]; none where
/// Windows would take its name for that of the folder beside it.
fn entries(folder: &Path) -> Vec<Entry> {
    let read = Some(folder).filter(|folder| !near::means_another(folder));
    let Some(Ok(read)) = read.map(std::fs::read_dir) else {
        return Vec::new();
    };
    let mut entries: Vec<(String, Entry)> = read
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = composed(&entry.file_name().to_string_lossy()).into_owned();
            if ALWAYS_SKIPPED.contains(&name.as_str()) {
                return None;
            }
            let kind = entry.file_type().ok()?;
            let (path, link) = (entry.path(), kind.is_symlink());
            let folder = if link {
                near::links_to_folder(&entry)
            } else {
                kind.is_dir()
            };
            let entry = Entry {
                path,
                name,
                folder,
                link,
            };
            Some((entry.name.to_lowercase(), entry))
        })
        .collect();
    entries.sort_unstable_by(|(left_name, left), (right_name, right)| {
        let left = rank(left.folder, left_name, &left.name);
        left.cmp(&rank(right.folder, right_name, &right.name))
    });
    entries.into_iter().map(|(_, entry)| entry).collect()
}

impl Tree {
    /// The tree of the folder at `root`, open at its first level, with or
    /// without the ignored entries, where the user has agreed to the links `followed`.
    pub(super) fn new(root: PathBuf, shows_ignored: bool, followed: Followed) -> Self {
        let mut tree = Self {
            expanded: HashSet::from([root.clone()]),
            real_root: final_path(&root),
            root,
            followed,
            visible: true,
            hides_ignored: !shows_ignored,
            ..Self::default()
        };
        tree.rebuild();
        tree
    }

    /// Has the next [`Self::rebuild`] show the ignored entries or leave them
    /// out; returns whether that differs from before.
    pub(super) const fn show_ignored(&mut self, shows_ignored: bool) -> bool {
        let hides_ignored = !shows_ignored;
        std::mem::replace(&mut self.hides_ignored, hides_ignored) != hides_ignored
    }

    /// Whether the entry at `path`, an ignored one, has a row.
    fn shows_ignored(&self, path: &Path) -> bool {
        let is_revealed = |revealed: &PathBuf| revealed.starts_with(path);
        !self.hides_ignored || self.revealed.as_ref().is_some_and(is_revealed)
    }

    /// Reads the open folders again and lays out the rows; the chosen row
    /// stays on its path where it can. Returns whether there are other rows now.
    pub(super) fn rebuild(&mut self) -> bool {
        let chosen = self.rows.get(self.chosen).map(|row| row.path.clone());
        let name = self.root.file_name().map_or_else(
            || self.root.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        );
        let mut rows = vec![Row {
            path: self.root.clone(),
            depth: 0,
            folder: true,
            name,
            ignored: false,
        }];
        let mut links = Links::default();
        self.is_away = !self.followed.reaches(&self.root);
        if self.expanded.contains(&self.root) && !self.is_away {
            let rules = Rules::for_folder(&self.root);
            let place = (&*self.root, 1, false);
            self.add_rows(place, Some(&rules), &mut rows, &mut links);
        }
        for path in &links.away {
            self.expanded.remove(path);
        }
        let is_other = self.rows != rows;
        self.rows = rows;
        self.behind_links = links.open;
        self.chosen = chosen
            .and_then(|path| self.rows.iter().position(|row| row.path == path))
            .unwrap_or(0)
            .min(self.rows.len().saturating_sub(1));
        is_other
    }

    /// Adds the rows of a folder and of its open folders: the folder, how
    /// deep its entries lie, and whether a link leads to it or into it.
    /// `rules` are its ignore rules, `None` in an ignored folder. The open
    /// folders that a link leads to go into `links`, too.
    fn add_rows(
        &self,
        (folder, depth, is_behind_link): (&Path, usize, bool),
        rules: Option<&Rules>,
        rows: &mut Vec<Row>,
        links: &mut Links,
    ) {
        for entry in entries(folder) {
            let Entry {
                path,
                name,
                folder,
                link,
            } = entry;
            // To Git a symbolic link is no folder, a junction of Windows is one.
            let is_folder = folder && (cfg!(windows) || !link);
            let ignored = rules.is_none_or(|rules| {
                (folder && HEAVY.contains(&name.as_str())) || rules.ignored(&name, is_folder)
            });
            if ignored && !self.shows_ignored(&path) {
                continue;
            }
            let mut open = folder && self.expanded.contains(&path);
            // One that is open can have become such a link since.
            if open && link && !self.followed.is_free(&path) {
                links.away.push(path.clone());
                open = false;
            }
            if open {
                let inner = rules
                    .filter(|_| !ignored)
                    .map(|rules| rules.enter(&name, &path));
                rows.push(Row {
                    path: path.clone(),
                    depth,
                    folder,
                    name,
                    ignored,
                });
                let is_behind_link = is_behind_link || link;
                if is_behind_link {
                    links.open.push(path.clone());
                }
                let place = (&*path, depth + 1, is_behind_link);
                self.add_rows(place, inner.as_ref(), rows, links);
            } else {
                rows.push(Row {
                    path,
                    depth,
                    folder,
                    name,
                    ignored,
                });
            }
        }
    }

    /// Opens or closes the folder of row `index`.
    pub(super) fn toggle(&mut self, index: usize) {
        let Some(row) = self.rows.get(index) else {
            return;
        };
        if !row.folder {
            return;
        }
        let path = row.path.clone();
        if !self.expanded.remove(&path) {
            self.expanded.insert(path);
        }
        self.chosen = index;
        self.rebuild();
    }

    /// Whether the folder of row `index` is open.
    fn is_open(&self, index: usize) -> bool {
        let is_open = |row: &Row| {
            let is_there = !(self.is_away && row.path == self.root);
            row.folder && is_there && self.expanded.contains(&row.path)
        };
        self.rows.get(index).is_some_and(is_open)
    }

    /// Chooses row `index`, kept in the `shown` rows.
    pub(super) fn choose(&mut self, index: usize, shown: usize) {
        self.chosen = index.min(self.rows.len().saturating_sub(1));
        if self.chosen < self.first {
            self.first = self.chosen;
        } else if shown > 0 && self.chosen >= self.first + shown {
            self.first = self.chosen + 1 - shown;
        }
    }

    /// Scrolls by `rows` while `shown` rows show; returns whether the tree
    /// moved.
    fn scroll(&mut self, rows: f32, shown: usize) -> bool {
        let last = self.rows.len().saturating_sub(shown);
        self.rest.scroll(&mut self.first, rows, last)
    }

    /// Has the row nearest to `place` at the top while `shown` rows show, as
    /// the scroll bar does; returns whether the tree moved.
    pub(super) fn go(&mut self, place: f64, shown: usize) -> bool {
        let last = self.rows.len().saturating_sub(shown);
        self.rest.go(&mut self.first, place, last)
    }

    /// How far the tree is scrolled; `None` when all of its rows show.
    pub(super) fn extent(&self, shown: usize) -> Option<Extent> {
        Extent::of_rows(self.first, shown, self.rows.len())
    }

    /// Keeps the last page full of which `shown` rows show, after rows went or the window
    /// got higher.
    fn settle(&mut self, shown: usize) {
        self.first = self.first.min(self.rows.len().saturating_sub(shown));
    }
}

impl Workspace {
    /// The width of the tree, in physical pixels: what the user chose, as far
    /// as there is room, and otherwise 32 cells, at most a third of the window;
    /// zero without a folder or when hidden.
    pub(super) fn tree_width(&self, viewport: &Viewport) -> f32 {
        if !(self.changes.is_open || self.shows_files()) {
            return 0.0;
        }
        let window = viewport.area().width;
        let (third, cell) = (window / 3.0, viewport.interface.cell_width);
        let width = match self.sizes.chosen(Edge::Tree, viewport.scale) {
            Some(chosen) => {
                let most = (window - KEPT * cell).max(third);
                chosen.max(LEAST * cell).min(most)
            }
            None => (WIDTH * cell).min(third),
        };
        width.round()
    }

    /// How many rows of the tree fit into the window.
    pub(super) fn tree_rows(viewport: &Viewport) -> usize {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a small number of rows"
        )]
        let rows = {
            let chrome = viewport.chrome;
            let room = viewport.area().height - chrome.head - chrome.inset;
            (room / row_height(viewport)).floor() as usize
        };
        rows.max(1)
    }

    /// Where the row begins that has `above` others above it in the window.
    pub(super) fn row_top(above: usize, viewport: &Viewport) -> f32 {
        #[expect(clippy::cast_precision_loss, reason = "rows of a window")]
        let above = above as f32 * row_height(viewport);
        viewport.chrome.head + above
    }

    /// Where the parts of a row stand that lies `depth` folders deep: what says whether a
    /// folder is open, the icon, and the name.
    pub(super) fn parts_of_row(depth: usize, viewport: &Viewport) -> [f32; 3] {
        let (cell, chrome) = (viewport.interface.cell_width, viewport.chrome);
        #[expect(clippy::cast_precision_loss, reason = "a shallow tree")]
        let state = chrome.inset + cell * (0.5 + 2.0 * depth as f32);
        let icon = state + 1.5 * cell + chrome.icon * 0.2;
        [state, icon, icon + beside_icon(viewport)]
    }

    /// Opens the folder at `path` in the window, its tree shown and focused; a
    /// box over the window, which was open for another folder, closes. The path
    /// is made absolute, so that a folder given as `.` has a name and the trash
    /// keeps what it gets, and gets the disk's spelling without a separator at
    /// its end, so that the recent folders and the searches know it again.
    pub(super) fn open_folder(&mut self, path: &Path) {
        let path: PathBuf = spelled(path).components().collect();
        self.remember(&path);
        let shows_ignored = self.settings().shows_ignored_files();
        self.tree = Some(Tree::new(path, shows_ignored, self.followed.clone()));
        self.changes.is_open = false;
        self.chooser = None;
        self.recall = None;
        self.keys = Keys::Tree;
        self.search_brought_back = false;
        self.forget_files();
        self.search_folder_soon();
    }

    /// Whether the tree shows, and not the view of the changes in its place.
    pub(super) fn shows_files(&self) -> bool {
        !self.changes.is_open && self.tree.as_ref().is_some_and(|tree| tree.visible)
    }

    /// Show or Hide File Tree (Alt+1, ⌘ 1): showing it focuses it.
    pub(super) fn toggle_tree(&mut self) -> bool {
        let shows = self.shows_files();
        let Some(tree) = &mut self.tree else {
            return false;
        };
        tree.visible = !shows;
        self.changes.is_open = false;
        if !shows {
            self.keys = Keys::Tree;
        } else if self.keys == Keys::Tree {
            self.keys = Keys::Text;
        }
        true
    }

    /// Opens the file of row `index` as a tab, or opens or closes its
    /// folder.
    fn open_row(&mut self, index: usize, platform: &mut dyn Platform) -> bool {
        let Some(tree) = &mut self.tree else {
            return false;
        };
        let Some(row) = tree.rows.get(index).cloned() else {
            return false;
        };
        if !row.folder {
            return self.open_path(&row.path, platform);
        }
        let was_away = tree.is_away;
        if !tree.is_open(index) && !self.may_follow(&row.path, platform) {
            return true;
        }
        if let Some(tree) = &mut self.tree {
            if was_away && row.path == tree.root {
                // It was open all the time.
                tree.rebuild();
            } else {
                tree.toggle(index);
            }
        }
        true
    }

    /// A key while the tree has the focus: the arrows choose a row, Left
    /// and Right close and open folders, Enter opens, Escape gives the focus
    /// back to the text. Returns whether the window changed.
    pub(super) fn tree_key(
        &mut self,
        key: Key,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        let shown = Self::tree_rows(viewport);
        let Some(tree) = &mut self.tree else {
            return false;
        };
        let chosen = tree.chosen;
        match key {
            Key::Up => tree.choose(chosen.saturating_sub(1), shown),
            Key::Down => tree.choose(chosen + 1, shown),
            Key::PageUp => tree.choose(chosen.saturating_sub(shown.max(2) - 1), shown),
            Key::PageDown => tree.choose(chosen + shown.max(2) - 1, shown),
            Key::Home | Key::LineStart => tree.choose(0, shown),
            Key::End | Key::LineEnd => tree.choose(usize::MAX, shown),
            Key::Right if tree.rows.get(chosen).is_some_and(|row| row.folder) => {
                if tree.is_open(chosen) {
                    tree.choose(chosen + 1, shown);
                } else {
                    return self.open_row(chosen, platform);
                }
            }
            Key::Left => {
                if tree.is_open(chosen) {
                    tree.toggle(chosen);
                } else if let Some(depth) = tree.rows.get(chosen).map(|row| row.depth)
                    && depth > 0
                {
                    // To the folder the row lies in.
                    let parent = tree.rows[..chosen]
                        .iter()
                        .rposition(|row| row.depth < depth)
                        .unwrap_or(0);
                    tree.choose(parent, shown);
                }
            }
            Key::Enter => return self.open_row(chosen, platform),
            Key::Escape => self.keys = Keys::Text,
            // Delete moves the chosen entry to the trash.
            Key::Delete => return self.trash_chosen(viewport, platform),
            _ => return false,
        }
        true
    }

    /// The row of the tree at `y`, if one shows there; what is left of the
    /// window below the last whole row is empty.
    pub(super) fn tree_row_at(&self, y: f32, viewport: &Viewport) -> Option<usize> {
        let tree = self.tree.as_ref().filter(|_| !self.changes.is_open)?;
        let row = ((y - viewport.chrome.head) / row_height(viewport)).floor();
        if row < 0.0 {
            return None;
        }
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a row of the window, not negative"
        )]
        let row = row as usize;
        let index = tree.first + row;
        (row < Self::tree_rows(viewport) && index < tree.rows.len()).then_some(index)
    }

    /// A press at `y` in the tree with `clicks` in a row: a folder opens or
    /// closes, a file is chosen, and with a double click opened.
    pub(super) fn click_tree(
        &mut self,
        y: f32,
        clicks: u32,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        self.keys = Keys::Tree;
        match self.tree_row_at(y, viewport) {
            Some(index) => self.click_row(index, clicks, viewport, platform),
            None => true,
        }
    }

    /// A press with `clicks` in a row on row `index` of the tree.
    pub(super) fn click_row(
        &mut self,
        index: usize,
        clicks: u32,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        self.keys = Keys::Tree;
        let shown = Self::tree_rows(viewport);
        let Some(tree) = &mut self.tree else {
            return false;
        };
        if index >= tree.rows.len() {
            return true;
        }
        tree.choose(index, shown);
        if tree.rows[index].folder || clicks >= 2 {
            return self.open_row(index, platform);
        }
        true
    }

    /// Where the tree lies in the window, while it shows.
    pub(super) fn tree_area(&self, viewport: &Viewport) -> Option<Rect> {
        let height = viewport.area().height;
        let width = self.tree_width(viewport);
        (width > 0.0).then_some(Rect {
            x: 0.0,
            y: 0.0,
            width,
            height,
        })
    }

    /// The tree with its scroll bar.
    pub(super) fn tree_list(&self, viewport: &Viewport) -> Option<List> {
        let area = self.tree_area(viewport).filter(|_| self.shows_files())?;
        let head = viewport.chrome.head;
        Some(List {
            rows: Rect {
                y: head,
                height: area.height - head,
                ..area
            },
            extent: self.tree.as_ref()?.extent(Self::tree_rows(viewport)),
        })
    }

    /// Scrolls the tree to the row nearest to `place`; returns whether it
    /// moved.
    pub(super) fn scroll_tree_to(&mut self, place: f64, viewport: &Viewport) -> bool {
        let shown = Self::tree_rows(viewport);
        self.tree.as_mut().is_some_and(|tree| tree.go(place, shown))
    }

    /// Keeps the last page of the tree full.
    pub(super) fn settle_tree(&mut self, viewport: &Viewport) {
        if let Some(tree) = &mut self.tree {
            tree.settle(Self::tree_rows(viewport));
        }
    }

    /// The wheel over the tree scrolls it.
    pub(super) fn scroll_tree(&mut self, wheel: &Wheel, viewport: &Viewport) -> bool {
        let shown = Self::tree_rows(viewport);
        let rows = wheel.rows(shown, row_height(viewport));
        self.tree
            .as_mut()
            .is_some_and(|tree| tree.scroll(rows, shown))
    }

    /// Draws the tree into `frame`.
    pub(super) fn draw_tree(&self, viewport: &Viewport, frame: &mut Frame) {
        let width = self.tree_width(viewport);
        let Some(tree) = self.tree.as_ref().filter(|_| width > 0.0) else {
            return;
        };
        let palette = viewport.palette();
        let chrome = viewport.chrome;
        let font = viewport.interface;
        let cell = font.cell_width;
        // What a row begins and ends with, and where the parts of it stand.
        let (start, end) = (chrome.inset, width - chrome.inset);
        if chrome.head > 0.0 {
            let title = self.language.pick("Files", "Dateien");
            let baseline = label::baseline_in(&font, 0.0, chrome.head);
            let (glyphs, left) = (&mut frame.glyphs, start + cell);
            label::put(
                glyphs,
                &viewport.interface,
                &title,
                left,
                baseline,
                palette.dim,
                end,
            );
        }
        let open_file = self.shown_path();
        let height = row_height(viewport);
        let has_keys = self.keys == Keys::Tree && !self.is_covered();
        let mut told = viewport.describes.then(|| {
            let area = Rect {
                x: 0.0,
                y: 0.0,
                width,
                height: viewport.area().height,
            };
            let name = self.word("Files", "Dateien");
            Part::new(Role::Tree, name, area).focused(has_keys && tree.rows.is_empty())
        });
        let shown = tree.rows.iter().enumerate().skip(tree.first);
        for (index, row) in shown.take(Self::tree_rows(viewport)) {
            let top = Self::row_top(index - tree.first, viewport);
            let color = if index == tree.chosen {
                Some(if self.keys == Keys::Tree {
                    palette.chosen
                } else {
                    palette.chosen_unfocused
                })
            } else if open_file.as_ref() == Some(&row.path) {
                Some(palette.open_file)
            } else {
                self.pointer
                    .is_on(Spot::Row(index))
                    .then_some(palette.hover)
            };
            let area = Rect {
                x: start,
                y: top,
                width: end - start,
                height,
            };
            if let Some(color) = color {
                frame.quads.push(Quad::round(area, color, chrome.corner));
            }
            let icon = |icon: Icon, x: f32, size: f32, color| Mark {
                icon,
                x,
                y: top + ((height - size) / 2.0).round(),
                size,
                color,
            };
            let [state_left, icon_left, x] = Self::parts_of_row(row.depth, viewport);
            // The row of the name field: a new entry has no state yet.
            let field = self.field.as_ref().filter(|field| field.row == index);
            let new = field.is_some_and(|field| field.naming != Naming::Rename);
            if row.folder {
                let state = if !new && tree.expanded.contains(&row.path) {
                    Icon::Opened
                } else {
                    Icon::Closed
                };
                let size = (chrome.icon * 0.8).round();
                frame.icons.push(icon(state, state_left, size, palette.dim));
            }
            let version = self.versions.kind_of(&row.path);
            let color = match version {
                _ if row.ignored => palette.dim,
                // What the last commit has otherwise.
                Some(kind) => color_of(kind, palette),
                None => palette.name,
            };
            let kind = if row.folder {
                Icon::Folder
            } else {
                Icon::of_file(&row.name)
            };
            // The icon of an ignored entry is faint, too.
            let faint = if row.ignored { 0x99 } else { 0xFF };
            let mark = icon(
                kind,
                icon_left.round(),
                chrome.icon,
                color.with_alpha(faint),
            );
            frame.icons.push(mark);
            // The row of a new entry has nothing but its field.
            if let Some(told) = told.as_mut().filter(|_| !new) {
                let is_chosen = index == tree.chosen;
                let state = match version {
                    _ if row.ignored => self.word("ignored", "ignoriert"),
                    Some(kind) => describing::state_of(kind, self.language),
                    None => String::new(),
                };
                let mut own = Part::new(Role::TreeItem, row.name.as_str(), area)
                    .keyed((&row.path, field.is_some()))
                    .about(state)
                    .deep(row.depth)
                    .placed_as(tree.place_of(index))
                    .selected(is_chosen)
                    .focused(is_chosen && has_keys && field.is_none());
                if row.folder {
                    own = own.open(!new && tree.expanded.contains(&row.path));
                }
                told.parts.push(own);
            }
            if let Some(field) = field {
                self.draw_field(field, x, top, viewport, frame);
                continue;
            }
            let baseline = top + text_in_row(viewport);
            let limit = end - chrome.inset;
            let (glyphs, name) = (&mut frame.glyphs, &row.name);
            label::put(glyphs, &viewport.interface, name, x, baseline, color, limit);
        }
        frame.parts.extend(told);
    }
}

impl Tree {
    /// Which one the entry of row `index` is in its folder, and of how many.
    fn place_of(&self, index: usize) -> (usize, usize) {
        let depth = self.rows[index].depth;
        let count = |rows: &mut dyn Iterator<Item = &Row>| {
            let own = rows.take_while(|row| row.depth >= depth);
            own.filter(|row| row.depth == depth).count()
        };
        let before = count(&mut self.rows[..index].iter().rev());
        let after = count(&mut self.rows[index + 1..].iter());
        (before, before + 1 + after)
    }

    /// The folder that a new entry goes into: the chosen folder, or the
    /// folder of the chosen file.
    pub(super) fn folder_for_new(&self) -> PathBuf {
        match self.rows.get(self.chosen) {
            Some(row) if row.folder => row.path.clone(),
            Some(row) => row
                .path
                .parent()
                .map_or_else(|| self.root.clone(), Path::to_path_buf),
            None => self.root.clone(),
        }
    }

    /// Opens `folder` and puts an empty row first in it, chosen, for the
    /// name of a new entry; returns the row. The next rebuild removes it.
    pub(super) fn add_new_row(&mut self, folder: &Path, is_folder: bool, shown: usize) -> usize {
        self.expanded.insert(folder.to_path_buf());
        self.rebuild();
        let parent = self
            .rows
            .iter()
            .position(|row| row.path == folder)
            .unwrap_or(0);
        let depth = self.rows.get(parent).map_or(1, |row| row.depth + 1);
        // The row carries the folder's path, so that dropping it chooses
        // the folder again.
        self.rows.insert(
            parent + 1,
            Row {
                path: folder.to_path_buf(),
                depth,
                folder: is_folder,
                name: String::new(),
                ignored: false,
            },
        );
        self.choose(parent + 1, shown);
        parent + 1
    }

    /// Chooses the row of `path`, kept in the `shown` rows; returns whether
    /// it shows.
    pub(super) fn choose_path(&mut self, path: &Path, shown: usize) -> bool {
        match self.rows.iter().position(|row| row.path == path) {
            Some(index) => {
                self.choose(index, shown);
                true
            }
            None => false,
        }
    }

    /// Opens the folders down to `path`, which lies in the tree, and
    /// chooses its row; returns whether it is there.
    pub(super) fn reveal(&mut self, path: &Path, shown: usize) -> bool {
        for folder in path.ancestors().skip(1) {
            if !folder.starts_with(&self.root) {
                break;
            }
            self.expanded.insert(folder.to_path_buf());
        }
        self.revealed = Some(path.to_path_buf());
        self.rebuild();
        self.choose_path(path, shown)
    }

    /// Follows an entry that moved from `from` to `to`: its open folders
    /// stay open, and the chosen row stays on it. Returns whether the root
    /// moved, as it does when another window renames it or a folder that it
    /// lies in.
    pub(super) fn moved(&mut self, from: &Path, to: &Path) -> bool {
        let follow = |path: PathBuf| moved_path(&path, from, to).unwrap_or(path);
        self.expanded = self.expanded.drain().map(follow).collect();
        self.revealed = self.revealed.take().map(follow);
        let Some(root) = moved_path(&self.root, from, to) else {
            return false;
        };
        for row in &mut self.rows {
            row.path = follow(std::mem::take(&mut row.path));
        }
        self.real_root = final_path(&root);
        self.root = root;
        self.rebuild();
        true
    }

    /// Whether the watch of the root sees what happens in `folder`, a final
    /// path or, where there is none, one as the user gave it.
    pub(super) fn is_watched(&self, folder: &Path) -> bool {
        let below = |root: &PathBuf| folder.strip_prefix(root).ok();
        let relative = below(&self.real_root).or_else(|| below(&self.root));
        relative.is_some_and(|relative| !crate::watch::is_skipped_folder(relative))
    }

    /// Forgets the open folders at and below `path`, which is gone.
    pub(super) fn forget(&mut self, path: &Path) {
        self.expanded.retain(|open| !open.starts_with(path));
    }

    /// The open folders below the root, for the session.
    pub(super) fn open_folder_list(&self) -> Vec<PathBuf> {
        let mut folders: Vec<PathBuf> = self
            .expanded
            .iter()
            .filter(|folder| **folder != self.root)
            .cloned()
            .collect();
        folders.sort_unstable();
        folders
    }

    /// Opens the folders of `folders` that lie below the root and exist, as the
    /// session kept them.
    pub(super) fn open_folders(&mut self, folders: &[PathBuf]) {
        let mut seen = HashSet::new();
        for folder in folders {
            let far = self.followed.far_link(folder, &mut seen);
            if folder.starts_with(&self.root) && far.is_none() && folder.is_dir() {
                self.expanded.insert(folder.clone());
            }
        }
        self.rebuild();
    }
}

/// The final path of `path`, with links followed, or `path` itself where it
/// leads nowhere.
fn final_path(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Where `path` lies after the entry at `from` moved to `to`; `None` when
/// it lies neither at nor below `from`.
pub(super) fn moved_path(path: &Path, from: &Path, to: &Path) -> Option<PathBuf> {
    let rest = path.strip_prefix(from).ok()?;
    Some(if rest.as_os_str().is_empty() {
        to.to_path_buf()
    } else {
        to.join(rest)
    })
}
