//! How quick open matches what is typed against the paths of files: the typed
//! characters in order with gaps, case ignored, spaces splitting the query into
//! parts that must all match. A score rewards consecutive characters, starts of
//! words and matches in the file name; the score follows the one of VS Code's
//! quick open (`fuzzyScorer.ts`): a matched character counts 1, more for
//! continuing a run of matched characters, 8 at the start of the path, 5 after
//! a slash, 4 after `_`, `-`, `.`, a space, a quote or a colon, and 2 for an
//! upper case letter inside a word. A part that matches in the file name scores
//! far above one that needs the folders, and a file name that starts with the
//! part higher still, the more of the name it covers the higher. Unlike VS
//! Code, the score ignores whether the case agrees.

/// The score of a query that is the whole path.
const WHOLE_PATH: u32 = 1 << 18;
/// The base score of a part with which the file name starts.
const NAME_PREFIX: u32 = 1 << 17;
/// The base score of a part found in the file name.
const NAME: u32 = 1 << 16;

/// What was typed, split into its parts, in lower case, with `\` read as
/// `/`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Query {
    parts: Vec<Vec<char>>,
    /// The query as typed, trimmed, for a match of the whole path.
    whole: Vec<char>,
}

impl Query {
    /// The query of `text`.
    #[must_use]
    pub(crate) fn new(text: &str) -> Self {
        Self {
            parts: text
                .split_whitespace()
                .map(|part| part.chars().map(normal).collect())
                .collect(),
            whole: text.trim().chars().map(normal).collect(),
        }
    }

    /// Whether every part matches the file name of `path`, or for a part with a
    /// slash the path, in order with gaps; recently opened files come first
    /// only when they match so.
    #[must_use]
    pub(crate) fn matches_name(&self, path: &str) -> bool {
        let target: Vec<char> = path.chars().map(normal).collect();
        let name = name_start(&target);
        self.parts.iter().all(|part| {
            let within = if part.contains(&'/') {
                &target[..]
            } else {
                &target[name..]
            };
            is_subsequence(part, within.iter().copied())
        })
    }
}

/// `character` in lower case where that is one character, and `\` as `/`.
fn normal(character: char) -> char {
    if character == '\\' {
        return '/';
    }
    // Most paths are of these, and a large folder has millions of them.
    if character.is_ascii() {
        return character.to_ascii_lowercase();
    }
    let mut lower = character.to_lowercase();
    match (lower.next(), lower.next()) {
        (Some(single), None) => single,
        _ => character,
    }
}

/// Where the file name starts in `path`.
fn name_start(path: &[char]) -> usize {
    path.iter()
        .rposition(|&character| character == '/')
        .map_or(0, |slash| slash + 1)
}

/// Whether the characters of `part` occur in `target` in their order.
fn is_subsequence(part: &[char], mut target: impl Iterator<Item = char>) -> bool {
    part.iter()
        .all(|&wanted| target.any(|character| character == wanted))
}

/// Scores paths for a query. It keeps its room from one path to the next,
/// because a large folder has hundreds of thousands of them.
#[derive(Debug)]
pub(crate) struct Scorer<'q> {
    query: &'q Query,
    /// The characters of the path.
    path: Vec<char>,
    /// The same in lower case.
    lower: Vec<char>,
    /// The table of [`Self::score_part`].
    cells: Vec<Cell>,
}

/// The best score of a part up to one of its characters within the path up
/// to one of that.
#[derive(Clone, Copy, Debug, Default)]
struct Cell {
    score: u32,
    /// How long the run of matched characters ending there is.
    run: u32,
}

impl<'q> Scorer<'q> {
    /// Scores paths for `query`.
    #[must_use]
    pub(crate) const fn new(query: &'q Query) -> Self {
        Self {
            query,
            path: Vec::new(),
            lower: Vec::new(),
            cells: Vec::new(),
        }
    }

    /// The score of `path`, `None` when a part does not match.
    pub(crate) fn score(&mut self, path: &str) -> Option<u32> {
        self.look_at(path, None)
    }

    /// The indices of the characters of `path` that match, in no particular
    /// order; none when a part does not.
    pub(crate) fn positions(&mut self, path: &str) -> Vec<usize> {
        let mut positions = Vec::new();
        match self.look_at(path, Some(&mut positions)) {
            Some(_) => positions,
            None => Vec::new(),
        }
    }

