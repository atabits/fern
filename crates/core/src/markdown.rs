//! Markdown formatting for an edited text, as the buttons of the original's editor toolbar do
//! it: the selection is wrapped in markers (`**bold**`), or its lines get a prefix (`> quote`).
//! Applying a format that is already there takes it off again.

use std::ops::Range;

mod live;
pub use live::{LivePreview, LiveRole, LiveRun, OffsetMap};

/// A toolbar button. The markers are the original's (its tooltips show them: `::Highlight::`,
/// `~Underline~`, `- [ ] Check Item`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// A heading of level 1 to 3.
    Heading(u8),
    Bold,
    Highlight,
    Checklist,
    Bullets,
    Numbered,
    Italic,
    Underline,
    Strike,
    Divider,
    Link,
    Code,
    Quote,
}

impl Format {
    fn markers(self) -> Option<&'static str> {
        Some(match self {
            Self::Bold => "**",
            Self::Highlight => "::",
            Self::Italic => "*",
            Self::Underline => "~",
            Self::Strike => "~~",
            Self::Code => "`",
            _ => return None,
        })
    }

    /// A line prefix: its text for the line numbered `n` (from 1), or `None` for inline formats.
    fn prefix(self, n: usize) -> Option<String> {
        Some(match self {
            Self::Heading(level) => format!("{} ", "#".repeat(level.clamp(1, 6) as usize)),
            Self::Checklist => "- [ ] ".to_owned(),
            Self::Bullets => "* ".to_owned(),
            Self::Numbered => format!("{n}. "),
            Self::Quote => "> ".to_owned(),
            _ => return None,
        })
    }
}

/// Applies `format` to `selection` (byte offsets) of `text`: the new text and the new selection.
pub fn apply(text: &str, selection: Range<usize>, format: Format) -> (String, Range<usize>) {
    let selection = clamp(text, selection);
    if let Some(markers) = format.markers() {
        return wrap(text, selection, markers);
    }
    match format {
        Format::Link => link(text, selection),
        Format::Divider => divider(text, selection),
        _ => prefix_lines(text, selection, format),
    }
}

/// Replaces the selection with `inserted`, leaving the cursor after it (the Time button).
pub fn insert(text: &str, selection: Range<usize>, inserted: &str) -> (String, Range<usize>) {
    let selection = clamp(text, selection);
    let new = format!("{}{inserted}{}", &text[..selection.start], &text[selection.end..]);
    let cursor = selection.start + inserted.len();
    (new, cursor..cursor)
}

fn clamp(text: &str, selection: Range<usize>) -> Range<usize> {
    let fit = |mut i: usize| {
        i = i.min(text.len());
        while !text.is_char_boundary(i) {
            i -= 1;
        }
        i
    };
    let (start, end) = (fit(selection.start), fit(selection.end));
    start.min(end)..start.max(end)
}

fn wrap(text: &str, selection: Range<usize>, markers: &str) -> (String, Range<usize>) {
    let (before, inner, after) = (&text[..selection.start], &text[selection.clone()], &text[selection.end..]);
    let len = markers.len();
    // Already wrapped, the markers outside the selection or inside it: unwrap.
    if before.ends_with(markers) && after.starts_with(markers) && !single_of_double(before, after, markers) {
        let new = format!("{}{inner}{}", &before[..before.len() - len], &after[len..]);
        return (new, selection.start - len..selection.end - len);
    }
    if inner.len() >= 2 * len && inner.starts_with(markers) && inner.ends_with(markers) {
        let new = format!("{before}{}{after}", &inner[len..inner.len() - len]);
        return (new, selection.start..selection.end - 2 * len);
    }
    let new = format!("{before}{markers}{inner}{markers}{after}");
    (new, selection.start + len..selection.end + len)
}

/// Whether one `*` or `~` around the selection belongs to a doubled marker (`**`, `~~`), which
/// is another format.
fn single_of_double(before: &str, after: &str, markers: &str) -> bool {
    markers.len() == 1
        && before.len() >= 2
        && after.len() >= 2
        && before[..before.len() - 1].ends_with(markers)
        && after[1..].starts_with(markers)
}

