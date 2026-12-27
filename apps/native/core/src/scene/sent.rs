//! A scene as a paired device draws it itself, behind its own screens (ADR-0027): the shader this
//! computer draws with, translated for Metal from the same source, and the numbers it reads. A
//! device changes only those that are its own: the size, the picture's size, where it is tilted,
//! the time and the pixels a point. It frosts a small copy as this computer does (`frost`) and
//! lays its glass over that itself, so it is told of no panes.

use super::{eased, numbered, Air, Moment, Pixels, Pressed, Stage, GLASS_AT, MOST_SHRINKS};
use serde::Serialize;
use std::sync::OnceLock;

/// The shader for Metal, and what its functions are called there. Its numbers are at buffer 0;
/// the picture, its depth, the frosted copy and the night at textures 0 to 3; its sampler at 0.
#[derive(Clone, Debug, Serialize)]
pub struct Shader {
    pub source: String,
    pub cover: String,
    pub frost: String,
    pub shade: String,
}

/// The shader, translated once.
pub fn shader() -> Option<&'static Shader> {
    static SHADER: OnceLock<Option<Shader>> = OnceLock::new();
    SHADER
        .get_or_init(|| {
            use crate::metal::Slot;
            let slots = [
                ((0, 0), Slot::Buffer(0)),
                ((0, 1), Slot::Texture(0)),
                ((0, 2), Slot::Texture(1)),
                ((0, 3), Slot::Sampler(0)),
                ((0, 4), Slot::Texture(2)),
                ((0, 5), Slot::Texture(3)),
            ];
            let named = ["cover", "frost", "shade"];
            match crate::metal::translated(include_str!("scene.wgsl"), &slots, named) {
                Ok((source, [cover, frost, shade])) => Some(Shader {
                    source,
                    cover,
                    frost,
                    shade,
                }),
                Err(why) => {
                    eprintln!("a phone's scene has no shader: {why}");
                    None
                }
            }
        })
        .as_ref()
}

/// The least a copy eight times smaller than the window is blurred: less leaves the picture's lines
/// thinner than its pixels, which then shows as steps.
const LEAST_LEVEL_SMALL: f32 = 3.0;

/// How the picture is blurred behind the glass, as the shader reads it: how small a copy of the
/// picture it is drawn from, and how many times smaller than the window it is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Blur {
    level: f32,
    shrinks: u32,
}

impl Blur {
    pub fn of(glass: Pressed) -> Self {
        Self {
            level: glass.level(),
            shrinks: glass.shrinks(),
        }
    }
}

/// The numbers of a scene with `air` in it, `both` pictures of a day that passes into its night
/// showing, under the glass that `glass` says: its tint, its edge, its veil and what it holds. A
/// phone whose app came before `Blur` draws the frosted copy eight times smaller whatever they
/// say, so they say that, and as much blur as so small a copy needs.
pub fn at_rest(air: &Air, both: bool, glass: Stage) -> Vec<f32> {
    let stage = Stage {
        scale: 1.0,
        ..glass
    };
    let mut numbers = numbered((0, 0), air, both, &stage, Moment::default());
    numbers[GLASS_AT] = numbers[GLASS_AT].max(LEAST_LEVEL_SMALL);
    numbers[GLASS_AT + 1] = MOST_SHRINKS as f32;
    numbers.to_vec()
}

/// `depth` as the shader reads it (`eased`), as a PNG.
pub fn depth(depth: &Pixels) -> Vec<u8> {
    let mut eased = eased(depth);
    for pixel in eased.bgra.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    crate::deck::picture::encode_png(eased.width, eased.height, &eased.bgra)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skin::scene::Moves;

    #[test]
    fn the_shader_a_phone_is_sent_has_its_functions_and_reads_its_numbers_where_it_is_told() {
        let shader = shader().expect("translated");
        for name in [&shader.cover, &shader.frost, &shader.shade] {
            assert!(shader.source.contains(&format!(" {name}(")), "{name}");
        }
        for slot in ["buffer(0)", "texture(0)", "texture(3)", "sampler(0)"] {
            assert!(shader.source.contains(slot), "{slot}");
        }
    }

    #[test]
    fn a_phone_is_told_of_the_glass_and_the_air_and_of_no_panes() {
        let air = Air {
            moves: Moves {
                rain: [1.0, 0.1, 1.0, 1.1],
                ..Moves::default()
            },
            ..Air::default()
        };
        let glass = Stage {
            tint: [0.1, 0.2, 0.3, 0.8],
            edge: [1.0, 1.0, 1.0, 0.2],
            veil: 0.1,
            holds: [0.0, 0.3, 0.1],
            ..Stage::default()
        };
        let numbers = at_rest(&air, false, glass);
        assert_eq!(numbers.len(), super::super::FLOATS);
        assert_eq!(numbers[8..12], [1.0, 0.1, 1.0, 1.1]);
        assert_eq!(numbers[32..40], [0.1, 0.2, 0.3, 0.1, 1.0, 1.0, 1.0, 0.2]);
        // No panes and no lights, and how opaque the glass's tint is.
        assert_eq!(numbers[72..75], [0.0, 0.0, 0.8]);
        assert_eq!(numbers[204..], [0.0, 0.3, 0.1, 0.0, 5.2, 8.0, 1.0, 0.0]);
    }

    #[test]
    fn a_phone_that_draws_only_the_small_copy_is_told_so_and_another_how_clear_the_glass_is() {
        let clear = Pressed {
            blur: 0.0,
            shadow: 0.0,
        };
        let glass = Stage {
            glass: clear,
            ..Stage::default()
        };
        let numbers = at_rest(&Air::default(), false, glass);
        assert_eq!(numbers[GLASS_AT..], [LEAST_LEVEL_SMALL, 8.0, 0.0, 0.0]);
        let blur = serde_json::to_value(Blur::of(clear)).expect("words");
        assert_eq!(blur, serde_json::json!({ "level": 0.0, "shrinks": 1 }));
        let most = Blur::of(Pressed::default());
        assert_eq!(
            (most.level, most.shrinks),
            (super::super::MOST_LEVEL, MOST_SHRINKS)
        );
    }

    #[test]
    fn a_depth_goes_with_what_is_near_in_red_and_its_sharp_edge_in_green() {
        let bgra: Vec<u8> = (0..200 * 4)
            .flat_map(|at| {
                let tone = if at % 200 == 100 { 200 } else { 0 };
                [tone, tone, tone, 255]
            })
            .collect();
        let (width, height) = (200, 4);
        let png = depth(&Pixels {
            width,
            height,
            bgra,
        });
        let read = crate::model::picture::decode(&png).expect("a picture");
        let at = |x: usize| &read.rgba[(200 * 2 + x) * 4..][..2];
        assert_eq!(at(100)[1], 200);
        assert_eq!(at(101)[1], 0);
        assert!(at(101)[0] > 100);
    }
}