    /// The score of `path`. With `positions`, the indices of the matched
    /// characters are added to it.
    fn look_at(&mut self, path: &str, mut positions: Option<&mut Vec<usize>>) -> Option<u32> {
        let query = self.query;
        self.lower.clear();
        if path.is_ascii() {
            let characters = path.bytes().map(|byte| normal(char::from(byte)));
            self.lower.extend(characters);
        } else {
            self.lower.extend(path.chars().map(normal));
        }
        // Most paths lack a part's characters.
        let has_part = |part: &Vec<char>| is_subsequence(part, self.lower.iter().copied());
        if !query.parts.iter().all(has_part) {
            return None;
        }
        if !query.whole.is_empty() && query.whole == self.lower {
            if let Some(positions) = positions {
                positions.extend(0..self.lower.len());
            }
            return Some(WHOLE_PATH);
        }
        self.path.clear();
        self.path.extend(path.chars());
        let name = name_start(&self.lower);
        let mut total: u32 = 0;
        for part in &query.parts {
            let in_name = (!part.contains(&'/'))
                .then(|| self.score_part(part, name, positions.as_deref_mut()))
                .flatten();
            let points = if let Some(points) = in_name {
                let name = &self.lower[name..];
                let base = if name.starts_with(part) {
                    // The more of the name the part covers, the higher.
                    #[expect(
                        clippy::cast_possible_truncation,
                        reason = "a percentage, at most 100"
                    )]
                    let share = (part.len() * 100 / name.len().max(1)) as u32;
                    NAME_PREFIX + share
                } else {
                    NAME
                };
                base + points
            } else {
                self.score_part(part, 0, positions.as_deref_mut())?
            };
            total = total.saturating_add(points);
        }
        Some(total)
    }

    /// VS Code's score of `part` in the path from its character `from` on;
    /// `None` when the part's characters do not all occur there in order.
    /// With `positions`, the indices of the characters matched are added to
    /// it.
    fn score_part(
        &mut self,
        part: &[char],
        from: usize,
        positions: Option<&mut Vec<usize>>,
    ) -> Option<u32> {
        let (original, target) = (&self.path[from..], &self.lower[from..]);
        let (rows, columns) = (part.len(), target.len());
        if rows == 0 {
            return Some(0);
        }
        if rows > columns || !is_subsequence(part, target.iter().copied()) {
            return None;
        }
        // A row of cells for each character of the part.
        self.cells.clear();
        self.cells.resize(rows * columns, Cell::default());
        for (row, &wanted) in part.iter().enumerate() {
            let (above, cells) = self.cells.split_at_mut(row * columns);
            let above = &above[row.saturating_sub(1) * columns..];
            let mut left = 0;
            for (column, cell) in cells[..columns].iter_mut().enumerate() {
                let diagonal = match column.checked_sub(1) {
                    Some(before) if row > 0 => above[before],
                    _ => Cell::default(),
                };
                // After the first character a match needs the ones before it.
                let points = if row > 0 && diagonal.score == 0 {
                    0
                } else {
                    character_score(wanted, original, target, column, diagonal.run)
                };
                if points > 0 && diagonal.score + points >= left {
                    left = diagonal.score + points;
                    cell.run = diagonal.run + 1;
                }
                cell.score = left;
            }
        }
        let total = self.cells[rows * columns - 1].score;
        if total == 0 {
            return None;
        }
        if let Some(positions) = positions {
            // Back from the bottom right corner: a run means a match there.
            let (mut row, mut column) = (rows, columns);
            while row > 0 && column > 0 {
                if self.cells[(row - 1) * columns + column - 1].run > 0 {
                    positions.push(from + column - 1);
                    row -= 1;
                }
                column -= 1;
            }
        }
        Some(total)
    }
}

/// The score of the query's character `wanted` at `index` of the target,
/// after a run of `run` matched characters.
fn character_score(
    wanted: char,
    original: &[char],
    target: &[char],
    index: usize,
    run: u32,
) -> u32 {
    if target[index] != wanted {
        return 0;
    }
    let mut points = 1;
    if run > 0 {
        points += run.min(3) * 6 + run.saturating_sub(3) * 3;
    }
    if index == 0 {
        points += 8;
    } else {
        match original[index - 1] {
            '/' | '\\' => points += 5,
            '_' | '-' | '.' | ' ' | '\'' | '"' | ':' => points += 4,
            _ if original[index].is_uppercase() && run == 0 => points += 2,
            _ => {}
        }
    }
    points
}

