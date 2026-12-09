use std::collections::VecDeque;

use chrono::NaiveDate;
use gpui::{
    Context, ElementId, FocusHandle, FontWeight, KeyDownEvent, Role, Window, div, prelude::*, px,
    rgb,
};
use gpui_component::{
    Disableable as _, Sizable as _,
    button::{Button, ButtonVariants as _},
};
use jiff::{Timestamp, ZonedDateTime, tz::TimeZone};
use logseq_todo::tasks::{Card, CardDeck};

use super::components::task::BlockText;
use super::{Surface, TodoApp, command::Command};
use crate::locale::Locale;
use crate::ui::theme::{Palette, Tokens, mixed_color};
use crate::ui::widgets::glyph;

const RATINGS: [(u8, &str, &str); 3] = [
    (1, "F", "cards-forgotten"),
    (3, "T", "cards-hesitated"),
    (5, "R", "cards-remembered"),
];

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Tab {
    #[default]
    Due,
    New,
    All,
}

impl Tab {
    fn label(self) -> &'static str {
        match self {
            Self::Due => "cards-due",
            Self::New => "cards-new",
            Self::All => "cards-all",
        }
    }

    fn includes(self, card: &Card, now: Timestamp) -> bool {
        match self {
            Self::Due => card.state().is_due_at(now),
            Self::New => card.state().repeats() == 0,
            Self::All => true,
        }
    }
}

struct Review {
    queue: VecDeque<Card>,
    total: usize,
    revealed: bool,
    saving: bool,
    /// One focus handle per grade, in [`RATINGS`] order. They are made with the review so a tab
    /// stop keeps its identity across redraws, which is what lets Tab walk F → T → R.
    grade_focus: [FocusHandle; RATINGS.len()],
    /// The two controls a graded card leaves behind, kept with the review so a save can hand the
    /// keyboard to one of them.
    answer_focus: FocusHandle,
    back_focus: FocusHandle,
}

/// Where the keyboard goes once a grade has been saved and its tile is gone from the page.
#[derive(Clone, Copy)]
enum Landing {
    /// The next card's "Show answer", so `s` still reveals it without reaching for the page.
    Answer,
    /// "Back to cards", when the save ended the queue.
    Back,
}

#[derive(Default)]
pub(super) struct Cards {
    deck: CardDeck,
    loaded: bool,
    tab: Tab,
    review: Option<Review>,
    /// Set by a successful save and taken by the next frame, which is the only place with a
    /// window to move focus in.
    landing: Option<Landing>,
    error: Option<String>,
}

impl Cards {
    fn current(&self) -> Option<&Card> {
        self.review.as_ref()?.queue.front()
    }
}

impl TodoApp {
    pub(super) fn card_time(&self) -> ZonedDateTime {
        let now = (self.clock)();
        Timestamp::new(now.timestamp(), now.timestamp_subsec_nanos() as i32)
            .unwrap_or(Timestamp::MIN)
            .to_zoned_datetime(TimeZone::system())
    }

    pub(super) fn toggle_cards(&mut self, cx: &mut Context<Self>) {
        let enabled = !self.config.cards_enabled;
        self.save_config(|config| config.cards_enabled = enabled, "error-save-cards");
        if enabled {
            self.enqueue(Command::LoadCards, cx);
        } else {
            self.cards = Cards::default();
        }
        cx.notify();
    }

    fn open_cards(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.surface != Some(Surface::Cards) {
            self.cards.review = None;
            self.show_surface(Surface::Cards, window, cx);
            self.enqueue(Command::LoadCards, cx);
        }
    }

