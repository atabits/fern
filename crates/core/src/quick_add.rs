//! Parsing of the quick-add line: "Buy milk tomorrow at 6pm #home !1".
//!
//! Recognized tokens (English and Russian keywords work in any UI language):
//! - tags: `#home`;
//! - list: `^work` (only existing lists; otherwise the word stays in the title);
//! - priority: `!1`/`!2`/`!3` (high/medium/low), `!high`, `!medium`, `!low`, `!высокий`, ...;
//! - dates: today, tomorrow, weekdays, "in 3 days", "in 2 weeks", `13.11`, `13.11.2026`,
//!   `2026-11-13`, "13 nov", and Russian equivalents ("завтра", "в пятницу", "через неделю");
//! - time: `18:00`, `6pm`, `6:30am`, `18ч`;
//! - repeat: "every day", "every 2 weeks", "daily", "weekly", "каждый день", "ежемесячно".
//!
//! Recognized words, together with a preposition right before them ("at", "on", "в"), are
//! removed from the title.

mod draft;
pub use draft::QuickAddOptions;

use chrono::{Datelike, Duration, Months, NaiveDate, NaiveTime, Weekday};

use crate::horizon::Horizon;
use crate::model::Priority;
use crate::recurrence::{Frequency, Recurrence};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ParsedTask {
    pub title: String,
    pub due_date: Option<NaiveDate>,
    /// A date was typed, rather than inferred as today from a time alone.
    pub explicit_date: bool,
    pub due_time: Option<NaiveTime>,
    /// Hard external deadline (`{dec 18}`, `deadline fri`, `дедлайн 18 дек`, or `завтра до пятницы`).
    pub deadline: Option<NaiveDate>,
    pub priority: Option<Priority>,
    pub tags: Vec<String>,
    pub repeat: Option<Recurrence>,
    /// Natural-language horizon bucket (`"this week"`, `"next month"`, `"this year"`, `"in life"`, etc.).
    pub horizon: Option<Horizon>,
    /// The list name as the user spelled it when creating the list.
    pub list: Option<String>,
    /// Byte ranges of the recognized words in the input, neighbouring words joined, for
    /// highlighting them as the user types ("tomorrow 9am", "#work").
    pub spans: Vec<std::ops::Range<usize>>,
}

/// `lists` holds the names of existing lists; `^name` is recognized only for those.
/// Settings → More → Smart Recognition: what quick add recognizes, and whether the recognized
/// text is removed from the title.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Recognition {
    pub dates: bool,
    pub remove_date_text: bool,
    pub tags: bool,
    pub remove_tag_text: bool,
}

impl Default for Recognition {
    fn default() -> Self {
        Self { dates: true, remove_date_text: true, tags: true, remove_tag_text: true }
    }
}

/// Builds quick-add project match candidates from a slice of projects: full slash-separated
/// paths (`"Parent/Subproject"`) as well as plain leaf names for active projects.
pub fn list_match_candidates(lists: &[crate::model::List]) -> Vec<String> {
    let tree = crate::list_tree::ListTree::build(lists);
    let archived = tree.effectively_archived_ids();
    let mut out = Vec::with_capacity(lists.len() * 2);
    for list in lists {
        if archived.contains(&list.id) {
            continue;
        }
        let path = tree.path_label(list.id, "/");
        if path.contains('/') {
            out.push(path);
        }
        out.push(list.name.clone());
    }
    out
}

/// Resolves a quick-add `ParsedTask::list` token (either `"Parent/Subproject"` or `"Project"`)
/// back to its project [`crate::model::Id`].
pub fn resolve_list_id(token: &str, lists: &[crate::model::List]) -> Option<crate::model::Id> {
    crate::list_tree::ListTree::build(lists).resolve_path(token).map(|l| l.id)
}

pub fn parse_quick_add(input: &str, today: NaiveDate, lists: &[String]) -> ParsedTask {
    parse_quick_add_with_horizons(input, today, lists, Recognition::default(), true)
}

pub fn parse_quick_add_with(input: &str, today: NaiveDate, lists: &[String], recognition: Recognition) -> ParsedTask {
    parse_quick_add_with_horizons(input, today, lists, recognition, true)
}

/// Like [`parse_quick_add_with`], allowing callers to gate natural-language horizon recognition
/// on the master `Features.horizons` switch.
pub fn parse_quick_add_with_horizons(
    input: &str,
    today: NaiveDate,
    lists: &[String],
    recognition: Recognition,
    recognize_horizons: bool,
) -> ParsedTask {
    parse_quick_add_context(input, today, lists, recognition, false, recognize_horizons)
}

/// A calendar cell already supplies the date. Recognize time without replacing that date
/// or consuming date/repeat/horizon words from the title, as the calendar's time-only editor does.
pub fn parse_quick_add_on_day(input: &str, day: NaiveDate, lists: &[String], recognition: Recognition) -> ParsedTask {
    parse_quick_add_context(input, day, lists, recognition, true, false)
}