#[cfg(test)]
mod tests {
    use super::{NAME, NAME_PREFIX, Query, Scorer, WHOLE_PATH, character_score, normal};
    use crate::testing::Random;

    fn scored(query: &str, path: &str) -> Option<u32> {
        Scorer::new(&Query::new(query)).score(path)
    }

    /// The indices of the characters of `path` that `query` matches, in
    /// their order.
    fn marked(query: &str, path: &str) -> Vec<usize> {
        let mut positions = Scorer::new(&Query::new(query)).positions(path);
        positions.sort_unstable();
        positions
    }

    /// The paths that match `query`, best first, ties by the shorter path.
    fn ranked<'a>(query: &str, paths: &[&'a str]) -> Vec<&'a str> {
        let query = Query::new(query);
        let mut found: Vec<(u32, &str)> = paths
            .iter()
            .filter_map(|path| Some((Scorer::new(&query).score(path)?, *path)))
            .collect();
        found.sort_by(|left, right| {
            right
                .0
                .cmp(&left.0)
                .then(left.1.len().cmp(&right.1.len()))
                .then(left.1.cmp(right.1))
        });
        found.into_iter().map(|(_, path)| path).collect()
    }

    #[test]
    fn characters_match_in_order_with_gaps_and_without_regard_to_case() {
        assert!(scored("fb", "foo_bar.rs").is_some());
        assert!(scored("FBR", "foo_bar.rs").is_some());
        assert!(scored("bf", "foo_bar.rs").is_none());
        assert!(scored("fbx", "foo_bar.rs").is_none());
        // Every part must match, in any order of the parts.
        assert!(scored("rs foo", "src/foo.rs").is_some());
        assert!(scored("rs foo zz", "src/foo.rs").is_none());
        // A backslash is read as a slash.
        assert!(scored("src\\foo", "src/foo.rs").is_some());
        // An empty query matches everything with nothing.
        assert_eq!(scored("  ", "src/foo.rs"), Some(0));
    }

    #[test]
    fn the_file_name_counts_before_the_folders() {
        // "main" is the name of the second, only letters of the folders of
        // the first.
        assert_eq!(
            ranked("main", &["m/a/i/n/x.rs", "src/main.rs"]),
            ["src/main.rs", "m/a/i/n/x.rs"]
        );
        // A name that starts with the query beats one that holds it, and
        // the shorter name wins: window.ts before windowActions.ts.
        assert_eq!(
            ranked(
                "window",
                &["src/my_window.ts", "src/windowActions.ts", "src/window.ts"]
            ),
            ["src/window.ts", "src/windowActions.ts", "src/my_window.ts"]
        );
        // Word starts beat letters inside words.
        assert_eq!(
            ranked("fb", &["src/fabric.rs", "src/foo_bar.rs"]),
            ["src/foo_bar.rs", "src/fabric.rs"]
        );
        // Camel humps count too.
        assert_eq!(
            ranked(
                "npe",
                &["src/Snippets.java", "src/NullPointerException.java"]
            ),
            ["src/NullPointerException.java", "src/Snippets.java"]
        );
        // A part with a slash is matched against the whole path.
        assert_eq!(
            ranked("view/mod", &["src/view/mod.rs", "src/workspace/mod.rs"]),
            ["src/view/mod.rs"]
        );
        // Equal scores: the shorter path first.
        assert_eq!(
            ranked("mod.rs", &["crates/core/src/mod.rs", "src/mod.rs"]),
            ["src/mod.rs", "crates/core/src/mod.rs"]
        );
    }

    #[test]
    fn positions_mark_the_matched_characters() {
        assert_eq!(marked("fb", "src/foo_bar.rs"), [4, 8]);
        assert_eq!(marked("src/foo.rs", "src/foo.rs").len(), 10);
        // A part that only the folders have counts from the start of the path,
        // and without a match nothing is marked.
        assert_eq!(marked("c b", "src/foo_bar.rs"), [2, 8]);
        assert!(marked("fb zz", "src/foo_bar.rs").is_empty());
        // A recent file stays first only when the query matches its name.
        assert!(Query::new("ts").matches_name("src/tests.rs"));
        assert!(!Query::new("sr").matches_name("src/main.rs"));
        assert!(Query::new("src/ma").matches_name("src/main.rs"));
    }

    /// The score of `part` in `path` as VS Code computes it, with a table of
    /// its own for each call, and the characters matched.
    fn plain_part(part: &[char], path: &[char]) -> Option<(u32, Vec<usize>)> {
        let lower: Vec<char> = path.iter().copied().map(normal).collect();
        let mut table = vec![vec![(0_u32, 0_u32); path.len() + 1]; part.len() + 1];
        for (row, &wanted) in part.iter().enumerate() {
            for column in 0..path.len() {
                let (diagonal, run) = table[row][column];
                let left = table[row + 1][column].0;
                let points = if row > 0 && diagonal == 0 {
                    0
                } else {
                    character_score(wanted, path, &lower, column, run)
                };
                table[row + 1][column + 1] = if points > 0 && diagonal + points >= left {
                    (diagonal + points, run + 1)
                } else {
                    (left, 0)
                };
            }
        }
        let total = table[part.len()][path.len()].0;
        let mut matched = Vec::new();
        let (mut row, mut column) = (part.len(), path.len());
        while row > 0 && column > 0 {
            if table[row][column].1 > 0 {
                matched.insert(0, column - 1);
                row -= 1;
            }
            column -= 1;
        }
        (total > 0).then_some((total, matched))
    }

    fn plain(query: &str, path: &str) -> Option<(u32, Vec<usize>)> {
        let lower = |text: &str| -> String { text.chars().map(normal).collect() };
        let path: Vec<char> = path.chars().collect();
        let whole: String = path.iter().collect();
        if !query.trim().is_empty() && lower(query.trim()) == lower(&whole) {
            return Some((WHOLE_PATH, (0..path.len()).collect()));
        }
        let name = path.iter().rposition(|character| *character == '/');
        let name = name.map_or(0, |slash| slash + 1);
        let (mut total, mut matched) = (0, Vec::new());
        for part in lower(query).split_whitespace() {
            let characters: Vec<char> = part.chars().collect();
            let in_name = plain_part(&characters, &path[name..]).filter(|_| !part.contains('/'));
            let (points, positions) = if let Some((points, positions)) = in_name {
                let length = path.len() - name;
                let is_start = lower(&path[name..].iter().collect::<String>()).starts_with(part);
                let share = u32::try_from(characters.len() * 100 / length).unwrap();
                let base = if is_start { NAME_PREFIX + share } else { NAME };
                let positions = positions.into_iter().map(|at| at + name).collect();
                (base + points, positions)
            } else {
                plain_part(&characters, &path)?
            };
            total += points;
            matched.extend(positions);
        }
        matched.sort_unstable();
        Some((total, matched))
    }

    #[test]
    fn a_scorer_gives_every_path_the_plain_score() {
        const PARTS: [&str; 16] = [
            "a", "b", "A", "B", "ab", "Ba", "/", "/", "_", "-", ".", " ", "é", "É", "日", "ß",
        ];
        let mut random = Random(0x9C_F022);
        let (mut matches, mut others) = (0, 0);
        for _ in 0..400 {
            let count = random.below(6);
            let typed: String = (0..count).map(|_| random.pick(&PARTS)).collect();
            let query = Query::new(&typed);
            // One scorer for many paths of different lengths.
            let mut scorer = Scorer::new(&query);
            for _ in 0..40 {
                let count = 1 + random.below(14);
                let mut path: String = (0..count).map(|_| random.pick(&PARTS)).collect();
                path.push('x');
                let expected = plain(&typed, &path);
                assert_eq!(
                    scorer.score(&path),
                    expected.as_ref().map(|(points, _)| *points),
                    "{typed:?} in {path:?}"
                );
                let mut positions = scorer.positions(&path);
                positions.sort_unstable();
                matches += usize::from(expected.is_some());
                others += usize::from(expected.is_none());
                assert_eq!(
                    positions,
                    expected.unwrap_or_default().1,
                    "{typed:?} in {path:?}"
                );
            }
        }
        assert!(matches > 4_000 && others > 4_000, "{matches} and {others}");
    }
}
