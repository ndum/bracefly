//! Where two ropes can differ, found by the nodes that they share.
//!
//! A rope and a snapshot of it share every node that no edit has touched
//! since, and an edit never moves a node to another place among the others.
//! So most of what two such texts have in common shows without reading them:
//! from the roots down, only the nodes that are not in both trees are opened.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use super::node::Node;

/// A stretch of a text and the one that took its place in another text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stretch {
    /// Its bytes in the old text.
    pub old: Range<usize>,
    /// Its bytes in the new one.
    pub new: Range<usize>,
}

/// How many levels of nodes are below `node`.
fn height(node: &Node) -> usize {
    match node {
        Node::Leaf { .. } => 0,
        Node::Internal { children, .. } => children.first().map_or(0, |child| height(child)) + 1,
    }
}

/// The children of all of `nodes`, in their order.
fn children<'a>(nodes: &[&'a Arc<Node>]) -> Vec<&'a Arc<Node>> {
    let children = nodes.iter().map(|node| match &***node {
        Node::Leaf { .. } => &[],
        Node::Internal { children, .. } => children.as_slice(),
    });
    children.flatten().collect()
}

fn bytes(nodes: &[&Arc<Node>]) -> usize {
    nodes.iter().map(|node| node.summary().bytes).sum()
}

/// The stretches outside of which the texts below `old` and `new` are the
/// same, in their order.
pub(super) fn stretches(old: &Arc<Node>, new: &Arc<Node>) -> Vec<Stretch> {
    let (old_height, new_height) = (height(old), height(new));
    let (mut old, mut new) = (vec![old], vec![new]);
    // A node keeps its height above the leaves, whatever comes above it.
    for _ in new_height..old_height {
        old = children(&old);
    }
    for _ in old_height..new_height {
        new = children(&new);
    }
    let mut stretches = Vec::new();
    compare(&old, &new, [0, 0], &mut stretches);
    stretches
}

/// Adds to `stretches` where the texts of the nodes `old` and `new` can
/// differ, which are all of the same height and start at the two bytes
/// `starts`.
fn compare(
    old: &[&Arc<Node>],
    new: &[&Arc<Node>],
    starts: [usize; 2],
    stretches: &mut Vec<Stretch>,
) {
    let places: HashMap<*const Node, usize> = old
        .iter()
        .enumerate()
        .map(|(place, node)| (Arc::as_ptr(node), place))
        .collect();
    let [mut old_start, mut new_start] = starts;
    // The first nodes behind the last one that both have.
    let (mut old_next, mut new_next) = (0, 0);
    for index in 0..=new.len() {
        let partner = match new.get(index) {
            Some(node) => places
                .get(&Arc::as_ptr(node))
                .copied()
                .filter(|place| *place >= old_next),
            // The ends belong together, too.
            None => Some(old.len()),
        };
        let Some(partner) = partner else {
            continue;
        };
        let (gone, come) = (&old[old_next..partner], &new[new_next..index]);
        let (old_end, new_end) = (old_start + bytes(gone), new_start + bytes(come));
        let (below_gone, below_come) = (children(gone), children(come));
        if !below_gone.is_empty() && !below_come.is_empty() {
            compare(&below_gone, &below_come, [old_start, new_start], stretches);
        } else if old_start < old_end || new_start < new_end {
            stretches.push(Stretch {
                old: old_start..old_end,
                new: new_start..new_end,
            });
        }
        let both = new.get(index).map_or(0, |node| node.summary().bytes);
        (old_start, new_start) = (old_end + both, new_end + both);
        (old_next, new_next) = (partner + 1, index + 1);
    }
}
