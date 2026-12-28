use std::sync::Arc;

use anyhow::{Result, bail};
use jiff::{Timestamp, ZonedDateTime};
use logseq_graph::domain::{
    CardMatchFacts, FlashcardQuery, JournalDate, OfMatrix, PageVersion, QueryContext, ReviewState,
    SrsConfig,
};

use super::TaskStore;

#[derive(Debug, Clone)]
pub struct Card {
    pub page: String,
    pub path: Vec<u32>,
    pub version: PageVersion,
    pub front: String,
    pub breadcrumb: Vec<String>,
    pub answer: Vec<(usize, String)>,
    facts: Arc<CardMatchFacts>,
}

impl Card {
    pub fn state(&self) -> &ReviewState {
        &self.facts.state
    }

    /// Whether `other` is this card at the same place with the same text.
    pub fn same_card(&self, other: &Self) -> bool {
        self.same_content(other) && self.path == other.path
    }

    /// Whether `other` carries this card's prompt and answer, wherever its block now sits.
    ///
    /// An edit elsewhere on the page moves every later block, and a card that only moved is still
    /// the same prompt with the same answer.
    pub fn same_content(&self, other: &Self) -> bool {
        self.page == other.page
            && self.front == other.front
            && self.answer == other.answer
            && self.breadcrumb == other.breadcrumb
    }
}

#[derive(Default)]
pub struct CardDeck {
    pub cards: Vec<Card>,
    pub matrix: OfMatrix,
}

impl CardDeck {
    pub fn preview(&self, card: &Card, score: u8, now: &ZonedDateTime) -> Option<Timestamp> {
        card.facts
            .preview(score, &self.matrix, SrsConfig::default(), now)
            .ok()
            .map(|outcome| outcome.next_schedule())
    }

    /// Where each of `queued` is in this deck, by identity, in the order given.
    ///
    /// A card that kept its block and its text matches by page, path and text. A card that only
    /// moved matches by its text, when the deck holds exactly one unclaimed card with that text.
    /// A card whose text changed in place matches by its block, when the deck has a card at the
    /// same page and path that no other queued card has claimed. Anything else — the card is
    /// gone, or the deck holds it more than once — has no match, so it is not guessed at.
    ///
    /// Matching never falls back to a position alone before the text has had its say: in a page
    /// whose cards were swapped, the block at a card's old path belongs to another card.
    pub fn match_queued(&self, queued: &[Card]) -> Vec<Option<usize>> {
        let mut matched = vec![None; queued.len()];
        let mut claimed = vec![false; self.cards.len()];
        // Same block, same place, same text.
        for (index, card) in queued.iter().enumerate() {
            if let Some(found) = self
                .cards
                .iter()
                .enumerate()
                .find(|(place, fresh)| !claimed[*place] && card.same_card(fresh))
            {
                claimed[found.0] = true;
                matched[index] = Some(found.0);
            }
        }
        // Same text somewhere else: the block moved.
        for (index, card) in queued.iter().enumerate() {
            if matched[index].is_some() {
                continue;
            }
            let mut candidates = self
                .cards
                .iter()
                .enumerate()
                .filter(|(place, fresh)| !claimed[*place] && card.same_content(fresh))
                .map(|(place, _)| place);
            if let Some(place) = candidates.next()
                && candidates.next().is_none()
            {
                claimed[place] = true;
                matched[index] = Some(place);
            }
        }
        // Same block, different text: the prompt or answer was edited in place.
        for (index, card) in queued.iter().enumerate() {
            if matched[index].is_some() {
                continue;
            }
            if let Some(found) = self.cards.iter().enumerate().find(|(place, fresh)| {
                !claimed[*place] && fresh.page == card.page && fresh.path == card.path
            }) {
                claimed[found.0] = true;
                matched[index] = Some(found.0);
            }
        }
        matched
    }
}

impl TaskStore {
    pub fn cards(&mut self, now: &ZonedDateTime) -> Result<CardDeck> {
        let Some(day) =
            JournalDate::new(i64::from(now.year()), now.month() as u32, now.day() as u32)
        else {
            bail!("Invalid review date");
        };
        let context = QueryContext::new(day, u32::MAX);
        let result = self
            .graph
            .flashcard_facts(&FlashcardQuery::parse("")?, &context)?
            .into_value();
        let mut cards = Vec::with_capacity(result.matches.len());
        for hit in result.matches {
            let Some(facts) = hit.facts else {
                continue;
            };
            let page = &result.pages[hit.block.page()];
            let root = &page.blocks()[hit.block.preorder() as usize];
            let depth = hit.block.depth();
            let answer = page
                .blocks()
                .iter()
                .skip(hit.block.preorder() as usize + 1)
                .take_while(|child| child.block.depth() > depth)
                .map(|child| {
                    (
                        (child.block.depth() - depth - 1) as usize,
                        child.editable_text.clone(),
                    )
                })
                .collect();
            cards.push(Card {
                page: hit.block.page().into(),
                path: root.child_path.clone(),
                version: page.version.clone(),
                front: root.editable_text.clone(),
                breadcrumb: page
                    .ancestors(hit.block.preorder())
                    .into_iter()
                    .map(|block| block.editable_text.clone())
                    .collect(),
                answer,
                facts: Arc::new(facts),
            });
        }
        Ok(CardDeck {
            cards,
            matrix: self.graph.card_review_matrix()?,
        })
    }

