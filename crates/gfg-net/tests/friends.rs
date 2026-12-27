//! Friends each on their own device, and what a slow or broken connection does to them.

mod tag;

use gfg_net::friend::Standing;
use gfg_net::kit::devices::{still, wild};
use gfg_net::words::{Has, ToFriend};
use gfg_net::{Game, Phase, HZ};
use tag::{devices, Ask, Push, Tag};

type Devices = gfg_net::kit::devices::Devices<Tag>;

/// How far the furthest behind of these is.
fn behind(game: &Devices) -> u32 {
    let all = game.friends.iter();
    let all = all.map(|d| d.shown.tick.abs_diff(game.host.tick));
    all.max().unwrap_or(0)
}

#[test]
fn every_device_plays_the_same_game() {
    let mut game = devices(&[1, 4]);
    for ice in [0, 9] {
        game.ask(&Ask::Ice(ice));
        game.run(40, |_, _| still());
        game.ask(&Ask::Go);
        for _ in 0..12 {
            game.run(100, wild);
            assert!(game.all_along(), "a device went its own way");
        }
        assert!(game.host.knocks > 0, "nobody met anybody");
        assert!(behind(&game) < 40);
        for d in &game.friends {
            assert_eq!(d.shown.start, game.host.start);
            assert_eq!(d.shown.games, game.host.games);
        }
    }
    // Hands off, they come to the same places.
    game.run(HZ, |_, _| still());
    while game.host.phase() != Phase::Done {
        game.run(1, |_, _| still());
    }
    game.run(HZ * 2, wild);
    for d in &game.friends {
        assert_eq!(d.shown.phase(), Phase::Done);
        assert_eq!(d.shown.pucks, game.host.pucks);
        assert!(!d.friend.is_stuck() && d.friend.standing == Standing::Playing);
    }
}

#[test]
fn a_friends_own_player_answers_at_once() {
    let mut game = devices(&[1]);
    game.ask(&Ask::Go);
    game.run(60, |_, _| still());
    let from = game.friends[0].shown.puck(1).at[1];
    let push = |color: usize, _| Push([0, if color == 1 { 90 } else { 0 }], false);
    game.run(3, push);
    let (shown, host) = (game.friends[0].shown.puck(1).at[1], game.host.puck(1).at[1]);
    assert!(shown > from, "it waited for the host");
    assert_eq!(host, from, "the host cannot know yet");
    // Nobody in the way: it goes on from there, and never back.
    let mut last = shown;
    for _ in 0..60 {
        game.run(1, push);
        let now = game.friends[0].shown.puck(1).at[1];
        assert!(now > last, "{now} after {last}");
        last = now;
    }
}

#[test]
fn whoever_goes_is_not_waited_for_and_comes_back_into_the_same_game() {
    let mut game = devices(&[1, 2]);
    game.ask(&Ask::Go);
    game.run(300, wild);
    game.hosting.went(2);
    game.friends.remove(1);
    game.run(60, wild);
    assert!(game.host.is_away(2));
    game.join(2);
    game.run(200, wild);
    assert!(game.all_along() && !game.host.is_away(2) && behind(&game) < 40);
    // Someone new sees all of this one, and plays from the next on.
    game.join(5);
    game.run(200, wild);
    let late = &game.friends[2];
    assert_eq!(late.friend.standing, Standing::Watching);
    assert!(late.shown.role().watching && behind(&game) < 40);
    assert_eq!(game.hosting.colors(), [0, 1, 2, 5]);
    game.ask(&Ask::Go);
    game.run(300, wild);
    assert!(game.all_along());
    assert_eq!(game.friends[2].shown.people.len(), 4);
}

#[test]
fn a_silent_host_stops_the_picture() {
    let mut game = devices(&[1]);
    game.ask(&Ask::Go);
    game.run(250, |_, _| still());
    let d = &mut game.friends[0];
    let before = d.shown.tick;
    for _ in 0..200 {
        d.friend.run_on(&mut d.shown, 1);
    }
    assert!(d.friend.is_stuck() && d.shown.tick < before + 60);
    assert!(matches!(d.friend.wants(), Some(Has::Ticks { .. })));
}

#[test]
fn what_is_lost_on_the_way_is_only_late() {
    let mut game = devices(&[1, 2]);
    game.ask(&Ask::Go);
    game.run(200, wild);
    for (down, up) in [(true, false), (false, true), (true, true)] {
        for ticks in [2, 30, 200] {
            (game.friends[0].down.dead, game.friends[0].up.dead) = (down, up);
            game.run(ticks, wild);
            (game.friends[0].down.dead, game.friends[0].up.dead) = (false, false);
            game.run(HZ * 5 / 2, wild);
            let what = format!("{ticks} ticks, down {down}, up {up}");
            assert!(game.all_along(), "{what}");
            if game.host.phase() == Phase::Play {
                assert!(!game.friends[0].friend.is_stuck(), "{what}");
                assert!(behind(&game) < 40, "{what}");
            } else {
                game.ask(&Ask::Go);
                game.run(200, wild);
            }
        }
    }
}

