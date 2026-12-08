use anyhow::{Result, bail};
use jiff::{Timestamp, ZonedDateTime};
use logseq_graph::domain::{
    FlashcardQuery, JournalDate, OfMatrix, PageVersion, QueryContext, QueryOutcome, ReviewState,
    SnapshotBlock, SrsConfig,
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
    pub state: ReviewState,
}

#[derive(Default)]
pub struct CardDeck {
    pub cards: Vec<Card>,
    pub matrix: OfMatrix,
}

impl CardDeck {
    pub fn preview(&self, card: &Card, score: u8, now: &ZonedDateTime) -> Option<Timestamp> {
        card.state
            .review_in_zone(
                score,
                &self.matrix,
                SrsConfig::default(),
                now.timestamp(),
                now.time_zone(),
            )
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
            .flashcards(&FlashcardQuery::parse("")?, &context)?
            .into_value();
        let QueryOutcome::Blocks(matches) = result.outcome() else {
            bail!("Cards query did not return blocks");
        };
        let mut cards = Vec::with_capacity(matches.len());
        for block in matches {
            let Some(snapshot) = self.graph.block_snapshot(block.selector())?.into_value() else {
                continue;
            };
            let root = snapshot.root();
            let property = |name| {
                root.properties()
                    .iter()
                    .rev()
                    .find(|property| property.normalized_key() == name)
                    .map(|property| property.value())
            };
            let state = ReviewState::from_optional(
                property("card-last-interval").and_then(|value| value.parse().ok()),
                property("card-repeats").and_then(|value| value.parse().ok()),
                property("card-ease-factor").and_then(|value| value.parse().ok()),
                property("card-next-schedule").and_then(|value| value.parse().ok()),
            );
            let mut answer = Vec::new();
            flatten_answer(root.children(), 0, &mut answer);
            cards.push(Card {
                page: snapshot.page().into(),
                path: root.child_path().to_vec(),
                version: snapshot.version().clone(),
                front: root.text().into(),
                breadcrumb: snapshot
                    .ancestors()
                    .iter()
                    .map(|block| block.text().into())
                    .collect(),
                answer,
                state,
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

fn flatten_answer(blocks: &[SnapshotBlock], depth: usize, answer: &mut Vec<(usize, String)>) {
    for block in blocks {
        answer.push((depth, block.text().into()));
        flatten_answer(block.children(), depth + 1, answer);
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
        assert!(card.state.is_due_at(now.timestamp()));
        let preview = deck.preview(card, 1, &now);
        store.review_card(card, 1, &now).unwrap();
        assert!(store.review_card(card, 1, &now).is_err());
        let deck = store.cards(&now).unwrap();
        assert_eq!(deck.cards[0].state.next_schedule(), preview);
        assert!(!deck.cards[0].state.is_due_at(now.timestamp()));
        assert_eq!(deck.matrix.factor(0, 2.5), Some(3.58));
    }
}
