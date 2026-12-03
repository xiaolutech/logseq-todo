use std::time::Duration;

use chrono::{DateTime, Datelike as _, Local, NaiveDate};
use gpui::{Context, Subscription, Task, Window};
use jiff::civil;

use super::TodoApp;

const CLOCK_RECHECK: Duration = Duration::from_secs(60);

/// The task model keeps `chrono` dates and GPUI Kit's calendar takes
/// `jiff::civil::Date`, so every component boundary crosses here.
pub(super) fn from_civil(date: civil::Date) -> NaiveDate {
    NaiveDate::from_ymd_opt(date.year().into(), date.month() as u32, date.day() as u32)
        .expect("a civil date names a day chrono also accepts")
}

pub(super) fn to_civil(day: NaiveDate) -> civil::Date {
    civil::date(day.year() as i16, day.month() as i8, day.day() as i8)
}

pub(super) fn observe(window: &mut Window, cx: &mut Context<TodoApp>) -> (Task<()>, Subscription) {
    let timer = cx.spawn(async move |this, cx| {
        while let Ok(delay) = this.update(cx, |app, cx| time_until_check(app.refresh_day(cx))) {
            cx.background_executor().timer(delay).await;
        }
    });
    let activation = cx.observe_window_activation(window, |app, window, cx| {
        if window.is_window_active() {
            app.refresh_day(cx);
        }
    });
    (timer, activation)
}

fn time_until_check(now: DateTime<Local>) -> Duration {
    let midnight = now
        .date_naive()
        .succ_opt()
        .and_then(|day| day.and_hms_opt(0, 0, 0))
        .and_then(|midnight| midnight.and_local_timezone(Local).earliest());
    midnight
        .and_then(|midnight| (midnight - now).to_std().ok())
        .unwrap_or(CLOCK_RECHECK)
        .clamp(Duration::from_millis(1), CLOCK_RECHECK)
}

impl TodoApp {
    pub(super) fn refresh_day(&mut self, cx: &mut Context<Self>) -> DateTime<Local> {
        let now = (self.clock)();
        let today = now.date_naive();
        if today != self.today {
            self.today = today;
            cx.notify();
        }
        now
    }
}
