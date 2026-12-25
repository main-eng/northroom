use super::*;
use northroom_core::theme::{Appearance, Backdrop, Mode, derive};

const INKS: Inks = Inks {
    ground: [0.0, 0.0, 0.0],
    text: [1.0, 1.0, 1.0],
    keys: [
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
        [1.0, 0.5, 0.0],
        [0.5, 0.2, 0.9],
    ],
};

/// A window 80 × 50 whose one pane is its right half. In it a square of text and one of the
/// accent, over a scene.
fn shot() -> Shot {
    let (width, height) = (80, 50);
    let mut shares = vec![0; width * height * SHARES];
    for y in 20..30 {
        for x in 45..55 {
            shares[(y * width + x) * SHARES] = 255;
            shares[(y * width + x + 15) * SHARES + 1] = 255;
        }
    }
    Shot {
        width,
        height,
        shares,
        panes: vec![Pane {
            left: 0.5,
            top: 0.0,
            width: 0.5,
            height: 0.625,
            radius: 0.0,
        }],
        glass: true,
        points: 80.0,
        version: 1,
        sized: Mutex::new(None),
    }
}

fn theme(picture: Option<[u8; 3]>) -> Theme {
    let appearance = Appearance {
        background: "#102040".to_owned(),
        foreground: "#F0F0F0".to_owned(),
        accent_color: "#E04040".to_owned(),
        picture: picture.map(|worst| Backdrop {
            worst,
            strength: 100.0,
            glass: true,
        }),
        ..Appearance::shipped(Mode::Dark)
    };
    derive(&appearance, Mode::Dark).expect("a theme")
}

/// The pixel of `made` at `x`, `y`, as red, green and blue from 0 to 1.
fn pixel(made: &Read, x: usize, y: usize) -> Colour {
    let at = (y * made.width as usize + x) * 4;
    [2, 1, 0].map(|part| f32::from(made.bgra[at + part]) / 255.0)
}

fn near(one: Colour, other: Colour) -> bool {
    one.iter()
        .zip(other)
        .all(|(one, other)| (one - other).abs() < 0.02)
}

#[test]
fn a_pixel_is_sorted_by_the_colour_it_was_drawn_in() {
    let only = |at: usize, value: u8| {
        let mut shares = [0; SHARES];
        shares[at] = value;
        shares
    };
    assert_eq!(sorted([0.0; 4], &INKS), [0; SHARES], "clear");
    assert_eq!(sorted([1.0; 4], &INKS), only(0, 255), "text");
    // Quieter text and text half there are the same grey over a dark ground.
    assert_eq!(sorted([0.5, 0.5, 0.5, 1.0], &INKS), only(0, 128));
    assert_eq!(sorted([0.5, 0.5, 0.5, 0.5], &INKS), only(0, 128));
    assert_eq!(
        sorted([0.0, 0.0, 0.0, 1.0], &INKS),
        only(0, 0),
        "the ground"
    );
    assert_eq!(sorted([0.0, 1.0, 0.0, 1.0], &INKS), only(1, 255), "accent");
    assert_eq!(sorted([0.5, 0.25, 0.0, 0.5], &INKS), only(3, 128));
    let own = sorted([0.9, 0.1, 0.6, 1.0], &INKS);
    assert_eq!(own[..=KEYS], [0; 1 + KEYS], "no colour of the theme's");
    assert_eq!(own[1 + KEYS..], [230, 26, 153, 255]);
}

#[test]
fn a_theme_pours_its_own_colours_into_the_window() {
    let theme = theme(None);
    let paints = Paints::of(&theme);
    let made = shot().painted(&theme, None, 80);
    assert_eq!((made.width, made.height), (80, 50));
    assert!(near(pixel(&made, 10, 25), paints.ground), "beside the pane");
    assert!(near(pixel(&made, 50, 40), paints.surface), "the pane");
    assert!(near(pixel(&made, 50, 25), paints.text));
    assert!(near(pixel(&made, 65, 25), paints.keys[0]), "the accent");
}

