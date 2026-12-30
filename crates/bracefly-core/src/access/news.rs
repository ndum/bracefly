//! What is new in a window since the frame before.

use super::{Node, Window};

/// Something that whoever reads the window aloud is told.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum News {
    /// Parts came or went within this one.
    Parts(u64),
    /// The keys are at this part now.
    Focus(u64),
    /// The text of this part is another one.
    Text(u64),
    /// The cursor in it or what is selected moved.
    Cursor(u64),
    /// This row or tab is the chosen one now.
    Chosen(u64),
    /// What is read aloud of this part changed.
    Name(u64),
    /// Its value changed, which is no part of that.
    Value(u64),
    /// It was switched on or off.
    On(u64),
    /// It was opened or closed.
    Open(u64),
    /// Something to say at once, wherever the keys are.
    Said(String),
}

/// What is said of `node` where it is told without going to it.
fn said_of(node: &Node) -> String {
    let (name, help) = (node.part.spoken(), node.part.help());
    if name.is_empty() || help.is_empty() {
        name + help
    } else {
        format!("{name}, {help}")
    }
}

impl Window {
    /// What is new since `before`.
    #[must_use]
    pub fn since(&self, before: &Self) -> Vec<News> {
        let mut news = Vec::new();
        for node in self.nodes() {
            let Some(old) = before.node(node.id) else {
                continue;
            };
            let ids = |window: &Self, node: &Node| -> Vec<u64> {
                window.parts_of(node).map(|part| part.id).collect()
            };
            if ids(self, node) != ids(before, old) {
                news.push(News::Parts(node.id));
            }
            let (now, was) = (&node.part, &old.part);
            if let (Some(now), Some(was)) = (&now.text, &was.text) {
                if now.content != was.content {
                    news.push(News::Text(node.id));
                }
                if now.selected != was.selected {
                    news.push(News::Cursor(node.id));
                }
            }
            if now.spoken() != was.spoken() {
                news.push(News::Name(node.id));
            } else if now.value != was.value {
                news.push(News::Value(node.id));
            }
            if now.state.is_on != was.state.is_on {
                news.push(News::On(node.id));
            }
            if now.state.is_open != was.state.is_open {
                news.push(News::Open(node.id));
            }
        }
        let is_chosen = |node: &Node| node.part.state.is_selected == Some(true);
        for node in self.nodes().iter().filter(|node| is_chosen(node)) {
            // In a list that just came nothing was chosen anew.
            let list = self.parent_of(node);
            let was_there = list.is_some_and(|list| before.node(list.id).is_some());
            if was_there && !before.node(node.id).is_some_and(is_chosen) {
                news.push(News::Chosen(node.id));
            }
        }
        if self.focus().id != before.focus().id {
            news.push(News::Focus(self.focus().id));
        }
        news.extend(self.said_since(before).into_iter().map(News::Said));
        news
    }

    /// What is told at once: what the bars and the lines below the fields say, and the row
    /// that Enter takes while one types.
    fn said_since(&self, before: &Self) -> Vec<String> {
        let live = self.nodes().iter().filter(|node| node.part.state.is_live);
        let mut said: Vec<String> = live
            .filter(|node| {
                let old = before.node(node.id).map(said_of);
                old != Some(said_of(node))
            })
            .map(said_of)
            .collect();
        let focus = self.focus();
        let was = before.node(focus.id);
        if let (Some(now), Some(was)) =
            (&focus.part.text, was.and_then(|was| was.part.text.as_ref()))
        {
            said.extend(now.written_since(was));
        }
        if let Some(row) = self.active()
            && row.id != self.focus().id
            && before.active().map(said_of) != Some(said_of(row))
        {
            said.push(said_of(row));
        }
        said.retain(|said| !said.is_empty());
        said
    }
}