fn link(text: &str, selection: Range<usize>) -> (String, Range<usize>) {
    let (before, inner, after) = (&text[..selection.start], &text[selection.clone()], &text[selection.end..]);
    let trimmed = inner.trim();
    if trimmed.starts_with("https://") || trimmed.starts_with("http://") || trimmed.starts_with("mailto:") {
        let new = format!("{before}[]({trimmed}){after}");
        let cursor = selection.start + 1;
        return (new, cursor..cursor);
    }
    let new = format!("{before}[{inner}](){after}");
    // The cursor goes where there is something to type: the URL, or the text when there is none.
    let cursor = if inner.is_empty() { selection.start + 1 } else { selection.end + 3 };
    (new, cursor..cursor)
}

fn divider(text: &str, selection: Range<usize>) -> (String, Range<usize>) {
    // The line goes under the cursor's line, or takes its place when that one is empty.
    let line_end = text[selection.end..].find('\n').map_or(text.len(), |i| selection.end + i);
    let line_start = text[..line_end].rfind('\n').map_or(0, |i| i + 1);
    let (at, inserted) = if text[line_start..line_end].trim().is_empty() { (line_start, "---") } else { (line_end, "\n---") };
    let new = format!("{}{inserted}{}", &text[..at], &text[at..]);
    let cursor = at + inserted.len();
    (new, cursor..cursor)
}

/// The prefix a line has for `format`, if any: the format's own, or for headings and
/// numbers any level or number.
fn existing_prefix(line: &str, format: Format) -> Option<usize> {
    match format {
        Format::Heading(_) => {
            let hashes = line.len() - line.trim_start_matches('#').len();
            (hashes > 0 && line[hashes..].starts_with(' ')).then_some(hashes + 1)
        }
        Format::Numbered => {
            let digits = line.len() - line.trim_start_matches(|c: char| c.is_ascii_digit()).len();
            (digits > 0 && line[digits..].starts_with(". ")).then_some(digits + 2)
        }
        Format::Checklist => ["- [ ] ", "- [x] ", "- [X] "]
            .into_iter()
            .find(|p| line.starts_with(p))
            .map(str::len),
        Format::Bullets => (line.starts_with("* ")
            || (line.starts_with("- ")
                && !line.starts_with("- [ ] ")
                && !line.starts_with("- [x] ")
                && !line.starts_with("- [X] ")))
            .then_some(2),
        _ => format.prefix(1).filter(|p| line.starts_with(p.as_str())).map(|p| p.len()),
    }
}

fn prefix_lines(text: &str, selection: Range<usize>, format: Format) -> (String, Range<usize>) {
    let Some(first_prefix) = format.prefix(1) else {
        return (text.to_owned(), selection);
    };
    let start = text[..selection.start].rfind('\n').map_or(0, |i| i + 1);
    let end = text[selection.end..].find('\n').map_or(text.len(), |i| selection.end + i);
    let lines: Vec<&str> = text[start..end].split('\n').collect();
    // A heading of the same level, or every line already formatted, is taken off.
    let remove = lines.iter().all(|line| match format {
        Format::Heading(_) => existing_prefix(line, format).is_some_and(|len| line[..len] == first_prefix),
        _ => existing_prefix(line, format).is_some(),
    });
    let mut n = 0;
    let changed: Vec<String> = lines
        .iter()
        .map(|line| {
            if remove {
                return line[existing_prefix(line, format).unwrap_or(0)..].to_owned();
            }
            n += 1;
            // A line formatted already, or a heading of another level, is not formatted twice.
            let rest = &line[existing_prefix(line, format).unwrap_or(0)..];
            let prefix = format.prefix(n).unwrap_or_default();
            format!("{prefix}{rest}")
        })
        .collect();
    let block = changed.join("\n");
    let new = format!("{}{block}{}", &text[..start], &text[end..]);
    // One line keeps the cursor at the same place in its text; several are selected whole.
    let range = if lines.len() == 1 {
        let shift = block.len() as isize - lines[0].len() as isize;
        let move_by = |i: usize| (i as isize + shift).clamp(start as isize, (start + block.len()) as isize) as usize;
        move_by(selection.start)..move_by(selection.end)
    } else {
        start..start + block.len()
    };
    (new, range)
}

