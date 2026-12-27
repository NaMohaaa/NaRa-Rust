//! The fire: its film, its pictures and how it follows the PC.

#![allow(clippy::unwrap_used)]

use miniz_oxide::deflate::compress_to_vec_zlib;
use nara_core::fire::{Film, Mood, NORMAL, Painter};
use std::sync::Arc;

fn real() -> Arc<Film> {
    Arc::new(Film::read(include_bytes!("../../app/ui/nara.fire")).unwrap())
}

#[test]
fn the_film_of_nara_burns_higher_and_brighter_with_its_strength() {
    let film = real();
    assert_eq!((film.strengths, film.frames, film.side), (2, 48, 80));
    for side in [26, 39, 56, 96, 192] {
        let mut painter = Painter::new(&film, side);
        let mut pixels = vec![0; side * side];
        let mut light = |strength: f64| {
            let mut sum = 0;
            for i in 0..6 {
                assert!(painter.paint(&mut pixels, f64::from(i) / 6.0, strength));
                for pixel in &pixels {
                    let [alpha, colors @ ..] = pixel.to_be_bytes();
                    assert!(
                        colors.iter().all(|&c| c <= alpha),
                        "no channel is brighter than the pixel is opaque"
                    );
                    sum += u64::from(alpha);
                }
            }
            sum as f64
        };
        let (calm, normal, wild) = (light(0.0), light(0.5), light(1.0));
        assert!(
            calm < normal * 0.8 && normal * 1.2 < wild,
            "{side}: {calm}, {normal}, {wild}"
        );
    }
}

#[test]
fn the_same_picture_is_painted_once() {
    let mut painter = Painter::new(&real(), 26);
    let mut pixels = vec![0; 26 * 26];
    let mut paint = |moment, strength| painter.paint(&mut pixels, moment, strength);
    assert!(paint(0.5, 0.5));
    assert!(!paint(0.501, 0.501));
    assert!(paint(0.53, 0.5));
    assert!(paint(0.53, 0.6));
    // The loop goes on after 1 with its first frame.
    assert!(paint(1.0, 0.6));
    assert!(!paint(0.0, 0.6));
}

#[test]
fn something_else_is_not_a_film() {
    let files: [&[u8]; 8] = [
        &[],
        &[1, 2, 48],
        &[2, 2, 48, 80],
        &[1, 0, 48, 80],
        &[1, 200, 200, 80],
        &[1, 2, 48, 1],
        &[1, 1, 1, 4],
        &[1, 1, 1, 4, 9, 9, 9, 9],
    ];
    for file in files {
        assert!(Film::read(file).is_err(), "{file:?}");
    }
    let mut short = vec![1, 1, 1, 4];
    short.extend(compress_to_vec_zlib(&[0; 768 + 15], 1));
    assert!(Film::read(&short).is_err());
}

#[test]
fn a_film_may_have_one_strength_and_any_size() {
    let mut file = vec![1, 1, 1, 4];
    file.extend(compress_to_vec_zlib(&[0; 768 + 16], 1));
    let film = Arc::new(Film::read(&file).unwrap());
    let mut pixels = vec![7; 100];
    assert!(Painter::new(&film, 10).paint(&mut pixels, -0.1, 2.0));
    assert!(pixels.iter().all(|&pixel| pixel == 0));
    assert!(Painter::new(&film, 1).paint(&mut pixels[..1], 0.0, 0.0));
}

fn burn(mood: &mut Mood, seconds: f64) {
    for _ in 0..(seconds / 0.05).round() as i32 {
        mood.step(0.05);
    }
}

#[test]
fn it_flares_up_in_two_seconds_and_calms_down_in_eight() {
    let mut mood = Mood::default();
    let mut after = |load: f64, seconds: f64| {
        mood.feel(load);
        burn(&mut mood, seconds);
        mood.strength()
    };
    assert!(after(0.0, 20.0) < 0.01);
    assert!((0.2..0.6).contains(&after(1.0, 0.3)));
    assert!(after(1.0, 1.7) > 0.94);
    assert!((0.4..0.6).contains(&after(0.0, 2.0)));
    assert!(after(0.0, 6.0) < 0.06);
}

#[test]
fn small_changes_are_left_alone() {
    let mut mood = Mood::default();
    mood.feel(0.30);
    burn(&mut mood, 20.0);
    let before = mood.strength();
    for load in [0.32, 0.28, 0.33, 0.27] {
        mood.feel(load);
        burn(&mut mood, 2.0);
    }
    assert!((mood.strength() - before).abs() < 0.0005);
    mood.feel(0.45);
    burn(&mut mood, 5.0);
    assert!(mood.strength() > before + 0.1);
}

#[test]
fn every_load_has_a_strength_and_it_can_relax() {
    for (load, strength) in [(-3.0, 0.0), (0.05, 0.0), (0.8, 1.0), (7.0, 1.0)] {
        let mut mood = Mood::default();
        mood.feel(load);
        burn(&mut mood, 30.0);
        assert!((mood.strength() - strength).abs() < 0.005, "{load}");
        mood.relax();
        burn(&mut mood, 30.0);
        assert!((mood.strength() - NORMAL).abs() < 0.005);
    }
}

#[test]
fn a_wild_fire_moves_faster_and_a_pause_does_not_make_it_jump() {
    let way = |load: f64| {
        let mut mood = Mood::default();
        mood.feel(load);
        burn(&mut mood, 30.0);
        let start = mood.moment();
        mood.step(0.1);
        (mood.moment() - start + 1.0) % 1.0
    };
    assert!(way(0.0) < way(0.425) && way(0.425) < way(1.0));
    let mut paused = Mood::default();
    paused.step(3600.0);
    assert!((0.0..0.2).contains(&paused.moment()));
    paused.step(-5.0);
    assert!((0.0..0.2).contains(&paused.moment()));
}
