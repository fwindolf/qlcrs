//! Where things are on a flat plan of the stage, in millimetres from its top left corner.

use qlcrs_core::{Place, StagePlan, StageView};

/// Between fixtures that were just added.
const GAP: f32 = 100.0;
/// A fixture finds no free spot after so many tries on a crowded stage.
const TRIES: usize = 20_000;

/// Millimetres in a metre or a foot.
pub fn unit(plan: &StagePlan) -> f32 {
    if plan.is_in_feet { 304.8 } else { 1000.0 }
}

/// Which of width, height and depth of the stage lie along the plan. QLC+ 4 only knows the flat one.
pub fn sides(plan: &StagePlan) -> [usize; 2] {
    match plan.view {
        StageView::Flat | StageView::Top => [0, 2],
        StageView::Front => [0, 1],
        StageView::Right | StageView::Left => [2, 1],
    }
}

/// Columns and rows of the grid.
pub fn cells(plan: &StagePlan) -> [u32; 2] {
    sides(plan).map(|side| plan.size[side])
}

/// In millimetres.
pub fn size(plan: &StagePlan) -> [f32; 2] {
    cells(plan).map(|cells| cells as f32 * unit(plan))
}

/// How large a fixture with this width, height and depth is on the plan.
pub fn seen_size(plan: &StagePlan, size: [f32; 3]) -> [f32; 2] {
    let sides = match plan.view {
        // QLC+ 4 shows the front of a fixture on the floor of the stage.
        StageView::Flat => [0, 1],
        _ => sides(plan),
    };
    sides.map(|side| size[side])
}

/// The farthest spot where a fixture of this size is still whole on the plan.
pub fn limit(plan: &StagePlan, fixture: [f32; 2]) -> [f32; 2] {
    let stage = size(plan);
    [0, 1].map(|axis| (stage[axis] - fixture[axis]).max(0.0))
}

/// How far fixtures can go together. Each has the spot where it is, and its farthest.
pub fn way_inside(all: &[([f32; 2], [f32; 2])], way: [f32; 2]) -> [f32; 2] {
    [0, 1].map(|axis| {
        // One that is outside already holds nobody back.
        let least = all.iter().map(|(spot, _)| (-spot[axis]).min(0.0)).fold(f32::MIN, f32::max);
        let most = all.iter().map(|(spot, limit)| (limit[axis] - spot[axis]).max(0.0));
        way[axis].clamp(least, most.fold(f32::MAX, f32::min))
    })
}

/// The one that is next to another in a direction. Those on the same spot come one after another, as QLC+ puts
/// all new ones into the same corner.
pub fn next<T: Copy + Ord>(all: &[(T, [f32; 2])], from: T, direction: [f32; 2]) -> Option<T> {
    let (_, start) = *all.iter().find(|(it, _)| *it == from)?;
    let is_back = direction[0] + direction[1] < 0.0;
    let mut others: Vec<_> = all.iter().filter(|(it, _)| *it != from).collect();
    others.sort_by_key(|(it, _)| *it);
    if is_back {
        others.reverse();
    }
    let is_ahead = |it: T| if is_back { it < from } else { it > from };
    if let Some((it, _)) = others.iter().find(|(it, spot)| *spot == start && is_ahead(*it)) {
        return Some(*it);
    }
    let far = |spot: [f32; 2]| {
        let way = [spot[0] - start[0], spot[1] - start[1]];
        let along = way[0] * direction[0] + way[1] * direction[1];
        let across = (way[0] * direction[1]).abs() + (way[1] * direction[0]).abs();
        // Those to the side come last.
        (along > 0.0).then_some(along + 2.0 * across)
    };
    let found = others.into_iter().filter_map(|(it, spot)| Some((*it, far(*spot)?)));
    found.min_by(|(_, a), (_, b)| a.total_cmp(b)).map(|(it, _)| it)
}

/// Which coordinates lie along the plan, and which of them count from the other end.
fn axes(plan: &StagePlan) -> [(usize, Option<f32>); 2] {
    let [_, height, depth] = plan.size.map(|size| size as f32 * unit(plan));
    match plan.view {
        StageView::Flat => [(0, None), (1, None)],
        StageView::Top => [(0, None), (2, None)],
        StageView::Front => [(0, None), (1, Some(height))],
        StageView::Right => [(2, Some(depth)), (1, Some(height))],
        StageView::Left => [(2, None), (1, Some(height))],
    }
}

pub fn spot(plan: &StagePlan, place: &Place) -> [f32; 2] {
    axes(plan).map(|(axis, from)| {
        let way = place.position[axis];
        from.map_or(way, |end| end - way)
    })
}

