use std::collections::VecDeque;

use chrono::NaiveDate;
use gpui::{
    Context, ElementId, FocusHandle, FontWeight, KeyDownEvent, Role, Window, div, prelude::*, px,
    rgb,
};
use gpui_component::{
    Disableable as _, Icon, Selectable as _, Sizable as _,
    button::{Button, ButtonVariants as _},
};
use jiff::{Timestamp, ZonedDateTime, tz::TimeZone};
use logseq_todo::tasks::{Card, CardDeck, stale_page};

use super::components::task::BlockText;
use super::{Surface, TodoApp, command::Command};
use crate::locale::Locale;
use crate::ui::theme::{Palette, Tokens};

const RATINGS: [(u8, &str, &str); 3] = [
    (1, "F", "cards-forgotten"),
    (3, "T", "cards-hesitated"),
    (5, "R", "cards-remembered"),
];

/// How many times a grade re-sends itself after the page moved under it, before the reader is
/// asked to read the card again instead.
const STALE_RETRIES: u8 = 2;

/// What the review says above the card in front of the reader, when it is not simply due.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Note {
    /// The card's text changed, so it is back at its prompt to be read from the page as it is now.
    Changed,
    /// The card in front left the queue without a grade, so the review moved on to the next one.
    Gone,
}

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
    /// The grade waiting for the graph, while it is in flight.
    saving: Option<Save>,
    /// The id this review was started under, which every grade and read it issues carries back.
    session: u64,
    /// What the review wants to say about the card in front, once it is the one on screen again.
    note: Option<Note>,
    /// One focus handle per grade, in [`RATINGS`] order. They are made with the review so a tab
    /// stop keeps its identity across redraws, which is what lets Tab walk F → T → R.
    grade_focus: [FocusHandle; RATINGS.len()],
    /// The two controls a graded card leaves behind, kept with the review so a save can hand the
    /// keyboard to one of them.
    answer_focus: FocusHandle,
    back_focus: FocusHandle,
}

impl Review {
    fn saving(&self) -> bool {
        self.saving.is_some()
    }
}

/// One grade the reader pressed.
///
/// The result comes back named by the session that asked for it, so a grade from a review the
/// reader left can never move the queue of the one they started afterwards.
#[derive(Clone, Copy)]
struct Save {
    score: u8,
    /// How many times this press has already been sent again after the page moved under it.
    retries: u8,
}

/// What reconciling a review's queue against the deck as it is now did to the card in front.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reconciled {
    /// The same prompt and answer the reader saw, at the same or a new place.
    Kept,
    /// The same block with different text: the reader has to read it again before grading it.
    Edited,
    /// The card in front is gone from the queue; whatever is in front now is the next card.
    Gone,
}

/// Rebuilds a review's queue from the deck as the graph holds it now.
///
/// A queued card is matched to the fresh deck by identity, never by position alone: a card whose
/// block and text are where they were keeps its place; a card that only moved is found by its
/// text; a card whose text changed in place keeps its place but must be read again. A card the
/// deck no longer holds, or whose review state changed because it was graded elsewhere, leaves
/// the queue. Returns what happened to the card that was in front, and how many cards left.
fn reconcile_queue(queue: &mut VecDeque<Card>, deck: &CardDeck) -> (Reconciled, usize) {
    let old: Vec<Card> = queue.drain(..).collect();
    let matched = deck.match_queued(&old);
    let mut fresh_queue = VecDeque::with_capacity(old.len());
    let mut dropped = 0;
    let mut front = Reconciled::Gone;
    for (index, card) in old.iter().enumerate() {
        let Some(place) = matched[index] else {
            dropped += 1;
            continue;
        };
        let fresh = &deck.cards[place];
        // A card graded elsewhere has a new schedule: it is not this review's to grade again.
        if fresh.state() != card.state() {
            dropped += 1;
            continue;
        }
        if index == 0 {
            front = if card.same_content(fresh) {
                Reconciled::Kept
            } else {
                Reconciled::Edited
            };
        }
        fresh_queue.push_back(fresh.clone());
    }
    *queue = fresh_queue;
    (front, dropped)
}

/// Where the keyboard goes once a grade has been saved and its tile is gone from the page.
#[derive(Clone, Copy)]
enum Landing {
    /// The next card's "Show answer", so `s` still reveals it without reaching for the page.
    Answer,
    /// "Back to cards", when the save ended the queue.
    Back,
}

/// The identity a graph work was issued under, checked when its result comes back.
///
/// The generation keeps a graph's work out of the next graph's page, and the session keeps one
/// review's out of the next review's queue.
#[derive(Clone, Copy)]
pub(super) struct CardScope {
    pub(super) generation: u64,
    pub(super) session: Option<u64>,
}