    pub fn review_card(&mut self, card: &Card, score: u8, now: &ZonedDateTime) -> Result<()> {
        self.graph.review_card(
            &card.page,
            &card.path,
            &card.version,
            score,
            SrsConfig::default(),
            now,
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_show_nested_answers_and_write_a_review_once() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("graph");
        std::fs::create_dir_all(root.join("pages")).unwrap();
        std::fs::write(
            root.join("pages/Deck.md"),
            "- Ordinary parent\n  - Prompt #card\n    - Answer\n      - Detail\n",
        )
        .unwrap();
        let now: ZonedDateTime = "2026-12-08T12:00:00Z[UTC]".parse().unwrap();
        let mut store = TaskStore::open_at(&root, &tmp.path().join("index.sqlite")).unwrap();
        let deck = store.cards(&now).unwrap();
        assert_eq!(deck.cards.len(), 1);
        let card = &deck.cards[0];
        assert_eq!(card.breadcrumb, ["Ordinary parent"]);
        assert_eq!(card.answer, [(0, "Answer".into()), (1, "Detail".into())]);
        assert!(card.state().is_due_at(now.timestamp()));
        let preview = deck.preview(card, 1, &now);
        store.review_card(card, 1, &now).unwrap();
        assert!(store.review_card(card, 1, &now).is_err());
        let deck = store.cards(&now).unwrap();
        assert_eq!(deck.cards[0].state().next_schedule(), preview);
        assert!(!deck.cards[0].state().is_due_at(now.timestamp()));
        assert_eq!(deck.matrix.factor(0, 2.5), Some(3.58));
    }

    #[test]
    fn a_queued_card_is_matched_by_identity_not_by_position() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("graph");
        std::fs::create_dir_all(root.join("pages")).unwrap();
        std::fs::write(
            root.join("pages/Deck.md"),
            "- Alpha #card\n  - A1\n- Beta #card\n  - B1\n",
        )
        .unwrap();
        let now: ZonedDateTime = "2026-12-08T12:00:00Z[UTC]".parse().unwrap();
        let mut store = TaskStore::open_at(&root, &tmp.path().join("index.sqlite")).unwrap();
        let queued = store.cards(&now).unwrap().cards;
        assert_eq!(queued.len(), 2);
        let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 8).unwrap();

        // The page's cards swapped places: each queued card still finds itself, at its new path,
        // and never the block that took its old place.
        std::fs::write(
            root.join("pages/Deck.md"),
            "- Beta #card\n  - B1\n- Alpha #card\n  - A1\n",
        )
        .unwrap();
        store
            .reload_paths(today, &["pages/Deck.md".into()])
            .unwrap();
        let deck = store.cards(&now).unwrap();
        assert_eq!(deck.match_queued(&queued), vec![Some(1), Some(0)]);
        assert_eq!(deck.cards[1].front, "Alpha #card");
        assert!(queued[0].same_content(&deck.cards[1]));
        assert!(!queued[0].same_card(&deck.cards[1]));
        assert!(!queued[0].same_content(&deck.cards[0]));

        // A review that starts from the swapped page knows Beta at path 0 and Alpha at path 1.
        let swapped = store.cards(&now).unwrap().cards;
        assert_eq!(swapped[0].front, "Beta #card");
        assert_eq!(swapped[1].front, "Alpha #card");

        // Alpha's answer is edited in place: same block, new text, matched by its place.
        std::fs::write(
            root.join("pages/Deck.md"),
            "- Beta #card\n  - B1\n- Alpha #card\n  - A2\n",
        )
        .unwrap();
        store
            .reload_paths(today, &["pages/Deck.md".into()])
            .unwrap();
        let deck = store.cards(&now).unwrap();
        assert_eq!(deck.match_queued(&swapped), vec![Some(0), Some(1)]);
        assert!(swapped[0].same_card(&deck.cards[0]));
        assert!(!swapped[1].same_content(&deck.cards[1]));

        // Alpha is gone: it has no match, and Beta still finds itself.
        std::fs::write(root.join("pages/Deck.md"), "- Beta #card\n  - B1\n").unwrap();
        store
            .reload_paths(today, &["pages/Deck.md".into()])
            .unwrap();
        let deck = store.cards(&now).unwrap();
        assert_eq!(deck.match_queued(&swapped), vec![Some(0), None]);
    }
}