/// A block of a description as the original shows it while it is not edited.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BlockKind {
    Paragraph,
    BlankLine,
    Heading(u8),
    /// A numbered item, with its number.
    Numbered(u32),
    Bullet,
    Check(bool),
    Quote,
    Divider,
    /// An image line, `![alt](url)`, with the image's address; the block's text is the alt text.
    Image(String),
}

/// Inline styles of a run of text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub highlight: bool,
    pub code: bool,
    /// A link's target, for `[text](url)` and bare `http(s)://` addresses.
    pub link: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub kind: BlockKind,
    /// The block's text without its markers, and its styled runs as byte ranges of it.
    pub text: String,
    pub runs: Vec<(std::ops::Range<usize>, Style)>,
}

/// Splits a description into blocks, one per line. Blank lines are kept so the preview preserves
/// the spacing entered in the editor. Inline markers are turned into styles.
pub fn blocks(text: &str) -> Vec<Block> {
    text.lines()
        .map(|line| {
            let (kind, rest) = classify(line);
            let (text, runs) = if matches!(kind, BlockKind::Image(_)) {
                (rest.to_owned(), Vec::new())
            } else {
                inline(rest)
            };
            Block { kind, text, runs }
        })
        .collect()
}

fn classify(line: &str) -> (BlockKind, &str) {
    let trimmed = line.trim_start();
    if let Some((alt, url)) = image(trimmed.trim_end()) {
        return (BlockKind::Image(url.to_owned()), alt);
    }
    if trimmed.is_empty() {
        (BlockKind::BlankLine, "")
    } else if trimmed == "---" || trimmed == "***" {
        (BlockKind::Divider, "")
    } else if let Some(rest) = trimmed.strip_prefix("- [ ] ") {
        (BlockKind::Check(false), rest)
    } else if let Some(rest) = trimmed.strip_prefix("- [x] ").or_else(|| trimmed.strip_prefix("- [X] ")) {
        (BlockKind::Check(true), rest)
    } else if let Some(rest) = trimmed.strip_prefix("- ").or_else(|| trimmed.strip_prefix("* ")) {
        (BlockKind::Bullet, rest)
    } else if let Some(rest) = trimmed.strip_prefix("> ") {
        (BlockKind::Quote, rest)
    } else if let Some((level, rest)) = heading(trimmed) {
        (BlockKind::Heading(level), rest)
    } else if let Some((n, rest)) = numbered(trimmed) {
        (BlockKind::Numbered(n), rest)
    } else {
        (BlockKind::Paragraph, line)
    }
}

/// A line that is just an image, `![alt](url)`: its alt text and address.
pub fn image(line: &str) -> Option<(&str, &str)> {
    let rest = line.strip_prefix("![")?.strip_suffix(')')?;
    let (alt, url) = rest.split_once("](")?;
    // Legacy file paths use the exact storage name. Uploaded names may contain
    // spaces. Do not broaden URL parsing or accept directories as attachments.
    let attachment = url.get(..36).is_some_and(|prefix| crate::Id::parse_str(prefix).is_ok())
        && url.as_bytes().get(36) == Some(&b'-')
        && !url.contains(['/', '\\', '\r', '\n', '\0']);
    (!url.is_empty() && (attachment || !url.contains(char::is_whitespace))).then_some((alt, url))
}

fn heading(line: &str) -> Option<(u8, &str)> {
    let hashes = line.bytes().take_while(|b| *b == b'#').count();
    (1..=6).contains(&hashes).then(|| line[hashes..].strip_prefix(' ').map(|rest| (hashes as u8, rest))).flatten()
}

fn numbered(line: &str) -> Option<(u32, &str)> {
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 {
        return None;
    }
    let rest = line[digits..].strip_prefix(". ")?;
    Some((line[..digits].parse().ok()?, rest))
}

/// Takes the inline markers out of a line: its plain text and the styled runs of it.
fn inline(line: &str) -> (String, Vec<(std::ops::Range<usize>, Style)>) {
    let mut text = String::with_capacity(line.len());
    let mut runs = Vec::new();
    let mut at = 0;
    visit_inline(line, |span, body, style| {
        text.push_str(&line[at..span.start]);
        let start = text.len();
        text.push_str(&line[body]);
        runs.push((start..text.len(), style));
        at = span.end;
    });
    text.push_str(&line[at..]);
    (text, runs)
}

