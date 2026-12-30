//! What stands beside and behind the lines of a text: its breakpoints, the line
//! at which the program stands, and the values.

use std::path::Path;

use super::Session;
use crate::view::{Beside, PointState};
use crate::workspace::Workspace;
use crate::workspace::sides::Side;

/// The values behind the lines, for as long as nothing changed.
#[derive(Debug, Default)]
pub(super) struct Values {
    /// The version of the text, the line at which the program stands in it, and
    /// how often the session had changed.
    of: Option<(u64, usize, u64)>,
    lines: Vec<(usize, String)>,
}

/// What debuggers call the parts of the program itself, whose values say
/// nothing that its text does not.
const CODE: [&str; 5] = [
    "module",
    "function",
    "type",
    "class",
    "builtin_function_or_method",
];

/// Whether what a debugger calls `kind` is a part of the program itself. Node
/// has several kinds of functions, such as `AsyncFunction`.
fn is_code(kind: &str) -> bool {
    CODE.iter().any(|own| kind.eq_ignore_ascii_case(own)) || kind.ends_with("Function")
}

/// Whether both paths are of the same file, as far as their spelling tells: a
/// debugger can write a drive or a folder otherwise than the editor.
pub(super) fn is_same(one: &Path, other: &Path) -> bool {
    let plain = |path: &Path| path.to_string_lossy().replace('\\', "/").to_lowercase();
    one == other || plain(one) == plain(other)
}

impl Workspace {
    /// All of it for the text on `side`, if there is any.
    pub(in crate::workspace) fn beside(&mut self, side: Side) -> Option<Beside> {
        let tab = self.text_on(side)?;
        let path = tab.doc().view.path.clone()?;
        let lines = self.editor.borrow().breakpoints.lines(&path);
        let session = self.running.session();
        let state = |line: usize| {
            let is_unfound = session.is_some_and(|session| session.is_unfound(&path, line + 1));
            if is_unfound {
                PointState::Unfound
            } else {
                PointState::Set
            }
        };
        let points: Vec<_> = lines.into_iter().map(|line| (line, state(line))).collect();
        let hovered = self.pointer.number_on(side);
        let stand = session.and_then(Session::stand);
        let call = stand.and_then(|stand| stand.calls.get(stand.chosen));
        let is_here = |own: &Path| is_same(own, &path);
        let call = call.filter(|call| call.path.as_deref().is_some_and(is_here));
        let here = call.and_then(|call| call.line.checked_sub(1));
        if points.is_empty() && hovered.is_none() && here.is_none() {
            return None;
        }
        Some(Beside {
            points,
            hovered,
            here,
            values: here
                .map(|here| self.values_at(side, here))
                .unwrap_or_default(),
        })
    }

    /// The values behind the lines of the text on `side`, in which the program
    /// stands at line `here`.
    fn values_at(&mut self, side: Side, here: usize) -> Vec<(usize, String)> {
        let Some(index) = self.tabs.shown(side) else {
            return Vec::new();
        };
        let Some(session) = self.running.session() else {
            return Vec::new();
        };
        let tab = &self.tabs[index];
        let mut document = tab.doc_mut();
        let view = document.view_of(tab.id);
        let of = Some((view.text_version(), here, session.changes()));
        if self.running.values.of != of {
            let stand = session.stand();
            let variables: Vec<(&str, &str)> = { stand.into_iter() }
                .flat_map(|stand| stand.variables.own())
                .filter(|variable| !is_code(&variable.kind))
                .map(|variable| (variable.name.as_str(), variable.value.as_str()))
                .collect();
            let lines = view.values_behind(here, &variables);
            self.running.values = Values { of, lines };
        }
        self.running.values.lines.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::{is_code, is_same};
    use std::path::Path;

    #[test]
    fn the_parts_of_a_program_are_no_values() {
        for kind in ["module", "Function", "AsyncFunction", "GeneratorFunction"] {
            assert!(is_code(kind), "{kind}");
        }
        for kind in ["Object", "number", "FunctionList", ""] {
            assert!(!is_code(kind), "{kind}");
        }
    }

    #[test]
    fn a_file_is_the_same_however_a_debugger_writes_it() {
        let is_same = |one: &str, other: &str| is_same(Path::new(one), Path::new(other));
        assert!(is_same("/work/a.py", "/work/a.py"));
        assert!(is_same(r"c:\work\A.py", r"C:\Work\a.py"));
        assert!(is_same("C:/Work/a.py", r"c:\Work\a.py"));
        assert!(!is_same("/work/a.py", "/work/b.py"));
    }
}
