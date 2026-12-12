use super::*;
use crate::{Mount, NodeSpec, Rect, Scene, Spring, prop};

fn scene_with(id: NodeId) -> Scene {
    let mut scene = Scene::new();
    scene.insert(id, NodeSpec::new(Rect::new(0.0, 0.0, 80.0, 20.0)), Mount::Initial);
    scene.frame_at(0.0);
    scene
}

fn presented_scale(scene: &Scene, id: NodeId) -> f32 {
    scene.presented(id).unwrap().transform.scale.x
}

#[test]
fn choreography_first_seen_property_is_set_and_presented() {
    let id = NodeId(1);
    let mut scene = scene_with(id);
    assert!(scene.store().get(id, prop::SCALE).is_none(), "SCALE never set before the step");

    let mut choreo = Choreography::new();
    choreo.step(Cue::now(), |ops| {
        ops.animate(id, prop::SCALE, 1.5, Spring::new(0.2, 0.0));
    });
    scene.set_time(0.016);
    choreo.tick(scene.store_mut());
    assert!(scene.store().has_pending_sets(), "first sight of a property reports a set, as typed animate does");
    scene.frame();
    assert_eq!(scene.store().get(id, prop::SCALE), Some(1.5));
    assert_eq!(presented_scale(&scene, id), 1.5, "scene adopts the track Ops created");

    // A later step that leaves the existing track's target unchanged reports nothing new.
    choreo.step(Cue::now(), |ops| {
        ops.animate(id, prop::SCALE, 1.5, Spring::new(0.2, 0.0));
    });
    scene.set_time(0.032);
    choreo.tick(scene.store_mut());
    assert!(!scene.store().has_pending_sets(), "unchanged target on an existing track is not re-reported");
    let out = scene.frame();
    assert!(out.changed.iter().all(|p| p.node != id), "nothing changed for the node");
}

#[test]
fn phase_animator_first_seen_property_in_later_phase_is_set_and_presented() {
    let id = NodeId(1);
    let mut scene = scene_with(id);
    let spring = Spring::new(0.2, 0.0);
    // Phase 0 is set outright; phase 1 animates SCALE, which no phase has set before.
    let mut phases = PhaseAnimator::new()
        .phase(|ops| {
            ops.animate(id, prop::OPACITY, 0.8, spring);
        })
        .phase(|ops| {
            ops.animate(id, prop::SCALE, 1.3, spring);
        })
        .once();
    scene.set_time(0.016);
    phases.tick(scene.store_mut());
    assert_eq!(phases.current(), 1, "phase 1 applied in the same tick as phase 0");
    scene.frame();
    assert_eq!(scene.store().get(id, prop::SCALE), Some(1.3));
    assert_eq!(presented_scale(&scene, id), 1.3, "scene adopts the track the phase created");
    assert_eq!(scene.presented(id).unwrap().opacity, 0.8);
}