/// Report both the full source span and its visible content. The static preview
/// strips delimiters, while a live editor can reveal them at the caret.
fn visit_inline(line: &str, mut emit: impl FnMut(Range<usize>, Range<usize>, Style)) {
    type Marker = (&'static str, fn(&mut Style));
    // Longer markers first, so `**` is not read as two `*` and `~~` not as two `~`.
    const MARKERS: [Marker; 6] = [
        ("**", |s| s.bold = true),
        ("~~", |s| s.strike = true),
        ("::", |s| s.highlight = true),
        ("*", |s| s.italic = true),
        ("~", |s| s.underline = true),
        ("`", |s| s.code = true),
    ];
    let mut rest = line;
    let mut links_possible = true;
    'outer: while !rest.is_empty() {
        // Skip plain text in one pass. Each candidate is ASCII and thus a UTF-8 boundary.
        let Some(next) = rest.bytes().position(|b| matches!(b, b'[' | b'h' | b'*' | b'~' | b':' | b'`')) else {
            break;
        };
        rest = &rest[next..];
        let at = line.len() - rest.len();
        // A link: [text](url).
        if links_possible && let Some(after) = rest.strip_prefix('[') {
            if let Some(close) = after.find("](")
                && let Some(end) = after[close + 2..].find(')')
            {
                let url = &after[close + 2..close + 2 + end];
                let len = close + end + 4;
                emit(at..at + len, at + 1..at + 1 + close, Style { link: Some(url.to_owned()), ..Default::default() });
                rest = &rest[len..];
                continue;
            }
            // No closing sequence remains. Avoid rescanning an incomplete line for every '['.
            links_possible = false;
        }
        if rest.starts_with("http://") || rest.starts_with("https://") {
            let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
            emit(at..at + end, at..at + end, Style { link: Some(rest[..end].to_owned()), ..Default::default() });
            rest = &rest[end..];
            continue;
        }
        for (marker, set) in MARKERS {
            if let Some(after) = rest.strip_prefix(marker)
                && let Some(end) = after.find(marker)
                && end > 0
            {
                let start = at + marker.len();
                let mut style = Style::default();
                set(&mut style);
                emit(at..start + end + marker.len(), start..start + end, style);
                rest = &after[end + marker.len()..];
                continue 'outer;
            }
        }
        rest = &rest[1..];
    }
}

/// Formats a task (with its optional checklist and subtasks) as Markdown
/// ("Export → Markdown" output).
pub fn format_task_markdown(
    task: &crate::model::Task,
    checklist: &[crate::model::ChecklistItem],
    subtasks: &[crate::model::Task],
) -> String {
    let mut out = String::new();
    out.push_str("# ");
    out.push_str(task.title.trim());
    let mut meta = Vec::new();
    if let Some(date) = task.due_date {
        match task.due_time {
            Some(time) => meta.push(format!("{date} {}", time.format("%H:%M"))),
            None => meta.push(date.to_string()),
        }
    }
    for tag in &task.tags {
        meta.push(format!("#{tag}"));
    }
    if !meta.is_empty() {
        out.push_str("\n\n");
        out.push_str(&meta.join(" "));
    }
    let notes = task.notes.trim();
    if !notes.is_empty() {
        out.push_str("\n\n");
        out.push_str(notes);
    }
    if !checklist.is_empty() {
        out.push_str("\n\n");
        for (i, item) in checklist.iter().enumerate() {
            if i > 0 {
                out.push('\n');
            }
            let mark = if item.completed { "x" } else { " " };
            out.push_str(&format!("- [{mark}] {}", item.title.trim()));
        }
    }
    if !subtasks.is_empty() {
        out.push_str("\n\n");
        for (i, sub) in subtasks.iter().enumerate() {
            if i > 0 {
                out.push('\n');
            }
            let mark = if sub.is_completed() { "x" } else { " " };
            out.push_str(&format!("- [{mark}] {}", sub.title.trim()));
        }
    }
    out
}

