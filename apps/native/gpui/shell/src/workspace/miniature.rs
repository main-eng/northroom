//! The window handed to the themes' tiles, each of which shows it in its own theme
//! (`kit::miniature`).

use super::Workspace;
use gpui::{App, Bounds, Context, Pixels, Window};
use kit::hosted::Picture;

/// The live pages of the window, each with where it stands.
type Pages = Vec<(Bounds<Pixels>, Picture)>;

/// The longest a live page's picture is waited for.
#[cfg(all(target_os = "macos", feature = "pictures"))]
const PAGE_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

impl Workspace {
    /// Has the tiles show the window as it was last drawn. Call as settings open, before they
    /// cover it.
    pub(super) fn take_miniature(&self, window: &mut Window, cx: &Context<Self>) {
        if let Some(taken) = kit::miniature::take(window) {
            taken.show(self.live_pages(window, cx), cx);
        }
    }

    /// The pictures of the live pages in sight. They are asked for now, while the pages show, and
    /// come once WebKit has them.
    #[cfg(all(target_os = "macos", feature = "pictures"))]
    fn live_pages(&self, window: &Window, cx: &App) -> impl Future<Output = Pages> + use<> {
        use crate::screens::{html, web};
        use futures::future::{Either, FutureExt, join_all, select};

        let opened = self.opened.as_ref().map(|opened| opened.screen.view());
        let file = opened.clone().and_then(|view| view.downcast().ok());
        let mut asked: Vec<_> = (self.widgets.read(cx).visible_pages().cloned())
            .chain(file)
            .filter_map(|page| html::viewport(&page, window, cx))
            .map(|(page, stands)| (stands, page.snapshot()))
            .collect();
        let site = opened.and_then(|view| view.downcast().ok());
        let site = site.and_then(|page| web::viewport_of(&page, cx));
        asked.extend(site.map(|(page, stands)| (stands, page.snapshot())));
        let deadline = cx.background_executor().timer(PAGE_WAIT).shared();
        let pictures = asked.into_iter().map(move |(stands, picture)| {
            let deadline = deadline.clone();
            async move {
                match select(picture, deadline).await {
                    Either::Left((picture, _)) => Some((stands, hosted(&picture?))),
                    Either::Right(_) => None,
                }
            }
        });
        async move { join_all(pictures).await.into_iter().flatten().collect() }
    }

    /// Elsewhere a page is drawn by GPUI as the rest of the window is.
    #[cfg(not(all(target_os = "macos", feature = "pictures")))]
    fn live_pages(&self, _: &Window, _: &App) -> impl Future<Output = Pages> + use<> {
        std::future::ready(Vec::new())
    }
}

/// A live page's picture as what a hosted view shows.
#[cfg(all(target_os = "macos", feature = "pictures"))]
pub(crate) fn hosted(page: &webhost::Picture) -> Picture {
    let mut rgb = Vec::with_capacity(page.rgba.len() / 4 * 3);
    let mut alpha = Vec::with_capacity(page.rgba.len() / 4);
    for &[r, g, b, a] in page.rgba.as_chunks::<4>().0 {
        rgb.extend([r, g, b]);
        alpha.push(a);
    }
    Picture {
        width: page.width,
        height: page.height,
        rgb,
        alpha: Some(alpha),
    }
}