fn parse_quick_add_context(
    input: &str,
    today: NaiveDate,
    lists: &[String],
    recognition: Recognition,
    time_only: bool,
    recognize_horizons: bool,
) -> ParsedTask {
    let words: Vec<&str> = input.split_whitespace().collect();
    let lower: Vec<String> = words.iter().map(|w| w.to_lowercase()).collect();
    let mut used = vec![false; words.len()];
    let mut parsed = ParsedTask::default();
    // With "Remove text in tasks" off, recognized date words are marked here and stay in the title.
    let mut dates_used = vec![false; words.len()];
    // Tracks whether `parsed.due_date` was preceded by `"до"` or `"by"` so a second non-by date
    // promotes the `"до/by"` date to `deadline` ("До пятницы сделать отчёт завтра").
    let mut due_from_by = false;

    let mut i = 0;
    while i < words.len() {
        let word = lower[i].as_str();

        if recognition.tags
            && let Some(raw_tag) = words[i].strip_prefix('#')
        {
            let tag: String = raw_tag.chars().filter(|c| !c.is_ascii_control()).collect();
            if !tag.is_empty() {
                if !parsed.tags.iter().any(|t: &String| t.to_lowercase() == tag.to_lowercase()) {
                    parsed.tags.push(tag);
                }
                used[i] = recognition.remove_tag_text;
            }
        } else if let Some(list) = word
            .strip_prefix('^')
            .or_else(|| word.strip_prefix('~'))
            .and_then(|name| {
                let needle = name.trim_matches('/');
                if needle.is_empty() {
                    return None;
                }
                lists
                    .iter()
                    .find(|l| l.to_lowercase() == needle)
                    .or_else(|| {
                        needle.contains('/').then(|| {
                            let suffix = format!("/{needle}");
                            lists.iter().find(|l| l.to_lowercase().ends_with(&suffix))
                        })?
                    })
            })
        {
            parsed.list = Some(list.clone());
            used[i] = true;
        } else if let Some(priority) = word.strip_prefix('!').and_then(parse_priority) {
            parsed.priority = Some(priority);
            used[i] = true;
        } else if recognition.dates
            && !time_only
            && parsed.deadline.is_none()
            && let Some((deadline, len)) = parse_explicit_deadline(&lower[i..], today)
        {
            parsed.deadline = Some(deadline);
            let target = if recognition.remove_date_text { &mut used } else { &mut dates_used };
            target[i..i + len].iter_mut().for_each(|u| *u = true);
            i += len;
            continue;
        } else if recognition.dates
            && !time_only
            && parsed.due_date.is_some()
            && parsed.deadline.is_none()
            && matches!(word, "до" | "by")
            && i + 1 < lower.len()
            && let Some((deadline, len)) = parse_date(&lower[i + 1..], today)
        {
            parsed.deadline = Some(deadline);
            let target = if recognition.remove_date_text { &mut used } else { &mut dates_used };
            target[i..i + 1 + len].iter_mut().for_each(|u| *u = true);
            i += 1 + len;
            continue;
        } else if recognition.dates
            && !time_only
            && parsed.repeat.is_none()
            && let Some((repeat, implied_weekday, len)) = parse_repeat(&lower[i..])
        {
            parsed.repeat = Some(repeat);
            if let Some(wd) = implied_weekday
                && parsed.due_date.is_none()
            {
                let ahead = (wd.num_days_from_monday() as i64
                    - today.weekday().num_days_from_monday() as i64)
                    .rem_euclid(7);
                parsed.due_date = Some(today + Duration::days(ahead));
            }
            if recognition.remove_date_text {
                used[i..i + len].iter_mut().for_each(|u| *u = true);
            } else {
                dates_used[i..i + len].iter_mut().for_each(|u| *u = true);
            }
            i += len;
            continue;
        } else if recognition.dates
            && parsed.due_time.is_none()
            && let Some(time) = parse_time(word)
        {
            parsed.due_time = Some(time);
            mark_with_preposition(if recognition.remove_date_text { &mut used } else { &mut dates_used }, &lower, i, 1);
        } else if recognition.dates
            && recognize_horizons
            && !time_only
            && parsed.due_date.is_none()
            && parsed.horizon.is_none()
            && let Some((horizon, len)) = parse_horizon(&lower[i..], today)
        {
            parsed.horizon = Some(horizon);
            let target = if recognition.remove_date_text { &mut used } else { &mut dates_used };
            if matches!(lower[i].as_str(), "в" | "на" | "in") {
                target[i..i + len].iter_mut().for_each(|u| *u = true);
            } else {
                mark_with_preposition(target, &lower, i, len);
            }
            i += len;
            continue;
        } else if recognition.dates
            && !time_only
            && parsed.due_date.is_none()
            && let Some((date, len)) = parse_date(&lower[i..], today)
        {
            due_from_by = i > 0
                && !used[i - 1]
                && !dates_used[i - 1]
                && matches!(lower[i - 1].as_str(), "до" | "by");
            parsed.due_date = Some(date);
            parsed.explicit_date = true;
            mark_with_preposition(if recognition.remove_date_text { &mut used } else { &mut dates_used }, &lower, i, len);
            i += len;
            continue;
        } else if recognition.dates
            && !time_only
            && due_from_by
            && parsed.deadline.is_none()
            && let Some((do_date, len)) = parse_date(&lower[i..], today)
        {
            // Promote the earlier "до/by <date>" to deadline and use this second date as Do Date.
            parsed.deadline = parsed.due_date;
            parsed.due_date = Some(do_date);
            parsed.explicit_date = true;
            due_from_by = false;
            mark_with_preposition(if recognition.remove_date_text { &mut used } else { &mut dates_used }, &lower, i, len);
            i += len;
            continue;
        }
        i += 1;
    }

    // A time without a date means today, as in TickTick.
    if parsed.due_time.is_some() && parsed.due_date.is_none() {
        parsed.due_date = Some(today);
    }
    // Exact due dates take precedence over a horizon bucket.
    if parsed.due_date.is_some() {
        parsed.horizon = None;
    }

    // Recognized words are those marked used, and kept date words; tags kept in the title too.
    let starts: Vec<usize> = words.iter().map(|w| w.as_ptr() as usize - input.as_ptr() as usize).collect();
    let recognized = |i: usize| {
        used[i]
            || dates_used[i]
            || (recognition.tags
                && words[i]
                    .strip_prefix('#')
                    .is_some_and(|t| t.chars().any(|c| !c.is_ascii_control())))
    };
    for i in 0..words.len() {
        if !recognized(i) {
            continue;
        }
        let (start, end) = (starts[i], starts[i] + words[i].len());
        match parsed.spans.last_mut() {
            Some(last) if i > 0 && recognized(i - 1) && !words[i].starts_with('#') && !words[i - 1].starts_with('#') => last.end = end,
            _ => parsed.spans.push(start..end),
        }
    }

    parsed.title = words
        .iter()
        .zip(&used)
        .filter(|(_, used)| !**used)
        .map(|(w, _)| *w)
        .collect::<Vec<_>>()
        .join(" ");
    parsed
}

/// Recognizes explicit deadline tokens at the start of `words`:
/// - braced Todoist-style dates: `{dec 18}`, `{friday}`, `{in 3 days}`, `{18 дек}`, `{через неделю}`;
/// - keyword prefixes: `deadline <date>`, `dl <date>`, `дедлайн <дата>`, `截止 <дата>`,
///   `due by <date>`, `к сроку <дата>`.
fn parse_explicit_deadline(words: &[String], today: NaiveDate) -> Option<(NaiveDate, usize)> {
    let first = words.first()?.as_str();
    if first.starts_with('{') {
        let max_end = words.len().min(5);
        for end in 0..max_end {
            if !words[end].ends_with('}') {
                continue;
            }
            let mut inner: Vec<String> = Vec::with_capacity(end + 1);
            for (idx, token) in words[..=end].iter().enumerate() {
                let mut s = token.as_str();
                if idx == 0 {
                    s = s.strip_prefix('{').unwrap_or(s);
                }
                if idx == end {
                    s = s.strip_suffix('}').unwrap_or(s);
                }
                if !s.is_empty() {
                    inner.push(s.to_owned());
                }
            }
            if !inner.is_empty()
                && let Some((date, used_len)) = parse_date(&inner, today)
                && used_len == inner.len()
            {
                return Some((date, end + 1));
            }
            break;
        }
    }
    if matches!(first, "deadline" | "dl" | "дедлайн" | "截止") && words.len() >= 2 {
        let rest = &words[1..];
        let skip = if rest.len() >= 2 && matches!(rest[0].as_str(), "до" | "к" | "by" | "on" | ":") {
            1
        } else {
            0
        };
        if let Some((date, len)) = parse_date(&rest[skip..], today) {
            return Some((date, 1 + skip + len));
        }
    }
    if words.len() >= 3
        && ((first == "due" && words[1] == "by") || (first == "к" && words[1] == "сроку"))
        && let Some((date, len)) = parse_date(&words[2..], today)
    {
        return Some((date, 2 + len));
    }
    None
}

/// Marks `len` words starting at `start`, plus a preposition right before them.
fn mark_with_preposition(used: &mut [bool], lower: &[String], start: usize, len: usize) {
    used[start..start + len].iter_mut().for_each(|u| *u = true);
    if start > 0
        && !used[start - 1]
        && matches!(
            lower[start - 1].as_str(),
            "в" | "во" | "на" | "к" | "до" | "at" | "on" | "by" | "next" | "am" | "um" | "bis" | "à" | "às" | "alle"
        )
    {
        used[start - 1] = true;
    }
}