/// Converts Markdown text into clean plain text by stripping syntax markers while preserving
/// readable list bullets, numbering, and checkboxes.
pub fn plain_text(text: &str) -> String {
    blocks(text)
        .into_iter()
        .map(|b| match b.kind {
            BlockKind::Divider => "---".to_owned(),
            BlockKind::Bullet => format!("• {}", b.text),
            BlockKind::Numbered(n) => format!("{n}. {}", b.text),
            BlockKind::Check(done) => format!("[{}] {}", if done { "x" } else { " " }, b.text),
            _ => b.text,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Formats a task (with its optional checklist and subtasks) as clean plain text
/// ("Export → Plain Text" output).
pub fn format_task_plain_text(
    task: &crate::model::Task,
    checklist: &[crate::model::ChecklistItem],
    subtasks: &[crate::model::Task],
) -> String {
    let mut out = String::new();
    out.push_str(task.title.trim());
    let mut meta = Vec::new();
    if let Some(date) = task.due_date {
        match task.due_time {
            Some(time) => meta.push(format!("{date} {}", time.format("%H:%M"))),
            None => meta.push(date.to_string()),
        }
    }
    for tag in &task.tags {
        meta.push(format!("#{tag}"));
    }
    if !meta.is_empty() {
        out.push('\n');
        out.push_str(&meta.join(" "));
    }
    let notes = task.notes.trim();
    if !notes.is_empty() {
        out.push_str("\n\n");
        out.push_str(&plain_text(notes));
    }
    if !checklist.is_empty() {
        out.push_str("\n\n");
        for (i, item) in checklist.iter().enumerate() {
            if i > 0 {
                out.push('\n');
            }
            let mark = if item.completed { "x" } else { " " };
            out.push_str(&format!("[{mark}] {}", item.title.trim()));
        }
    }
    if !subtasks.is_empty() {
        out.push_str("\n\n");
        for (i, sub) in subtasks.iter().enumerate() {
            if i > 0 {
                out.push('\n');
            }
            let mark = if sub.is_completed() { "x" } else { " " };
            out.push_str(&format!("[{mark}] {}", sub.title.trim()));
        }
    }
    out
}

/// Counts words in text, treating each CJK ideograph as a word and splitting other scripts on
/// whitespace (accurate across English, Russian, and Chinese).
pub fn count_words(text: &str) -> usize {
    let mut count = 0usize;
    let mut in_word = false;
    // Filenames and UUIDs in an image block are not words in the description.
    let lines = text.split_inclusive('\n').filter(|line| image(line.trim()).is_none());
    for ch in lines.flat_map(str::chars) {
        let is_cjk = matches!(
            ch as u32,
            0x4E00..=0x9FFF | 0x3400..=0x4DBF | 0x3040..=0x30FF | 0xAC00..=0xD7AF
        );
        if is_cjk {
            if in_word {
                count += 1;
                in_word = false;
            }
            count += 1;
        } else if ch.is_alphanumeric() {
            in_word = true;
        } else if in_word {
            count += 1;
            in_word = false;
        }
    }
    if in_word {
        count += 1;
    }
    count
}

/// Toggles a Markdown checklist line (`- [ ] ` ↔ `- [x] `) at `line_index`, returning the updated
/// text and the new checked state (`true` if now checked).
pub fn toggle_check_line(text: &str, line_index: usize) -> Option<(String, bool)> {
    let mut offset = 0;
    for (index, line) in text.split_inclusive('\n').enumerate() {
        if index == line_index {
            let trimmed = line.trim_start();
            if trimmed.is_empty() {
                return None;
            }
            return toggle_check_at(text, offset + line.len() - trimmed.len());
        }
        offset += line.len();
    }
    None
}

// Only the check mark changes. Preserve indentation, line endings and byte offsets.
fn toggle_check_at(text: &str, at: usize) -> Option<(String, bool)> {
    let checked = match text.get(at..at + 6)? {
        "- [ ] " => true,
        "- [x] " | "- [X] " => false,
        _ => return None,
    };
    let mut updated = text.to_owned();
    updated.replace_range(at + 3..at + 4, if checked { "x" } else { " " });
    Some((updated, checked))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_as_the_original_draws_them() {
        let text = "# Plan\n1. Keyboard **shortcuts**\n2. A week\n- [x] done\n* item with [a link](https://x.org)\n> said\nplain ::bright:: and ~~gone~~";
        let blocks = blocks(text);
        let kinds: Vec<_> = blocks.iter().map(|b| b.kind.clone()).collect();
        assert_eq!(
            kinds,
            [
                BlockKind::Heading(1),
                BlockKind::Numbered(1),
                BlockKind::Numbered(2),
                BlockKind::Check(true),
                BlockKind::Bullet,
                BlockKind::Quote,
                BlockKind::Paragraph
            ]
        );
        assert_eq!(blocks[1].text, "Keyboard shortcuts");
        assert_eq!(blocks[1].runs, [(9..18, Style { bold: true, ..Default::default() })]);
        assert_eq!(blocks[4].text, "item with a link");
        assert_eq!(blocks[4].runs[0].1.link.as_deref(), Some("https://x.org"));
        assert_eq!(blocks[6].text, "plain bright and gone");
        assert!(blocks[6].runs[0].1.highlight && blocks[6].runs[1].1.strike);
        assert_eq!(super::blocks("Привет, мир")[0].text, "Привет, мир", "non-ASCII text is kept");
        let image = &super::blocks("![cat](https://x.org/cat.png)")[0];
        assert_eq!((&image.kind, image.text.as_str()), (&BlockKind::Image("https://x.org/cat.png".into()), "cat"));
    }

    #[test]
    fn preserves_blank_lines_between_list_items() {
        let blocks = blocks("- first\r\n\r\n \t\r\n- second\r\n");
        assert_eq!(
            blocks.iter().map(|b| &b.kind).collect::<Vec<_>>(),
            [&BlockKind::Bullet, &BlockKind::BlankLine, &BlockKind::BlankLine, &BlockKind::Bullet]
        );
    }

    #[test]
    fn toggle_check_line_flips_markdown_checkboxes() {
        let src = "# Notes\n- [ ] buy milk\n  - [x] call mom\n";
        let (toggled, checked) = toggle_check_line(src, 1).unwrap();
        assert!(checked);
        assert_eq!(toggled, "# Notes\n- [x] buy milk\n  - [x] call mom\n");
        let (untoggled, checked) = toggle_check_line(&toggled, 2).unwrap();
        assert!(!checked);
        assert_eq!(untoggled, "# Notes\n- [x] buy milk\n  - [ ] call mom\n");
        assert!(toggle_check_line(src, 0).is_none());
        let crlf = " \r\n  - [X] check\r\n";
        assert!(toggle_check_line(crlf, 0).is_none());
        assert_eq!(toggle_check_line(crlf, 1).unwrap().0, " \r\n  - [ ] check\r\n");
    }

    fn run(text: &str, selection: Range<usize>, format: Format) -> (String, String) {
        let (new, range) = apply(text, selection, format);
        let selected = new[range].to_owned();
        (new, selected)
    }

    #[test]
    fn inline_markers() {
        assert_eq!(run("say hi now", 4..6, Format::Bold), ("say **hi** now".into(), "hi".into()));
        assert_eq!(run("say **hi** now", 6..8, Format::Bold), ("say hi now".into(), "hi".into()), "toggled off");
        assert_eq!(run("say **hi** now", 4..10, Format::Bold), ("say hi now".into(), "hi".into()));
        assert_eq!(run("a b", 2..3, Format::Highlight).0, "a ::b::");
        assert_eq!(run("a b", 2..3, Format::Underline).0, "a ~b~");
        assert_eq!(run("a b", 2..3, Format::Strike).0, "a ~~b~~");
        assert_eq!(run("a b", 2..3, Format::Code).0, "a `b`");
        // Italic inside bold adds a marker rather than taking bold's apart.
        assert_eq!(run("**b**", 2..3, Format::Italic).0, "***b***");
        let (new, range) = apply("ab", 1..1, Format::Italic);
        assert_eq!((new.as_str(), range), ("a**b", 2..2), "an empty selection gets the cursor inside");
    }

    #[test]
    fn line_prefixes() {
        assert_eq!(run("one\ntwo\nthree", 1..6, Format::Numbered), ("1. one\n2. two\nthree".into(), "1. one\n2. two".into()));
        assert_eq!(run("1. one\n2. two", 0..9, Format::Numbered).0, "one\ntwo");
        assert_eq!(run("a\n- [ ] b", 0..9, Format::Checklist).0, "- [ ] a\n- [ ] b", "a mixed block is all formatted");
        assert_eq!(run("todo", 2..2, Format::Bullets), ("* todo".into(), "".into()));
        assert_eq!(apply("todo", 2..2, Format::Quote), ("> todo".into(), 4..4));
        assert_eq!(run("# Title", 3..3, Format::Heading(2)).0, "## Title", "another level replaces it");
        assert_eq!(run("## Title", 3..3, Format::Heading(2)).0, "Title", "the same level takes it off");
    }

    #[test]
    fn links_dividers_and_time() {
        assert_eq!(apply("see docs", 4..8, Format::Link), ("see [docs]()".into(), 11..11));
        assert_eq!(apply("x", 1..1, Format::Link), ("x[]()".into(), 2..2));
        assert_eq!(apply("one\ntwo", 1..1, Format::Divider), ("one\n---\ntwo".into(), 7..7));
        assert_eq!(apply("one\n", 4..4, Format::Divider), ("one\n---".into(), 7..7));
        assert_eq!(insert("at ", 3..3, "14:05"), ("at 14:05".into(), 8..8));
        assert_eq!(insert("é", 1..9, "x").0, "x", "a selection inside a character or past the end is clamped");
    }

    #[test]
    fn task_export_formats_markdown_and_plain_text() {
        let store = crate::store::Store::open_in_memory().unwrap();
        let task = store.add_task("Ship v1.0").unwrap();
        store.set_notes(task.id, "Review **notes** and *docs*").unwrap();
        store
            .set_due(
                task.id,
                chrono::NaiveDate::from_ymd_opt(2026, 11, 21),
                chrono::NaiveTime::from_hms_opt(14, 30, 0),
            )
            .unwrap();
        store.set_tags(task.id, &["release".to_owned()]).unwrap();
        let item1 = store.add_checklist_item(task.id, "Run tests", None).unwrap();
        store.set_checklist_item_completed(item1.id, true).unwrap();
        store.add_checklist_item(task.id, "Tag build", None).unwrap();

        let task = store.task(task.id).unwrap().unwrap();
        let checklist = store.checklist(task.id).unwrap();
        let md = format_task_markdown(&task, &checklist, &[]);
        assert!(md.starts_with("# Ship v1.0\n\n2026-11-21 14:30 #release"));
        assert!(md.contains("Review **notes** and *docs*"));
        assert!(md.contains("- [x] Run tests\n- [ ] Tag build"));

        let plain = format_task_plain_text(&task, &checklist, &[]);
        assert!(plain.starts_with("Ship v1.0\n2026-11-21 14:30 #release"));
        assert!(plain.contains("Review notes and docs"));
        assert!(plain.contains("[x] Run tests\n[ ] Tag build"));
    }

    #[test]
    fn word_counter_handles_latin_cyrillic_and_cjk() {
        assert_eq!(count_words(""), 0);
        assert_eq!(count_words("   ---   "), 0);
        assert_eq!(count_words("Hello world"), 2);
        assert_eq!(count_words("Привет, мир! 2026"), 3);
        assert_eq!(count_words("你好世界"), 4);
        assert_eq!(count_words("Hello 世界 test"), 4);
        assert_eq!(count_words("Before\n![pasted-image.png](01a2935f-ff56-73b0-9d0c-d8f04b22d212-file name.png)\nAfter"), 2);
    }

    #[test]
    fn link_wraps_selected_url_and_prefix_toggles_dash_bullets_and_checked_items() {
        let (out, sel) = apply("see https://example.com now", 4..23, Format::Link);
        assert_eq!(out, "see [](https://example.com) now");
        assert_eq!(sel, 5..5);

        let (out, _) = apply("- bullet", 2..2, Format::Bullets);
        assert_eq!(out, "bullet");

        let (out, _) = apply("- [x] done", 6..6, Format::Checklist);
        assert_eq!(out, "done");
    }
}
