//! The calendar's Agenda: the days ahead that have something due, with repeating tasks shown on
//! each of their coming dates, as in the original, and countdowns on theirs.

use chrono::{Datelike, NaiveDate, NaiveTime};

use crate::countdown::{Countdown, CountdownKind};
use crate::model::{Id, Priority, Task};

/// One entry of a day in the agenda.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgendaItem {
    pub task: Id,
    pub title: String,
    pub time: Option<NaiveTime>,
    pub priority: Priority,
    /// A repeating task: its first date is the task itself, later ones are the dates to come.
    pub repeats: bool,
    /// A countdown rather than a task; `task` is then the countdown's id.
    pub countdown: bool,
    /// A deadline marker entry for a task whose hard deadline falls on this day.
    pub is_deadline: bool,
    /// A countdown's own color, a hex color.
    pub color: Option<String>,
    /// A countdown's icon (an emoji) and kind, which the agenda shows in its round badge.
    pub icon: Option<String>,
    pub kind: Option<CountdownKind>,
}

/// The days from `from` through `until` with open tasks due or countdowns, in order; on a day,
/// all-day tasks come first, then countdowns, then timed tasks by time. Completed, Won't Do and
/// deleted tasks are left out. Anniversaries and holidays come back every year; a countdown is
/// listed on its date only.
pub fn agenda(
    tasks: &[Task],
    countdowns: &[Countdown],
    from: NaiveDate,
    until: NaiveDate,
) -> Vec<(NaiveDate, Vec<AgendaItem>)> {
    let empty = std::collections::HashSet::new();
    agenda_with_holidays(tasks, countdowns, &empty, from, until)
}

