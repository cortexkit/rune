//! Fit an outline's outside edges to the rectangular part of its paint clip.

use super::RuntimeCore;

pub(in crate::runtime::paint::build) fn prepare_scopes(
    rt: &mut RuntimeCore,
    default_ring: Option<usize>,
) {
    let force = rt.commit.defaults.force_focus_rings;
    let focus_path = rt.kbd.focus.path();
    if focus_path.is_none() && !force {
        let scopes = &mut rt.paint.spatial.focus_ring_scopes;
        scopes.focus_stamp = None;
        scopes.active_rings.clear();
        return;
    }
    let tree_stamp = (rt.commit.commit_gen(), rt.tree.nodes_gen());
    let focus_stamp = (
        rt.focus_gen(),
        rt.kbd.focus.keyboard(),
        rt.kbd.focus.entered_by_keys(),
        force,
        default_ring,
    );
    let scopes = &mut rt.paint.spatial.focus_ring_scopes;
    if scopes.tree_stamp != Some(tree_stamp) {
        scopes.tree_stamp = Some(tree_stamp);
        scopes.focus_stamp = None;
    }
    if scopes.focus_stamp == Some(focus_stamp) {
        return;
    }
    scopes.focus_stamp = Some(focus_stamp);
    let mut active = std::mem::take(&mut scopes.active_rings);
    active.clear();
    let visible_ring = |i| {
        !rt.tree.node(i).is_contents_active()
            && rt
                .node_focus_ring(i, default_ring)
                .is_some_and(|r| r.width > 0.0 && r.color.a > 0.0)
    };
    if force {
        active.extend(
            rt.tree
                .walk_nodes()
                .map(|(i, _)| i)
                .filter(|&i| visible_ring(i)),
        );
    } else if let Some(focused) = rt.focused_index() {
        // A ring for focus anywhere in a group can be on an ancestor. The focused control's
        // own ring can be on a visual child, but never inside another focusable control.
        active.extend(
            std::iter::successors(Some(focused), |&i| rt.tree.node(i).parent())
                .filter(|&i| visible_ring(i)),
        );
        if rt.tree.topo_is_synced() {
            let mut cursor = rt.tree.walk_preorder_skip(focused);
            while let Some(i) = cursor.next() {
                if i == focused {
                    continue;
                }
                if rt.takes_focus(rt.tree.node(i)) {
                    cursor.skip_subtree(i);
                } else if visible_ring(i) {
                    active.push(i);
                }
            }
        }
    } else if let Some(mut prefix) = focus_path {
        // A virtual focus path can be unmounted while its enclosing within ring is still active.
        while let Some((parent, _)) = prefix.rsplit_once('/') {
            prefix = parent;
            if let Some(i) = rt.tree.index_of_path(prefix) {
                active.extend(
                    std::iter::successors(Some(i), |&i| rt.tree.node(i).parent())
                        .filter(|&i| visible_ring(i)),
                );
                break;
            }
        }
    }
    if !force {
        // A ring_for can be anywhere, not just on the focus path. The commit's sparse list
        // avoids a scan on scroll ticks, including commits that mount a few virtual rows.
        let tree = &rt.tree;
        let summary = &rt.commit.apply_scratch.prev_summary;
        if summary.matches(
            tree.nodes_gen(),
            tree.present_count(),
            tree.live_len(),
            tree.slot_cap(),
            tree.storage_ptr(),
        ) {
            active.extend(
                summary
                    .keyed_focus_rings
                    .iter()
                    .copied()
                    .chain(tree.exiting_slots().filter(|&i| tree.node(i).focus.ring_for.is_some()))
                    .filter(|&i| visible_ring(i)),
            );
        } else {
            active.extend(
                rt.tree.walk_nodes().filter_map(|(i, n)| {
                    (n.focus.ring_for.is_some() && visible_ring(i)).then_some(i)
                }),
            );
        }
    }
    rt.paint.spatial.focus_ring_scopes.active_rings = active;
}

pub(in crate::runtime::paint::build) fn scope_has_ring(
    rt: &RuntimeCore,
    root: usize,
    include_root: bool,
) -> bool {
    rt.paint
        .spatial
        .focus_ring_scopes
        .active_rings
        .iter()
        .any(|&i| (include_root || i != root) && rt.tree.contains_descendant(root, i))
}

pub(in crate::runtime::paint::build) fn fit(
    control: [f32; 4],
    rect: [f32; 4],
    radii: [f32; 4],
    stroke: f32,
    clip: [f32; 4],
) -> Option<([f32; 4], [f32; 4])> {
    if stroke <= 0.0
        || !stroke.is_finite()
        || !rect.iter().chain(&control).all(|v| v.is_finite())
        || clip[2] <= clip[0]
        || clip[3] <= clip[1]
        || control[2] - control[0] < 2.0 * stroke
        || control[3] - control[1] < 2.0 * stroke
    {
        return None;
    }
    let edges = [rect[0], rect[1], rect[0] + rect[2], rect[1] + rect[3]];
    let inset = |clearance: f32, reach: f32| {
        if reach <= 0.0 || clearance <= -stroke {
            return 0.0;
        }
        if clearance >= 0.0 {
            (reach - clearance).max(0.0)
        } else {
            // Once the control crosses the clip, let the stroke slide behind the clip rather
            // than jumping from fully visible to fully cut on the first frame outside.
            reach * (1.0 + clearance / stroke)
        }
    };
    let [l, t, r, b] = [
        inset(control[0] - clip[0], control[0] - edges[0]),
        inset(control[1] - clip[1], control[1] - edges[1]),
        inset(clip[2] - control[2], edges[2] - control[2]),
        inset(clip[3] - control[3], edges[3] - control[3]),
    ];
    if [l, t, r, b] == [0.0; 4] {
        return None;
    }
    let rect = [rect[0] + l, rect[1] + t, rect[2] - l - r, rect[3] - t - b];
    let half = 0.5 * rect[2].min(rect[3]).max(0.0);
    let insets = [l.max(t), r.max(t), r.max(b), l.max(b)];
    // The painter uses one radius per corner; use the tighter of its two edges, preserving
    // the sign that selects circular versus continuous corners.
    let radii = std::array::from_fn(|i| {
        (radii[i].abs() - insets[i])
            .clamp(0.0, half)
            .copysign(radii[i])
    });
    Some((rect, radii))
}