/// A repeat rule at the start of `words`, an optional implied weekday (e.g. "every monday"),
/// and how many words it took.
fn parse_repeat(words: &[String]) -> Option<(Recurrence, Option<Weekday>, usize)> {
    let single = |word: &str| {
        Some(match word {
            "daily" | "ежедневно" | "每天" | "täglich" | "diario" | "diariamente" | "毎日"
            | "quotidien" | "quotidiennement" | "매일" | "codziennie" | "giornaliero"
            | "quotidianamente" | "günlük" => Frequency::Daily,
            "weekly" | "еженедельно" | "每周" | "每週" | "wöchentlich" | "semanal"
            | "semanalmente" | "毎週" | "hebdomadaire" | "매주" | "cotygodniowo"
            | "settimanale" | "settimanalmente" | "haftalık" => Frequency::Weekly,
            "monthly" | "ежемесячно" | "每月" | "monatlich" | "mensual" | "mensualmente"
            | "毎月" | "mensuel" | "mensal" | "mensalmente" | "매월" | "매달"
            | "comiesięcznie" | "mensile" | "mensilmente" | "aylık" => Frequency::Monthly,
            "yearly" | "annually" | "ежегодно" | "每年" | "jährlich" | "anual" | "anualmente"
            | "毎年" | "annuel" | "annuellement" | "매년" | "corocznie" | "annuale"
            | "annualmente" | "yıllık" => Frequency::Yearly,
            _ => return None,
        })
    };
    if let Some(frequency) = single(&words[0]) {
        return Some((Recurrence::new(frequency, 1), None, 1));
    }
    if matches!(words[0].as_str(), "biweekly" | "fortnightly" | "每两周" | "每兩週" | "隔週") {
        return Some((Recurrence::new(Frequency::Weekly, 2), None, 1));
    }
    if matches!(words[0].as_str(), "每周末" | "每週末") {
        let mut r = Recurrence::new(Frequency::Weekly, 1);
        r.weekdays = 0b0110_0000;
        return Some((r, Some(Weekday::Sat), 1));
    }
    if let Some(rest) = words[0].strip_prefix("每")
        && let Some(weekday) = parse_weekday(rest)
    {
        let mut r = Recurrence::new(Frequency::Weekly, 1);
        r.weekdays = 1u8 << weekday.num_days_from_monday();
        return Some((r, Some(weekday), 1));
    }
    if matches!(words[0].as_str(), "weekdays" | "workdays" | "工作日" | "werktags" | "平日" | "평일") {
        let mut r = Recurrence::new(Frequency::Weekly, 1);
        r.weekdays = 0b0001_1111;
        return Some((r, None, 1));
    }
    if words[0] == "по" && words.len() >= 2 && matches!(words[1].as_str(), "будням" | "будни") {
        let mut r = Recurrence::new(Frequency::Weekly, 1);
        r.weekdays = 0b0001_1111;
        return Some((r, None, 2));
    }
    if words[0] == "по" && words.len() >= 2 && matches!(words[1].as_str(), "выходным" | "выходные") {
        let mut r = Recurrence::new(Frequency::Weekly, 1);
        r.weekdays = 0b0110_0000;
        return Some((r, Some(Weekday::Sat), 2));
    }
    if !matches!(
        words[0].as_str(),
        "every"
            | "каждый"
            | "каждую"
            | "каждое"
            | "каждые"
            | "jeden"
            | "jede"
            | "jedes"
            | "cada"
            | "chaque"
            | "ogni"
            | "her"
    ) || words.len() < 2
    {
        return None;
    }
    if matches!(words[1].as_str(), "weekday" | "workday" | "будний" | "рабочий") {
        let mut r = Recurrence::new(Frequency::Weekly, 1);
        r.weekdays = 0b0001_1111;
        let len = if words.len() >= 3 && matches!(words[2].as_str(), "день" | "day") { 3 } else { 2 };
        return Some((r, None, len));
    }
    if matches!(words[1].as_str(), "weekend" | "выходные") {
        let mut r = Recurrence::new(Frequency::Weekly, 1);
        r.weekdays = 0b0110_0000;
        return Some((r, Some(Weekday::Sat), 2));
    }
    if let Some(weekday) = parse_weekday(&words[1]) {
        let mut r = Recurrence::new(Frequency::Weekly, 1);
        r.weekdays = 1u8 << weekday.num_days_from_monday();
        return Some((r, Some(weekday), 2));
    }
    let (interval, unit, len) = if words[1] == "other" && words.len() >= 3 {
        (2, words[2].as_str(), 3)
    } else {
        match words[1].parse::<u32>() {
            Ok(n) if words.len() >= 3 => (n, words[2].as_str(), 3),
            Ok(_) => return None,
            Err(_) => (1, words[1].as_str(), 2),
        }
    };
    let frequency = if unit.starts_with("day")
        || unit.starts_with("дн")
        || unit.starts_with("ден")
        || unit.starts_with("tag")
        || unit.starts_with("día")
        || unit.starts_with("dia")
        || unit.starts_with("jour")
        || unit.starts_with("giorn")
        || unit.starts_with("dzień")
        || unit.starts_with("dni")
        || unit.starts_with("gün")
    {
        Frequency::Daily
    } else if unit.starts_with("week")
        || unit.starts_with("недел")
        || unit.starts_with("woch")
        || unit.starts_with("seman")
        || unit.starts_with("semain")
        || unit.starts_with("settiman")
        || unit.starts_with("tydz")
        || unit.starts_with("tygod")
        || unit.starts_with("hafta")
    {
        Frequency::Weekly
    } else if unit.starts_with("month")
        || unit.starts_with("месяц")
        || unit.starts_with("monat")
        || unit.starts_with("mes")
        || unit.starts_with("mês")
        || unit.starts_with("mois")
        || unit.starts_with("mies")
        || unit == "ay"
    {
        Frequency::Monthly
    } else if unit.starts_with("year")
        || unit.starts_with("год")
        || unit.starts_with("лет")
        || unit.starts_with("jahr")
        || unit.starts_with("año")
        || unit.starts_with("ano")
        || unit.starts_with("ann")
        || unit.starts_with("rok")
        || unit.starts_with("yıl")
    {
        Frequency::Yearly
    } else {
        return None;
    };
    Some((Recurrence::new(frequency, interval), None, len))
}

fn parse_priority(value: &str) -> Option<Priority> {
    match value {
        "1" | "p1" | "h" | "high" | "!!" | "высокий" | "в" | "高" => Some(Priority::High),
        "2" | "p2" | "m" | "med" | "medium" | "!" | "средний" | "с" | "中" => Some(Priority::Medium),
        "3" | "p3" | "l" | "low" | "низкий" | "н" | "低" => Some(Priority::Low),
        _ => None,
    }
}

fn parse_time(word: &str) -> Option<NaiveTime> {
    match word {
        "morning" | "утром" | "早上" | "morgens" | "朝" | "matin" | "manhã" | "아침" | "오전"
        | "rano" | "mattina" | "sabah" => return NaiveTime::from_hms_opt(9, 0, 0),
        "noon" | "днём" | "днем" | "中午" | "mittags" | "mediodía" | "正午" | "midi"
        | "meio-dia" | "정오" | "점심" | "południe" | "mezzogiorno" | "öğle" | "öğlen" => {
            return NaiveTime::from_hms_opt(12, 0, 0);
        }
        "afternoon" | "下午" | "nachmittags" | "tarde" | "午後" | "après-midi" | "오후"
        | "popołudnie" | "pomeriggio" => return NaiveTime::from_hms_opt(14, 0, 0),
        "evening" | "tonight" | "вечером" | "晚上" | "abends" | "noche" | "夜" | "夕方"
        | "soir" | "noite" | "저녁" | "밤" | "wieczorem" | "sera" | "akşam" => {
            return NaiveTime::from_hms_opt(19, 0, 0);
        }
        _ => {}
    }
    let (clock, pm) = match word.strip_suffix("pm") {
        Some(clock) => (clock, Some(true)),
        None => match word.strip_suffix("am") {
            Some(clock) => (clock, Some(false)),
            None => (word.strip_suffix("ч").unwrap_or(word), None),
        },
    };
    let has_suffix = clock.len() != word.len();
    let (hours, minutes) = match clock.split_once(':') {
        Some((h, m)) if m.len() == 2 => (h, m.parse::<u32>().ok()?),
        Some(_) => return None,
        // A bare number is a time only with a suffix: "6pm", "18ч".
        None if has_suffix => (clock, 0),
        None => return None,
    };
    if hours.is_empty() || hours.len() > 2 {
        return None;
    }
    let mut hours: u32 = hours.parse().ok()?;
    if let Some(pm) = pm {
        if !(1..=12).contains(&hours) {
            return None;
        }
        hours = match (hours, pm) {
            (12, false) => 0,
            (12, true) => 12,
            (h, true) => h + 12,
            (h, false) => h,
        };
    }
    NaiveTime::from_hms_opt(hours, minutes, 0)
}

