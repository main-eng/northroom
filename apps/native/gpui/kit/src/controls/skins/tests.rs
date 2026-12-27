use super::*;
use gpui::{TestAppContext, VisualTestContext, point, size};
use std::cell::RefCell;
use std::rc::Rc;

/// Starts the core and installs the text system, which supply theme colours and metrics.
fn start(cx: &mut TestAppContext) {
    crate::nr::nr_app_start();
    cx.update(|cx| crate::text::install(cx.text_system().clone()));
}

fn tile(id: &str, name: &str, collection: &'static str, keywords: &str) -> SkinTile {
    SkinTile {
        collection: collection.into(),
        id: id.to_owned(),
        name: name.to_owned(),
        keywords: keywords.to_owned(),
        background: "#101010".to_owned(),
        foreground: "#f0f0f0".to_owned(),
        accent: "#f0f0f0".to_owned(),
        cta: "#f0f0f0".to_owned(),
        needs_you: "#f0f0f0".to_owned(),
        terminal: ["#f0f0f0"; 4].map(str::to_owned),
        picture: None,
        glass: northroom_core::skin::glass::Glass::PLAIN,
        strength: 45.0,
        coming: false,
    }
}

/// Three collections of four, three and two tiles, and one of the person's own.
fn tiles() -> Vec<SkinTile> {
    let mut tiles = Vec::new();
    for (collection, count) in [("Fantasy", 4), ("Cozy", 3), ("Colors", 2)] {
        for at in 0..count {
            let id = format!("{}-{at}", collection.to_lowercase());
            let name = format!("{collection} {at}");
            tiles.push(tile(&id, &name, collection, ""));
        }
    }
    tiles[0].keywords = "castle stone bridge".to_owned();
    tiles[5].keywords = "rain castle window".to_owned();
    tiles.push(tile("mine", "Lake", "Yours", "water"));
    tiles
}

fn words() -> SkinWords {
    SkinWords {
        search: "Search 10 themes".to_owned(),
        yours: "Yours".to_owned(),
        all: "All".to_owned(),
        add: "From a picture…".to_owned(),
        nothing: "No theme matches “{query}”".to_owned(),
    }
}

fn themes(selected: usize, yours: Vec<usize>) -> Themes {
    Themes {
        tiles: tiles(),
        selected: Some(selected),
        yours,
        words: words(),
    }
}

/// What the view asked for, as words a test compares.
type Heard = Rc<RefCell<Vec<String>>>;

struct Shown<'a> {
    view: Entity<Skins>,
    heard: Heard,
    cx: &'a mut VisualTestContext,
    _listening: Subscription,
}

/// The view 900 wide, its top 200 below the top of a column 600 tall, with
/// the first of Fantasy in use and the keys in its field.
fn shown(cx: &mut TestAppContext) -> Shown<'_> {
    start(cx);
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut skins = Skins::new(themes(0, vec![0, 9]), window, cx);
        skins.fit(900.0);
        skins
    });
    let heard = Heard::default();
    let said = heard.clone();
    let listening = cx.update(|window, cx| {
        cx.bind_keys(input::bindings());
        window.activate_window();
        let keys = view.read(cx).keys(cx);
        window.focus(&keys, cx);
        cx.subscribe(&view, move |_, picked: &Picked, _| {
            said.borrow_mut().push(match picked {
                Picked::Skin(id) => format!("keep {id}"),
                Picked::Try(id) => format!("try {id}"),
                Picked::Back => "back".to_owned(),
                Picked::FromPicture => "picture".to_owned(),
                Picked::Share(id, _) => format!("share {id}"),
                Picked::Resized => "resized".to_owned(),
                Picked::Reveal(from, to) => format!("reveal {from} {to}"),
            });
        })
    });
    let mut shown = Shown {
        view,
        heard,
        cx,
        _listening: listening,
    };
    shown.place(0.0);
    shown.heard();
    shown
}