/// Leaves the coordinate that the plan does not show as it is.
pub fn put(plan: &StagePlan, place: &mut Place, spot: [f32; 2]) {
    for ((axis, from), way) in axes(plan).into_iter().zip(spot) {
        place.position[axis] = from.map_or(way, |end| end - way);
    }
}

/// The axis around which a fixture turns on the plan.
pub fn turns(plan: &StagePlan) -> usize {
    match plan.view {
        StageView::Flat | StageView::Top => 1,
        StageView::Front => 2,
        StageView::Right | StageView::Left => 0,
    }
}

/// A spot and a size.
pub type Area = ([f32; 2], [f32; 2]);

/// Whether it would hide a part of one of these.
pub fn covers(taken: &[Area], (spot, size): &Area) -> bool {
    taken.iter().any(|(other, other_size)| {
        (0..2).all(|axis| {
            spot[axis] < other[axis] + other_size[axis] && other[axis] < spot[axis] + size[axis]
        })
    })
}

/// The first spot from the top left where a fixture of this size covers no other one. If there is
/// none, the corner.
pub fn free_spot(taken: &[Area], size: [f32; 2], stage: [f32; 2]) -> [f32; 2] {
    let steps = |axis: usize| {
        let count = ((stage[axis] - size[axis]).max(0.0) / (size[axis] + GAP)) as usize + 1;
        (0..count).map(move |step| step as f32 * (size[axis] + GAP))
    };
    let spots = steps(1).flat_map(|y| steps(0).map(move |x| [x, y]));
    spots.take(TRIES).find(|spot| !covers(taken, &(*spot, size))).unwrap_or([0.0; 2])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fixture_stays_where_it_was_put_from_every_side() {
        use StageView::{Flat, Front, Left, Right, Top};
        for view in [Flat, Top, Front, Right, Left] {
            let plan = StagePlan { size: [5, 3, 7], view, ..StagePlan::default() };
            let mut place = Place { position: [1.0, 2.0, 3.0], ..Place::default() };
            put(&plan, &mut place, [500.0, 700.0]);
            assert_eq!(spot(&plan, &place), [500.0, 700.0], "{view:?}");
            let kept = place.position.iter().filter(|it| [1.0, 2.0, 3.0].contains(it)).count();
            assert_eq!(kept, 1, "{view:?}");
        }
    }

    #[test]
    fn fixtures_that_move_together_stop_together() {
        let all = [([0.0, 100.0], [1000.0, 1000.0]), ([500.0, 100.0], [1000.0, 1000.0])];
        assert_eq!(way_inside(&all, [900.0, 50.0]), [500.0, 50.0]);
        assert_eq!(way_inside(&all, [-10.0, -900.0]), [0.0, -100.0]);
        // One outside comes back.
        let outside = [([1500.0, 0.0], [1000.0, 1000.0])];
        assert_eq!(way_inside(&outside, [-700.0, 0.0]), [-700.0, 0.0]);
        assert_eq!(way_inside(&outside, [10.0, 0.0]), [0.0, 0.0]);
    }

    #[test]
    fn arrows_go_to_the_nearest_one() {
        let all =
            [('a', [0.0, 0.0]), ('b', [400.0, 0.0]), ('c', [800.0, 50.0]), ('d', [0.0, 900.0])];
        assert_eq!(next(&all, 'a', [1.0, 0.0]), Some('b'));
        assert_eq!(next(&all, 'a', [0.0, 1.0]), Some('d'));
        assert_eq!(next(&all, 'b', [-1.0, 0.0]), Some('a'));
        assert_eq!(next(&all, 'a', [-1.0, 0.0]), None);
        let stack = [('a', [0.0, 0.0]), ('b', [0.0, 0.0]), ('c', [400.0, 0.0])];
        assert_eq!(next(&stack, 'a', [1.0, 0.0]), Some('b'));
        assert_eq!(next(&stack, 'b', [1.0, 0.0]), Some('c'));
        assert_eq!(next(&stack, 'c', [-1.0, 0.0]), Some('b'));
        assert_eq!(next(&stack, 'b', [-1.0, 0.0]), Some('a'));
    }

    #[test]
    fn new_fixtures_stand_beside_each_other() {
        let size = [300.0, 300.0];
        let mut taken: Vec<Area> = Vec::new();
        for _ in 0..3 {
            let spot = free_spot(&taken, size, [1000.0, 5000.0]);
            taken.push((spot, size));
        }
        let spots: Vec<_> = taken.iter().map(|it| it.0).collect();
        assert_eq!(spots, [[0.0, 0.0], [400.0, 0.0], [0.0, 400.0]]);
        // Too large for the stage.
        assert_eq!(free_spot(&taken, [9000.0, 300.0], [1000.0, 500.0]), [0.0, 0.0]);
    }
}
