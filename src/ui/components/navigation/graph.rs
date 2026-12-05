use std::path::{Path, PathBuf};

use gpui::{App, FontWeight, IntoElement, RenderOnce, Window, div, prelude::*, px, rgb};

use crate::locale::Locale;
use crate::ui::events::EventHandler;
use crate::ui::theme::{Palette, Tokens};

/// The open graph's name, with its home-relative path as a tooltip; clicking asks for another.
#[derive(IntoElement)]
pub(super) struct GraphChoice {
    pub graph: Option<PathBuf>,
    pub locale: Locale,
    pub palette: Palette,
    pub on_choose: EventHandler<()>,
}

impl RenderOnce for GraphChoice {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (lang, p) = (self.locale, self.palette);
        let path = self.graph.as_deref().map_or_else(
            || lang.text("no-graph"),
            |root| {
                let home = directories::BaseDirs::new();
                home.as_ref()
                    .and_then(|base| root.strip_prefix(base.home_dir()).ok())
                    .map_or_else(
                        || root.display().to_string(),
                        |path| Path::new("~").join(path).display().to_string(),
                    )
            },
        );
        let name = self.graph.as_deref().and_then(Path::file_name).map_or_else(
            || lang.text("no-graph"),
            |name| name.to_string_lossy().into_owned(),
        );
        div()
            .id("open-graph")
            .debug_selector(|| "open-graph".into())
            .mb_1()
            .px(Tokens::SPACE_10)
            .h(px(28.))
            .rounded(Tokens::RADIUS_MD)
            .hover(move |el| el.bg(rgb(p.hover)))
            .flex()
            .items_center()
            .gap_2()
            .text_size(Tokens::TEXT_BODY_MEDIUM)
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(p.ink))
            .cursor_pointer()
            .child(div().flex_1().min_w_0().truncate().child(name))
            .child("▾")
            .tooltip(move |window, cx| {
                gpui_component::tooltip::Tooltip::new(path.clone()).build(window, cx)
            })
            .on_click(self.on_choose.listener(()))
    }
}