impl Shown<'_> {
    fn place(&mut self, scrolled: f64) {
        let column = Bounds {
            origin: point(px(0.0), px(40.0)),
            size: size(px(1000.0), px(600.0)),
        };
        let view = self.view.clone();
        self.cx.update(|window, cx| {
            view.update(cx, |skins, cx| {
                skins.place(
                    Place {
                        left: 100.0,
                        top: 240.0,
                        column,
                        scrolled,
                    },
                    cx,
                );
            });
            window.draw(cx).clear(cx);
        });
    }

    /// What was asked for since the last look.
    fn heard(&mut self) -> Vec<String> {
        self.cx.run_until_parked();
        std::mem::take(&mut *self.heard.borrow_mut())
    }

    fn typing(&mut self, typed: &str) {
        let view = self.view.clone();
        self.cx.update(|window, cx| {
            let field = view.read(cx).field.clone();
            field.update(cx, |field, cx| field.insert(typed, window, cx));
        });
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
    }

    /// The names of the tiles shown, in their order.
    fn names(&mut self) -> Vec<String> {
        self.read(|skins| {
            let named = |index: &usize| skins.tiles[*index].name.clone();
            skins.shown.iter().map(named).collect()
        })
    }

    fn read<T>(&mut self, read: impl FnOnce(&Skins) -> T) -> T {
        let view = self.view.clone();
        self.cx.update(|_, cx| read(view.read(cx)))
    }

    /// The core put the theme `selected` on, as it does after it is asked to.
    fn put_on(&mut self, selected: usize, yours: Vec<usize>) {
        let view = self.view.clone();
        self.cx.update(|_, cx| {
            view.update(cx, |skins, cx| skins.set(themes(selected, yours), cx));
        });
    }

    fn press(&mut self, at: Point<Pixels>) {
        self.cx
            .simulate_mouse_down(at, MouseButton::Left, gpui::Modifiers::default());
        self.cx
            .simulate_mouse_up(at, MouseButton::Left, gpui::Modifiers::default());
    }

    fn centre(&mut self, target: Target) -> Point<Pixels> {
        self.read(|skins| {
            let head = skins.head();
            match target {
                Target::Tile(slot) => skins.preview(slot).center(),
                Target::Add => head.add.center(),
                Target::Clear => head.clear.center(),
                Target::Chip(chip) => {
                    let (left, wide) = skins.chips.span(chip);
                    point(
                        head.chips.left() + px(left + wide / 2.0),
                        head.chips.center().y,
                    )
                }
                Target::Earlier | Target::Later => head.chips.center(),
            }
        })
    }
}

#[gpui::test]
fn every_theme_shows_first_a_collection_at_a_time_in_turn(cx: &mut TestAppContext) {
    let mut shown = shown(cx);
    let labels = shown.read(|skins| {
        let label = |chip| skins.label(chip).to_owned();
        (0..skins.sets.len()).map(label).collect::<Vec<_>>()
    });
    assert_eq!(labels, ["Yours", "All", "Fantasy", "Cozy", "Colors"]);
    assert_eq!(shown.read(|skins| skins.chip), 1, "All");
    assert_eq!(
        shown.names(),
        [
            "Fantasy 0",
            "Cozy 0",
            "Colors 0",
            "Lake",
            "Fantasy 1",
            "Cozy 1",
            "Colors 1",
            "Fantasy 2",
            "Cozy 2",
            "Fantasy 3"
        ]
    );
    // Four columns of 214 in 900, so ten tiles are three rows under the head.
    let (cols, height) = shown.read(|skins| (skins.grid.cols, skins.grid.height()));
    assert_eq!((cols, height), (4, 106.0 + 3.0 * 174.0));
}

#[gpui::test]
fn a_press_on_a_collection_shows_it_and_a_press_on_a_tile_keeps_it(cx: &mut TestAppContext) {
    let mut shown = shown(cx);
    let cozy = shown.centre(Target::Chip(3));
    shown.press(cozy);
    assert_eq!(shown.names(), ["Cozy 0", "Cozy 1", "Cozy 2"]);
    assert_eq!(shown.heard(), ["resized"], "one row, not three");
    let second = shown.centre(Target::Tile(1));
    shown.press(second);
    assert_eq!(shown.heard(), ["keep cozy-1"]);
    shown.put_on(5, vec![5, 0, 9]);
    assert_eq!(shown.names(), ["Cozy 0", "Cozy 1", "Cozy 2"], "still Cozy");
    shown.press(second);
    assert!(shown.heard().is_empty(), "the one in use is kept already");
    let yours = shown.centre(Target::Chip(0));
    shown.press(yours);
    assert_eq!(shown.names(), ["Cozy 1", "Fantasy 0", "Lake"]);
    let add = shown.centre(Target::Add);
    shown.press(add);
    assert_eq!(shown.heard(), ["picture"]);
}

