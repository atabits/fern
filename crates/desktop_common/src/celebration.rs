//! Short, non-interactive acknowledgements. Views publish successful changes,
//! and only the main window hosts the transient surface.
use std::{collections::HashSet, time::Duration};

use chrono::NaiveDate;
use gpui::{FontWeight, Global};
use ui::{Frond, motion::{self, Instant}, prelude::*};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Milestone {
    FirstTask,
    Today,
    Habit,
    Week,
    FocusGoal,
    Month,
}

#[derive(Clone, Copy)]
pub struct Celebration {
    event: Milestone,
    start: Instant,
}
impl Global for Celebration {}

pub fn celebrate(event: Milestone, cx: &mut App) {
    if cx.reduce_motion() { return; }
    cx.set_global(Celebration { event, start: cx.background_executor().now() });
}

pub fn habit(date: NaiveDate, completed: &HashSet<NaiveDate>, cx: &mut App) {
    if completed.contains(&date) {
        let week = (1..7).all(|n| completed.contains(&(date - chrono::Duration::days(n))));
        celebrate(if week { Milestone::Week } else { Milestone::Habit }, cx);
    }
}

pub fn cancel_task(cx: &mut App) {
    if cx.try_global::<Celebration>().is_some_and(|s| matches!(s.event, Milestone::FirstTask | Milestone::Today)) {
        cx.remove_global::<Celebration>();
        cx.refresh_windows();
    }
}

pub fn overlay(window: &Window, cx: &App) -> Option<impl IntoElement + use<>> {
    let Celebration { event, start } = *cx.try_global::<Celebration>()?;
    let time = motion::elapsed(start, cx.background_executor().now(), Duration::from_millis(2200));
    if time >= 1. || cx.reduce_motion() { return None; }
    let text = fern_i18n::t(cx).motion_milestones[event as usize];
    let show = motion::ease(time / 0.095);
    let hide = motion::ease((time - 0.85) / 0.15);
    let amount = show * (1. - hide);
    let colors = cx.theme().colors();
    let ink = cx.theme().status().success;
    let (plants, growth) = match event {
        Milestone::FirstTask => (1, 0.56),
        Milestone::Today => (3, 0.93),
        Milestone::Habit => (1, 0.78),
        Milestone::Week => (7, 0.85),
        Milestone::FocusGoal => (2, 0.9),
        Milestone::Month => (5, 1.),
    };
    window.request_animation_frame();
    let width = if plants > 3 { 14. } else { 30. };
    let fronds = h_flex().flex_none().items_end().children((0..plants).map(|i| {
        let height = 37. - ((plants - 1) as f32 * 0.5 - i as f32).abs() * 4.;
        div().w(px(width)).h(px(height))
            .child(Frond::new(("reward", i), growth).variant(i + 1).delay(i as f32 * 0.044).floating())
    }));
    Some(div().absolute().left_0().right_0().bottom(px(76. + 8. * amount))
        .flex().justify_center().opacity(amount)
        .child(h_flex()
            .id(("moment", event as usize)).relative().gap_3()
            .max_w_full().h(px(56.)).px_4().rounded(px(18.)).shadow_md()
            .border_1().border_color(ink.opacity(0.28))
            .bg(colors.elevated_surface_background.blend(ink.opacity(0.05)))
            .child(fronds)
            .child(div().min_w_0().child(Label::new(text).weight(FontWeight::MEDIUM).truncate()))))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[gpui::test]
    fn only_a_full_run_of_seven_days_triggers_the_week(cx: &mut gpui::TestAppContext) {
        let today = chrono::Local::now().date_naive();
        let mut dates: HashSet<_> = (0..7).map(|i| today - chrono::Duration::days(i)).collect();
        cx.update(|cx| {
            habit(today, &dates, cx);
            assert_eq!(cx.global::<Celebration>().event, Milestone::Week);
            dates.remove(&(today - chrono::Duration::days(3)));
            habit(today, &dates, cx);
            assert_eq!(cx.global::<Celebration>().event, Milestone::Habit);
            cx.set_reduce_motion(true);
            celebrate(Milestone::Month, cx);
            assert_eq!(cx.global::<Celebration>().event, Milestone::Habit);
        });
    }
}