    pub(super) fn cards_loaded(
        &mut self,
        reviewed: Option<anyhow::Result<()>>,
        deck: anyhow::Result<CardDeck>,
    ) {
        let mut review_failed = false;
        let did_review = reviewed.is_some();
        let mut reviewed_page = None;
        if let Some(result) = reviewed {
            let saved = result.is_ok();
            if let Some(review) = self.cards.review.as_mut() {
                review.saving = false;
                if saved {
                    reviewed_page = review.queue.pop_front().map(|card| card.page);
                    review.revealed = false;
                }
            }
            if let Err(error) = result {
                self.cards.error = Some(self.locale.error("error-review-card", error));
                review_failed = true;
            }
            // The graded tile is gone from the page, so the keyboard would fall back to the
            // window root and the surface's own shortcuts would stop answering. Hand focus to a
            // control that stays: the next answer's button, or Back when the queue is empty. A
            // save that failed leaves the tile in place, so focus must not move.
            if saved && let Some(review) = self.cards.review.as_ref() {
                self.cards.landing = Some(if review.queue.is_empty() {
                    Landing::Back
                } else {
                    Landing::Answer
                });
            }
        }
        self.cards.loaded = true;
        match deck {
            Ok(deck) => {
                if let Some(page) = reviewed_page
                    && let Some(review) = self.cards.review.as_mut()
                {
                    for card in review.queue.iter_mut().filter(|card| card.page == page) {
                        if let Some(updated) = deck.cards.iter().find(|updated| {
                            updated.page == card.page
                                && updated.path == card.path
                                && updated.front == card.front
                                && updated.answer == card.answer
                                && updated.breadcrumb == card.breadcrumb
                                && updated.state() == card.state()
                        }) {
                            card.version = updated.version.clone();
                        }
                    }
                }
                self.cards.deck = deck;
                if !review_failed && !did_review {
                    self.cards.error = None;
                }
            }
            Err(error) if !review_failed => {
                self.cards.error = Some(self.locale.error("error-load-cards", error));
            }
            Err(_) => {}
        }
    }

    fn start_cards(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.card_time().timestamp();
        let queue: VecDeque<_> = self
            .cards
            .deck
            .cards
            .iter()
            .filter(|card| Tab::Due.includes(card, now))
            .cloned()
            .collect();
        if !queue.is_empty() {
            let answer_focus = cx.focus_handle().tab_stop(true);
            self.cards.review = Some(Review {
                total: queue.len(),
                queue,
                revealed: false,
                saving: false,
                grade_focus: std::array::from_fn(|_| cx.focus_handle().tab_stop(true)),
                answer_focus: answer_focus.clone(),
                back_focus: cx.focus_handle().tab_stop(true),
            });
            // The button that started the review leaves the page with it. Hand the keyboard to
            // the review's own first decision, or a reader who got here with Enter would be left
            // on a control that no longer exists.
            answer_focus.focus(window, cx);
        }
        cx.notify();
    }

    fn reveal_card(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(review) = self.cards.review.as_mut() else {
            return;
        };
        if review.revealed {
            return;
        }
        review.revealed = true;
        // The button that revealed the answer is the one the reader was on, and it leaves the page
        // with the answer. Focus moves to the page's next decision, which also keeps the surface's
        // own shortcuts answering: a window whose focused element is gone dispatches past them.
        let first = review.grade_focus[0].clone();
        first.focus(window, cx);
        cx.notify();
    }

    fn rate_card(&mut self, score: u8, cx: &mut Context<Self>) {
        let Some(card) = self.cards.current().cloned() else {
            return;
        };
        let Some(review) = self.cards.review.as_mut() else {
            return;
        };
        if !review.revealed || review.saving {
            return;
        }
        review.saving = true;
        self.cards.error = None;
        if !self.enqueue(Command::ReviewCard { card, score }, cx)
            && let Some(review) = self.cards.review.as_mut()
        {
            review.saving = false;
        }
    }