pub fn agenda_with_holidays(
    tasks: &[Task],
    countdowns: &[Countdown],
    holidays: &std::collections::HashSet<NaiveDate>,
    from: NaiveDate,
    until: NaiveDate,
) -> Vec<(NaiveDate, Vec<AgendaItem>)> {
    let mut entries: Vec<(NaiveDate, AgendaItem)> = Vec::new();
    for task in tasks.iter().filter(|t| !t.is_closed() && !t.is_deleted()) {
        if let Some(dl) = task.deadline
            && dl >= from
            && dl <= until
            && task.due_date != Some(dl)
        {
            entries.push((
                dl,
                AgendaItem {
                    task: task.id,
                    title: task.title.clone(),
                    time: None,
                    priority: task.priority,
                    repeats: false,
                    countdown: false,
                    is_deadline: true,
                    color: None,
                    icon: None,
                    kind: None,
                },
            ));
        }
        let Some(mut date) = task.due_date else { continue };
        let item = AgendaItem {
            task: task.id,
            title: task.title.clone(),
            time: task.due_time,
            priority: task.priority,
            repeats: task.repeat.is_some(),
            countdown: false,
            is_deadline: false,
            color: None,
            icon: None,
            kind: None,
        };
        let mut current_repeat = task.repeat.clone();
        loop {
            if date > until {
                break;
            }
            if date >= from {
                entries.push((date, item.clone()));
            }
            match &current_repeat {
                Some(repeat) => {
                    let next = repeat.next_after_with_holidays(date, |d| holidays.contains(&d));
                    if next <= date {
                        break;
                    }
                    date = next;
                    current_repeat = Some(repeat.advance());
                }
                None => break,
            }
        }
    }
    // Archived countdowns stay off the calendar.
    for countdown in countdowns.iter().filter(|c| !c.archived) {
        let item = AgendaItem {
            task: countdown.id,
            title: countdown.name.clone(),
            time: None,
            priority: Priority::None,
            repeats: false,
            countdown: true,
            is_deadline: false,
            color: countdown.color.clone(),
            icon: countdown.icon.clone(),
            kind: Some(countdown.kind),
        };
        // A countdown with its own repeat is listed on each of its dates, like a repeating task.
        if let Some(repeat) = &countdown.repeat {
            let mut date = countdown.date;
            while date <= until {
                if date >= from {
                    entries.push((date, item.clone()));
                }
                let next = repeat.next_after(date);
                if next <= date {
                    break;
                }
                date = next;
            }
            continue;
        }
        let yearly = countdown.kind != CountdownKind::Countdown;
        let years = if yearly { from.year().max(countdown.date.year())..=until.year() } else { countdown.date.year()..=countdown.date.year() };
        for year in years {
            // Feb 29 falls on Feb 28 in other years.
            let Some(date) = countdown.date.with_year(year).or_else(|| NaiveDate::from_ymd_opt(year, 2, 28)) else { continue };
            if date >= from && date <= until {
                entries.push((date, item.clone()));
            }
        }
    }
    entries.sort_by(|(a, x), (b, y)| a.cmp(b).then(x.time.is_some().cmp(&y.time.is_some())).then(x.time.cmp(&y.time)));
    let mut days: Vec<(NaiveDate, Vec<AgendaItem>)> = Vec::new();
    for (date, item) in entries {
        match days.last_mut() {
            Some((day, items)) if *day == date => items.push(item),
            _ => days.push((date, vec![item])),
        }
    }
    days
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recurrence::{Frequency, Recurrence};
    use crate::store::Store;

    fn d(m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, m, day).unwrap()
    }

    #[test]
    fn days_ahead_with_repeats() -> anyhow::Result<()> {
        let store = Store::open_in_memory()?;
        let rent = store.add_task("Pay rent")?;
        store.set_due(rent.id, Some(d(10, 13)), None)?;
        store.set_repeat(rent.id, Some(Recurrence::new(Frequency::Monthly, 1)), d(10, 18))?;
        let call = store.add_task("Call")?;
        store.set_due(call.id, Some(d(10, 20)), NaiveTime::from_hms_opt(15, 0, 0))?;
        let plants = store.add_task("Water the plants")?;
        store.set_due(plants.id, Some(d(10, 20)), None)?;
        let done = store.add_task("Done already")?;
        store.set_due(done.id, Some(d(10, 21)), None)?;
        store.set_completed(done.id, true)?;
        let past = store.add_task("Overdue")?;
        store.set_due(past.id, Some(d(10, 1)), None)?;

        let days = agenda(&store.tasks()?, &[], d(10, 18), d(12, 31));
        let dates: Vec<NaiveDate> = days.iter().map(|(date, _)| *date).collect();
        assert_eq!(dates, [d(10, 20), d(11, 13), d(12, 13)], "past and completed tasks are left out");
        let titles: Vec<&str> = days[0].1.iter().map(|i| i.title.as_str()).collect();
        assert_eq!(titles, ["Water the plants", "Call"], "all-day first, then by time");
        assert!(days[1].1[0].repeats);
        Ok(())
    }

    #[test]
    fn countdowns_on_their_dates() {
        let countdown = |name: &str, date, kind| Countdown { id: uuid::Uuid::now_v7(), name: name.into(), date, kind, icon: None, color: Some("#ff6b6b".into()), repeat: None, pinned_at: None, show_age: false, reminders: Vec::new(), custom_reminders: Vec::new(), constant_reminder: false, show_in_list: Default::default(), plus_one_day: false, count_up: false, archived: false, background: None };
        let countdowns = [
            countdown("Release", d(11, 19), CountdownKind::Countdown),
            countdown("New Year", NaiveDate::from_ymd_opt(2024, 1, 1).unwrap(), CountdownKind::Holiday),
            countdown("Long gone", d(1, 5), CountdownKind::Countdown),
        ];
        let until = NaiveDate::from_ymd_opt(2027, 10, 18).unwrap();
        let days = agenda(&[], &countdowns, d(10, 18), until);
        let listed: Vec<(NaiveDate, &str)> = days.iter().map(|(date, items)| (*date, items[0].title.as_str())).collect();
        assert_eq!(listed, [(d(11, 19), "Release"), (NaiveDate::from_ymd_opt(2027, 1, 1).unwrap(), "New Year")]);
        assert!(days[0].1[0].countdown);
        let monthly = Countdown {
            repeat: Some(crate::recurrence::Recurrence::new(crate::recurrence::Frequency::Monthly, 1)),
            ..countdown("Rent", d(10, 13), CountdownKind::Countdown)
        };
        let rent = agenda(&[], &[monthly], d(10, 18), d(12, 31));
        assert_eq!(rent.iter().map(|(date, _)| *date).collect::<Vec<_>>(), [d(11, 13), d(12, 13)]);
        assert_eq!(days[0].1[0].color.as_deref(), Some("#ff6b6b"));
        assert_eq!(days[1].1[0].kind, Some(CountdownKind::Holiday), "the badge knows the kind");
    }

    #[test]
    fn deadline_markers_appear_when_distinct_from_due_date() -> anyhow::Result<()> {
        let store = Store::open_in_memory()?;
        let split = store.add_task("Split task")?;
        store.set_due(split.id, Some(d(10, 20)), None)?;
        store.set_deadline(split.id, Some(d(10, 24)))?;

        let same_day = store.add_task("Same day")?;
        store.set_due(same_day.id, Some(d(10, 21)), None)?;
        store.set_deadline(same_day.id, Some(d(10, 21)))?;

        let dl_only = store.add_task("Deadline only")?;
        store.set_deadline(dl_only.id, Some(d(10, 22)))?;

        let days = agenda(&store.tasks()?, &[], d(10, 18), d(10, 30));
        let by_day: std::collections::BTreeMap<NaiveDate, Vec<(String, bool)>> = days
            .into_iter()
            .map(|(date, items)| (date, items.into_iter().map(|i| (i.title, i.is_deadline)).collect()))
            .collect();

        assert_eq!(by_day[&d(10, 20)], [("Split task".to_owned(), false)]);
        assert_eq!(by_day[&d(10, 21)], [("Same day".to_owned(), false)], "same-day due & deadline is not duplicated");
        assert_eq!(by_day[&d(10, 22)], [("Deadline only".to_owned(), true)]);
        assert_eq!(by_day[&d(10, 24)], [("Split task".to_owned(), true)]);
        Ok(())
    }
}