/// Natural-language horizon phrases (EN / RU / ZH_CN) at the start of `words`.
/// Intentionally leaves `"next week"`, `"через неделю"`, and `"下周"` to exact-date parsing.
fn parse_horizon(words: &[String], today: NaiveDate) -> Option<(Horizon, usize)> {
    let w0 = words.first()?.as_str();
    let w1 = words.get(1).map(String::as_str);
    let w2 = words.get(2).map(String::as_str);

    if let (Some(a), Some(b)) = (w1, w2) {
        match (w0, a, b) {
            ("на", "этой", "неделе") => return Some((Horizon::current_week(today), 3)),
            ("в", "этом", "месяце") => return Some((Horizon::current_month(today), 3)),
            ("в", "следующем", "месяце") => return Some((Horizon::current_month(today).shift(1), 3)),
            ("в", "этом", "квартале") => return Some((Horizon::current_quarter(today), 3)),
            ("в", "следующем", "квартале") => return Some((Horizon::current_quarter(today).shift(1), 3)),
            ("в", "этом", "году") => return Some((Horizon::current_year(today), 3)),
            ("в", "следующем", "году") => return Some((Horizon::current_year(today).shift(1), 3)),
            _ => {}
        }
    }

    if let Some(a) = w1 {
        match (w0, a) {
            ("this", "week") | ("эта", "неделя") | ("эту", "неделю") | ("этой", "неделе") => {
                return Some((Horizon::current_week(today), 2));
            }
            ("this", "month") | ("этот", "месяц") | ("этом", "месяце") => {
                return Some((Horizon::current_month(today), 2));
            }
            ("next", "month") | ("следующий", "месяц") | ("следующем", "месяце") => {
                return Some((Horizon::current_month(today).shift(1), 2));
            }
            ("this", "quarter") | ("этот", "квартал") | ("этом", "квартале") => {
                return Some((Horizon::current_quarter(today), 2));
            }
            ("next", "quarter") | ("следующий", "квартал") | ("следующем", "квартале") => {
                return Some((Horizon::current_quarter(today).shift(1), 2));
            }
            ("this", "year") | ("этот", "год") | ("этом", "году") => {
                return Some((Horizon::current_year(today), 2));
            }
            ("next", "year") | ("следующий", "год") | ("следующем", "году") => {
                return Some((Horizon::current_year(today).shift(1), 2));
            }
            ("in", "life") | ("на", "жизнь") | ("цель", "жизни") => {
                return Some((Horizon::Life, 2));
            }
            _ => {}
        }
    }

    match w0 {
        "本周" => Some((Horizon::current_week(today), 1)),
        "本月" => Some((Horizon::current_month(today), 1)),
        "下个月" => Some((Horizon::current_month(today).shift(1), 1)),
        "本季度" => Some((Horizon::current_quarter(today), 1)),
        "下季度" => Some((Horizon::current_quarter(today).shift(1), 1)),
        "今年" => Some((Horizon::current_year(today), 1)),
        "明年" => Some((Horizon::current_year(today).shift(1), 1)),
        "人生目标" => Some((Horizon::Life, 1)),
        _ => None,
    }
}

/// A date at the start of `words` and how many words it took.
fn parse_date(words: &[String], today: NaiveDate) -> Option<(NaiveDate, usize)> {
    let first = words[0].as_str();
    match first {
        "сегодня" | "today" | "今天" | "heute" | "hoy" | "今日" | "aujourd'hui" | "hoje"
        | "오늘" | "dzisiaj" | "dziś" | "oggi" | "bugün" => return Some((today, 1)),
        "завтра" | "tomorrow" | "明天" | "morgen" | "mañana" | "明日" | "demain" | "amanhã"
        | "내일" | "jutro" | "domani" | "yarın" => return Some((today + Duration::days(1), 1)),
        "послезавтра" | "后天" | "後天" | "übermorgen" | "明後日" | "après-demain" | "모레"
        | "pojutrze" | "dopodomani" => return Some((today + Duration::days(2), 1)),
        "下周" | "下週" | "来週" | "다음주" => return Some((today + Duration::days(7), 1)),
        "下个月" | "下個月" | "来月" | "다음달" => {
            return today.checked_add_months(Months::new(1)).map(|d| (d, 1));
        }
        "明年" | "来年" | "내년" => {
            return today.checked_add_months(Months::new(12)).map(|d| (d, 1));
        }
        "weekend" | "выходные" | "выходных" | "周末" | "週末" | "wochenende" | "week-end"
        | "주말" => {
            let ahead = (Weekday::Sat.num_days_from_monday() as i64
                - today.weekday().num_days_from_monday() as i64)
                .rem_euclid(7);
            return Some((today + Duration::days(ahead), 1));
        }
        _ => {}
    }
    if let Some(rest) = first.strip_prefix("下周").or_else(|| first.strip_prefix("下週"))
        && let Some(weekday) = parse_weekday(&format!("周{rest}"))
    {
        let days_to_next_mon = 7 - today.weekday().num_days_from_monday() as i64;
        return Some((today + Duration::days(days_to_next_mon + weekday.num_days_from_monday() as i64), 1));
    }
    if first == "day"
        && words.len() >= 3
        && words[1] == "after"
        && words[2] == "tomorrow"
    {
        return Some((today + Duration::days(2), 3));
    }
    if matches!(first, "this" | "эти" | "этих")
        && words.len() >= 2
        && matches!(words[1].as_str(), "weekend" | "выходные" | "выходных")
    {
        let ahead = (Weekday::Sat.num_days_from_monday() as i64
            - today.weekday().num_days_from_monday() as i64)
            .rem_euclid(7);
        return Some((today + Duration::days(ahead), 2));
    }
    if matches!(first, "next" | "следующая" | "следующую" | "следующей" | "следующий" | "следующем" | "следующее")
        && words.len() >= 2
    {
        if matches!(words[1].as_str(), "week" | "неделя" | "неделю" | "неделе") {
            return Some((today + Duration::days(7), 2));
        }
        if matches!(words[1].as_str(), "month" | "месяц" | "месяце") {
            return today.checked_add_months(Months::new(1)).map(|d| (d, 2));
        }
        if matches!(words[1].as_str(), "year" | "год" | "году") {
            return today.checked_add_months(Months::new(12)).map(|d| (d, 2));
        }
        if let Some(weekday) = parse_weekday(&words[1]) {
            let days_to_next_mon = 7 - today.weekday().num_days_from_monday() as i64;
            return Some((today + Duration::days(days_to_next_mon + weekday.num_days_from_monday() as i64), 2));
        }
    }
    if let Some(weekday) = parse_weekday(first) {
        let ahead = (weekday.num_days_from_monday() as i64
            - today.weekday().num_days_from_monday() as i64)
            .rem_euclid(7);
        // The same weekday as today means next week.
        let ahead = if ahead == 0 { 7 } else { ahead };
        return Some((today + Duration::days(ahead), 1));
    }
    if matches!(first, "через" | "in") && words.len() >= 2 {
        let (count, unit, len) = match words[1].parse::<u32>() {
            Ok(n) if words.len() >= 3 => (n, words[2].as_str(), 3),
            Ok(_) => return None,
            Err(_) => (1, words[1].as_str(), 2),
        };
        return shift(today, count, unit).map(|date| (date, len));
    }
    if let Some(stem) = first.strip_suffix("天后")
        && let Ok(n) = stem.parse::<u32>()
    {
        return today
            .checked_add_signed(Duration::days(i64::from(n)))
            .map(|date| (date, 1));
    }
    if let Some(stem) = first.strip_suffix("周后")
        && let Ok(n) = stem.parse::<u32>()
    {
        return today
            .checked_add_signed(Duration::weeks(i64::from(n)))
            .map(|date| (date, 1));
    }
    if let Some(stem) = first.strip_suffix("个月后")
        && let Ok(n) = stem.parse::<u32>()
    {
        return today.checked_add_months(Months::new(n)).map(|d| (d, 1));
    }
    if let Some(date) = parse_numeric_date(first, today) {
        return Some((date, 1));
    }
    if words.len() >= 2
        && let Some(month) = parse_month(&words[1])
    {
        let raw_day = first
            .strip_suffix("st")
            .or_else(|| first.strip_suffix("nd"))
            .or_else(|| first.strip_suffix("rd"))
            .or_else(|| first.strip_suffix("th"))
            .unwrap_or(first);
        if let Ok(day) = raw_day.parse::<u32>() {
            let date = next_month_day(today, month, day)?;
            return Some((date, 2));
        }
    }
    if words.len() >= 2
        && let Some(month) = parse_month(first)
    {
        let raw_day = words[1]
            .strip_suffix("st")
            .or_else(|| words[1].strip_suffix("nd"))
            .or_else(|| words[1].strip_suffix("rd"))
            .or_else(|| words[1].strip_suffix("th"))
            .unwrap_or(&words[1]);
        if let Ok(day) = raw_day.parse::<u32>() {
            let date = next_month_day(today, month, day)?;
            return Some((date, 2));
        }
    }
    None
}

/// Returns the next occurrence of `(month, day)` on or after `today`, advancing across non-leap
/// years for February 29 (up to 8 years for century non-leap years such as 2100).
fn next_month_day(today: NaiveDate, month: u32, day: u32) -> Option<NaiveDate> {
    for offset in 0..=8 {
        let year = today.year().checked_add(offset)?;
        if let Some(date) = NaiveDate::from_ymd_opt(year, month, day)
            && date >= today
        {
            return Some(date);
        }
    }
    None
}

