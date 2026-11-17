// Whether a goal can be reached, asked without searching (`MeshSearch::reaches`): on two rooms
// with no way between them, each strewn with boxes, it answers what the search's route says
// (`goal_reached`) for every pair asked, reachable and not, and refuses what the search refuses.

use std::time::Instant;

use super::{box_field, g, square, Lcg};
use xrpg_pathing::{MeshSearch, NavMesh, Point, Polygon};

/// Two 20 m rooms 5 m apart, each with its own field of boxes.
fn two_rooms() -> NavMesh {
    let rooms = [
        square(0, 0, 20_000, 20_000),
        square(25_000, 0, 45_000, 20_000),
    ];
    let mut boxes = box_field(7, 20_000, 6);
    let shifted: Vec<Polygon> = box_field(11, 20_000, 6)
        .into_iter()
        .map(|b| {
            b.into_iter()
                .map(|q| Point::new(q.x + 25_000, q.y))
                .collect()
        })
        .collect();
    boxes.extend(shifted);
    NavMesh::build(&rooms, &boxes, 300).unwrap()
}

#[test]
fn reaches_answers_what_the_route_found_says_for_every_pair() {
    let mesh = two_rooms();
    let search = MeshSearch::new(&mesh);
    let mut random = Lcg(23);
    let (mut reached, mut cut_off, mut refused) = (0, 0, 0);
    let (mut asked_ms, mut searched_ms) = (0.0, 0.0);
    for _ in 0..400 {
        let start = Point::new(random.below(45_000), random.below(20_000));
        let goal = Point::new(random.below(45_000), random.below(20_000));
        let timer = Instant::now();
        let asked = MeshSearch::reaches(&mesh, g(start), g(goal));
        asked_ms += timer.elapsed().as_secs_f64() * 1e3;
        let timer = Instant::now();
        let found = search.find_route(g(start), g(goal));
        searched_ms += timer.elapsed().as_secs_f64() * 1e3;
        match (&asked, &found) {
            (Ok(answer), Ok(route)) => {
                assert_eq!(*answer, route.goal_reached, "{start:?} to {goal:?}");
                if *answer {
                    reached += 1;
                } else {
                    cut_off += 1;
                }
            }
            (Err(a), Err(b)) => {
                assert_eq!(a, b, "{start:?} to {goal:?}");
                refused += 1;
            }
            _ => panic!("{start:?} to {goal:?}: reaches gave {asked:?}, the search {found:?}"),
        }
    }
    eprintln!(
        "reach: {reached} reached, {cut_off} cut off, {refused} refused; asked in {asked_ms:.1} \
         ms, searched in {searched_ms:.1} ms"
    );
    // Both answers and the refusal were asked about, so each was compared.
    assert!(
        reached > 50 && cut_off > 50 && refused > 10,
        "{reached} {cut_off} {refused}"
    );
}