#[gpui::test]
fn typing_leaves_the_themes_found_and_escape_brings_the_rest_back(cx: &mut TestAppContext) {
    let mut shown = shown(cx);
    let fantasy = shown.centre(Target::Chip(2));
    shown.press(fantasy);
    shown.heard();
    shown.typing("cast");
    assert_eq!(shown.names(), ["Fantasy 0", "Cozy 1"], "among every theme");
    assert_eq!(
        shown.read(|skins| (skins.chip, skins.found())),
        (1, "2".to_owned())
    );
    assert!(shown.heard().is_empty(), "one row, as before");
    shown.typing("le rai");
    assert_eq!(shown.names(), ["Cozy 1"], "each word typed");
    // A collection pressed narrows what was found.
    shown.press(fantasy);
    assert!(shown.names().is_empty());
    assert_eq!(shown.read(|skins| skins.grid.height()), 106.0 + 120.0);
    shown.heard();
    // Return puts on the first found; with none found it does nothing.
    shown.keys("enter");
    assert!(shown.heard().is_empty());
    shown.keys("escape");
    assert_eq!(shown.read(|skins| skins.query.clone()), "");
    assert_eq!(shown.names().len(), 4, "Fantasy again, whole");
    assert_eq!(shown.heard(), ["resized"]);
    shown.typing("lake");
    shown.heard();
    shown.keys("enter");
    assert_eq!(shown.heard(), ["keep mine"]);
    // The cross clears what was typed as Escape does.
    let clear = shown.centre(Target::Clear);
    shown.press(clear);
    assert_eq!(shown.read(|skins| skins.query.clone()), "");
}

#[gpui::test]
fn arrows_try_themes_on_return_keeps_one_and_escape_goes_back(cx: &mut TestAppContext) {
    let mut shown = shown(cx);
    // From Fantasy 0, the first: right is Cozy 0, down from there Cozy 1, a row below.
    shown.keys("right");
    assert_eq!(shown.heard(), ["reveal 0 280", "try cozy-0"]);
    shown.put_on(4, vec![4, 0, 9]);
    shown.keys("down");
    assert_eq!(shown.heard(), ["reveal 174 454", "try cozy-1"]);
    shown.put_on(5, vec![5, 0, 9]);
    shown.keys("up");
    assert_eq!(shown.heard(), ["reveal 0 280", "try cozy-0"]);
    shown.put_on(4, vec![4, 0, 9]);
    shown.keys("up");
    assert!(shown.heard().is_empty(), "the top row stays");
    shown.keys("enter");
    assert_eq!(shown.heard(), ["keep cozy-0"]);
    shown.keys("escape");
    assert!(shown.heard().is_empty(), "kept: nothing to go back to");
    // Tried and not kept, Escape goes back; a second Escape has nothing left to do.
    shown.keys("left");
    assert_eq!(shown.heard(), ["reveal 0 280", "try fantasy-0"]);
    shown.put_on(0, vec![0, 4, 9]);
    shown.keys("escape");
    assert_eq!(shown.heard(), ["back"]);
    shown.keys("escape");
    assert!(shown.heard().is_empty());
    // While something is typed, left and right are the field's and up and down the tiles'.
    shown.typing("co");
    shown.heard();
    assert_eq!(
        shown.names(),
        ["Cozy 0", "Colors 0", "Cozy 1", "Colors 1", "Cozy 2"]
    );
    shown.put_on(0, vec![0, 9]);
    shown.keys("left right");
    assert!(shown.heard().is_empty());
    shown.keys("down");
    assert_eq!(
        shown.heard(),
        ["reveal 0 280", "try cozy-0"],
        "the first found"
    );
    // Escape takes back the last thing done: the theme tried on, and only then the words.
    shown.put_on(4, vec![4, 0, 9]);
    shown.keys("escape");
    assert_eq!(shown.heard(), ["back"]);
    assert_eq!(shown.read(|skins| skins.query.clone()), "co");
    shown.put_on(0, vec![0, 9]);
    shown.keys("escape");
    assert_eq!(shown.read(|skins| skins.query.clone()), "");
}

#[gpui::test]
fn a_theme_tried_on_is_kept_though_typing_hides_it_or_its_screen_goes(cx: &mut TestAppContext) {
    let mut shown = shown(cx);
    let tried = |shown: &mut Shown| {
        let view = shown.view.clone();
        shown
            .cx
            .update(|_, cx| view.update(cx, |skins, _| skins.tried()))
    };
    assert_eq!(tried(&mut shown), None, "nothing tried on");
    // Cozy 0 is tried on, then what is typed finds only Fantasy: Return keeps Cozy 0 still.
    shown.keys("right");
    assert_eq!(shown.heard(), ["reveal 0 280", "try cozy-0"]);
    shown.put_on(4, vec![4, 0, 9]);
    shown.typing("fan");
    shown.heard();
    assert!(shown.names().iter().all(|name| name.starts_with("Fantasy")));
    shown.keys("enter");
    assert_eq!(shown.heard(), ["keep cozy-0"]);
    shown.keys("escape");
    assert_eq!(
        shown.read(|skins| skins.query.clone()),
        "",
        "kept: the words go"
    );

    // The screen that goes while a theme is tried on is told which, once, to keep it.
    shown.keys("down");
    assert_eq!(shown.heard().last().map(String::as_str), Some("try cozy-1"));
    shown.put_on(5, vec![5, 4, 0, 9]);
    assert_eq!(tried(&mut shown).as_deref(), Some("cozy-1"));
    assert_eq!(tried(&mut shown), None, "once");
    shown.keys("escape");
    assert!(shown.heard().is_empty(), "kept: nothing to go back to");
}

