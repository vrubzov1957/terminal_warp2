//! Recursive split-pane tree.
//!
//! A tab owns one tree. Every leaf holds a live `PaneView`; every axis holds at least two
//! children and a normalized flex vector. The model is deliberately free of animation: flexes
//! are the stable layout truth, while `motion::SpringValue` animates presentation towards them.
//! That split is what lets open/close retarget mid-flight without corrupting persisted geometry.

use gpui::Entity;

use crate::pane::PaneView;

/// Stable identity for a pane inside one tab.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub struct PaneId(pub u64);

/// Stable identity for a split axis inside one tab.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub struct SplitId(pub u64);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SplitAxis {
    /// Children sit side by side: `Split Right`.
    Horizontal,
    /// Children are stacked: `Split Down`.
    Vertical,
}

impl SplitAxis {
    #[must_use]
    pub const fn is_horizontal(self) -> bool {
        matches!(self, Self::Horizontal)
    }
}

#[derive(Clone, Debug)]
pub enum SplitNode {
    Leaf {
        pane_id: PaneId,
        pane: Entity<PaneView>,
    },
    Axis {
        id: SplitId,
        axis: SplitAxis,
        children: Vec<SplitNode>,
        flexes: Vec<f32>,
    },
}

impl SplitNode {
    #[must_use]
    pub fn leaf(&self, pane_id: PaneId) -> Option<&Entity<PaneView>> {
        match self {
            Self::Leaf { pane_id: id, pane } if *id == pane_id => Some(pane),
            Self::Leaf { .. } => None,
            Self::Axis { children, .. } => children.iter().find_map(|child| child.leaf(pane_id)),
        }
    }

    pub fn visit_leaves(&self, visit: &mut impl FnMut(PaneId, &Entity<PaneView>)) {
        match self {
            Self::Leaf { pane_id, pane } => visit(*pane_id, pane),
            Self::Axis { children, .. } => {
                for child in children {
                    child.visit_leaves(visit);
                }
            }
        }
    }

    fn first_leaf_id(&self) -> PaneId {
        match self {
            Self::Leaf { pane_id, .. } => *pane_id,
            Self::Axis { children, .. } => children[0].first_leaf_id(),
        }
    }

    fn flatten_ids(&self, out: &mut Vec<PaneId>) {
        match self {
            Self::Leaf { pane_id, .. } => out.push(*pane_id),
            Self::Axis { children, .. } => {
                for child in children {
                    child.flatten_ids(out);
                }
            }
        }
    }

