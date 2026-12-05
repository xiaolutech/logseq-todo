//! Calendar presentation components.
//!
//! The components are stateless. The application controls the anchor date, mode, open day and
//! selected task, receives [`CalendarEvent`]s and renders again; the only value derived during
//! layout is how many chips fit in a month cell.

mod chip;
mod month;
mod popup;
mod toolbar;
mod week;

use std::{collections::BTreeMap, sync::Arc};

use chrono::NaiveDate;
use gpui::{AnyElement, App, IntoElement, RenderOnce, SharedString, Window, div, prelude::*};
use logseq_graph::domain::TaskMarker;
use logseq_todo::{
    presentation::CalendarMode,
    tasks::{DateKind, TaskId},
};

use crate::locale::Locale;
use crate::ui::events::EventHandler;
use crate::ui::theme::Palette;
use chip::TaskChips;
use month::MonthGrid;
use toolbar::CalendarToolbar;
use week::WeekColumns;

#[derive(Clone)]
pub(in crate::ui) enum CalendarEvent {
    ShowDate(NaiveDate),
    SetMode(CalendarMode),
    OpenDay(NaiveDate),
    CloseDay(NaiveDate),
    SelectTask(TaskId),
    CompleteTask(TaskId),
}

/// One task on one day: a task planned, written or due on different days has an entry on each.
#[derive(Clone)]
pub(in crate::ui) struct CalendarEntry {
    /// Element key, unique among the tasks on screen.
    pub index: usize,
    pub id: TaskId,
    pub title: SharedString,
    pub untitled: bool,
    pub status: TaskMarker,
    pub kind: DateKind,
}

pub(in crate::ui) type CalendarDays = Arc<BTreeMap<NaiveDate, Vec<CalendarEntry>>>;

#[derive(IntoElement)]
pub(in crate::ui) struct Calendar {
    pub locale: Locale,
    pub today: NaiveDate,
    pub anchor: NaiveDate,
    pub mode: CalendarMode,
    pub open_day: Option<NaiveDate>,
    pub selected: Option<TaskId>,
    pub completable: bool,
    /// Entries for the visible days; `None` hides the grid, as before a graph is open.
    pub days: Option<CalendarDays>,
    /// Shown at the end of the toolbar.
    pub filter: Option<AnyElement>,
    /// Shown between the toolbar and the grid.
    pub notices: Vec<AnyElement>,
    pub palette: Palette,
    pub events: EventHandler<CalendarEvent>,
}

impl RenderOnce for Calendar {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (locale, palette, events) = (self.locale, self.palette, self.events);
        let chips = TaskChips {
            selected: self.selected,
            completable: self.completable,
            locale,
            palette,
            events: events.clone(),
        };
        div()
            .id("calendar-body")
            .debug_selector(|| "calendar-body".into())
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(CalendarToolbar {
                locale,
                today: self.today,
                anchor: self.anchor,
                mode: self.mode,
                filter: self.filter,
                palette,
                events: events.clone(),
            })
            .children(self.notices)
            .when_some(self.days, |el, days| {
                el.child(match self.mode {
                    CalendarMode::Month => MonthGrid {
                        locale,
                        today: self.today,
                        anchor: self.anchor,
                        open_day: self.open_day,
                        days,
                        chips,
                        palette,
                        events,
                    }
                    .into_any_element(),
                    CalendarMode::Week => WeekColumns {
                        locale,
                        today: self.today,
                        anchor: self.anchor,
                        days,
                        chips,
                        palette,
                    }
                    .into_any_element(),
                })
            })
    }
}
