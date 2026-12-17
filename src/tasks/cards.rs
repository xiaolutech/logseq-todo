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

    /// Whether `other` is this card as the graph now holds it.
    ///
    /// Position is not part of it: an edit elsewhere on the page moves every later block, and a
    /// card that only moved is still the same prompt with the same answer.
    pub fn same_card(&self, other: &Self) -> bool {
        self.page == other.page
            && self.path == other.path
            && self.front == other.front
            && self.answer == other.answer
            && self.breadcrumb == other.breadcrumb
    }

    /// This card's version moved to the revision a deck read found the same card at.
    ///
    /// The review keeps the facts it read the card with — the schedule its grade is computed from
    /// — and only follows the page's bytes, because a save the file watcher has already caught up
    /// with must not turn a second press of that grade into rating a card nobody read again.
    pub fn follow_version(&mut self, deck: &CardDeck) {
        if let Some(updated) = deck.cards.iter().find(|updated| self.same_card(updated)) {
            self.version = updated.version.clone();
        }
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
    fn a_moved_card_is_still_the_same_card_and_following_the_deck_keeps_its_schedule() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("graph");
        std::fs::create_dir_all(root.join("pages")).unwrap();
        std::fs::write(root.join("pages/Deck.md"), "- Prompt #card\n  - Answer\n").unwrap();
        let now: ZonedDateTime = "2026-12-08T12:00:00Z[UTC]".parse().unwrap();
        let mut store = TaskStore::open_at(&root, &tmp.path().join("index.sqlite")).unwrap();
        let reviewed = store.cards(&now).unwrap().cards.remove(0);
        store.review_card(&reviewed, 1, &now).unwrap();

        // Another writer adds a block above the card, so the block's child path moves.
        std::fs::write(
            root.join("pages/Deck.md"),
            "- An inserted note\n- Prompt #card\n  - Answer\n",
        )
        .unwrap();
        let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 8).unwrap();
        store
            .reload_paths(today, &["pages/Deck.md".into()])
            .unwrap();
        let moved = store.cards(&now).unwrap().cards.remove(0);
        assert!(!reviewed.same_card(&moved), "a position is not a card");
        let mut at_old_place = reviewed.clone();
        at_old_place.path = moved.path.clone();
        assert!(at_old_place.same_card(&moved));

        // Following the deck moves the card to the revision that now holds it and leaves the
        // schedule this review already has, so a retry saves against the bytes as they are without
        // re-rating the card.
        let deck = store.cards(&now).unwrap();
        let mut rebound = at_old_place.clone();
        rebound.follow_version(&deck);
        assert_eq!(rebound.version, moved.version);
        assert_eq!(rebound.state(), reviewed.state());
        // The unknown card is not the one on the page, so the deck does not claim it.
        let mut other = at_old_place.clone();
        other.front = "Another prompt".into();
        let before = other.version.clone();
        other.follow_version(&deck);
        assert_eq!(other.version, before);
    }
}
