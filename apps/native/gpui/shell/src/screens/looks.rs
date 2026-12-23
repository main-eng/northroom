//! Pictures of a widget for the agent that makes it (`northroom_core::sessions::tools`): its page
//! is run in a web view of its own, never on screen, at some of the sizes a widget can have,
//! with the skin's colours as a pin has them (`widgets::skin_script`).

use futures::future::{Either, select};
use gpui::{App, AsyncApp};
use kit::theme::Token;
use northroom_core::sessions::tools::{self, Look, SEEN_AT, Seen};
use northroom_core::window::widgets::Background;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;
use webhost::{HtmlPage, Picture};

/// The longest a page has to load, and to draw at one size.
const LOADS: Duration = Duration::from_secs(10);
const DRAWS: Duration = Duration::from_secs(2);
/// How long a page is left once it loaded, for what it reads from its files and database.
const READS: Duration = Duration::from_millis(400);
/// How long it is left at each size, to draw itself again for it.
const SETTLES: Duration = Duration::from_millis(150);

/// How much of the page is out of sight, below its foot and past its side.
const MEASURE: &str = "(() => { const all = [document.documentElement, document.body].filter(Boolean);\
    const over = (long, seen) => Math.max(0, ...all.map((e) => Math.ceil(e[long]) - seen));\
    return JSON.stringify([over('scrollHeight', innerHeight), over('scrollWidth', innerWidth)]) })()";

/// Draws each widget an agent asked to see since this last ran, and answers with the pictures.
pub fn draw(cx: &mut App) {
    for look in tools::take_looks() {
        cx.spawn(async move |cx| {
            let drew = drawn(&look, cx).await;
            look.answer(drew);
        })
        .detach();
    }
}

async fn drawn(look: &Look, cx: &mut AsyncApp) -> Result<(Vec<Seen>, Vec<String>), String> {
    let page = Rc::new(HtmlPage::unseen(&look.path));
    let glass = kit::scene::live();
    page.set_clear(glass || matches!(look.background, Background::Own(_)));
    let [_, (width, height, _), _] = SEEN_AT;
    page.resize(f64::from(width), f64::from(height));
    load(&page, cx).await?;
    asked(&page, &super::widgets::skin_script(&look.background), cx).await?;
    cx.background_executor().timer(READS).await;
    let mut seen = Vec::new();
    for (width, height, when) in SEEN_AT {
        page.resize(f64::from(width), f64::from(height));
        within(DRAWS, page.first_paint(0.0), cx).await;
        cx.background_executor().timer(SETTLES).await;
        let measured = asked(&page, MEASURE, cx).await?.unwrap_or_default();
        let (below, beside): (u32, u32) = serde_json::from_str(&measured).unwrap_or_default();
        let picture = within(DRAWS, page.snapshot(), cx).await.flatten();
        let picture = picture.ok_or("The page did not draw in time.")?;
        let png = webhost::host::png(&grounded(picture, &look.background));
        seen.push(Seen {
            width,
            height,
            when,
            below,
            beside,
            png: png.ok_or("The picture could not be written.")?,
        });
    }
    let mut errors = page.log().page_errors();
    let blocked = page.log().blocked().into_iter();
    errors
        .extend(blocked.map(|address| format!("{address} was not loaded: a page has no network")));
    let missing = page.log().missing().into_iter();
    errors.extend(missing.map(|file| format!("{file} was not found beside the page")));
    Ok((seen, errors))
}

/// What `script` comes to in `page`. One of the page's own that never ends holds this one up too.
async fn asked(page: &HtmlPage, script: &str, cx: &AsyncApp) -> Result<Option<String>, String> {
    let answer = within(DRAWS, page.evaluate(script), cx).await;
    answer.ok_or("A script of the page's keeps it busy, so it can't be drawn.")?
}

/// Loads `page`, or says why it did not.
async fn load(page: &Rc<HtmlPage>, cx: &AsyncApp) -> Result<(), String> {
    let (resolver, loaded) = webhost::run::promise();
    let resolver = RefCell::new(Some(resolver));
    page.on_loaded(move |failure| {
        if let Some(resolver) = resolver.borrow_mut().take() {
            resolver.resolve(failure.map(|error| error.to_string()));
        }
    });
    page.start().await;
    match within(LOADS, loaded, cx).await {
        Some(None) => Ok(()),
        Some(Some(why)) => Err(format!("The page did not load: {why}")),
        None => Err("The page took too long to load.".to_owned()),
    }
}

/// What `work` comes to, unless it takes longer than `most`.
async fn within<T>(most: Duration, work: impl Future<Output = T>, cx: &AsyncApp) -> Option<T> {
    let deadline = cx.background_executor().timer(most);
    match select(Box::pin(work), Box::pin(deadline)).await {
        Either::Left((done, _)) => Some(done),
        Either::Right(_) => None,
    }
}

/// `picture` over what stands in for the glass a page is clear on, or for Home itself where it
/// has no glass.
fn grounded(mut picture: Picture, background: &Background) -> Picture {
    let ground = kit::theme::stated(match background {
        Background::Clear | Background::Own(_) => Token::Ground,
        Background::Theme | Background::Glass | Background::Solid => Token::Panel,
    });
    let ground = [ground.r, ground.g, ground.b].map(|part| part * 255.0);
    for pixel in picture.rgba.as_chunks_mut::<4>().0 {
        let clear = 1.0 - f32::from(pixel[3]) / 255.0;
        for (part, under) in pixel.iter_mut().zip(ground) {
            *part = (f32::from(*part) + under * clear).round().min(255.0) as u8;
        }
        pixel[3] = 255;
    }
    picture
}