fn shift(today: NaiveDate, count: u32, unit: &str) -> Option<NaiveDate> {
    let unit = unit.trim_end_matches(|c: char| !c.is_alphabetic());
    if unit.starts_with("дн") || unit.starts_with("ден") || unit.starts_with("day") {
        today.checked_add_signed(Duration::days(i64::from(count)))
    } else if unit.starts_with("недел") || unit.starts_with("week") {
        today.checked_add_signed(Duration::weeks(i64::from(count)))
    } else if unit.starts_with("месяц") || unit.starts_with("month") {
        today.checked_add_months(Months::new(count))
    } else if unit.starts_with("год") || unit.starts_with("лет") || unit.starts_with("year") {
        let months = count.checked_mul(12)?;
        today.checked_add_months(Months::new(months))
    } else {
        None
    }
}

fn parse_numeric_date(word: &str, today: NaiveDate) -> Option<NaiveDate> {
    if let Ok(date) = NaiveDate::parse_from_str(word, "%Y-%m-%d") {
        return Some(date);
    }
    if let Ok(date) = NaiveDate::parse_from_str(word, "%Y/%m/%d") {
        return Some(date);
    }
    let num = |s: &str| s.parse::<u32>().ok();
    let dot_parts: Vec<&str> = word.split('.').collect();
    match dot_parts.as_slice() {
        [d, m] if d.len() <= 2 && m.len() <= 2 => {
            return next_month_day(today, num(m)?, num(d)?);
        }
        [d, m, y] if d.len() <= 2 && m.len() <= 2 && y.len() == 4 => {
            return NaiveDate::from_ymd_opt(y.parse().ok()?, num(m)?, num(d)?);
        }
        _ => {}
    }
    let slash_parts: Vec<&str> = word.split('/').collect();
    match slash_parts.as_slice() {
        [m, d] if m.len() <= 2 && d.len() <= 2 => {
            next_month_day(today, num(m)?, num(d)?)
        }
        [m, d, y] if m.len() <= 2 && d.len() <= 2 && y.len() == 4 => {
            NaiveDate::from_ymd_opt(y.parse().ok()?, num(m)?, num(d)?)
        }
        _ => None,
    }
}

fn parse_weekday(word: &str) -> Option<Weekday> {
    Some(match word {
        "пн" | "понедельник" | "понедельника" | "понедельнику" | "mon" | "monday" | "周一" | "週一" | "星期一" | "montag"
        | "lunes" | "月曜" | "月曜日" | "lundi" | "segunda" | "segunda-feira" | "월요일"
        | "poniedziałek" | "poniedzialek" | "lunedì" | "lunedi" | "pazartesi" => Weekday::Mon,
        "вт" | "вторник" | "вторника" | "вторнику" | "tue" | "tuesday" | "周二" | "週二" | "星期二" | "dienstag"
        | "martes" | "火曜" | "火曜日" | "mardi" | "terça" | "terca" | "terça-feira"
        | "화요일" | "wtorek" | "martedì" | "martedi" | "salı" | "sali" => Weekday::Tue,
        "ср" | "среда" | "среду" | "среды" | "среде" | "wed" | "wednesday" | "周三" | "週三" | "星期三"
        | "mittwoch" | "miércoles" | "miercoles" | "水曜" | "水曜日" | "mercredi" | "quarta"
        | "quarta-feira" | "수요일" | "środa" | "sroda" | "mercoledì" | "mercoledi"
        | "çarşamba" | "carsamba" => Weekday::Wed,
        "чт" | "четверг" | "четверга" | "четвергу" | "thu" | "thursday" | "周四" | "週四" | "星期四" | "donnerstag"
        | "jueves" | "木曜" | "木曜日" | "jeudi" | "quinta" | "quinta-feira" | "목요일"
        | "czwartek" | "giovedì" | "giovedi" | "perşembe" | "persembe" => Weekday::Thu,
        "пт" | "пятница" | "пятницу" | "пятницы" | "пятнице" | "fri" | "friday" | "周五" | "週五" | "星期五"
        | "freitag" | "viernes" | "金曜" | "金曜日" | "vendredi" | "sexta" | "sexta-feira"
        | "금요일" | "piątek" | "piatek" | "venerdì" | "venerdi" | "cuma" => Weekday::Fri,
        "сб" | "суббота" | "субботу" | "субботы" | "субботе" | "sat" | "saturday" | "周六" | "週六" | "星期六"
        | "samstag" | "sábado" | "sabado" | "土曜" | "土曜日" | "samedi" | "토요일"
        | "sobota" | "sabato" | "cumartesi" => Weekday::Sat,
        "вс" | "воскресенье" | "воскресенья" | "воскресенью" | "sun" | "sunday" | "周日" | "週日" | "星期日" | "星期天"
        | "sonntag" | "domingo" | "日曜" | "日曜日" | "dimanche" | "일요일" | "niedziela"
        | "domenica" | "pazar" => Weekday::Sun,
        _ => return None,
    })
}