#[test]
fn a_locked_phone_lets_go_and_nobody_waits_for_it() {
    let mut game = devices(&[1, 2]);
    game.ask(&Ask::Go);
    let push = |color: usize, _| Push([if color == 1 { 90 } else { 0 }, 0], false);
    game.run(60, push);
    game.friends[0].asleep = true;
    game.run(HZ * 3, push);
    assert!(!game.host.is_away(1));
    let before = game.host.puck(1).at;
    game.run(HZ, push);
    assert!(
        (game.host.puck(1).at[0] - before[0]).abs() < 100,
        "it was still pushed"
    );
    game.run(HZ * 4, push);
    assert!(game.host.is_away(1));
    game.friends[0].asleep = false;
    game.run(HZ * 4, push);
    assert!(!game.host.is_away(1) && game.all_along());
}

#[test]
fn a_device_that_makes_something_else_of_it_says_so_and_plays_the_next() {
    let mut game = devices(&[1, 2]);
    game.ask(&Ask::Go);
    game.run(200, wild);
    // Only its truth is held against the host's: a sum that is not the host's.
    let d = &mut game.friends[0];
    for at in 0..400 {
        d.friend.told(&mut d.shown, ToFriend::Check(at, 1));
    }
    assert_eq!(d.friend.standing, Standing::Waiting);
    game.run(HZ * 2, wild);
    assert!(game.host.is_away(1));
    assert_eq!(game.friends[0].friend.standing, Standing::Waiting);
    game.ask(&Ask::Go);
    game.run(200, wild);
    assert!(game.all_along() && !game.host.is_away(1));
}

#[test]
fn a_sum_of_a_game_whose_start_was_lost_is_not_held_against_the_one_before() {
    let mut game = devices(&[1]);
    game.ask(&Ask::Go);
    game.run(200, wild);
    let run = game.host.run().wrapping_add(1);
    let d = &mut game.friends[0];
    let ticks = ToFriend::Ticks {
        run,
        from: 0,
        used: 0,
        turns: Vec::new(),
    };
    d.friend.told(&mut d.shown, ticks);
    for at in 0..400 {
        d.friend.told(&mut d.shown, ToFriend::Check(at, 1));
    }
    assert_eq!(d.friend.standing, Standing::Playing);
    assert!(matches!(d.friend.wants(), Some(Has::Ticks { .. })));
}

/// The relay lets 300 messages a second by from the host, and 100 at once.
#[test]
fn eight_players_stay_well_under_what_the_relay_lets_by_and_hold_up_nobody() {
    let mut game = devices(&[1, 2, 3, 4, 5, 6, 7]);
    game.ask(&Ask::Go);
    game.run(HZ, wild);
    let before = game.told;
    game.run(HZ * 5, wild);
    let each = (game.told - before) / 5;
    assert!(each < 170, "{each} a second");
    for many in [3, 7] {
        for d in &mut game.friends[..many] {
            d.down.dead = true;
        }
        game.run(HZ * 4, wild);
        for d in &mut game.friends[..many] {
            d.down.dead = false;
        }
        for _ in 0..7 {
            let before = game.told;
            for _ in 0..HZ {
                game.run(1, wild);
                let held = game.friends[many..].iter().any(|d| d.friend.is_stuck());
                assert!(!held, "somebody was held up");
            }
            let sent = game.told - before;
            assert!(sent < 290, "{sent} in a second");
        }
        assert!(game.all_along());
        assert!(behind(&game) < 60, "{many}: {} behind", behind(&game));
    }
}

#[test]
fn a_connection_that_blinks_between_games_costs_nobody_the_next() {
    let mut game = devices(&[1, 2]);
    game.ask(&Ask::Go);
    game.join(5);
    while game.host.phase() != Phase::Done {
        game.run(10, wild);
    }
    game.run(HZ, |_, _| still());
    assert_eq!(game.friends[2].friend.standing, Standing::Watching);
    assert_eq!(game.friends[2].shown.phase(), Phase::Done);
    // The host's connection goes and comes; nobody is told.
    for c in [1, 2, 5] {
        game.hosting.went(c);
    }
    game.run(HZ * 4, |_, _| still());
    assert_eq!(game.hosting.colors(), [0, 1, 2, 5]);
    for d in &game.friends[..2] {
        assert_eq!(d.shown.phase(), Phase::Done, "the result went");
    }
    // In a lobby it does not begin again and again for them.
    game.ask(&Ask::Ice(3));
    game.run(HZ, |_, _| still());
    let run = game.host.run();
    game.run(HZ * 8, |_, _| still());
    assert_eq!(game.host.run(), run);
    assert!(game.all_along());
}
