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

    /// Swap the entity behind an existing leaf without moving it in the tree.
    ///
    /// Reconnect uses this so a failed SSH leaf can be replaced in place; ids, focus and flexes
    /// stay stable.
    pub fn replace_pane(&mut self, pane_id: PaneId, pane: Entity<PaneView>) -> bool {
        match self {
            Self::Leaf {
                pane_id: id,
                pane: current,
            } if *id == pane_id => {
                *current = pane;
                true
            }
            Self::Leaf { .. } => false,
            Self::Axis { children, .. } => children
                .iter_mut()
                .any(|child| child.replace_pane(pane_id, pane.clone())),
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

/// Result of a split mutation, consumed by the motion layer.
///
/// `previous_flexes` is already padded to the post-split child count: inserting the new leaf also
/// inserts a `0.0` slot at its position, so callers can seed every spring by index without knowing
/// where the leaf landed.
#[derive(Clone, Debug)]
pub struct SplitOutcome {
    pub pane_id: PaneId,
    pub split_id: SplitId,
    pub previous_flexes: Vec<f32>,
}

/// Result of starting an animated pane close.
///
/// The leaf stays in the tree while the closing flex animates to zero; the caller then calls
/// [`SplitTree::remove`]. The axis tells the renderer which dimension to freeze inside the
/// shrinking, clipped card so the terminal never reflows mid-close.
#[derive(Clone, Debug)]
pub struct PaneCloseOutcome {
    pub split_id: SplitId,
    pub axis: SplitAxis,
    /// Child slot that is closing and its flex before the close began. The renderer divides the
    /// current spring position by `start_flex` to collapse the divider gap in step with the card.
    pub index: usize,
    pub start_flex: f32,
    /// Flexes before the close and the equal-share targets after it, in child order.
    pub previous_flexes: Vec<f32>,
    pub target_flexes: Vec<f32>,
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

    /// Replace the pane entity at `pane_id`, keeping ids, focus and flexes.
    pub fn replace_pane(&mut self, pane_id: PaneId, pane: Entity<PaneView>) -> bool {
        self.root.replace_pane(pane_id, pane)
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

    /// Split a specific leaf and focus the new pane.
    ///
    /// When the leaf already lives in an axis with the same orientation, the new leaf is inserted
    /// next to it and the axis is re-balanced to equal shares. That is the Rex behaviour: splitting
    /// one of two panes produces three equal panes, not `25 / 25 / 50`. A leaf whose parent has a
    /// different orientation (or the root leaf) is wrapped in a new binary axis.
    ///
    /// The explicit target matters for SSH: the connection resolves asynchronously and must land
    /// next to the leaf that was focused when the user clicked, not whatever is focused later.
    pub fn split_at(
        &mut self,
        target: PaneId,
        axis: SplitAxis,
        new_pane: Entity<PaneView>,
        flexes: [f32; 2],
    ) -> Option<SplitOutcome> {
        let pane_id = PaneId(self.next_pane_id);
        self.next_pane_id = self.next_pane_id.saturating_add(1);
        let mut new_pane = Some(new_pane);

        if let Some((split_id, previous_flexes)) =
            insert_sibling_leaf(&mut self.root, target, axis, pane_id, &mut new_pane)
        {
            self.focused = pane_id;
            return Some(SplitOutcome {
                pane_id,
                split_id,
                previous_flexes,
            });
        }

        let split_id = SplitId(self.next_split_id);
        self.next_split_id = self.next_split_id.saturating_add(1);
        let normalized = normalize_flexes(flexes);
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
            flexes: normalized.clone(),
        });
        if inserted {
            self.focused = pane_id;
            Some(SplitOutcome {
                pane_id,
                split_id,
                // The old child owned the whole axis; the new child grows from zero.
                previous_flexes: vec![1.0, 0.0],
            })
        } else {
            None
        }
    }

    /// Move an existing leaf next to `target`, so a floating pane can dock where the user dropped
    /// it without creating a new session. The leaf keeps its id and entity; only its tree position
    /// changes. Returns `false` and leaves the tree untouched when either leaf is missing.
    ///
    /// A same-orientation parent gets a sibling slot with equal shares; a different orientation
    /// wraps the target in a new binary axis. This mirrors `split_at`, but takes the entity from
    /// the existing leaf instead of a freshly spawned pane.
    pub fn dock_at(
        &mut self,
        pane_id: PaneId,
        target: PaneId,
        axis: SplitAxis,
        before: bool,
    ) -> bool {
        if pane_id == target || !contains_leaf(&self.root, target) {
            return false;
        }
        let Some(pane) = self.pane(pane_id).cloned() else {
            return false;
        };
        let backup = self.root.clone();
        let (removed, _) = remove_leaf(&mut self.root, pane_id);
        if !removed {
            self.root = backup;
            return false;
        }
        if !insert_existing_leaf(
            &mut self.root,
            target,
            axis,
            pane_id,
            &pane,
            before,
            &mut self.next_split_id,
        ) {
            self.root = backup;
            return false;
        }
        self.focused = pane_id;
        true
    }

    /// Start an animated close: keep the leaf, give its slot a zero flex target and re-divide
    /// the surviving siblings equally. The caller animates the split springs, then calls
    /// [`Self::remove`] to collapse the leaf and the axis.
    ///
    /// Returns `None` when the leaf has no parent axis (the caller should close the tab) or the
    /// axis cannot animate (fewer than two children).
    pub fn begin_close(&mut self, pane_id: PaneId) -> Option<PaneCloseOutcome> {
        let outcome = prepare_closing_leaf(&mut self.root, pane_id)?;
        let order = self.order();
        if let Some(position) = order.iter().position(|id| *id == pane_id) {
            let remaining = order
                .into_iter()
                .filter(|id| *id != pane_id)
                .collect::<Vec<_>>();
            self.focused = remaining
                .get(position.min(remaining.len().saturating_sub(1)))
                .copied()
                .or_else(|| remaining.first().copied())
                .unwrap_or_else(|| self.root.first_leaf_id());
        }
        Some(outcome)
    }

    /// Live axes and their child counts, used to drop stale split springs after a close.
    #[must_use]
    pub fn axis_child_counts(&self) -> Vec<(SplitId, usize)> {
        let mut counts = Vec::new();
        collect_axis_child_counts(&self.root, &mut counts);
        counts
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

/// Flex target for an axis that lost one child.
///
/// The remaining panes share the axis equally, matching the split rule. Donating the removed
/// share to a neighbour would leave a 2/3 + 1/3 layout after closing one of three equal panes,
/// so one pane would stay visibly wider than the other. The caller keeps the children vector and
/// this flex vector in the same order.
fn flexes_after_removal(index: usize, flexes: &[f32]) -> Vec<f32> {
    let remaining = flexes.len().saturating_sub(1);
    if remaining == 0 {
        return Vec::new();
    }
    let mut next = flexes
        .iter()
        .enumerate()
        .filter(|(current, _)| *current != index)
        .map(|(_, flex)| *flex)
        .collect::<Vec<_>>();
    #[allow(clippy::cast_precision_loss)]
    let equal = 1.0 / remaining as f32;
    next.fill(equal);
    next
}

/// Compute the flex vectors for inserting a sibling after `index`.
///
/// `previous` keeps the old ratios, with a zero slot where the new leaf will appear, so the motion
/// layer can animate every child from its current size. `next` is the equal-share target.
fn sibling_flex_plan(index: usize, flexes: &[f32]) -> (Vec<f32>, Vec<f32>, usize) {
    let new_index = index + 1;
    let mut previous = flexes.to_vec();
    previous.insert(new_index, 0.0);
    let count = previous.len();
    #[allow(clippy::cast_precision_loss)]
    let equal = 1.0 / count as f32;
    (previous, vec![equal; count], new_index)
}

/// Insert `pane_id` as a sibling of `target` when `target` sits directly inside an axis with the
/// same orientation, then re-balance that axis to equal shares.
///
/// Returns `(axis id, previous flexes with the new slot padded in)`. A different-orientation
/// parent is left untouched so the caller can wrap the leaf instead.
fn insert_sibling_leaf(
    node: &mut SplitNode,
    target: PaneId,
    axis: SplitAxis,
    pane_id: PaneId,
    new_pane: &mut Option<Entity<PaneView>>,
) -> Option<(SplitId, Vec<f32>)> {
    let SplitNode::Axis {
        id,
        axis: node_axis,
        children,
        flexes,
    } = node
    else {
        return None;
    };
    if let Some(index) = children.iter().position(|child| {
        matches!(
            child,
            SplitNode::Leaf {
                pane_id: child_id,
                ..
            } if *child_id == target
        )
    }) {
        if *node_axis != axis {
            return None;
        }
        let split_id = *id;
        let (previous_flexes, next_flexes, new_index) = sibling_flex_plan(index, flexes);
        let pane = new_pane.take().expect("new pane inserted once");
        children.insert(new_index, SplitNode::Leaf { pane_id, pane });
        *flexes = next_flexes;
        return Some((split_id, previous_flexes));
    }
    for child in children.iter_mut() {
        if let Some(result) = insert_sibling_leaf(child, target, axis, pane_id, new_pane) {
            return Some(result);
        }
    }
    None
}

/// Flex targets for an animated close: the closing child gets zero and every survivor gets an
/// equal share. The caller keeps the tree's child order, so the renderer can animate in place.
fn closing_flex_targets(index: usize, count: usize) -> Vec<f32> {
    let remaining = count.saturating_sub(1);
    if remaining == 0 {
        return Vec::new();
    }
    #[allow(clippy::cast_precision_loss)]
    let equal = 1.0 / remaining as f32;
    (0..count)
        .map(|current| if current == index { 0.0 } else { equal })
        .collect()
}

fn prepare_closing_leaf(node: &mut SplitNode, target: PaneId) -> Option<PaneCloseOutcome> {
    let SplitNode::Axis {
        id,
        axis,
        children,
        flexes,
    } = node
    else {
        return None;
    };
    if let Some(index) = children
        .iter()
        .position(|child| matches!(child, SplitNode::Leaf { pane_id, .. } if *pane_id == target))
    {
        let targets = closing_flex_targets(index, children.len());
        if targets.is_empty() {
            return None;
        }
        #[allow(clippy::cast_precision_loss)]
        let equal = 1.0 / children.len() as f32;
        let start_flex = flexes.get(index).copied().unwrap_or(equal).max(0.001);
        let previous_flexes = flexes.clone();
        flexes.clone_from(&targets);
        return Some(PaneCloseOutcome {
            split_id: *id,
            axis: *axis,
            index,
            start_flex,
            previous_flexes,
            target_flexes: targets,
        });
    }
    for child in children {
        if let Some(outcome) = prepare_closing_leaf(child, target) {
            return Some(outcome);
        }
    }
    None
}

fn collect_axis_child_counts(node: &SplitNode, out: &mut Vec<(SplitId, usize)>) {
    if let SplitNode::Axis { id, children, .. } = node {
        out.push((*id, children.len()));
        for child in children {
            collect_axis_child_counts(child, out);
        }
    }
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

fn contains_leaf(node: &SplitNode, pane_id: PaneId) -> bool {
    match node {
        SplitNode::Leaf { pane_id: id, .. } => *id == pane_id,
        SplitNode::Axis { children, .. } => {
            children.iter().any(|child| contains_leaf(child, pane_id))
        }
    }
}

/// Insert an existing leaf next to `target`.
///
/// The direct-parent case with the same orientation mirrors `insert_sibling_leaf` and rebalances
/// the axis to equal shares; every other case wraps the target leaf in a new binary axis. The
/// target is guaranteed to exist by `dock_at`, which restores its backup if insertion fails.
fn insert_existing_leaf(
    node: &mut SplitNode,
    target: PaneId,
    axis: SplitAxis,
    pane_id: PaneId,
    pane: &Entity<PaneView>,
    before: bool,
    next_split_id: &mut u64,
) -> bool {
    if matches!(
        node,
        SplitNode::Leaf {
            pane_id: id,
            ..
        } if *id == target
    ) {
        let old = std::mem::replace(
            node,
            SplitNode::Leaf {
                pane_id,
                pane: pane.clone(),
            },
        );
        let split_id = SplitId(*next_split_id);
        *next_split_id = next_split_id.saturating_add(1);
        let leaf = SplitNode::Leaf {
            pane_id,
            pane: pane.clone(),
        };
        let children = if before {
            vec![leaf, old]
        } else {
            vec![old, leaf]
        };
        *node = SplitNode::Axis {
            id: split_id,
            axis,
            children,
            flexes: vec![0.5, 0.5],
        };
        return true;
    }
    let SplitNode::Axis {
        axis: node_axis,
        children,
        flexes,
        ..
    } = node
    else {
        return false;
    };
    if *node_axis == axis
        && let Some(index) = children.iter().position(|child| {
            matches!(
                child,
                SplitNode::Leaf {
                    pane_id: child_id,
                    ..
                } if *child_id == target
            )
        })
    {
        let at = index + usize::from(!before);
        children.insert(
            at,
            SplitNode::Leaf {
                pane_id,
                pane: pane.clone(),
            },
        );
        #[allow(clippy::cast_precision_loss)]
        let equal = 1.0 / children.len() as f32;
        *flexes = vec![equal; children.len()];
        return true;
    }
    children.iter_mut().any(|child| {
        insert_existing_leaf(child, target, axis, pane_id, pane, before, next_split_id)
    })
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
                let next_flexes = flexes_after_removal(index, flexes);
                children.remove(index);
                if children.len() == 1 {
                    // Collapse an axis that lost a child: keep the surviving subtree in place.
                    // The node is still present, so the parent must not remove this slot.
                    let surviving = children.pop().expect("one child remains");
                    *node = surviving;
                    return (true, false);
                }
                // The remaining panes re-divide the axis by count instead of keeping a stale
                // 2/3 + 1/3 split from the old three-pane plan.
                *flexes = next_flexes;
                return (true, false);
            }
            (false, false)
        }
    }
}

/// Move the divider between children `index` and `index + 1` to `pointer_fraction`.
///
/// The divider index is the boundary *before* child `index + 1`; passing a raw child index here
/// read `flexes[index + 1]` past the end of a two-child axis and panicked on the first drag.
/// A stale payload after a close returns `false` instead.
fn resize_flexes_at_boundary(flexes: &mut [f32], index: usize, pointer_fraction: f32) -> bool {
    let (Some(&current), Some(&next)) = (flexes.get(index), flexes.get(index + 1)) else {
        return false;
    };
    let prefix: f32 = flexes.iter().take(index).sum();
    let total = current + next;
    if total <= 0.0 {
        return false;
    }
    let minimum = 0.12_f32.min(total * 0.5);
    let desired = (pointer_fraction - prefix).clamp(minimum, total - minimum);
    flexes[index] = desired;
    flexes[index + 1] = total - desired;
    true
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
                return resize_flexes_at_boundary(flexes, index, pointer_fraction);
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

    #[test]
    fn splitting_the_first_of_two_rebalances_to_three_equal_shares() {
        let (previous, next, new_index) = sibling_flex_plan(0, &[0.5, 0.5]);
        assert_eq!(new_index, 1);
        assert_eq!(previous, vec![0.5, 0.0, 0.5]);
        assert_eq!(next.len(), 3);
        for flex in &next {
            assert!((flex - 1.0 / 3.0).abs() < 1e-6);
        }
        assert!((next.iter().sum::<f32>() - 1.0).abs() < 1e-6);
    }

    #[test]
    fn splitting_the_last_of_two_rebalances_to_three_equal_shares() {
        let (previous, next, new_index) = sibling_flex_plan(1, &[0.5, 0.5]);
        assert_eq!(new_index, 2);
        assert_eq!(previous, vec![0.5, 0.5, 0.0]);
        assert_eq!(next, vec![1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0]);
    }

    #[test]
    fn closing_flex_targets_zero_the_slot_and_equalize_the_survivors() {
        assert_eq!(closing_flex_targets(0, 2), vec![0.0, 1.0]);
        assert_eq!(closing_flex_targets(1, 2), vec![1.0, 0.0]);
        let three = closing_flex_targets(1, 3);
        assert_eq!(three, vec![0.5, 0.0, 0.5]);
        let four = closing_flex_targets(2, 4);
        assert_eq!(four.len(), 4);
        assert!((four.iter().sum::<f32>() - 1.0).abs() < 1e-6);
        assert_eq!(closing_flex_targets(0, 1), Vec::<f32>::new());
    }

    #[test]
    fn closing_one_of_three_equal_panes_leaves_two_equal_shares() {
        let next = flexes_after_removal(0, &[1.0 / 3.0; 3]);
        assert_eq!(next.len(), 2);
        assert!((next[0] - 0.5).abs() < 1e-6);
        assert!((next[1] - 0.5).abs() < 1e-6);
        assert!((next.iter().sum::<f32>() - 1.0).abs() < 1e-5);
    }

    #[test]
    fn closing_the_middle_of_three_dragged_panes_re_equalizes() {
        let next = flexes_after_removal(1, &[0.2, 0.5, 0.3]);
        assert_eq!(next, vec![0.5, 0.5]);
    }

    #[test]
    fn closing_one_of_four_panes_leaves_three_equal_shares() {
        let next = flexes_after_removal(2, &[0.1, 0.2, 0.3, 0.4]);
        assert_eq!(next.len(), 3);
        for flex in &next {
            assert!((flex - 1.0 / 3.0).abs() < 1e-6);
        }
        assert_eq!(flexes_after_removal(0, &[1.0]), Vec::<f32>::new());
    }

    #[test]
    fn resizing_the_only_divider_moves_the_first_two_children() {
        let mut flexes = [0.5, 0.5];
        assert!(resize_flexes_at_boundary(&mut flexes, 0, 0.7));
        assert!((flexes[0] - 0.7).abs() < 1e-6);
        assert!((flexes[1] - 0.3).abs() < 1e-6);
    }

    #[test]
    fn resizing_an_interior_divider_keeps_the_prefix_fixed() {
        let mut flexes = [0.2, 0.3, 0.5];
        assert!(resize_flexes_at_boundary(&mut flexes, 1, 0.8));
        assert!((flexes[0] - 0.2).abs() < 1e-6);
        assert!((flexes[1] - 0.6).abs() < 1e-6);
        assert!((flexes[2] - 0.2).abs() < 1e-6);
    }

    #[test]
    fn resizing_clamps_to_the_minimum_and_ignores_a_stale_boundary() {
        let mut flexes = [0.5, 0.5];
        assert!(resize_flexes_at_boundary(&mut flexes, 0, 0.0));
        assert!((flexes[0] - 0.12).abs() < 1e-6);
        assert!((flexes[1] - 0.88).abs() < 1e-6);
        // A drag that outlives a close must not index past the end.
        assert!(!resize_flexes_at_boundary(&mut flexes, 1, 0.5));
        assert_eq!(flexes, [0.12, 0.88]);
    }

    #[test]
    fn splitting_a_dragged_axis_re_equalizes_without_keeping_manual_ratios() {
        let (previous, next, new_index) = sibling_flex_plan(1, &[0.3, 0.7]);
        assert_eq!(new_index, 2);
        assert_eq!(previous, vec![0.3, 0.7, 0.0]);
        for flex in &next {
            assert!((flex - 1.0 / 3.0).abs() < 1e-6);
        }
    }
}