    pub(super) fn card_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(review) = &self.cards.review else {
            return false;
        };
        let modifiers = event.keystroke.modifiers;
        if modifiers.control || modifiers.alt || modifiers.platform {
            return false;
        }
        if review.queue.is_empty() || review.saving || event.is_held {
            return false;
        }
        match event.keystroke.key.as_str() {
            "s" if !review.revealed => self.reveal_card(window, cx),
            key if review.revealed => {
                let Some((score, _, _)) = RATINGS
                    .iter()
                    .find(|(_, shortcut, _)| shortcut.eq_ignore_ascii_case(key))
                else {
                    return false;
                };
                self.rate_card(*score, cx);
            }
            _ => return false,
        }
        true
    }

    pub(super) fn cards_sidebar_item(
        &self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let active = self.surface == Some(Surface::Cards);
        let now = self.card_time().timestamp();
        let due = self
            .cards
            .deck
            .cards
            .iter()
            .filter(|card| Tab::Due.includes(card, now))
            .count();
        div()
            .id("nav-cards")
            .debug_selector(|| "nav-cards".into())
            .h(px(28.))
            .flex()
            .items_center()
            .gap(Tokens::SPACE_8)
            .px(Tokens::SPACE_10)
            .rounded(Tokens::RADIUS_MD)
            .cursor_pointer()
            .when(active, |el| {
                el.bg(rgb(p.selected)).text_color(rgb(p.blue_ink))
            })
            .hover(move |el| {
                el.bg(rgb(if active {
                    p.selected
                } else {
                    mixed_color(p.rail, p.ink, 0.06)
                }))
            })
            .on_click(cx.listener(|app, _, window, cx| app.open_cards(window, cx)))
            .child(glyph(
                "icons/archive.svg",
                16.,
                if active { p.blue_ink } else { p.muted },
            ))
            .child(div().flex_1().child(self.locale.text("cards")))
            .child(div().text_color(rgb(p.muted)).child(due.to_string()))
    }

    pub(super) fn cards_page(
        &mut self,
        p: Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        // A grade that saved has left the page with the focus it held, and a window whose focus
        // is gone dispatches to the outer root, past this surface's key listener. This frame is
        // the first one with a window, so it hands the keyboard to a control that stays.
        if let Some(landing) = self.cards.landing.take() {
            let focus = self.cards.review.as_ref().map(|review| match landing {
                Landing::Answer => review.answer_focus.clone(),
                Landing::Back => review.back_focus.clone(),
            });
            if let Some(focus) = focus {
                focus.focus(window, cx);
            }
        }
        let lang = self.locale;
        let now = self.card_time();
        let mut body = div().flex().flex_col().gap_3();
        if let Some(error) = &self.cards.error {
            body = body.child(div().text_color(rgb(p.red)).child(error.clone()));
        }
        if let Some(review) = &self.cards.review {
            body = body.child(self.review_page(review, &now, p, window, cx));
        } else {
            let deck = &self.cards.deck.cards;
            let due = deck
                .iter()
                .any(|card| Tab::Due.includes(card, now.timestamp()));
            let mut tabs = div().flex().gap_2().items_center();
            for tab in [Tab::Due, Tab::New, Tab::All] {
                tabs = tabs.child(
                    Button::new(tab.label())
                        .small()
                        .when(self.cards.tab == tab, |button| button.primary())
                        .when(self.cards.tab != tab, |button| button.ghost())
                        .label(lang.text(tab.label()))
                        .on_click(cx.listener(move |app, _, _, cx| {
                            app.cards.tab = tab;
                            cx.notify();
                        })),
                );
            }
            body = body.child(
                tabs.child(div().flex_1()).child(
                    Button::new("cards-start")
                        .small()
                        .primary()
                        .disabled(!due)
                        .label(lang.text("cards-start"))
                        .on_click(cx.listener(|app, _, window, cx| app.start_cards(window, cx))),
                ),
            );
            let mut rows = deck
                .iter()
                .filter(|card| self.cards.tab.includes(card, now.timestamp()))
                .peekable();
            if rows.peek().is_none() {
                let message = if self.root.is_none() {
                    "cards-no-graph"
                } else if !self.cards.loaded {
                    "cards-loading"
                } else {
                    match self.cards.tab {
                        Tab::Due => "cards-no-due",
                        Tab::New => "cards-no-new",
                        Tab::All => "cards-empty",
                    }
                };
                body = body.child(div().text_color(rgb(p.muted)).child(lang.text(message)));
            } else {
                body = body.child(
                    div()
                        .border_1()
                        .border_color(rgb(p.line))
                        .rounded(Tokens::RADIUS_XL)
                        .children(rows.map(|card| {
                            // Every element a row draws is named after the card, so two rows that
                            // share a page or a parent still keep their accessibility nodes
                            // apart, and the row's own id scopes its subtree.
                            let name = card_name(card);
                            let row = name.clone();
                            div()
                                .id(ElementId::Name(row.clone().into()))
                                .debug_selector(move || row.clone())
                                .flex()
                                .flex_col()
                                .px_3()
                                .py_2()
                                .border_b_1()
                                .border_color(rgb(p.line))
                                .child(
                                    div().font_weight(FontWeight::MEDIUM).child(
                                        BlockText::new(
                                            format!("{name}-front"),
                                            &card.front,
                                            lang,
                                            p,
                                        )
                                        .clamped(),
                                    ),
                                )
                                .child(
                                    div()
                                        .text_size(Tokens::TEXT_SMALL)
                                        .text_color(rgb(p.muted))
                                        .child(source(card, &name, lang, p, p.muted)),
                                )
                        })),
                );
            }
        }
        div()
            .id("cards-page")
            .debug_selector(|| "cards-page".into())
            .size_full()
            .overflow_y_scroll()
            .bg(rgb(p.canvas))
            .child(
                div().w_full().flex().justify_center().child(
                    div()
                        .w_full()
                        .max_w(Tokens::LIST_COLUMN_WIDTH)
                        .px_6()
                        .py_4()
                        .flex()
                        .flex_col()
                        .gap_4()
                        .child(
                            div()
                                .text_size(Tokens::TEXT_VIEW_HEADING)
                                .font_weight(FontWeight::BOLD)
                                .child(lang.text("cards")),
                        )
                        .child(body),
                ),
            )
    }

    fn review_page(
        &self,
        review: &Review,
        now: &ZonedDateTime,
        p: Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let lang = self.locale;
        let back = Button::new("cards-back")
            .small()
            .ghost()
            .track_focus(&review.back_focus)
            .disabled(review.saving)
            .label(lang.text("cards-back"))
            .on_click(cx.listener(|app, _, window, cx| {
                app.cards.review = None;
                // The review's controls leave with it, taking the focus with them. The page's own
                // handle is the neutral place the app already returns to, and it keeps the
                // surface's shortcuts answering.
                app.focus.focus(window, cx);
                cx.notify();
            }));
        let mut page = div().flex().flex_col().items_start().gap_3().child(back);
        if review.queue.is_empty() {
            return page
                .child(
                    div()
                        .font_weight(FontWeight::BOLD)
                        .child(lang.text("cards-done")),
                )
                .child(lang.variable("cards-reviewed", "count", review.total.to_string()));
        }
        let Some(card) = self.cards.current() else {
            return page.child(lang.text("cards-changed"));
        };
        let progress = format!("{}/{}", review.total - review.queue.len() + 1, review.total);
        page = page.child(div().text_color(rgb(p.muted)).child(lang.variable(
            "cards-progress",
            "progress",
            progress,
        )));
        let panel = div()
            .w_full()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .border_1()
            .border_color(rgb(p.line))
            .rounded(Tokens::RADIUS_XL)
            .child(
                div()
                    .text_size(Tokens::TEXT_SMALL)
                    .text_color(rgb(p.muted))
                    .child(source(card, &card_name(card), lang, p, p.muted)),
            )
            .child(
                div()
                    .text_lg()
                    .line_height(px(28.))
                    .font_weight(FontWeight::BOLD)
                    .child(BlockText::new("cards-front", &card.front, lang, p)),
            );
        if !review.revealed {
            return page.child(panel).child(
                Button::new("cards-show-answer")
                    .primary()
                    .track_focus(&review.answer_focus)
                    .label(lang.text("cards-show-answer"))
                    .on_click(cx.listener(|app, _, window, cx| app.reveal_card(window, cx))),
            );
        }
        let answer =
            div()
                .border_t_1()
                .border_color(rgb(p.line))
                .pt_2()
                .when(card.answer.is_empty(), |el| {
                    el.child(lang.text("cards-no-answer"))
                })
                .children(
                    card.answer
                        .iter()
                        .enumerate()
                        .map(|(index, (depth, text))| {
                            div().pl(px(*depth as f32 * 16.)).py_1().min_w_0().child(
                                BlockText::new(format!("cards-answer-{index}"), text, lang, p),
                            )
                        }),
                );
        // The three grades are the page's one decision: equal tiles, each carrying the date its
        // own answer buys, so a reader compares outcomes rather than reading a caption under a
        // button. The keycap keeps the F/T/R shortcuts visible without smuggling them into the
        // label.
        let mut ratings = div().flex().w_full().gap(Tokens::SPACE_8);
        for (index, &(score, key, label)) in RATINGS.iter().enumerate() {
            let next = self.cards.deck.preview(card, score, now).and_then(|next| {
                let next = next.to_zoned_datetime(now.time_zone().clone());
                NaiveDate::from_ymd_opt(
                    i32::from(next.year()),
                    next.month() as u32,
                    next.day() as u32,
                )
            });
            let preview = next.map_or_else(
                || lang.text("cards-no-preview"),
                |date| {
                    if score == 1 {
                        lang.text("cards-tomorrow")
                    } else {
                        lang.full_date(date)
                    }
                },
            );
            let tone = grade_tone(p, score);
            let focus = review.grade_focus[index].clone();
            let aria = format!("{}, {preview}", lang.text(label));
            ratings = ratings.child(
                div()
                    .id(ElementId::Name(format!("cards-rate-{key}").into()))
                    .debug_selector(move || format!("cards-rate-{key}"))
                    .relative()
                    // A grade is a button: Tab reaches it, Enter and Space choose it, and
                    // assistive technology reads it as one. `track_focus` makes it focusable for
                    // the pointer as well; the ring below is what shows where the keyboard is.
                    .track_focus(&focus)
                    .role(Role::Button)
                    .aria_label(aria)
                    .aria_keyshortcuts(key)
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(Tokens::SPACE_2)
                    .px(Tokens::SPACE_12)
                    .py(Tokens::SPACE_8)
                    .border_1()
                    .border_color(rgb(p.line))
                    .rounded(Tokens::RADIUS_LG)
                    .when(review.saving, |el| el.opacity(0.5))
                    .when(!review.saving, |el| {
                        el.cursor_pointer()
                            .hover(move |el| el.bg(rgb(p.hover)).border_color(rgb(p.rail_line)))
                            .on_click(cx.listener(move |app, _, _, cx| app.rate_card(score, cx)))
                    })
                    // Enter and Space choose the grade the keyboard is on, the way a button
                    // answers a click. The shortcuts still work through `card_key_down`; this is
                    // the path a reader without them uses.
                    .on_key_down(cx.listener(move |app, event: &KeyDownEvent, _, cx| {
                        let keystroke = &event.keystroke;
                        if event.is_held
                            || keystroke.modifiers.control
                            || keystroke.modifiers.alt
                            || keystroke.modifiers.platform
                            || !matches!(keystroke.key.as_str(), "enter" | "space")
                        {
                            return;
                        }
                        cx.stop_propagation();
                        app.rate_card(score, cx);
                    }))
                    // The ring sits inside the tile's own border rather than replacing it, so
                    // the border keeps outlining the tile while the ring adds where focus is.
                    .when(focus.is_focused(window), |el| {
                        el.child(
                            div()
                                .debug_selector(move || format!("cards-rate-{key}-focus"))
                                .absolute()
                                .inset(px(1.))
                                .rounded(Tokens::RADIUS_LG)
                                .border_2()
                                .border_color(rgb(p.blue)),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(Tokens::SPACE_6)
                            .child(div().size(px(6.)).rounded_full().bg(rgb(tone)))
                            .child(
                                div()
                                    .text_size(Tokens::TEXT_BODY_MEDIUM)
                                    .line_height(px(18.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(lang.text(label)),
                            )
                            .child(div().flex_1())
                            .child(
                                div()
                                    .size(px(16.))
                                    .flex()
                                    .flex_shrink_0()
                                    .items_center()
                                    .justify_center()
                                    .border_1()
                                    .border_color(rgb(p.line))
                                    .rounded(Tokens::RADIUS_SM)
                                    .text_size(Tokens::TEXT_XSMALL)
                                    .line_height(px(16.))
                                    .text_color(rgb(p.muted))
                                    .child(key),
                            ),
                    )
                    .child(
                        div()
                            .debug_selector(move || format!("cards-preview-{key}"))
                            .text_size(Tokens::TEXT_SMALL)
                            .line_height(px(15.))
                            .text_color(rgb(p.muted))
                            .child(preview),
                    ),
            );
        }
        page.child(panel.child(answer)).child(ratings)
    }
}

/// The dot that marks a grade's place on the forgotten-to-remembered axis. The label carries the
/// meaning; the colour only repeats it, so a reader who cannot tell them apart loses nothing.
fn grade_tone(p: Palette, score: u8) -> u32 {
    match score {
        1 => p.red,
        3 => p.amber,
        _ => p.green,
    }
}

/// The name a card's row is drawn under: its page and block path, which are what identify the
/// card and stay put across redraws.
///
/// The page is length-prefixed because a page name may itself read as another page plus a path,
/// and two cards must never name the same row.
pub(in crate::ui) fn card_name(card: &Card) -> String {
    let path = card
        .path
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join("-");
    format!("cards-card-{}:{}-{path}", card.page.len(), card.page)
}

/// Where the card lives, `<page> › <parent> › …`, each block rendered the way its row is.
///
/// The trail reads the way its ancestors do in the list: their text, their inline Markdown, and
/// the colour the caller gives every line, including the markers and links inside them. `name` is
/// the row's element name: every block in the trail is named after it, so two rows sharing an
/// ancestor cannot derive the same accessibility node ids.
fn source(card: &Card, name: &str, lang: Locale, p: Palette, ink: u32) -> impl IntoElement {
    let mut trail = div().flex().flex_wrap().items_center().gap(px(4.));
    for (index, block) in std::iter::once(card.page.as_str())
        .chain(card.breadcrumb.iter().map(String::as_str))
        .enumerate()
    {
        if index > 0 {
            trail = trail.child(div().text_color(rgb(ink)).child("›"));
        }
        let block_name = format!("{name}-source-{index}");
        trail = trail.child(
            div()
                .debug_selector({
                    let block_name = block_name.clone();
                    move || block_name.clone()
                })
                .text_color(rgb(ink))
                .child(BlockText::new(block_name, block, lang, p).clamped()),
        );
    }
    trail
}