#[test]
fn a_painting_is_sharp_beside_the_glass_and_frosted_under_it() {
    // Stripes a pixel wide, black and white.
    let stripes: Vec<u8> = (0..80 * 50)
        .flat_map(|at| [if at % 2 == 0 { 255 } else { 0 }; 4])
        .collect();
    let picture = Read {
        width: 80,
        height: 50,
        bgra: stripes,
    };
    let mut window = shot();
    window.points = 800.0;
    let mut theme = theme(Some([128; 3]));
    let made = window.painted(&theme, Some(&picture), 80);
    let step = |x: usize| (pixel(&made, x, 45)[0] - pixel(&made, x + 1, 45)[0]).abs();
    assert!(step(10) > 0.9, "sharp: {}", step(10));
    assert!(step(60) < 0.05, "frosted: {}", step(60));
    let glass = pixel(&made, 60, 45);
    assert!(
        glass[2] > glass[0],
        "under the theme's blue tint: {glass:?}"
    );
    // A film, and any picture off a Mac, shows sharp behind a plain veil.
    let veil = theme.veil.as_mut().expect("a veil");
    (veil.glass, veil.alpha) = (false, 0.5);
    let made = window.painted(&theme, Some(&picture), 80);
    let step = (pixel(&made, 60, 45)[0] - pixel(&made, 61, 45)[0]).abs();
    assert!((step - 0.5).abs() < 0.02, "veiled: {step}");
}

#[test]
fn panes_of_a_window_without_a_scene_stand_apart_over_a_painting() {
    let mut window = shot();
    assert_eq!(window.drawn_in(80), 0.0);
    window.glass = false;
    assert_eq!(window.drawn_in(160), 2.0 * crate::scene::APART);
    let pane = Placed::of(&window.panes[0], 80.0, window.drawn_in(80));
    assert_eq!(pane.left, 40.0 + crate::scene::APART);
    assert!(pane.outside((41.0, 25.0)) > 0.0);
    assert!(pane.outside((60.0, 25.0)) < 0.0);
}

#[test]
fn a_live_page_shows_where_the_frame_left_it_room() {
    let mut frame = Frame {
        asked: 0,
        width: 40,
        height: 20,
        rgba: vec![[0.0; 4]; 40 * 20],
        points: 80.0,
        inks: INKS,
        panes: Vec::new(),
        glass: true,
    };
    // The window drew over the page here.
    frame.rgba[5 * 40 + 12] = [0.0, 0.0, 0.0, 1.0];
    let page = Picture {
        width: 4,
        height: 4,
        rgb: vec![255; 4 * 4 * 3],
        alpha: None,
    };
    let stands = crate::core::frame(20.0, 8.0, 20.0, 12.0);
    let frame = frame.over(&[(stands, page)]);
    let at = |x: usize, y: usize| frame.rgba[y * 40 + x];
    assert_eq!(at(11, 5), [1.0; 4]);
    assert_eq!(at(12, 5), [0.0, 0.0, 0.0, 1.0]);
    assert_eq!(
        (at(9, 5), at(20, 5), at(11, 3)),
        ([0.0; 4], [0.0; 4], [0.0; 4])
    );
}

#[test]
fn a_smaller_picture_keeps_every_pixel_s_share() {
    let bytes: Vec<u8> = (0..60).map(|at| if at < 30 { 255 } else { 0 }).collect();
    // Ten across and six down, the first three rows white.
    let made = resampled::<1>(&bytes, 10, Area::whole(10, 6), (4, 4));
    let rows: Vec<f32> = made.chunks(4).map(|row| row[0][0]).collect();
    for (made, expected) in rows.iter().zip([1.0, 1.0, 0.0, 0.0]) {
        assert!((made - expected).abs() < 1e-4, "{rows:?}");
    }
    let mean = made.iter().map(|[part]| part).sum::<f32>() / made.len() as f32;
    assert!((mean - 0.5).abs() < 1e-4);
    // Larger than it was, it still fills every pixel.
    assert_eq!(
        resampled::<1>(&[255], 1, Area::whole(1, 1), (3, 2)),
        [[1.0]; 6]
    );
    assert_eq!(
        resampled::<1>(&[], 0, Area::whole(0, 0), (2, 1)),
        [[0.0]; 2]
    );
}