/// Month by full name or common abbreviation across supported languages.
/// Exact forms only, so that "5 marbles" is not read as 5 March.
fn parse_month(word: &str) -> Option<u32> {
    const FORMS: [&[&str]; 12] = [
        &[
            "jan", "january", "янв", "январь", "января", "januar", "enero", "janvier",
            "janeiro", "styczeń", "stycznia", "gennaio", "ocak",
        ],
        &[
            "feb", "february", "фев", "февр", "февраль", "февраля", "februar", "febrero",
            "février", "fevrier", "fevereiro", "luty", "lutego", "febbraio", "şubat", "subat",
        ],
        &[
            "mar", "march", "мар", "март", "марта", "märz", "marz", "marzo", "mars", "março",
            "marco", "marzec", "marca", "mart",
        ],
        &[
            "apr", "april", "апр", "апрель", "апреля", "abril", "avril", "kwiecień", "kwietnia",
            "aprile", "nisan",
        ],
        &[
            "may", "май", "мая", "mai", "mayo", "maio", "maj", "maja", "maggio", "mayıs", "mayis",
        ],
        &[
            "jun", "june", "июн", "июнь", "июня", "juni", "junio", "juin", "junho", "czerwiec",
            "czerwca", "giugno", "haziran",
        ],
        &[
            "jul", "july", "июл", "июль", "июля", "juli", "julio", "juillet", "julho", "lipiec",
            "lipca", "luglio", "temmuz",
        ],
        &[
            "aug", "august", "авг", "август", "августа", "agosto", "août", "aout", "sierpień",
            "sierpnia", "ağustos", "agustos",
        ],
        &[
            "sep", "sept", "september", "сен", "сент", "сентябрь", "сентября", "septiembre",
            "septembre", "setembro", "wrzesień", "września", "settembre", "eylül", "eylul",
        ],
        &[
            "oct", "october", "окт", "октябрь", "октября", "oktober", "octubre", "octobre",
            "outubro", "październik", "października", "ottobre", "ekim",
        ],
        &[
            "nov", "november", "ноя", "нояб", "ноябрь", "ноября", "noviembre", "novembre",
            "novembro", "listopad", "listopada", "kasım", "kasim",
        ],
        &[
            "dec", "december", "дек", "декабрь", "декабря", "dezember", "diciembre", "décembre",
            "decembre", "dezembro", "grudzień", "grudnia", "dicembre", "aralık", "aralik",
        ],
    ];
    let word = word.trim_end_matches('.');
    FORMS.iter().position(|forms| forms.contains(&word)).map(|i| i as u32 + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_cell_recognizes_time_without_consuming_date_words() {
        let day = NaiveDate::from_ymd_opt(2028, 7, 6).unwrap();
        let parsed = parse_quick_add_on_day("Plan tomorrow 9am #work", day, &[], Recognition::default());
        assert_eq!(parsed.title, "Plan tomorrow");
        assert_eq!(parsed.due_date, Some(day));
        assert_eq!(parsed.due_time, NaiveTime::from_hms_opt(9, 0, 0));
        assert!(!parsed.explicit_date);
        assert_eq!(parsed.tags, ["work"]);
    }

    // 18 October 2026 is a Sunday.
    fn today() -> NaiveDate {
        d(2026, 10, 18)
    }

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    fn t(h: u32, m: u32) -> Option<NaiveTime> {
        NaiveTime::from_hms_opt(h, m, 0)
    }

    fn date(input: &str) -> Option<NaiveDate> {
        parse_quick_add(input, today(), &[]).due_date
    }

    #[test]
    fn plain_title_is_untouched() {
        let p = parse_quick_add("  Buy   milk ", today(), &[]);
        assert_eq!(p, ParsedTask { title: "Buy milk".into(), ..Default::default() });
    }

    #[test]
    fn full_example() {
        let p = parse_quick_add("Buy milk tomorrow at 6pm #home !1", today(), &[]);
        assert_eq!(p.title, "Buy milk");
        assert_eq!(p.due_date, Some(d(2026, 10, 19)));
        assert_eq!(p.due_time, t(18, 0));
        assert_eq!(p.tags, ["home"]);
        assert_eq!(p.priority, Some(Priority::High));
    }

    #[test]
    fn relative_dates() {
        assert_eq!(date("x today"), Some(today()));
        assert_eq!(date("x in 3 days"), Some(d(2026, 10, 21)));
        assert_eq!(date("x in 2 weeks"), Some(d(2026, 11, 1)));
        assert_eq!(date("x in 1 month"), Some(d(2026, 11, 18)));
    }

    #[test]
    fn oversized_relative_dates_are_ignored_without_panicking() {
        for input in [
            "in 1000000000 days",
            "in 1000000000 weeks",
            "in 1000000000 months",
            "in 1000000000 years",
            "1000000000天后",
            "1000000000周后",
        ] {
            let parsed = parse_quick_add(input, today(), &[]);
            assert_eq!(parsed.due_date, None, "input={input:?}");
        }
    }

    #[test]
    fn weekdays_point_forward() {
        assert_eq!(date("report on friday"), Some(d(2026, 10, 23)));
        assert_eq!(date("report mon"), Some(d(2026, 10, 19)));
        // Today is Sunday, so "sunday" means next week.
        assert_eq!(date("report next sunday"), Some(d(2026, 10, 25)));
        assert_eq!(parse_quick_add("report next sunday", today(), &[]).title, "report");
    }

    #[test]
    fn absolute_dates() {
        assert_eq!(date("x 13.11"), Some(d(2026, 11, 13)));
        assert_eq!(date("x 01.03"), Some(d(2027, 3, 1)));
        assert_eq!(date("x 13.11.2027"), Some(d(2027, 11, 13)));
        assert_eq!(date("x 2026-12-31"), Some(d(2026, 12, 31)));
        assert_eq!(date("x 13 nov"), Some(d(2026, 11, 13)));
        assert_eq!(date("x nov 13"), Some(d(2026, 11, 13)));
        assert_eq!(date("x nov 13th"), Some(d(2026, 11, 13)));
        assert_eq!(date("x march 5"), Some(d(2027, 3, 5)));
        assert_eq!(date("x by 5 march"), Some(d(2027, 3, 5)));
        // When horizons are disabled, "next month" / "следующий месяц" / "下个月" parse as +1 month exact dates.
        let date_no_h = |input: &str| {
            parse_quick_add_with_horizons(input, today(), &[], Recognition::default(), false).due_date
        };
        assert_eq!(date_no_h("x next month"), Some(d(2026, 11, 18)));
        assert_eq!(date_no_h("x следующий месяц"), Some(d(2026, 11, 18)));
        assert_eq!(date_no_h("x 下个月"), Some(d(2026, 11, 18)));
        // 2026-10-18 is Sunday, so upcoming Saturday is 2026-10-24.
        assert_eq!(date("x this weekend"), Some(d(2026, 10, 24)));
        assert_eq!(date("x выходные"), Some(d(2026, 10, 24)));
        assert_eq!(parse_quick_add("call mom завтра вечером", today(), &[]).due_time, t(19, 0));
        assert_eq!(parse_quick_add("standup tomorrow morning", today(), &[]).due_time, t(9, 0));
        assert_eq!(parse_quick_add("Pay rent by 5 march", today(), &[]).title, "Pay rent");
    }

    #[test]
    fn times() {
        let time = |s: &str| parse_quick_add(s, today(), &[]).due_time;
        assert_eq!(time("x 9:05"), t(9, 5));
        assert_eq!(time("x 6:30am"), t(6, 30));
        assert_eq!(time("x 12am"), t(0, 0));
        assert_eq!(time("x 12pm"), t(12, 0));
        assert_eq!(time("x 13pm"), None);
        // A time without a date is for today.
        let p = parse_quick_add("standup 9am", today(), &[]);
        assert_eq!((p.title.as_str(), p.due_date, p.due_time), ("standup", Some(today()), t(9, 0)));
    }

    #[test]
    fn russian_keywords() {
        let p = parse_quick_add("Купить молоко завтра в 18:00 #дом !высокий", today(), &[]);
        assert_eq!(p.title, "Купить молоко");
        assert_eq!((p.due_date, p.due_time), (Some(d(2026, 10, 19)), t(18, 0)));
        assert_eq!(p.priority, Some(Priority::High));
        assert_eq!(date("x послезавтра"), Some(d(2026, 10, 20)));
        assert_eq!(date("x через 3 дня"), Some(d(2026, 10, 21)));
        assert_eq!(date("x через неделю"), Some(d(2026, 10, 25)));
        assert_eq!(date("x в пятницу"), Some(d(2026, 10, 23)));
        assert_eq!(date("x 13 ноября"), Some(d(2026, 11, 13)));
        assert_eq!(parse_quick_add("x 9ч", today(), &[]).due_time, t(9, 0));
    }

    #[test]
    fn numbers_and_words_that_are_not_dates_stay() {
        let p = parse_quick_add("Buy 3 apples at the store", today(), &[]);
        assert_eq!((p.title.as_str(), p.due_date), ("Buy 3 apples at the store", None));
        let p = parse_quick_add("Read 25:99 and #", today(), &[]);
        assert_eq!(p.title, "Read 25:99 and #");
        assert_eq!(parse_quick_add("Read page 18", today(), &[]).due_time, None);
        assert_eq!(date("Buy 5 marbles"), None);
    }

    #[test]
    fn repeats() {
        let repeat = |s: &str| parse_quick_add(s, today(), &[]).repeat;
        assert_eq!(repeat("x every day"), Some(Recurrence::new(Frequency::Daily, 1)));
        assert_eq!(repeat("x every 2 weeks"), Some(Recurrence::new(Frequency::Weekly, 2)));
        assert_eq!(repeat("x monthly"), Some(Recurrence::new(Frequency::Monthly, 1)));
        assert_eq!(repeat("x каждую неделю"), Some(Recurrence::new(Frequency::Weekly, 1)));
        assert_eq!(repeat("x ежегодно"), Some(Recurrence::new(Frequency::Yearly, 1)));
        assert_eq!(repeat("x every time"), None);
        let p = parse_quick_add("Water the plants every 3 days at 9am", today(), &[]);
        assert_eq!(p.title, "Water the plants");
        assert_eq!(p.repeat, Some(Recurrence::new(Frequency::Daily, 3)));
        assert_eq!(p.due_time, t(9, 0));
    }

    #[test]
    fn known_lists_only() {
        let lists = ["Work".to_owned()];
        let p = parse_quick_add("Report ^work", today(), &lists);
        assert_eq!((p.title.as_str(), p.list.as_deref()), ("Report", Some("Work")));
        let p = parse_quick_add("Report ^garden", today(), &lists);
        assert_eq!((p.title.as_str(), p.list), ("Report ^garden", None));
    }

    #[test]
    fn recognized_spans() {
        let lists: [String; 0] = [];
        let input = "Call mom tomorrow 9am #work";
        let parsed = parse_quick_add(input, today(), &lists);
        let spans: Vec<&str> = parsed.spans.iter().map(|r| &input[r.clone()]).collect();
        assert_eq!(spans, ["tomorrow 9am", "#work"]);
        assert!(parse_quick_add("just words", today(), &lists).spans.is_empty());
    }

    #[test]
    fn smart_recognition_switches() {
        let lists: [String; 0] = [];
        let off = Recognition { dates: false, tags: false, ..Default::default() };
        let parsed = parse_quick_add_with("Call mom tomorrow #family", today(), &lists, off);
        assert_eq!((parsed.title.as_str(), parsed.due_date, parsed.tags.len()), ("Call mom tomorrow #family", None, 0));

        let keep = Recognition { remove_date_text: false, remove_tag_text: false, ..Default::default() };
        let parsed = parse_quick_add_with("Call mom tomorrow #family", today(), &lists, keep);
        assert_eq!(parsed.title, "Call mom tomorrow #family");
        assert_eq!(parsed.due_date, Some(today() + chrono::Duration::days(1)));
        assert_eq!(parsed.tags, ["family"]);
    }

    #[test]
    fn priorities_and_duplicate_tags() {
        let p = parse_quick_add("x !medium #Home #home #work", today(), &[]);
        assert_eq!(p.priority, Some(Priority::Medium));
        assert_eq!(p.tags, ["Home", "work"]);
        assert_eq!(parse_quick_add("x !3", today(), &[]).priority, Some(Priority::Low));
        assert_eq!(parse_quick_add("hooray!", today(), &[]).title, "hooray!");
    }

    #[test]
    fn weekday_repeats_next_week_and_chinese_tokens() {
        // today() is 2026-10-16 (Friday), so next Monday is 2026-10-19.
        let p = parse_quick_add("Standup every weekday 9:00", today(), &[]);
        assert_eq!(p.title, "Standup");
        assert_eq!(p.repeat.as_ref().map(|r| (r.frequency, r.weekdays)), Some((Frequency::Weekly, 0b0001_1111)));

        let p = parse_quick_add("Sync по будням", today(), &[]);
        assert_eq!(p.title, "Sync");
        assert_eq!(p.repeat.as_ref().map(|r| r.weekdays), Some(0b0001_1111));

        let p = parse_quick_add("Sprint review every monday", today(), &[]);
        assert_eq!(p.title, "Sprint review");
        assert_eq!(p.repeat.as_ref().map(|r| (r.frequency, r.weekdays)), Some((Frequency::Weekly, 1 << 0)));
        assert_eq!(p.due_date, Some(NaiveDate::from_ymd_opt(2026, 10, 19).unwrap()));

        let p = parse_quick_add("Plan sprint next week", today(), &[]);
        assert_eq!(p.title, "Plan sprint");
        assert_eq!(p.due_date, Some(today() + Duration::days(7)));

        let p = parse_quick_add("买菜 明天 每天 !高", today(), &[]);
        assert_eq!(p.title, "买菜");
        assert_eq!(p.due_date, Some(today() + Duration::days(1)));
        assert_eq!(p.repeat, Some(Recurrence::new(Frequency::Daily, 1)));
        assert_eq!(p.priority, Some(Priority::High));
    }

    #[test]
    fn recognizes_slash_dates_ordinal_day_first_next_year_and_zh_relative() {
        let d = |y, m, day| NaiveDate::from_ymd_opt(y, m, day).unwrap();
        assert_eq!(parse_quick_add("Trip 2026/11/25", today(), &[]).due_date, Some(d(2026, 11, 25)));
        assert_eq!(parse_quick_add("Trip 11/25", today(), &[]).due_date, Some(d(2026, 11, 25)));
        assert_eq!(parse_quick_add("Trip 11/25/2027", today(), &[]).due_date, Some(d(2027, 11, 25)));
        assert_eq!(parse_quick_add("Event 13th nov", today(), &[]).due_date, Some(d(2026, 11, 13)));
        assert_eq!(
            parse_quick_add_with_horizons("Renew next year", today(), &[], Recognition::default(), false).due_date,
            Some(d(2027, 10, 18))
        );
        assert_eq!(
            parse_quick_add_with_horizons("Renew 明年", today(), &[], Recognition::default(), false).due_date,
            Some(d(2027, 10, 18))
        );
        assert_eq!(parse_quick_add("汇报 3天后", today(), &[]).due_date, Some(d(2026, 10, 21)));
        assert_eq!(parse_quick_add("复盘 2周后", today(), &[]).due_date, Some(d(2026, 11, 1)));
        assert_eq!(parse_quick_add("体检 1个月后", today(), &[]).due_date, Some(d(2026, 11, 18)));
    }

    #[test]
    fn recognizes_extended_repeat_phrases() {
        let p = parse_quick_add("Water plants every other day", today(), &[]);
        assert_eq!(p.title, "Water plants");
        assert_eq!(p.repeat, Some(Recurrence::new(Frequency::Daily, 2)));

        let p = parse_quick_add("Payroll biweekly", today(), &[]);
        assert_eq!(p.title, "Payroll");
        assert_eq!(p.repeat, Some(Recurrence::new(Frequency::Weekly, 2)));

        let p = parse_quick_add("Clean house every weekend", today(), &[]);
        assert_eq!(p.title, "Clean house");
        assert_eq!(p.repeat.as_ref().map(|r| (r.frequency, r.weekdays)), Some((Frequency::Weekly, 0b0110_0000)));

        let p = parse_quick_add("Уборка по выходным", today(), &[]);
        assert_eq!(p.title, "Уборка");
        assert_eq!(p.repeat.as_ref().map(|r| r.weekdays), Some(0b0110_0000));

        let p = parse_quick_add("周会 每周一", today(), &[]);
        assert_eq!(p.title, "周会");
        assert_eq!(p.repeat.as_ref().map(|r| (r.frequency, r.weekdays)), Some((Frequency::Weekly, 1 << 0)));
    }

    #[test]
    fn recognizes_tilde_list_and_shorthand_priorities() {
        let lists = vec!["Work".to_owned(), "Personal".to_owned()];
        let p = parse_quick_add("Send report ~work !!!", today(), &lists);
        assert_eq!(p.title, "Send report");
        assert_eq!(p.list.as_deref(), Some("Work"));
        assert_eq!(p.priority, Some(Priority::High));

        let p = parse_quick_add("Review PR !m ~personal", today(), &lists);
        assert_eq!(p.title, "Review PR");
        assert_eq!(p.list.as_deref(), Some("Personal"));
        assert_eq!(p.priority, Some(Priority::Medium));

        let p = parse_quick_add("Read book !l", today(), &lists);
        assert_eq!(p.title, "Read book");
        assert_eq!(p.priority, Some(Priority::Low));

        let p = parse_quick_add("Deploy !! !p1", today(), &lists);
        assert_eq!(p.priority, Some(Priority::High));
    }

    #[test]
    fn recognizes_next_weekday_and_day_after_tomorrow() {
        // today() is Sunday 2026-10-18, so next week starts Monday 2026-10-19.
        let p = parse_quick_add("Standup next mon", today(), &[]);
        assert_eq!(p.title, "Standup");
        assert_eq!(p.due_date, NaiveDate::from_ymd_opt(2026, 10, 19));

        let p = parse_quick_add("Релиз следующую пятницу", today(), &[]);
        assert_eq!(p.title, "Релиз");
        assert_eq!(p.due_date, NaiveDate::from_ymd_opt(2026, 10, 23));

        let p = parse_quick_add("复盘 下周三", today(), &[]);
        assert_eq!(p.title, "复盘");
        assert_eq!(p.due_date, NaiveDate::from_ymd_opt(2026, 10, 21));

        let p = parse_quick_add("Doctor day after tomorrow", today(), &[]);
        assert_eq!(p.title, "Doctor");
        assert_eq!(p.due_date, NaiveDate::from_ymd_opt(2026, 10, 20));
    }

    #[test]
    fn parses_feb_29_by_advancing_to_next_leap_year() {
        let non_leap = NaiveDate::from_ymd_opt(2026, 1, 15).unwrap();
        let after_leap = NaiveDate::from_ymd_opt(2028, 3, 1).unwrap();
        let leap_day = NaiveDate::from_ymd_opt(2028, 2, 29).unwrap();

        assert_eq!(
            parse_quick_add("Party 29 feb", non_leap, &[]).due_date,
            NaiveDate::from_ymd_opt(2028, 2, 29)
        );
        assert_eq!(
            parse_quick_add("Party feb 29", after_leap, &[]).due_date,
            NaiveDate::from_ymd_opt(2032, 2, 29)
        );
        assert_eq!(
            parse_quick_add("Party 29.02", after_leap, &[]).due_date,
            NaiveDate::from_ymd_opt(2032, 2, 29)
        );
        assert_eq!(
            parse_quick_add("Party 02/29", leap_day, &[]).due_date,
            Some(leap_day)
        );
        // Invalid calendar dates still do not parse.
        assert_eq!(parse_quick_add("Bad 31 feb", non_leap, &[]).due_date, None);
    }

    #[test]
    fn recognizes_natural_language_horizons_in_en_ru_zh_and_respects_flags() {
        let day = d(2026, 11, 23); // Mon of 2026-W48, Q4
        let cases = [
            ("Ship v2 this week", "Ship v2", Horizon::current_week(day), "this week"),
            ("Сделать отчёт на этой неделе", "Сделать отчёт", Horizon::current_week(day), "на этой неделе"),
            ("Обзор эта неделя", "Обзор", Horizon::current_week(day), "эта неделя"),
            ("发布新版本 本周", "发布新版本", Horizon::current_week(day), "本周"),
            ("Pay taxes this month", "Pay taxes", Horizon::current_month(day), "this month"),
            ("Оплатить в этом месяце", "Оплатить", Horizon::current_month(day), "в этом месяце"),
            ("Бюджет этот месяц", "Бюджет", Horizon::current_month(day), "этот месяц"),
            ("整理财务 本月", "整理财务", Horizon::current_month(day), "本月"),
            ("Plan trip next month", "Plan trip", Horizon::current_month(day).shift(1), "next month"),
            ("Поездка в следующем месяце", "Поездка", Horizon::current_month(day).shift(1), "в следующем месяце"),
            ("Ремонт следующий месяц", "Ремонт", Horizon::current_month(day).shift(1), "следующий месяц"),
            ("体检 下个月", "体检", Horizon::current_month(day).shift(1), "下个月"),
            ("Launch API this quarter", "Launch API", Horizon::current_quarter(day), "this quarter"),
            ("Релиз в этом квартале", "Релиз", Horizon::current_quarter(day), "в этом квартале"),
            ("План этот квартал", "План", Horizon::current_quarter(day), "этот квартал"),
            ("完成目标 本季度", "完成目标", Horizon::current_quarter(day), "本季度"),
            ("Hiring next quarter", "Hiring", Horizon::current_quarter(day).shift(1), "next quarter"),
            ("Найм в следующем квартале", "Найм", Horizon::current_quarter(day).shift(1), "в следующем квартале"),
            ("复盘 下季度", "复盘", Horizon::current_quarter(day).shift(1), "下季度"),
            ("Run marathon this year", "Run marathon", Horizon::current_year(day), "this year"),
            ("Марафон в этом году", "Марафон", Horizon::current_year(day), "в этом году"),
            ("Цель этот год", "Цель", Horizon::current_year(day), "этот год"),
            ("读完十本书 今年", "读完十本书", Horizon::current_year(day), "今年"),
            ("Renew passport next year", "Renew passport", Horizon::current_year(day).shift(1), "next year"),
            ("Паспорт в следующем году", "Паспорт", Horizon::current_year(day).shift(1), "в следующем году"),
            ("Покупка следующий год", "Покупка", Horizon::current_year(day).shift(1), "следующий год"),
            ("旅行 明年", "旅行", Horizon::current_year(day).shift(1), "明年"),
            ("Write a book in life", "Write a book", Horizon::Life, "in life"),
            ("Написать книгу на жизнь", "Написать книгу", Horizon::Life, "на жизнь"),
            ("Выучить японский цель жизни", "Выучить японский", Horizon::Life, "цель жизни"),
            ("环游世界 人生目标", "环游世界", Horizon::Life, "人生目标"),
        ];
        for (input, expected_title, expected_horizon, expected_span) in cases {
            let parsed = parse_quick_add(input, day, &[]);
            assert_eq!(parsed.title, expected_title, "title mismatch for {input:?}");
            assert_eq!(parsed.horizon, Some(expected_horizon), "horizon mismatch for {input:?}");
            assert_eq!(parsed.due_date, None, "due_date must stay None for {input:?}");
            let spans: Vec<&str> = parsed.spans.iter().map(|r| &input[r.clone()]).collect();
            assert_eq!(spans, vec![expected_span], "span mismatch for {input:?}");
        }

        // remove_date_text = false keeps horizon text in title while still highlighting its span.
        let keep = Recognition { remove_date_text: false, ..Default::default() };
        let kept_input = "Ship v2 this week #work";
        let kept = parse_quick_add_with_horizons(kept_input, day, &[], keep, true);
        assert_eq!(kept.title, "Ship v2 this week");
        assert_eq!(kept.horizon, Some(Horizon::current_week(day)));
        let kept_spans: Vec<&str> = kept.spans.iter().map(|r| &kept_input[r.clone()]).collect();
        assert_eq!(kept_spans, vec!["this week", "#work"]);

        // recognize_horizons = false leaves horizon-only phrases untouched.
        let disabled = parse_quick_add_with_horizons("Ship v2 this week", day, &[], Recognition::default(), false);
        assert_eq!(disabled.title, "Ship v2 this week");
        assert_eq!(disabled.horizon, None);
        assert_eq!(disabled.due_date, None);
        assert!(disabled.spans.is_empty());

        // parse_quick_add_on_day also passes recognize_horizons = false.
        let on_day = parse_quick_add_on_day("Review this week 9am", day, &[], Recognition::default());
        assert_eq!(on_day.title, "Review this week");
        assert_eq!(on_day.horizon, None);
        assert_eq!(on_day.due_date, Some(day));

        // "next week" and "через неделю" remain exact dates (+7 days), never intercepted as horizons.
        let nw = parse_quick_add("Sprint next week", day, &[]);
        assert_eq!(nw.horizon, None);
        assert_eq!(nw.due_date, Some(day + Duration::days(7)));
        let ru_nw = parse_quick_add("Созвон через неделю", day, &[]);
        assert_eq!(ru_nw.horizon, None);
        assert_eq!(ru_nw.due_date, Some(day + Duration::days(7)));
    }

    #[test]
    fn deadlines_braced_keywords_hybrid_and_horizons() {
        let day = NaiveDate::from_ymd_opt(2026, 11, 23).unwrap(); // Monday
        let tue = day + Duration::days(1);
        let fri = day + Duration::days(4);

        // 1. Todoist braced syntax `{date}` works alone, with Do Date, and with Horizon.
        let p = parse_quick_add("Tax return tomorrow {fri}", day, &[]);
        assert_eq!(p.title, "Tax return");
        assert_eq!(p.due_date, Some(tue));
        assert_eq!(p.deadline, Some(fri));

        let braced_only = parse_quick_add("Submit forms {2026-12-01}", day, &[]);
        assert_eq!(braced_only.title, "Submit forms");
        assert_eq!(braced_only.due_date, None);
        assert_eq!(braced_only.deadline, NaiveDate::from_ymd_opt(2026, 12, 1));

        let with_horizon = parse_quick_add("Draft proposal this week {fri}", day, &[]);
        assert_eq!(with_horizon.title, "Draft proposal");
        assert_eq!(with_horizon.due_date, None);
        assert_eq!(with_horizon.horizon, Some(Horizon::current_week(day)));
        assert_eq!(with_horizon.deadline, Some(fri));

        // 2. Explicit keywords in EN / RU / ZH.
        for input in [
            "Report tomorrow deadline fri",
            "Report tomorrow dl fri",
            "Report tomorrow due by fri",
            "Report завтра дедлайн пятница",
            "Report завтра к сроку пятница",
            "Report 明天 截止 2026-11-27",
        ] {
            let parsed = parse_quick_add(input, day, &[]);
            assert_eq!(parsed.title, "Report", "title for {input:?}");
            assert_eq!(parsed.due_date, Some(tue), "due_date for {input:?}");
            assert_eq!(parsed.deadline, Some(fri), "deadline for {input:?}");
        }

        // 3. Hybrid "до / by" promotion: two dates promote the prepositional date to deadline in either order.
        let ru_a = parse_quick_add("Сдать отчёт завтра до пятницы", day, &[]);
        assert_eq!(ru_a.title, "Сдать отчёт");
        assert_eq!(ru_a.due_date, Some(tue));
        assert_eq!(ru_a.deadline, Some(fri));

        let ru_b = parse_quick_add("Сдать отчёт до пятницы завтра", day, &[]);
        assert_eq!(ru_b.title, "Сдать отчёт");
        assert_eq!(ru_b.due_date, Some(tue));
        assert_eq!(ru_b.deadline, Some(fri));

        let en_a = parse_quick_add("Send deck tomorrow by fri", day, &[]);
        assert_eq!(en_a.title, "Send deck");
        assert_eq!(en_a.due_date, Some(tue));
        assert_eq!(en_a.deadline, Some(fri));

        // Single "до пятницы" stays due_date for backward compatibility.
        let single = parse_quick_add("Сдать отчёт до пятницы", day, &[]);
        assert_eq!(single.due_date, Some(fri));
        assert_eq!(single.deadline, None);
    }
}
