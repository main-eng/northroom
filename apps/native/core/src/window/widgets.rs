//! The space between the tree and window edge is shared by the file and one stack of
//! live pages. Resizing does not change the size the person asked for in a wider window.

use super::OPENED_FEWEST;
use crate::geometry::Rect;
use serde::{Deserialize, Serialize};

/// Keep every page usable even at the window's minimum height.
pub const LIMIT: usize = 4;
pub const WIDTH: f64 = 320.0;
pub(super) const MIN_WIDTH: f64 = 224.0;
const MAX_WIDTH: f64 = 520.0;
const MIN_HEIGHT: f64 = 132.0;
const EDGE: f64 = 1.0;
/// The least room a page has, within the lines beside and above it.
pub const LEAST_PAGE: (f64, f64) = (MIN_WIDTH - EDGE, MIN_HEIGHT - EDGE);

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
    /// `asked` as a width the stack can be kept at.
    pub fn kept_width(asked: f64) -> f64 {
        asked.round().clamp(MIN_WIDTH, MAX_WIDTH)
    }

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

/// Only the line between neighbours sits above a page. The first page uses its whole slot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Panel {
    pub page: Rect,
    pub divider: Option<Rect>,
}

impl Panel {
    pub fn top(&self) -> f64 {
        self.divider.unwrap_or(self.page).y
    }
}

/// Share only the height beyond each page's minimum. A page keeps its share when moved.
pub fn panels(stack: Rect, side: Side, weights: &[f64]) -> Vec<Panel> {
    let x = stack.x + if side == Side::Right { EDGE } else { 0.0 };
    let width = (stack.width - EDGE).max(0.0);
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
            let divider = (index > 0).then(|| Rect::new(x, top, width, EDGE.min(bottom - top)));
            let y = divider.map_or(top, |line| line.max_y());
            let page = Rect::new(x, y, width, bottom - y);
            top = bottom;
            Panel { page, divider }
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
    let top = panels.get(upper)?.top() + MIN_HEIGHT;
    let bottom = panels.get(lower)?.page.max_y() - MIN_HEIGHT;
    if bottom <= top || !y.is_finite() {
        return None;
    }
    let line = y.round().clamp(top, bottom);
    let mut weights: Vec<_> = panels
        .iter()
        .map(|panel| (panel.page.max_y() - panel.top() - MIN_HEIGHT).max(0.0))
        .collect();
    weights[upper] = line - top;
    weights[lower] = bottom - line;
    Some(weights)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_dividers_take_space_away_from_the_pages() {
        let stack = Rect::new(960.0, 42.0, WIDTH, 758.0);
        let one = panels(stack, Side::Left, &[1.0]);
        assert_eq!(one[0].page, Rect::new(960.0, 42.0, 319.0, 758.0));

        let two = panels(stack, Side::Right, &[1.0; 2]);
        assert_eq!(two[0].page, Rect::new(961.0, 42.0, 319.0, 379.0));
        assert_eq!(two[1].page, Rect::new(961.0, 422.0, 319.0, 378.0));
    }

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
        let split = divided(&equal, 1, 366.0).unwrap();
        let moved = panels(stack, Side::Right, &split);
        assert_eq!(moved[0].page.max_y(), 366.0);
        assert_eq!(moved[1].top(), 366.0);
        assert_eq!(moved[1].page.y, 367.0);
        assert_eq!(moved[2], equal[2]);
        let bottom = divided(&moved, 2, 5000.0).unwrap();
        let clamped = panels(stack, Side::Right, &bottom);
        assert_eq!(clamped[2].page.height, MIN_HEIGHT - EDGE);
        assert_eq!(clamped[2].page.max_y(), 800.0);
        assert!(divided(&equal, 0, 200.0).is_none());
        assert!(divided(&equal, 3, 200.0).is_none());
    }
}
