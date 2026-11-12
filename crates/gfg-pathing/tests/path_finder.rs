// Test area: the path finder end to end: the cases of MatterSlice's PathFinderTests, ported
// with their expected routes; the sample outlines those tests carry; and the finder used as
// the game will use it, to walk around obstacles in an area.

#[path = "path_finder/obstacle_tests.rs"]
mod obstacle_tests;
#[path = "path_finder/path_solver_tests.rs"]
mod path_solver_tests;
#[path = "path_finder/sample_outline_tests.rs"]
mod sample_outline_tests;
