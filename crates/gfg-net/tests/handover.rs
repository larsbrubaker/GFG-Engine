//! The host goes in the middle of a game, and a friend's device goes on with it.

mod tag;

use gfg_net::friend::Standing;
use gfg_net::kit::devices::{still, wild};
use gfg_net::words::ToFriend;
use gfg_net::{Game, Phase, HZ};
use tag::{devices, Ask, Tag};

type Devices = gfg_net::kit::devices::Devices<Tag>;

/// Runs until the new host lets the game go on.
fn until_it_goes_on(game: &mut Devices) -> u32 {
    let mut ticks = 0;
    while game.hosting.count().is_some() {
        game.run(1, wild);
        ticks += 1;
        assert!(ticks < HZ * 5, "it never goes on");
    }
    ticks
}

#[test]
fn the_game_goes_on_where_it_was_for_everyone() {
    for i in 0..12 {
        let mut game = devices(&[1, 4, 6]);
        game.ask(&Ask::Go);
        game.run(HZ * 7, wild);
        let before = game.host.tick;
        // Some of what the last host said never came, and more of it to some than to others.
        game.friends[i % 3].down.dead = true;
        game.run(i as u32 % 5, wild);
        game.friends[i % 3].down.dead = false;
        game.go_on_with([1, 4, 6][i % 2], i as u32 % 9);
        let paused = until_it_goes_on(&mut game);
        assert!((HZ * 2..HZ * 4).contains(&paused), "{paused} ticks");
        assert!(game.host.tick + 60 > before);
        for _ in 0..6 {
            game.run(HZ, wild);
            assert!(game.all_along(), "a device went its own way");
        }
        for d in &game.friends {
            assert!(!d.friend.is_stuck() && d.friend.count().is_none());
            assert!(d.shown.tick.abs_diff(game.host.tick) < 40);
        }
        // Whoever left is not waited for, and the rest are.
        for p in &game.host.people {
            assert_eq!(p.away, p.color == 0, "{}", p.color);
        }
    }
}

#[test]
fn what_somebody_else_knew_of_it_is_not_lost() {
    let mut game = devices(&[1, 2, 3]);
    game.ask(&Ask::Go);
    game.run(HZ * 5, wild);
    game.friends[0].down.dead = true;
    game.run(50, wild);
    let most = game.friends[1].shown.tick;
    game.go_on_with(1, 0);
    assert!(game.host.tick + 30 < most);
    until_it_goes_on(&mut game);
    assert!(game.host.tick + 30 > most, "{} of {most}", game.host.tick);
    game.run(HZ * 4, wild);
    assert!(game.all_along());
}

#[test]
fn the_first_host_comes_back_and_may_be_host_again() {
    let mut game = devices(&[1, 2]);
    game.ask(&Ask::Go);
    game.run(HZ * 4, wild);
    game.go_on_with(2, 5);
    until_it_goes_on(&mut game);
    game.run(HZ, wild);
    game.join(0);
    game.run(HZ * 4, wild);
    assert!(game.all_along() && game.host.people.iter().all(|p| !p.away));
    game.go_on_with(0, 5);
    until_it_goes_on(&mut game);
    game.run(HZ * 3, wild);
    assert!(game.all_along());
    game.ask(&Ask::Go);
    game.run(HZ * 4, wild);
    assert!(game.all_along());
    assert_eq!(game.host.people.len(), 2);
}

#[test]
fn whoever_looks_on_can_go_on_with_it_too() {
    let mut game = devices(&[1, 2]);
    game.ask(&Ask::Go);
    game.run(HZ * 3, wild);
    game.join(5);
    game.run(HZ * 3, wild);
    assert_eq!(game.friends[2].friend.standing, Standing::Watching);
    game.go_on_with(5, 5);
    until_it_goes_on(&mut game);
    game.run(HZ * 3, wild);
    assert!(game.all_along() && game.host.role().watching);
    game.ask(&Ask::Go);
    game.run(HZ * 4, wild);
    assert!(game.all_along() && !game.host.role().watching);
}

#[test]
fn between_games_it_is_only_another_host() {
    let mut game = devices(&[1, 2]);
    game.go_on_with(1, 5);
    game.run(HZ * 3, |_, _| still());
    assert!(game.all_along() && game.hosting.count().is_none());
    assert_eq!(game.host.people.len(), 2);
    // And behind a result, which stays up.
    game.join(0);
    game.ask(&Ask::Go);
    while game.host.phase() != Phase::Done {
        game.run(10, wild);
    }
    game.run(HZ, |_, _| still());
    game.go_on_with(2, 5);
    game.run(HZ * 3, |_, _| still());
    assert_eq!(game.host.phase(), Phase::Done);
    assert!(game.friends.iter().all(|d| d.shown.phase() == Phase::Done));
    game.ask(&Ask::Go);
    game.run(HZ * 4, wild);
    assert!(game.all_along());
}

/// Someone who never hears that the count is over was once shut out for good.
#[test]
fn a_lost_end_of_the_count_shuts_nobody_out() {
    for next in [false, true] {
        let mut game = devices(&[1, 2]);
        game.ask(&Ask::Go);
        game.run(HZ * 4, wild);
        game.go_on_with(1, 5);
        while game.hosting.count() != Some(1) || game.friends[0].friend.count() != Some(1) {
            game.run(1, wild);
        }
        game.friends[0].down.dead = true;
        while game.hosting.count().is_some() {
            game.run(1, wild);
        }
        game.run(1, wild);
        game.friends[0].down.dead = false;
        assert_eq!(game.friends[0].friend.count(), Some(1), "it was not lost");
        if next {
            game.ask(&Ask::Go);
        }
        game.run(HZ * 3, wild);
        assert_eq!(game.friends[0].friend.count(), None);
        assert!(game.all_along() && !game.host.is_away(2));
        assert!(game.friends[0].shown.tick.abs_diff(game.host.tick) < 40);
    }
}

#[test]
fn whoever_comes_while_it_counts_sees_the_count() {
    let mut game = devices(&[1, 2]);
    game.ask(&Ask::Go);
    game.run(HZ * 4, wild);
    game.go_on_with(1, 5);
    while game.hosting.count() != Some(3) {
        game.run(1, wild);
    }
    game.join(5);
    let count = |g: &Devices| g.friends[1].friend.count();
    // Before the next number comes for everyone.
    game.run(35, wild);
    assert_eq!((game.hosting.count(), count(&game)), (Some(3), Some(3)));
    game.run(HZ * 4, wild);
    assert!(count(&game).is_none());
    assert_eq!(game.friends[1].friend.standing, Standing::Watching);
    // A number is only believed for as long as it can last.
    let d = &mut game.friends[0];
    d.friend.told(&mut d.shown, ToFriend::Count(2));
    for _ in 0..HZ * 2 {
        d.friend.run_on(&mut d.shown, 1);
    }
    assert_eq!(d.friend.count(), None);
}
