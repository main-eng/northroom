//! The space between the tree and window edge is shared by the file and one stack of
//! live pages. Resizing does not change the size the person asked for in a wider window.

use super::OPENED_FEWEST;
use crate::geometry::Rect;
use serde::{Deserialize, Serialize};

/// Even at the window's minimum height every web view has room for its header and content.
pub const LIMIT: usize = 4;
pub const WIDTH: f64 = 320.0;
pub(super) const MIN_WIDTH: f64 = 224.0;
const MAX_WIDTH: f64 = 520.0;
const MIN_HEIGHT: f64 = 132.0;
const HEADER: f64 = 32.0;
const EDGE: f64 = 1.0;
const BUTTON: f64 = 22.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Side {
    Left,
    #[default]
    #[serde(other)]
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DockSize {
    pub side: Side,
    pub width: f64,
}

impl Default for DockSize {
    fn default() -> Self {
        Self {
            side: Side::Right,
            width: WIDTH,
        }
    }
}

impl DockSize {
    /// The open file keeps its minimum and at least half of the available width.
    pub fn in_room(self, room: f64) -> f64 {
        let asked = if self.width.is_finite() {
            self.width
        } else {
            WIDTH
        };
        asked
            .round()
            .clamp(MIN_WIDTH, MAX_WIDTH)
            .min((room * 0.5).floor())
            .min(room - OPENED_FEWEST)
            .max(0.0)
    }
}

/// Window coordinates. The header and the live page never overlap, even while dragging.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Panel {
    pub header: Rect,
    pub page: Rect,
    pub close: Rect,
    pub open: Rect,
}

impl Panel {
    fn new(stack: Rect, side: Side, top: f64, bottom: f64) -> Self {
        let x = stack.x + if side == Side::Right { EDGE } else { 0.0 };
        let width = (stack.width - EDGE).max(0.0);
        let header = Rect::new(x, top, width, HEADER.min(bottom - top));
        let page = Rect::new(x, header.max_y(), width, (bottom - header.max_y()).max(0.0));
        let button_y = header.mid_y() - BUTTON / 2.0;
        let close = Rect::new(header.max_x() - BUTTON - 5.0, button_y, BUTTON, BUTTON);
        let open = Rect::new(close.x - BUTTON - 2.0, button_y, BUTTON, BUTTON);
        Self {
            header,
            page,
            close,
            open,
        }
    }
}

/// Share only the height beyond each page's minimum. A page keeps its share when moved.
pub fn panels(stack: Rect, side: Side, weights: &[f64]) -> Vec<Panel> {
    let count = weights.len() as f64;
    let least = MIN_HEIGHT.min(stack.height / count.max(1.0));
    let extra = (stack.height - count * least).max(0.0);
    let total: f64 = weights.iter().sum();
    let mut through = 0.0;
    let mut top = stack.y;
    weights
        .iter()
        .enumerate()
        .map(|(index, weight)| {
            through += weight;
            let n = (index + 1) as f64;
            let share = if total > 0.0 {
                through / total
            } else {
                n / count
            };
            let bottom = if index + 1 == weights.len() {
                stack.max_y()
            } else {
                stack.y + (least * n + extra * share).round()
            };
            let panel = Panel::new(stack, side, top, bottom);
            top = bottom;
            panel
        })
        .collect()
}

/// Reorder on the stack. Dropping over the opposite edge moves the stack together.
/// The file tree, the middle of the file and everything outside the window cancel.
pub fn drop_at(
    room: Rect,
    stack: Rect,
    side: Side,
    panels: &[Panel],
    from: usize,
    x: f64,
    y: f64,
) -> Option<(usize, Side)> {
    if !(room.x..room.max_x()).contains(&x) || !(room.y..room.max_y()).contains(&y) {
        return None;
    }
    if (stack.x..stack.max_x()).contains(&x) {
        let to = panels.iter().position(|p| y < p.page.max_y())?;
        return (to != from).then_some((to, side));
    }
    match side {
        Side::Right if x < room.x + stack.width => Some((from, Side::Left)),
        Side::Left if x >= room.max_x() - stack.width => Some((from, Side::Right)),
        _ => None,
    }
}

/// Drag the line above panel `lower` to window coordinate `y`. Only the adjacent two
/// change. Their weights and those of the other pages use the same unit.
pub fn divided(panels: &[Panel], lower: usize, y: f64) -> Option<Vec<f64>> {
    let upper = lower.checked_sub(1)?;
    let top = panels.get(upper)?.header.y + MIN_HEIGHT;
    let bottom = panels.get(lower)?.page.max_y() - MIN_HEIGHT;
    if bottom <= top || !y.is_finite() {
        return None;
    }
    let line = y.round().clamp(top, bottom);
    let mut weights: Vec<_> = panels
        .iter()
        .map(|panel| (panel.page.max_y() - panel.header.y - MIN_HEIGHT).max(0.0))
        .collect();
    weights[upper] = line - top;
    weights[lower] = bottom - line;
    Some(weights)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_widget_can_move_within_the_stack_or_to_the_other_edge_but_not_outside() {
        let room = Rect::new(240.0, 42.0, 1040.0, 758.0);
        let stack = Rect::new(960.0, 42.0, WIDTH, 758.0);
        let panels = panels(stack, Side::Right, &[1.0; 2]);
        let target = |x, y| drop_at(room, stack, Side::Right, &panels, 0, x, y);
        assert_eq!(target(990.0, 500.0), Some((1, Side::Right)));
        assert_eq!(target(290.0, 500.0), Some((0, Side::Left)));
        assert_eq!(target(990.0, 65.0), None);
        assert_eq!(target(120.0, 300.0), None);
        assert_eq!(target(1000.0, 35.0), None);
        assert_eq!(target(700.0, 250.0), None);
    }

    #[test]
    fn dragging_only_changes_the_two_neighbors_and_keeps_both_usable() {
        let stack = Rect::new(960.0, 42.0, WIDTH, 758.0);
        let equal = panels(stack, Side::Right, &[1.0; 3]);
        assert_eq!(equal[0].page.x, 961.0);
        assert_eq!(equal[0].page.y, 74.0);
        let split = divided(&equal, 1, 366.0).unwrap();
        let moved = panels(stack, Side::Right, &split);
        assert_eq!(moved[0].page.max_y(), 366.0);
        assert_eq!(moved[1].header.y, 366.0);
        assert_eq!(moved[2], equal[2]);
        let bottom = divided(&moved, 2, 5000.0).unwrap();
        let clamped = panels(stack, Side::Right, &bottom);
        assert_eq!(clamped[2].page.height, 100.0);
        assert_eq!(clamped[2].page.max_y(), 800.0);
        assert!(divided(&equal, 0, 200.0).is_none());
        assert!(divided(&equal, 3, 200.0).is_none());
    }
}