#[derive(Default)]
pub(super) struct Cards {
    deck: CardDeck,
    loaded: bool,
    tab: Tab,
    review: Option<Review>,
    /// The last review id handed out. Never reused, so a result can always be told apart from
    /// the review it belongs to.
    sessions: u64,
    /// Set by a successful save and taken by the next frame, which is the only place with a
    /// window to move focus in.
    landing: Option<Landing>,
    error: Option<String>,
}

impl Cards {
    fn current(&self) -> Option<&Card> {
        self.review.as_ref()?.queue.front()
    }

    /// Starts the next review session, so every callback issued from now on can name it.
    pub(super) fn begin_session(&mut self) -> u64 {
        self.sessions += 1;
        self.sessions
    }

    pub(super) fn session(&self) -> Option<u64> {
        self.review.as_ref().map(|review| review.session)
    }

    fn saving(&self) -> bool {
        self.review.as_ref().is_some_and(Review::saving)
    }

    /// Whether a review is on screen.
    pub(super) fn in_review(&self) -> bool {
        self.review.is_some()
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

    /// Takes the result of one card read.
    ///
    /// Every result names the graph generation and the review session it was issued under, and a
    /// result from another generation, or from a review the reader has left, is dropped: the page
    /// it would change belongs to someone else now.
    pub(super) fn cards_loaded(
        &mut self,
        scope: CardScope,
        reviewed: Option<anyhow::Result<()>>,
        deck: Option<anyhow::Result<CardDeck>>,
        cx: &mut Context<Self>,
    ) {
        if scope.generation != self.graph_generation {
            return;
        }
        // A grade belongs to the review that pressed it: one that comes home after the reader
        // left that review must not move the queue of the one they started afterwards. A deck
        // read only feeds the list, so any review may receive it.
        if reviewed.is_some() && scope.session != self.cards.session() {
            return;
        }
        match reviewed {
            Some(result) => self.grade_loaded(result, deck, cx),
            None => self.deck_loaded(deck),
        }
    }

    /// Takes the deck a list read found.
    ///
    /// A read that lands while a review runs is kept for the list — leaving the review and
    /// starting again must see the cards the graph holds now — without reaching into the review's
    /// own queue: that queue was reconciled when its cards were graded.
    fn deck_loaded(&mut self, deck: Option<anyhow::Result<CardDeck>>) {
        let Some(deck) = deck else {
            return;
        };
        match deck {
            Ok(deck) => {
                self.cards.deck = deck;
                self.cards.loaded = true;
                if !self.cards.in_review() {
                    self.cards.error = None;
                }
            }
            Err(error) => {
                self.cards.error = Some(self.locale.error("error-load-cards", error));
            }
        }
    }

    /// Takes the outcome of one grade, and the deck read after it.
    ///
    /// The deck is there after a save (it feeds the next card's preview and the queue's
    /// reconciliation) and after a save the graph refused because the page moved on.
    fn grade_loaded(
        &mut self,
        result: anyhow::Result<()>,
        deck: Option<anyhow::Result<CardDeck>>,
        cx: &mut Context<Self>,
    ) {
        match result {
            Ok(()) => {
                match deck {
                    Some(Ok(deck)) => {
                        self.cards.deck = deck;
                        self.cards.loaded = true;
                        self.cards.error = None;
                        self.grade_saved();
                        self.reconcile_review();
                    }
                    Some(Err(error)) => {
                        self.grade_saved();
                        self.cards.error = Some(self.locale.error("error-load-cards", error));
                    }
                    None => self.grade_saved(),
                }
                self.settle_landing();
            }
            Err(error) if stale_page(&error).is_some() => self.stale_grade(error, deck, cx),
            // Nothing was written and the page is still where it was: the card stays with its
            // answer showing, so the reader can grade it again or leave.
            Err(error) => self.fail_grade(error),
        }
    }

    /// Takes the saved card out of the queue.
    fn grade_saved(&mut self) {
        let Some(review) = self.cards.review.as_mut() else {
            return;
        };
        if review.saving.take().is_none() {
            return;
        }
        review.queue.pop_front();
        review.revealed = false;
        review.note = None;
    }

    /// Brings the review's queue up to date with the deck read after a save.
    ///
    /// The save rewrote the page, and other cards may have moved, changed or been graded
    /// elsewhere meanwhile: each queued card is matched to the deck by identity, and one that is
    /// gone, ambiguous or has another review state leaves the queue.
    fn reconcile_review(&mut self) {
        let Some(review) = self.cards.review.as_mut() else {
            return;
        };
        let (_, dropped) = reconcile_queue(&mut review.queue, &self.cards.deck);
        review.total = review.total.saturating_sub(dropped);
    }

    /// Hands the keyboard to a control that stays on the page, now the queue is as it will be.
    fn settle_landing(&mut self) {
        let Some(review) = self.cards.review.as_ref() else {
            return;
        };
        self.cards.landing = Some(if review.queue.is_empty() {
            Landing::Back
        } else {
            Landing::Answer
        });
    }

    /// Recovers a grade the graph refused because the page moved on.
    ///
    /// The refusal names no revision a positional retry could trust, so the review reads the
    /// deck again and reconciles every queued card to it by identity. A card that kept its text
    /// is graded again against the page as it is now; a card whose text changed goes back to its
    /// prompt to be read again; a card the deck no longer holds leaves the queue and the next
    /// card comes forward.
    fn stale_grade(
        &mut self,
        error: anyhow::Error,
        deck: Option<anyhow::Result<CardDeck>>,
        cx: &mut Context<Self>,
    ) {
        let deck = match deck {
            Some(Ok(deck)) => deck,
            Some(Err(read)) => {
                self.fail_grade(read);
                return;
            }
            None => {
                self.fail_grade(error);
                return;
            }
        };
        self.cards.deck = deck;
        self.cards.loaded = true;
        self.cards.error = None;
        let Some(save) = self.cards.review.as_ref().and_then(|review| review.saving) else {
            return;
        };
        let Some(review) = self.cards.review.as_mut() else {
            return;
        };
        review.saving = None;
        let (front, dropped) = reconcile_queue(&mut review.queue, &self.cards.deck);
        review.total = review.total.saturating_sub(dropped);
        match front {
            Reconciled::Kept if save.retries < STALE_RETRIES => {
                let retry = Save {
                    score: save.score,
                    retries: save.retries + 1,
                };
                if let Some(review) = self.cards.review.as_mut() {
                    review.saving = Some(retry);
                }
                self.send_grade(retry, cx);
            }
            Reconciled::Kept | Reconciled::Edited => {
                if let Some(review) = self.cards.review.as_mut() {
                    review.revealed = false;
                    review.note = Some(Note::Changed);
                }
                self.cards.landing = Some(Landing::Answer);
            }
            Reconciled::Gone => {
                let empty = {
                    let Some(review) = self.cards.review.as_mut() else {
                        return;
                    };
                    review.revealed = false;
                    review.note = (!review.queue.is_empty()).then_some(Note::Gone);
                    review.queue.is_empty()
                };
                self.cards.landing = Some(if empty {
                    Landing::Back
                } else {
                    Landing::Answer
                });
            }
        }
    }

    /// Shows why a grade could not be saved, and clears the slot so the reader can retry or leave.
    fn fail_grade(&mut self, error: anyhow::Error) {
        if let Some(review) = self.cards.review.as_mut() {
            review.saving = None;
        }
        self.cards.error = Some(self.locale.error("error-review-card", error));
    }

    /// Sends the grade for the card in front to the graph, which is already waiting on it.
    fn send_grade(&mut self, save: Save, cx: &mut Context<Self>) {
        let Some(card) = self.cards.current().cloned() else {
            return;
        };
        let scope = self.card_scope();
        if !self.enqueue(
            Command::ReviewCard {
                card,
                score: save.score,
                scope,
            },
            cx,
        ) && let Some(review) = self.cards.review.as_mut()
        {
            review.saving = None;
        }
    }

    /// The graph generation and the session any card work issued now belongs to.
    fn card_scope(&self) -> CardScope {
        CardScope {
            generation: self.graph_generation,
            session: self.cards.session(),
        }
    }

    #[cfg(test)]
    pub(super) fn cards_on_screen(&self) -> Option<Surface> {
        self.surface
    }

    #[cfg(test)]
    pub(super) fn deck_len_for_test(&self) -> usize {
        self.cards.deck.cards.len()
    }

    #[cfg(test)]
    pub(super) fn review_note_shown(&self) -> bool {
        self.cards
            .review
            .as_ref()
            .is_some_and(|review| review.note.is_some())
    }

    #[cfg(test)]
    pub(super) fn review_saving(&self) -> bool {
        self.cards.saving()
    }

    #[cfg(test)]
    pub(super) fn queue_len(&self) -> usize {
        self.cards
            .review
            .as_ref()
            .map_or(0, |review| review.queue.len())
    }

    #[cfg(test)]
    pub(super) fn review_in_front(&self) -> Option<Card> {
        self.cards.current().cloned()
    }

    /// Leaves the review, unless a grade is still on its way to the graph.
    ///
    /// The Back button is disabled while one is, and Escape has to answer the same way: leaving
    /// would let the reader start a second review whose queue that save's result then pops.
    /// The cards page itself stays: a reader on the review's list sees it again.
    pub(super) fn leave_cards(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.cards.saving() {
            return false;
        }
        self.cards.review = None;
        // The review's controls leave with it, taking the focus with them. The page's own handle
        // is the neutral place the app already returns to, and it keeps the surface's shortcuts
        // answering.
        self.focus.focus(window, cx);
        cx.notify();
        true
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

    /// Queues the grade the reader has revealed for the card in front, without pumping the queue.
    ///
    /// A test that wants to look at the review while its save is on its way calls this: the queue
    /// is not drained here, so the save can be held off the window's own thread.
    #[cfg(test)]
    pub(super) fn grade_in_background_for_test(&mut self) {
        let Some(card) = self.cards.current().cloned() else {
            return;
        };
        let Some(review) = self.cards.review.as_mut() else {
            return;
        };
        if !review.revealed || review.saving() {
            return;
        }
        review.saving = Some(Save {
            score: 5,
            retries: 0,
        });
        review.note = None;
        self.cards.error = None;
        let scope = self.card_scope();
        crate::ui::command::enqueue(
            &mut self.pending,
            Command::ReviewCard {
                card,
                score: 5,
                scope,
            },
        );
    }

    /// Brings the cards page up without the footer, for a test that is already on it.
    #[cfg(test)]
    pub(super) fn open_cards_for_test(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_surface(Surface::Cards, window, cx);
    }

    /// Starts the review from the deck, the way the Start button does.
    #[cfg(test)]
    pub(super) fn start_review_for_test(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.start_cards(window, cx);
    }

    /// Sends `save`'s grade for the card in front to the graph.
    ///
    /// The card on screen has to be the one shown: a grade for a card the review no longer holds
    /// is dropped rather than sent against whatever moved into its place.
    fn rate_card(&mut self, save: Save, cx: &mut Context<Self>) {
        let Some(review) = self.cards.review.as_ref() else {
            return;
        };
        if !review.revealed || review.saving() || review.queue.is_empty() {
            return;
        }
        if let Some(review) = self.cards.review.as_mut() {
            review.saving = Some(save);
            review.note = None;
        }
        self.cards.error = None;
        self.send_grade(save, cx);
    }

    /// Grades the card in front with `score`, as the review on screen now stands.
    fn grade(&mut self, score: u8, cx: &mut Context<Self>) {
        if self.cards.review.is_some() {
            self.rate_card(Save { score, retries: 0 }, cx);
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
        if review.queue.is_empty() || review.saving() || event.is_held {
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
                self.grade(*score, cx);
            }
            _ => return false,
        }
        true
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
            // A new session, so a save the reader left behind can never move this queue.
            let session = self.cards.begin_session();
            self.cards.review = Some(Review {
                total: queue.len(),
                queue,
                revealed: false,
                saving: None,
                note: None,
                session,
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

    pub(super) fn cards_footer_button(
        &self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let now = self.card_time().timestamp();
        let due = self
            .cards
            .deck
            .cards
            .iter()
            .filter(|card| Tab::Due.includes(card, now))
            .count();
        Button::new("nav-cards")
            .debug_selector(|| "nav-cards".into())
            .small()
            .ghost()
            .selected(self.surface == Some(Surface::Cards))
            .icon(Icon::empty().path("icons/archive.svg"))
            .label(self.locale.text("cards"))
            .when(due > 0, |button| {
                button.child(div().text_color(rgb(p.muted)).child(due.to_string()))
            })
            .on_click(cx.listener(|app, _, window, cx| app.open_cards(window, cx)))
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
            body = body.child(
                div()
                    .debug_selector(|| "cards-error".into())
                    .text_color(rgb(p.red))
                    .child(error.clone()),
            );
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
        // Disabled while a grade is on its way, and Escape answers the same way: leaving would let
        // the save's result pop the head of a review the reader started after coming back.
        let back = Button::new("cards-back")
            .small()
            .ghost()
            .track_focus(&review.back_focus)
            .disabled(review.saving())
            .label(lang.text("cards-back"))
            .on_click(cx.listener(|app, _, window, cx| {
                app.leave_cards(window, cx);
            }));
        let mut page = div().flex().flex_col().items_start().gap_3().child(back);
        if let Some(note) = review.note {
            page = page.child(
                div()
                    .debug_selector(|| "cards-note".into())
                    .text_color(rgb(p.muted))
                    .child(lang.text(match note {
                        Note::Changed => "cards-reread",
                        Note::Gone => "cards-gone",
                    })),
            );
        }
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
                    .when(review.saving(), |el| el.opacity(0.5))
                    .when(!review.saving(), |el| {
                        el.cursor_pointer()
                            .hover(move |el| el.bg(rgb(p.hover)).border_color(rgb(p.rail_line)))
                            .on_click(cx.listener(move |app, _, _, cx| app.grade(score, cx)))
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
                        app.grade(score, cx);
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