#[gpui::test]
fn yours_keeps_its_order_while_themes_are_tried_on_in_it(cx: &mut TestAppContext) {
    let mut shown = shown(cx);
    let yours = shown.centre(Target::Chip(0));
    shown.press(yours);
    assert_eq!(shown.names(), ["Fantasy 0", "Lake"]);
    shown.keys("right");
    assert_eq!(shown.heard(), ["resized", "reveal 0 280", "try mine"]);
    // The core lists the one in use first; the tiles stay where the arrows left them.
    shown.put_on(9, vec![9, 0]);
    assert_eq!(shown.names(), ["Fantasy 0", "Lake"]);
    shown.keys("left");
    assert_eq!(shown.heard(), ["reveal 0 280", "try fantasy-0"]);
    // One the person never used leaves Yours only once another collection has shown.
    shown.put_on(0, vec![0]);
    assert_eq!(shown.names(), ["Fantasy 0", "Lake"]);
    shown.keys("enter");
    assert_eq!(shown.heard(), ["keep fantasy-0"]);
    shown.put_on(0, vec![0]);
    assert_eq!(shown.names(), ["Fantasy 0"]);
}

#[gpui::test]
fn the_head_stays_at_the_column_s_top_and_takes_the_presses_there(cx: &mut TestAppContext) {
    let mut shown = shown(cx);
    assert!(!shown.read(Skins::pinned));
    let frame = shown.read(Skins::frame);
    assert_eq!(
        (frame.top(), frame.bottom()),
        (px(240.0), px(640.0)),
        "from its top to the column's bottom"
    );
    // Scrolled 300: the control's top is 100 above the column's, where the head now is.
    shown.place(300.0);
    assert!(shown.read(Skins::pinned));
    let frame = shown.read(Skins::frame);
    assert_eq!(frame.top(), px(40.0));
    assert_eq!(frame.bottom(), px(240.0 - 300.0 + 106.0 + 3.0 * 174.0));
    let cozy = shown.centre(Target::Chip(3));
    assert_eq!(cozy.y, px(40.0 + 60.0 + 16.0));
    // The tile scrolled under the head is not pressed through it.
    let under = shown.read(|skins| skins.preview(0));
    assert!(under.top() < px(140.0) && under.bottom() > px(140.0));
    assert_eq!(
        shown.read(|skins| skins.target(point(px(150.0), px(95.0)))),
        None
    );
    assert_eq!(
        shown.read(|skins| skins.target(point(px(150.0), px(160.0)))),
        Some(Target::Tile(0))
    );
    shown.press(cozy);
    assert_eq!(
        shown.heard(),
        ["resized", "reveal 0 600"],
        "back to its first row"
    );
    // Typing with the tiles scrolled away brings the first found under the head too.
    shown.typing("cozy");
    assert_eq!(shown.heard(), ["reveal 0 600"]);
}

#[gpui::test]
fn tiles_a_screen_away_are_made_before_they_come_into_view(cx: &mut TestAppContext) {
    let mut shown = shown(cx);
    let read = |shown: &mut Shown| {
        shown.read(|skins| (skins.in_view(), skins.nearby().collect::<Vec<_>>()))
    };
    assert_eq!(read(&mut shown), (0..8, vec![8, 9]));
    // Scrolled past the first row, that one is ready to come back, the nearest tile first.
    shown.place(500.0);
    assert_eq!(read(&mut shown), (4..10, vec![3, 2, 1, 0]));
}

#[test]
fn a_count_is_said_with_its_thousands_apart() {
    assert_eq!(counted(0), "0");
    assert_eq!(counted(200), "200");
    assert_eq!(counted(5_000), "5,000");
    assert_eq!(counted(1_000_000), "1,000,000");
}

#[test]
fn every_theme_in_turn_takes_one_of_each_collection_at_a_time() {
    let groups = [("A", 0..3), ("B", 3..4), ("C", 4..6)].map(|(name, tiles)| (name.into(), tiles));
    assert_eq!(in_turn(&groups), [0, 3, 4, 1, 5, 2]);
    assert!(in_turn(&[]).is_empty());
}
