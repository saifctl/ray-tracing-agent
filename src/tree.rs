//! Groups nearby objects in nested boxes, so a ray skips every group whose box it misses.

use glam::DVec3;

use crate::render::{hit, hit_box};
use crate::scene::{Object, Shape};

/// Nodes in depth-first order: a group is directly followed by its members.
pub struct Tree<'a>(Vec<Node<'a>>);

struct Node<'a> {
    min: DVec3,
    max: DVec3,
    /// Set on single objects, not on groups.
    object: Option<&'a Object>,
    /// The node to go on with when a ray misses this one.
    skip: usize,
}

type Bounded<'a> = (DVec3, DVec3, &'a Object);

impl<'a> Tree<'a> {
    pub fn new(objects: &'a [Object]) -> Self {
        let mut bounded: Vec<Bounded> = objects.iter().map(bounds).collect();
        let mut nodes = Vec::with_capacity(objects.len() * 2);
        if !bounded.is_empty() {
            build(&mut bounded, &mut nodes);
        }
        Self(nodes)
    }

    pub fn nearest(&self, origin: DVec3, direction: DVec3) -> Option<(f64, &'a Object)> {
        self.search(origin, direction, false)
    }

    pub fn is_blocked(&self, origin: DVec3, direction: DVec3) -> bool {
        self.search(origin, direction, true).is_some()
    }

    fn search(&self, origin: DVec3, direction: DVec3, any: bool) -> Option<(f64, &'a Object)> {
        let inverse_direction = direction.recip();
        let mut best: Option<(f64, &Object)> = None;
        let mut i = 0;
        while let Some(node) = self.0.get(i) {
            let limit = best.map_or(f64::INFINITY, |(distance, _)| distance);
            let (near, far) = hit_box(node.min, node.max, origin, inverse_direction);
            if near > far || far < 0.0 || near > limit {
                i = node.skip;
                continue;
            }
            if let Some(object) = node.object
                && let Some(distance) = hit(&object.shape, origin, direction)
                && distance < limit
            {
                best = Some((distance, object));
                if any {
                    return best;
                }
            }
            i += 1;
        }
        best
    }
}

fn build<'a>(objects: &mut [Bounded<'a>], nodes: &mut Vec<Node<'a>>) {
    let (min, max) = enclose(objects);
    let index = nodes.len();
    let object = if let [(_, _, object)] = objects { Some(*object) } else { None };
    nodes.push(Node { min, max, object, skip: 0 });
    if object.is_none() {
        let split = best_split(objects);
        let (left, right) = objects.split_at_mut(split);
        build(left, nodes);
        build(right, nodes);
    }
    nodes[index].skip = nodes.len();
}

/// Sorts along the axis, and returns the split, that rays are expected to pass fastest: a box is
/// hit in proportion to its surface, and then costs a test for each object inside.
fn best_split(objects: &mut [Bounded]) -> usize {
    let sort = |objects: &mut [Bounded], axis: usize| {
        objects.sort_by(|a, b| (a.0 + a.1)[axis].total_cmp(&(b.0 + b.1)[axis]));
    };
    let mut best = (f64::INFINITY, 0, 1);
    for axis in 0..3 {
        sort(objects, axis);
        // shortcut: this rescans the group for every split, sweep once if scenes pass 500 objects.
        for split in 1..objects.len() {
            let (left, right) = objects.split_at(split);
            let cost = [left, right].map(|side| surface(enclose(side)) * side.len() as f64);
            if cost[0] + cost[1] < best.0 {
                best = (cost[0] + cost[1], axis, split);
            }
        }
    }
    sort(objects, best.1);
    best.2
}

fn enclose(objects: &[Bounded]) -> (DVec3, DVec3) {
    objects.iter().fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |(min, max), object| {
        (min.min(object.0), max.max(object.1))
    })
}

fn surface((min, max): (DVec3, DVec3)) -> f64 {
    let size = max - min;
    size.x * size.y + size.y * size.z + size.z * size.x
}

fn bounds(object: &Object) -> Bounded<'_> {
    let around = |center: &[f64; 3], radius: f64| {
        (DVec3::from(*center) - radius, DVec3::from(*center) + radius)
    };
    let (min, max) = match &object.shape {
        Shape::Sphere { center, radius } => around(center, *radius),
        // The bulge is never higher than the radius.
        Shape::Dome { center, radius, .. } => around(center, *radius),
        Shape::Box { min, max } => ((*min).into(), (*max).into()),
    };
    (min, max, object)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Scene;

    #[test]
    fn finds_the_same_hits_as_testing_every_object() {
        let scene: Scene =
            serde_json::from_str(include_str!("../scenes/corner-mirror.json")).unwrap();
        let tree = Tree::new(&scene.objects);
        let mut hits = 0;
        for i in 0..20_000 {
            // Points and directions spread evenly by irrational steps.
            let step = |scale: f64| (i as f64 * scale).fract() * 2.0 - 1.0;
            let origin = DVec3::new(9.0 * step(0.618), 2.0 + 2.0 * step(0.755), 9.0 * step(0.57));
            let direction = DVec3::new(step(0.414), step(0.732), step(0.236)).normalize();
            let expected = scene
                .objects
                .iter()
                .filter_map(|object| hit(&object.shape, origin, direction))
                .min_by(f64::total_cmp);
            assert_eq!(tree.nearest(origin, direction).map(|(distance, _)| distance), expected);
            assert_eq!(tree.is_blocked(origin, direction), expected.is_some());
            hits += expected.is_some() as usize;
        }
        assert!((1_000..19_900).contains(&hits), "{hits} hits test too little");
        assert!(Tree::new(&[]).nearest(DVec3::ZERO, DVec3::X).is_none());
    }
}
