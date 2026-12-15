//! Keep navigation anchored on the visible page. Clicking a different date on
//! the same page moves just the day marker, not the whole calendar.
use chrono::NaiveDate;
use gpui::{App, Point, Window, point};
use ui::motion;

use super::{CalendarMode, CalendarView, calendar};

#[derive(Clone, Copy, PartialEq, Eq)]
struct Page {
    mode: CalendarMode,
    first: NaiveDate,
}

impl CalendarView {
    fn page(&self, cx: &App) -> Page {
        let first = match self.mode {
            CalendarMode::Week | CalendarMode::MultiWeek(_) => calendar::week_of(self.anchor, cx)[0],
            CalendarMode::Day | CalendarMode::MultiDay(_) => self.anchor,
            CalendarMode::Agenda => self.agenda_start(),
            // The Year view owns a continuous scroll position, including year boundaries.
            CalendarMode::Year => NaiveDate::MIN,
            CalendarMode::Month => self.month,
        };
        Page { mode: self.mode, first }
    }

    fn day_origin(&self, from: Page, date: NaiveDate, cx: &App) -> Point<f32> {
        let (first, rows) = match from.mode {
            CalendarMode::Month => {
                let weeks = calendar::month_weeks(from.first, cx);
                (weeks[0][0], weeks.len())
            }
            CalendarMode::MultiWeek(n) => (from.first, usize::from(n).max(1)),
            CalendarMode::Week => (from.first, 1),
            _ => return point(0.5, 0.5),
        };
        let row = (date - first).num_days().div_euclid(7);
        let mut days = calendar::week_of(date, cx).into_iter().filter(|d| self.options.shows_day(*d));
        let count = days.clone().count();
        let Some(col) = days.position(|d| d == date) else { return point(0.5, 0.5) };
        let x = (col as f32 + 0.5) / count as f32;
        let y = ((row as f32 + 0.5) / rows as f32).clamp(0., 1.);
        point(x, y)
    }

    pub(super) fn page_transition(&self, window: &mut Window, cx: &App) -> Transition {
        let page = self.page(cx);
        let Some((from, phase)) = motion::change("calendar-page", page, motion::PANEL, window, cx) else {
            return Transition::STILL;
        };
        if cx.has_active_drag() || self.timed_resize.is_some() {
            return Transition::STILL;
        }
        let remaining = 1. - motion::ease(phase);
        if from.mode == page.mode {
            let sign = if from.first < page.first { 1. } else { -1. };
            return Transition {
                dx: sign * remaining * 18.,
                opacity: 1. - remaining * 0.52,
                ..Transition::STILL
            }
        }
        let zoom_in = page.mode.is_timed() && (!from.mode.is_timed() || page.mode == CalendarMode::Day);
        let focus = if zoom_in {
            self.day_origin(from, self.anchor, cx)
        } else {
            self.day_origin(page, self.anchor, cx)
        };
        let direction = if zoom_in { 1. } else { -1. };
        Transition {
            focus,
            extent: if zoom_in && page.mode == CalendarMode::Day { 1. - remaining * 0.48 } else { 1. },
            dx: (focus.x - 0.5) * remaining * direction * 24.,
            dy: (focus.y - 0.5) * remaining * direction * 18.,
            opacity: 1. - remaining * 0.50,
        }
    }
}

pub(super) struct Transition {
    pub(super) focus: Point<f32>,
    pub(super) extent: f32,
    pub(super) dx: f32,
    pub(super) dy: f32,
    pub(super) opacity: f32,
}

impl Transition {
    const STILL: Self = Self { focus: Point { x: 0.5, y: 0.5 }, extent: 1., dx: 0., dy: 0., opacity: 1. };
}
