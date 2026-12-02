use ratatui::{
    Frame,
    layout::{
        Constraint::{Fill, Length},
        Layout, Rect,
    },
    style::Color,
    text::{Line, Span},
};

use super::{ACCENT, AMBER, BLUE, GREEN, bold, fg, inset, muted, nonempty, pane, partition_color};
use crate::{
    app::{Pane, Record},
    model::{Data, Node, NodeState, Partition, quantity},
};

const GLYPHS: [&str; 3] = ["■", "□", "▧"];
const COLORS: [Color; 3] = [BLUE, GREEN, AMBER];
const LABELS: [&str; 3] = ["Used", "Idle", "Other"];
/// Glyph, a space, then the node name; cells are separated by this many spaces.
const CELL_GAP: usize = 2;

/// Draws one tile per node of the partition selected in the table.
pub(super) fn draw(frame: &mut Frame<'_>, data: &Pane, area: Rect) {
    let selected = data.selected();
    let nodes = match (selected, data.data.as_ref()) {
        (Some(Record::Partition(part)), Some(Data::Overview { nodes, .. })) => {
            partition_nodes(part, nodes)
        }
        _ => Vec::new(),
    };

    let block = pane("Partition heatmap", false);
    let inside = inset(block.inner(area), 1, 0);
    frame.render_widget(block, area);

    let Some(Record::Partition(part)) = selected else {
        let message = if data.error.is_some() && data.data.is_none() {
            "Partition data unavailable"
        } else if data.data.is_none() {
            "Waiting for partition data…"
        } else if data.is_filtered() {
            "No partitions match the current filters"
        } else {
            "No partitions to display"
        };
        frame.render_widget(Line::from(muted(message)).centered(), inside);
        return;
    };

    let [legend, title, grid] = Layout::vertical([Length(1), Length(1), Fill(1)]).areas(inside);
    let counts = counts(&nodes);
    frame.render_widget(Line::from(key(counts, legend.width)), legend);
    frame.render_widget(partition_title(part, nodes.len()), title);

    if nodes.is_empty() {
        frame.render_widget(Line::from(muted("No nodes in this partition")), grid);
        return;
    }

    let cell = cell_width(&nodes);
    let columns = columns(grid.width, cell);
    let capacity = columns * usize::from(grid.height);
    for (row, chunk) in nodes
        .chunks(columns)
        .take(usize::from(grid.height))
        .enumerate()
    {
        let line = Rect::new(grid.x, grid.y + row as u16, grid.width, 1);
        frame.render_widget(Line::from(tile_spans(chunk, cell, grid.width)), line);
    }
    if nodes.len() > capacity {
        let hidden = format!("+{} more", nodes.len() - capacity);
        frame.render_widget(Line::from(muted(hidden)).right_aligned(), title);
    }
}

/// Nodes belonging to `part`, in the order Slurm reported them.
fn partition_nodes<'a>(part: &Partition, nodes: &'a [Node]) -> Vec<&'a Node> {
    nodes
        .iter()
        .filter(|node| node.partitions.contains(&part.name))
        .collect()
}

/// Same buckets as the capacity summary: used (active), idle, and other.
fn bucket(node: &Node) -> usize {
    if node.state.active() {
        0
    } else if node.state == NodeState::Idle {
        1
    } else {
        2
    }
}

fn counts(nodes: &[&Node]) -> [usize; 3] {
    let mut counts = [0; 3];
    for node in nodes {
        counts[bucket(node)] += 1;
    }
    counts
}

/// Width of one cell: glyph, space, the longest node name, and the gap.
fn cell_width(nodes: &[&Node]) -> usize {
    let longest = nodes
        .iter()
        .map(|node| node.name.chars().count())
        .max()
        .unwrap_or(0);
    2 + longest + CELL_GAP
}

/// How many cells fit in `width`; the last cell needs no trailing gap.
fn columns(width: u16, cell: usize) -> usize {
    ((usize::from(width) + CELL_GAP) / cell).max(1)
}

fn tile_spans(nodes: &[&Node], cell: usize, width: u16) -> Vec<Span<'static>> {
    nodes
        .iter()
        .map(|node| {
            let bucket = bucket(node);
            let text = format!("{} {:<pad$}", GLYPHS[bucket], node.name, pad = cell - 2);
            // A single cell wider than the pane is clipped instead of wrapping.
            let text: String = text.chars().take(usize::from(width)).collect();
            fg(text, COLORS[bucket])
        })
        .collect()
}

fn key(counts: [usize; 3], width: u16) -> Vec<Span<'static>> {
    let mut spans = Vec::new();
    for ((glyph, color), (label, count)) in GLYPHS
        .into_iter()
        .zip(COLORS)
        .zip(LABELS.into_iter().zip(counts))
    {
        spans.push(fg(glyph, color));
        spans.push(muted(if width >= 40 {
            format!(" {label} {count}  ")
        } else {
            format!(" {label}  ")
        }));
    }
    if width >= 70 {
        spans.push(muted("  ·  One tile per node"));
    }
    spans
}

fn partition_title<'a>(part: &'a Partition, nodes: usize) -> Line<'a> {
    let state = nonempty(&part.state);
    let color = partition_color(&state);
    Line::from(vec![
        bold(part.name.as_str(), ACCENT),
        muted("  "),
        fg(state, color),
        muted(format!("  ·  {} nodes", quantity(nodes as u64))),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(name: &str, state: NodeState, partitions: &[&str]) -> Node {
        Node {
            name: name.into(),
            state,
            partitions: partitions.iter().map(|&p| p.into()).collect(),
            ..Node::default()
        }
    }

    #[test]
    fn partition_nodes_keeps_only_members() {
        let nodes = [
            node("a", NodeState::Idle, &["x", "y"]),
            node("b", NodeState::Down, &["y"]),
            node("c", NodeState::Mixed, &["x"]),
        ];
        let part = Partition {
            name: "x".into(),
            ..Partition::default()
        };
        let names: Vec<_> = partition_nodes(&part, &nodes)
            .iter()
            .map(|node| node.name.as_str())
            .collect();
        assert_eq!(names, ["a", "c"]);
    }

    #[test]
    fn cells_fit_the_longest_name() {
        let nodes = [
            node("n1", NodeState::Idle, &[]),
            node("cresco8-n042", NodeState::Idle, &[]),
        ];
        let refs: Vec<_> = nodes.iter().collect();
        let cell = cell_width(&refs);
        assert_eq!(cell, 2 + 12 + CELL_GAP);
        assert_eq!(columns(100, cell), 6);
        assert_eq!(columns(3, cell), 1);
    }

    #[test]
    fn nodes_fall_into_used_idle_and_other() {
        let nodes = [
            node("a", NodeState::Allocated, &[]),
            node("b", NodeState::Mixed, &[]),
            node("c", NodeState::Idle, &[]),
            node("d", NodeState::Drained, &[]),
            node("e", NodeState::Down, &[]),
        ];
        let refs: Vec<_> = nodes.iter().collect();
        assert_eq!(counts(&refs), [2, 1, 2]);
    }
}
