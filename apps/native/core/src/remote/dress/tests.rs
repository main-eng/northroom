use super::*;

fn settings(folder: &Path, skin: &str) -> Settings {
    let mut settings = Settings::open(&folder.join("settings.json"));
    if !skin.is_empty() {
        assert!(settings.choose_skin(skin));
    }
    settings
}

/// Measures what `settings` shows without the app that would hear of it.
fn read(settings: &Settings) {
    for path in unread(settings) {
        let small = smaller(decoded(&path).expect("a picture"), MEASURED_AT);
        let reading = crate::skin::picture::read(&as_measured(&small)).expect("a reading");
        crate::skin::keep_reading(&path, reading);
    }
}

/// The window draws a depth of a thousand pixels or so, however many a theme's has.
#[test]
fn a_depth_goes_no_larger_than_it_is_drawn() {
    let folder = tempfile::tempdir().expect("a folder");
    let path = folder.path().join("depth.png");
    let (width, height) = (6000, 40);
    let grey = vec![255; width as usize * height as usize * 4];
    let png = crate::deck::picture::encode_png(width, height, &grey);
    std::fs::write(&path, png).expect("written");
    let mut shelf = Shelf::default();
    let name = shelf.depth(&path).expect("a depth");
    let made = shelf.now.iter().find(|art| art.name == name);
    let made = made.and_then(|art| art.made.clone()).expect("made");
    let read = crate::model::picture::decode(&made).expect("a picture");
    assert!(
        read.width <= 2 * crate::scene::DEPTH_DETAIL,
        "{}",
        read.width
    );
}

#[test]
fn a_phone_dresses_in_the_theme_in_use_in_both_modes() {
    let folder = tempfile::tempdir().expect("folder");
    let settings = settings(folder.path(), "ronin");
    read(&settings);
    let mut art = Shelf::default();
    let looks = looks_of(&settings, &mut art).expect("looks");
    assert_eq!((looks.mode, looks.moves), (None, true));
    let [light, dark] =
        [&looks.light, &looks.dark].map(|look| look.dress.as_ref().expect("dressed"));
    let [day, night] = [light, dark].map(|dress| dress.picture.as_ref().expect("a painting"));
    assert_ne!(day.picture, night.picture);
    assert_eq!(day.depth, night.depth, "one depth, sent once");
    assert!(light.heading.is_some());
    for (dress, look, text) in [(light, &looks.light, "#2"), (dark, &looks.dark, "#f")] {
        assert_eq!(
            dress.colors["background"][7..],
            *"00",
            "the glass is the page's ground"
        );
        assert_eq!(dress.colors["card"][..7], dress.colors["foreground"][..7]);
        assert!(dress.colors["foreground"].starts_with(text));
        assert_eq!(dress.colors["primary"], format!("{}ff", look.accent));
        let scene = &dress.picture.as_ref().expect("a painting").scene;
        assert_eq!(scene[21], 3.0, "petals fall");
        // The glass is as thick as the ground says.
        let thick = u8::from_str_radix(&dress.colors["ground"][7..], 16).expect("hex");
        assert!((1..255).contains(&thick));
        assert!((scene[74] - f32::from(thick) / 255.0).abs() < 0.01);
    }
    let wanted = [
        Some(&day.picture),
        day.depth.as_ref(),
        Some(&night.picture),
        light.heading.as_ref(),
        looks.shader.as_ref(),
    ];
    for name in wanted {
        let name = name.expect("named");
        let held = art.now.iter().find(|art| art.name == *name).expect("held");
        assert_eq!(held.piece(0, 4).expect("a piece").bytes.len(), 4, "{name}");
    }
    assert_eq!(art.now.len(), wanted.len());
    // Nothing is read again while the files are as they were.
    let mut again = Shelf {
        before: art.now.clone(),
        now: Vec::new(),
    };
    assert_eq!(looks_of(&settings, &mut again), Some(looks));
}

#[test]
fn a_theme_without_a_painting_gives_grounds_of_its_own() {
    let folder = tempfile::tempdir().expect("folder");
    let looks = looks_of(&settings(folder.path(), ""), &mut Shelf::default()).expect("looks");
    let dress = looks.dark.dress.expect("dressed");
    assert!(dress.picture.is_none() && looks.shader.is_none());
    for name in ["background", "card", "ground"] {
        assert_eq!(dress.colors[name][7..], *"ff", "{name}");
    }
}

#[test]
fn a_phone_keeps_to_the_mode_the_person_chose_here() {
    let folder = tempfile::tempdir().expect("folder");
    let mut settings = settings(folder.path(), "");
    assert_eq!(held(&settings), None);
    settings.choose(Choice::Dark);
    assert_eq!(held(&settings), Some("dark"));
    settings.choose(Choice::Light);
    assert_eq!(held(&settings), Some("light"));
}

#[test]
fn a_picture_painted_over_is_another_and_the_old_one_is_no_longer_sent() {
    let folder = tempfile::tempdir().expect("folder");
    let file = folder.path().join("day.png");
    std::fs::write(&file, b"morning").expect("written");
    let mut art = Shelf::default();
    let morning = art.file(&file).expect("a name");
    assert_eq!(art.now[0].piece(0, 100).expect("bytes").bytes, b"morning");
    std::fs::write(&file, b"an afternoon").expect("written");
    assert!(art.now[0].piece(0, 100).is_none());
    assert_ne!(art.file(&file), Some(morning));
}
