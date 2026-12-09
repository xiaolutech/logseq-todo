//! Block text: a fenced code block is code, not inline Markdown.
//!
//! The inline renderer reads a single backtick as an inline code span, so a fence handed to it
//! loses its delimiters and pairs the backticks of a template literal with the next one. These
//! tests pin what a block shows: the fence's body verbatim on its own surface, its prose around
//! it still rendered as Markdown, and a fence inside a directive body still drawn as code.

use gpui::{Context, IntoElement as _, Render, Window, div, point, prelude::*, px, size};

use super::*;
use crate::ui::components::task::{BlockText, Piece, pieces};
use crate::ui::theme::Palette;

/// The answer the bug report showed: a template literal and emphasis markers inside a fence, and
/// a URL that the inline parser would otherwise shorten into a link.
const ANSWER: &str = concat!(
    "```js\n",
    "// don't *touch* this\n",
    "const name = `Ada`;\n",
    "const docs = \"https://example.com/a\";\n",
    "```\n",
);

/// The answer's code, without the fence's delimiters or its closing line break.
const ANSWER_BODY: &str =
    "// don't *touch* this\nconst name = `Ada`;\nconst docs = \"https://example.com/a\";";

/// What a block text shows, in order, as `BlockText` decides it.
fn pieces_of(text: &str) -> Vec<Piece<'_>> {
    pieces(text, Palette::new(false))
}

/// Renders one `BlockText` in a window of its own and returns that window.
fn draw_block(cx: &mut gpui::TestAppContext, text: &'static str) -> gpui::VisualTestContext {
    struct BlockHost {
        text: &'static str,
    }

    impl Render for BlockHost {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().w(px(720.)).p(px(16.)).child(BlockText::new(
                "block-text-test",
                self.text,
                Locale::resolve(None),
                Palette::new(false),
            ))
        }
    }

    cx.update(gpui_component::init);
    let (view, mut window) = window_view(cx, |_, _| BlockHost { text });
    window.draw(point(px(0.), px(0.)), size(px(800.), px(600.)), |_, _| {
        view.clone().into_element()
    });
    window
}

#[test]
fn a_fenced_answer_keeps_its_backticks_and_emphasis_marker_verbatim() {
    let shown = pieces_of(ANSWER);
    assert_eq!(shown.len(), 1, "a fence is one piece");
    assert!(shown[0].is_code(), "the fence is code, not prose");
    assert_eq!(
        shown[0].text(),
        ANSWER_BODY,
        "the body is shown as written: backticks, `*`, and the URL keep their characters"
    );
}

#[test]
fn prose_around_a_fence_still_gets_its_inline_markdown() {
    let text = "**Bold lead**\n```js\nconst name = `Ada`;\n```\nAfter *it*.";
    let shown = pieces_of(text);
    assert_eq!(shown.len(), 3, "prose, code, prose");
    assert!(!shown[0].is_code());
    assert_eq!(
        shown[0].text(),
        "Bold lead",
        "the prose before the fence keeps its Markdown"
    );
    assert!(shown[1].is_code());
    assert_eq!(shown[1].text(), "const name = `Ada`;");
    assert_eq!(
        shown[2].text(),
        "After it.",
        "the prose after the fence keeps its Markdown"
    );
}

#[test]
fn an_unclosed_fence_keeps_its_remaining_text() {
    let text = "Before\n```js\nlet a = 1;\n**not bold** and `kept`\n";
    let shown = pieces_of(text);
    assert_eq!(shown.len(), 2, "prose then an open fence");
    assert_eq!(shown[0].text(), "Before");
    assert!(shown[1].is_code());
    assert_eq!(
        shown[1].text(),
        "let a = 1;\n**not bold** and `kept`",
        "every remaining character stays, and none of it is inline Markdown"
    );
}

#[gpui::test]
fn a_fence_draws_on_a_code_surface_that_keeps_its_lines(cx: &mut gpui::TestAppContext) {
    let mut one = draw_block(cx, "```\nconst name = `Ada`;\n```\n");
    let one_line = one
        .debug_bounds("block-code")
        .expect("a fence draws a code surface")
        .size
        .height;

    let mut many = draw_block(cx, "```js\n1\n2\n3\n4\n5\n```\n");
    let five_lines = many
        .debug_bounds("block-code")
        .expect("a fence draws a code surface")
        .size
        .height;

    assert!(
        five_lines > one_line,
        "the code surface keeps the body's line breaks: one line {one_line:?}, five {five_lines:?}"
    );
}

#[gpui::test]
fn directives_outside_a_fence_still_render_and_a_fence_hides_one_inside_it(
    cx: &mut gpui::TestAppContext,
) {
    let mut window = draw_block(
        cx,
        "#+BEGIN_TIP\nRead the fence:\n```js\nlet a = `b`;\n```\n#+END_TIP",
    );
    assert!(
        window.debug_bounds("directive-tip").is_some(),
        "a directive outside a fence is still a directive"
    );
    assert!(
        window.debug_bounds("block-code").is_some(),
        "a fence inside a directive body is still code"
    );

    let mut window = draw_block(
        cx,
        "#+BEGIN_TIP\nA tip\n#+END_TIP\n```js\nlet a = `b`;\n```\n",
    );
    assert!(
        window.debug_bounds("directive-tip").is_some(),
        "a directive next to a fence still renders"
    );
    assert!(
        window.debug_bounds("block-code").is_some(),
        "the fence after the directive is still code"
    );

    let mut window = draw_block(cx, "```\n#+BEGIN_TIP\nnot a tip\n#+END_TIP\n```\n");
    assert!(
        window.debug_bounds("directive-tip").is_none(),
        "directive text inside a fence is literal code"
    );
    assert!(
        window.debug_bounds("block-code").is_some(),
        "the fence is still drawn as code"
    );
}
