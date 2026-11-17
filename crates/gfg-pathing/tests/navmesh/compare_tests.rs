// The mesh search against the path finder on the same outlines: never a longer route, and how
// long building and asking take.

use std::time::Instant;

use super::{box_field, g, square, Lcg};
use xrpg_pathing::{MeshSearch, NavMesh, PathFinder, Point, Polygon, Rect, Sheet};

fn route_length(start: Point, end: Point, route: &[Point]) -> f64 {
    let mut points = vec![start];
    points.extend_from_slice(route);
    points.push(end);
    points.dedup();
    points
        .windows(2)
        .map(|w| {
            let (dx, dy) = ((w[1].x - w[0].x) as f64, (w[1].y - w[0].y) as f64);
            (dx * dx + dy * dy).sqrt()
        })
        .sum()
}

fn median_and_worst(mut times: Vec<f64>) -> (f64, f64) {
    times.sort_by(f64::total_cmp);
    (times[times.len() / 2], times.last().copied().unwrap_or(0.0))
}

/// Asks both planners `queries` random questions over the field; returns how many were
/// compared. Panics when the mesh's route is longer than the path finder's.
fn compare(size: i64, field: &[Polygon], queries: usize, seed: u64) -> usize {
    let started = Instant::now();
    let mesh = NavMesh::build(&[square(0, 0, size, size)], field, 0).unwrap();
    let build_mesh = started.elapsed().as_secs_f64() * 1e3;
    let search = MeshSearch::new(&mesh);
    let started = Instant::now();
    let mut finder = PathFinder::new(field, 0, Some(Rect::new(0, 0, size, size)), true);
    let build_finder = started.elapsed().as_secs_f64() * 1e3;

    let mut random = Lcg(seed);
    let (mut compared, mut mesh_times, mut finder_times) = (0, Vec::new(), Vec::new());
    let mut nodes = Vec::new();
    let mut shorter = 0;
    let mut attempts = 0;
    while compared < queries && attempts < queries * 20 {
        attempts += 1;
        let start = Point::new(random.below(size), random.below(size));
        let goal = Point::new(random.below(size), random.below(size));
        if search.polygons_containing(start, Sheet::GROUND).is_empty()
            || search.polygons_containing(goal, Sheet::GROUND).is_empty()
        {
            continue;
        }
        let timer = Instant::now();
        let route = search.find_route(g(start), g(goal)).unwrap();
        mesh_times.push(timer.elapsed().as_secs_f64() * 1e3);
        nodes.push(route.nodes as f64);
        finder.forget_requests();
        let timer = Instant::now();
        let Some((old, reached)) = finder.create_path_and_reach(start, goal, true) else {
            continue;
        };
        finder_times.push(timer.elapsed().as_secs_f64() * 1e3);
        if !reached || !route.goal_reached {
            continue;
        }
        let old_length = route_length(start, goal, &old);
        assert!(
            route.length <= old_length + 1e-6,
            "from {start:?} to {goal:?} the mesh's route ({}) is longer than the path finder's ({old_length}): {:?} against {old:?}",
            route.length,
            route.points
        );
        if route.length + 1.0 < old_length {
            shorter += 1;
        }
        compared += 1;
    }
    let (mesh_median, mesh_worst) = median_and_worst(mesh_times);
    let (finder_median, finder_worst) = median_and_worst(finder_times);
    let (nodes_median, nodes_worst) = median_and_worst(nodes);
    println!(
        "{} obstacles, {} polygons: mesh built in {build_mesh:.2} ms, path finder in {build_finder:.2} ms; \
         queries (ms, median / worst) mesh {mesh_median:.3} / {mesh_worst:.3}, path finder \
         {finder_median:.3} / {finder_worst:.3}; search nodes made median {nodes_median} / worst \
         {nodes_worst}; {compared} compared, mesh shorter by over 1 unit in {shorter}",
        field.len(),
        mesh.polygons().len()
    );
    compared
}

#[test]
fn on_a_random_field_the_mesh_route_is_never_longer_than_the_path_finders() {
    let field = box_field(3, 100_000, 10);
    assert!(compare(100_000, &field, 60, 5) >= 40);
}

/// A 256 m level with about 1,400 props; `--no-capture` prints the times.
#[test]
fn on_a_large_level_the_mesh_route_is_never_longer_than_the_path_finders() {
    let field = box_field(9, 256_000, 43);
    assert!(field.len() > 1_300, "{} props", field.len());
    assert!(compare(256_000, &field, 100, 13) >= 60);
}