    #[must_use]
    pub fn pane_count(&self) -> usize {
        match self {
            Self::Leaf { .. } => 1,
            Self::Axis { children, .. } => children.iter().map(Self::pane_count).sum(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct SplitTree {
    root: SplitNode,
    focused: PaneId,
    next_pane_id: u64,
    next_split_id: u64,
}

impl SplitTree {
    #[must_use]
    pub fn new(pane: Entity<PaneView>) -> Self {
        let focused = PaneId(1);
        Self {
            root: SplitNode::Leaf {
                pane_id: focused,
                pane,
            },
            focused,
            next_pane_id: 2,
            next_split_id: 1,
        }
    }

    /// Rebuild a saved tree. `root` must already carry stable pane and split ids.
    #[must_use]
    pub fn from_parts(root: SplitNode, focused: PaneId) -> Self {
        let mut max_pane = 0;
        let mut max_split = 0;
        collect_max_ids(&root, &mut max_pane, &mut max_split);
        Self {
            root,
            focused,
            next_pane_id: max_pane.saturating_add(1),
            next_split_id: max_split.saturating_add(1),
        }
    }

    #[must_use]
    pub fn focused(&self) -> PaneId {
        self.focused
    }

    #[must_use]
    pub fn root(&self) -> &SplitNode {
        &self.root
    }

    #[must_use]
    pub fn focused_pane(&self) -> &Entity<PaneView> {
        self.root
            .leaf(self.focused)
            .expect("focused pane must be a leaf of this tree")
    }

    #[must_use]
    pub fn pane(&self, pane_id: PaneId) -> Option<&Entity<PaneView>> {
        self.root.leaf(pane_id)
    }

    #[must_use]
    pub fn leaf_count(&self) -> usize {
        self.root.pane_count()
    }

    #[must_use]
    pub fn is_single(&self) -> bool {
        matches!(self.root, SplitNode::Leaf { .. })
    }

    pub fn visit_leaves(&self, mut visit: impl FnMut(PaneId, &Entity<PaneView>)) {
        self.root.visit_leaves(&mut visit);
    }

    #[must_use]
    pub fn panes(&self) -> Vec<(PaneId, Entity<PaneView>)> {
        let mut panes = Vec::new();
        self.root.visit_leaves(&mut |id, pane| {
            panes.push((id, pane.clone()));
        });
        panes
    }

    #[must_use]
    pub fn set_focused(&mut self, pane_id: PaneId) -> bool {
        if self.root.leaf(pane_id).is_some() {
            self.focused = pane_id;
            true
        } else {
            false
        }
    }

    /// Replace the focused leaf with a two-child axis and focus the new pane.
    pub fn split_focused(
        &mut self,
        axis: SplitAxis,
        new_pane: Entity<PaneView>,
        flexes: [f32; 2],
    ) -> Option<(PaneId, SplitId)> {
        let target = self.focused;
        let split_id = SplitId(self.next_split_id);
        let pane_id = PaneId(self.next_pane_id);
        self.next_split_id = self.next_split_id.saturating_add(1);
        self.next_pane_id = self.next_pane_id.saturating_add(1);
        let mut new_pane = Some(new_pane);
        let inserted = replace_leaf(&mut self.root, target, &mut |old| SplitNode::Axis {
            id: split_id,
            axis,
            children: vec![
                old,
                SplitNode::Leaf {
                    pane_id,
                    pane: new_pane.take().expect("new pane inserted once"),
                },
            ],
            flexes: normalize_flexes(flexes),
        });
        if inserted {
            self.focused = pane_id;
            Some((pane_id, split_id))
        } else {
            None
        }
    }

    /// Remove a leaf. Returns `true` when something was removed; the caller closes the tab when
    /// the removed leaf was the last one.
    pub fn remove(&mut self, pane_id: PaneId) -> bool {
        let order = self.order();
        let position = order.iter().position(|id| *id == pane_id);
        let (removed, _) = remove_leaf(&mut self.root, pane_id);
        if removed {
            let remaining = self.order();
            self.focused = position
                .and_then(|position| remaining.get(position.min(remaining.len().saturating_sub(1))))
                .copied()
                .or_else(|| remaining.first().copied())
                .unwrap_or_else(|| self.root.first_leaf_id());
        }
        removed
    }

    /// Stable visual order: depth-first, children in layout order.
    #[must_use]
    pub fn order(&self) -> Vec<PaneId> {
        let mut ids = Vec::new();
        self.root.flatten_ids(&mut ids);
        ids
    }

    /// Move focus to the previous/next leaf in visual order. Returns the new focus.
    pub fn focus_step(&mut self, forward: bool) -> PaneId {
        let order = self.order();
        let Some(current) = order.iter().position(|id| *id == self.focused) else {
            self.focused = self.root.first_leaf_id();
            return self.focused;
        };
        let len = order.len();
        let next = if forward {
            (current + 1) % len
        } else if current == 0 {
            len - 1
        } else {
            current - 1
        };
        self.focused = order[next];
        self.focused
    }

    /// Snap a divider to an absolute position along its axis, expressed as a fraction of the
    /// whole axis (0.0 = left/top edge, 1.0 = right/bottom edge).
    pub fn resize_from_axis_position(
        &mut self,
        split_id: SplitId,
        index: usize,
        pointer_fraction: f32,
    ) -> bool {
        resize_axis_to(split_id, &mut self.root, index, pointer_fraction)
    }
}

fn normalize_flexes(flexes: [f32; 2]) -> Vec<f32> {
    let total = flexes.iter().sum::<f32>().max(f32::EPSILON);
    flexes.iter().map(|flex| flex / total).collect()
}

fn collect_max_ids(node: &SplitNode, max_pane: &mut u64, max_split: &mut u64) {
    match node {
        SplitNode::Leaf { pane_id, .. } => *max_pane = (*max_pane).max(pane_id.0),
        SplitNode::Axis { id, children, .. } => {
            *max_split = (*max_split).max(id.0);
            for child in children {
                collect_max_ids(child, max_pane, max_split);
            }
        }
    }
}

fn replace_leaf(
    node: &mut SplitNode,
    target: PaneId,
    replacement: &mut impl FnMut(SplitNode) -> SplitNode,
) -> bool {
    match node {
        SplitNode::Leaf { pane_id, .. } if *pane_id == target => {
            let old = std::mem::replace(
                node,
                SplitNode::Axis {
                    id: SplitId(0),
                    axis: SplitAxis::Horizontal,
                    children: Vec::new(),
                    flexes: Vec::new(),
                },
            );
            *node = replacement(old);
            true
        }
        SplitNode::Leaf { .. } => false,
        SplitNode::Axis { children, .. } => {
            for child in children {
                if replace_leaf(child, target, replacement) {
                    return true;
                }
            }
            false
        }
    }
}

fn remove_leaf(node: &mut SplitNode, target: PaneId) -> (bool, bool) {
    match node {
        SplitNode::Leaf { pane_id, .. } if *pane_id == target => (true, true),
        SplitNode::Leaf { .. } => (false, false),
        SplitNode::Axis {
            children, flexes, ..
        } => {
            for index in 0..children.len() {
                let (removed, child_empty) = remove_leaf(&mut children[index], target);
                if !removed {
                    continue;
                }
                if !child_empty {
                    // The child axis collapsed in place but its surviving leaf remains: the
                    // parent keeps this child exactly where it was.
                    return (true, false);
                }
                let removed_flex = flexes.remove(index);
                children.remove(index);
                if children.len() == 1 {
                    // Collapse an axis that lost a child: keep the surviving subtree in place.
                    // The node is still present, so the parent must not remove this slot.
                    let surviving = children.pop().expect("one child remains");
                    *node = surviving;
                    return (true, false);
                }
                if let Some(flex) = flexes.get_mut(index) {
                    *flex += removed_flex;
                } else if let Some(last) = flexes.last_mut() {
                    *last += removed_flex;
                }
                return (true, false);
            }
            (false, false)
        }
    }
}

fn resize_axis_to(
    split_id: SplitId,
    node: &mut SplitNode,
    index: usize,
    pointer_fraction: f32,
) -> bool {
    match node {
        SplitNode::Leaf { .. } => false,
        SplitNode::Axis {
            id,
            children,
            flexes,
            ..
        } => {
            if *id == split_id {
                let prefix: f32 = flexes.iter().take(index).sum();
                let total = flexes.get(index).copied().unwrap_or(0.0)
                    + flexes.get(index + 1).copied().unwrap_or(0.0);
                if total <= 0.0 {
                    return false;
                }
                let minimum = 0.12;
                let desired = (pointer_fraction - prefix).clamp(minimum, total - minimum);
                flexes[index] = desired;
                flexes[index + 1] = total - desired;
                return true;
            }
            children
                .iter_mut()
                .any(|child| resize_axis_to(split_id, child, index, pointer_fraction))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_flexes_keeps_a_unit_sum() {
        let flexes = normalize_flexes([1.0, 3.0]);
        assert!((flexes.iter().sum::<f32>() - 1.0).abs() < 1e-5);
        assert!(flexes[1] > flexes[0]);
    }
}
