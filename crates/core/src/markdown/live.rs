//! A display-only projection of a Markdown note. Edits, the clipboard, undo and
//! synchronization continue to use byte offsets in the original source.

use std::ops::Range;

use super::{BlockKind, Style, classify, visit_inline};

#[derive(Debug, Default)]
pub struct LivePreview {
    pub text: String,
    pub runs: Vec<LiveRun>,
    pub offsets: OffsetMap,
    /// Zero-based paragraph index and heading level for per-line typography.
    pub headings: Vec<(usize, u8)>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LiveRole {
    #[default]
    Body,
    Heading(u8),
    Checked,
    Muted,
    Accent,
}

#[derive(Debug)]
pub struct LiveRun {
    pub len: usize,
    pub role: LiveRole,
    pub style: Style,
}

/// Only hidden delimiters and substituted block markers need entries. All other
/// UTF-8 bytes map one-to-one between the two neighboring replacements.
#[derive(Debug, Default)]
pub struct OffsetMap {
    changes: Vec<Replacement>,
}

#[derive(Debug)]
struct Replacement {
    source: Range<usize>,
    visible: Range<usize>,
    closing: bool,
}

impl OffsetMap {
    /// Only clicks on a folded check mark toggle a task. A revealed Markdown
    /// prefix remains ordinary editable text.
    pub fn toggle_checkbox(&self, source: &str, at: usize) -> Option<(String, bool)> {
        let index = self.changes.binary_search_by_key(&at, |r| r.source.start).ok()?;
        let change = &self.changes[index];
        if change.visible.is_empty() || change.source.len() != 6 {
            return None;
        }
        super::toggle_check_at(source, at)
    }

    pub fn to_display(&self, source: usize) -> usize {
        let i = self.changes.partition_point(|change| change.source.start <= source);
        let Some(change) = i.checked_sub(1).map(|i| &self.changes[i]) else { return source };
        if source < change.source.end {
            return change.visible.start;
        }
        change.visible.end + (source - change.source.end)
    }

    pub fn to_source(&self, visible: usize) -> usize {
        let i = self.changes.partition_point(|change| change.visible.start <= visible);
        let Some(change) = i.checked_sub(1).map(|i| &self.changes[i]) else { return visible };
        // At a folded span's edges a selection includes its delimiters, and a
        // click immediately outside never inserts into a hidden URL or marker.
        if visible < change.visible.end || (visible == change.visible.start && !change.closing) {
            return change.source.start;
        }
        change.source.end + (visible - change.visible.end)
    }
}

impl LivePreview {
    /// Reveal the syntax under the caret or selection. At the end of a completed
    /// span, the closing delimiter folds immediately, even before typing a space.
    pub fn new(source: &str, active: Option<Range<usize>>) -> Self {
        Self::with_images(source, active, true, |_, _, _| None)
    }

    /// Substitute only images resolved by the host. The caller supplies a short
    /// fallback label and may reserve a taller paragraph for the decoded asset.
    /// Other Markdown can remain plain text independently of image previews.
    pub fn with_images(
        source: &str,
        active: Option<Range<usize>>,
        style_markdown: bool,
        mut image_label: impl FnMut(usize, Range<usize>, &str) -> Option<String>,
    ) -> Self {
        let mut preview = Self { text: String::with_capacity(source.len()), ..Self::default() };
        let mut offset = 0;
        for (index, raw) in source.split_inclusive('\n').enumerate() {
            let line = raw.strip_suffix('\n').unwrap_or(raw);
            let line = line.strip_suffix('\r').unwrap_or(line);
            let range = offset..offset + line.len();
            if let Some((_, target)) = super::image(line.trim())
                && let Some(label) = image_label(index, range.clone(), target)
            {
                preview.replace(range, &label, false);
            } else if style_markdown {
                preview.line(line, index, offset, active.as_ref());
            } else {
                preview.push(line, LiveRole::Body, Style::default());
            }
            preview.push(&raw[line.len()..], LiveRole::Body, Style::default());
            offset += raw.len();
        }
        preview
    }

    fn push(&mut self, text: &str, role: LiveRole, style: Style) {
        if text.is_empty() {
            return;
        }
        self.text.push_str(text);
        if let Some(last) = self.runs.last_mut()
            && last.role == role
            && last.style == style
        {
            last.len += text.len();
        } else {
            self.runs.push(LiveRun { len: text.len(), role, style });
        }
    }

    fn replace(&mut self, source: Range<usize>, text: &str, closing: bool) {
        if source.is_empty() {
            return;
        }
        let start = self.text.len();
        self.push(text, LiveRole::Accent, Style::default());
        self.offsets.changes.push(Replacement { source, visible: start..self.text.len(), closing });
    }

    fn line(&mut self, line: &str, index: usize, offset: usize, active: Option<&Range<usize>>) {
        let (kind, body) = classify(line);
        let end = offset + line.len();
        let trimmed = line.trim_start();
        let indent = line.len() - trimmed.len();
        let start = offset + indent;
        let editing = |span: Range<usize>| active.is_some_and(|sel| sel.start < span.end && sel.end > span.start);
        let role = match kind {
            BlockKind::Heading(level) => {
                self.headings.push((index, level));
                LiveRole::Heading(level)
            }
            BlockKind::Check(true) => LiveRole::Checked,
            BlockKind::Quote => LiveRole::Muted,
            BlockKind::BlankLine => return self.push(line, LiveRole::Body, Style::default()),
            BlockKind::Divider => {
                self.push(&line[..indent], LiveRole::Body, Style::default());
                if editing(start..end) || active.is_some_and(|sel| sel.start == start) {
                    self.push(trimmed, LiveRole::Muted, Style::default());
                } else {
                    self.replace(start..end, "━━━━━━", false);
                }
                return;
            }
            BlockKind::Image(url) => {
                if editing(start..end) || active.is_some_and(|sel| sel.start == start) {
                    self.push(line, LiveRole::Muted, Style::default());
                } else {
                    self.push(&line[..indent], LiveRole::Body, Style::default());
                    // The task view loads local images after editing. Never fetch
                    // or decode media during text layout.
                    let label = if body.is_empty() { url.as_str() } else { body };
                    self.replace(start..end, &format!("▧ {label}"), false);
                }
                return;
            }
            _ => LiveRole::Body,
        };
        let body_start = end - body.len();
        if body_start > offset {
            self.push(&line[..indent], LiveRole::Body, Style::default());
            let prefix = &line[indent..body_start - offset];
            let marker = match kind {
                BlockKind::Heading(_) => "",
                BlockKind::Bullet => "• ",
                BlockKind::Quote => "▏ ",
                BlockKind::Check(true) => "☑ ",
                BlockKind::Check(false) => "☐ ",
                _ => prefix,
            };
            if active.is_some_and(|sel| sel.start <= body_start && sel.end >= start)
                || (marker.is_empty() && body.is_empty())
            {
                self.push(prefix, LiveRole::Muted, Style::default());
            } else if marker == prefix {
                self.push(prefix, LiveRole::Accent, Style::default());
            } else {
                self.replace(start..body_start, marker, false);
            }
        }

        let mut at = 0;
        visit_inline(body, |span, content, style| {
            self.push(&body[at..span.start], role, Style::default());
            let reveal = content.is_empty() || editing(body_start + span.start..body_start + span.end);
            if reveal {
                self.push(&body[span.start..content.start], LiveRole::Muted, Style::default());
            } else {
                self.replace(body_start + span.start..body_start + content.start, "", false);
            }
            self.push(&body[content.clone()], role, style);
            if reveal {
                self.push(&body[content.end..span.end], LiveRole::Muted, Style::default());
            } else {
                self.replace(body_start + content.end..body_start + span.end, "", true);
            }
            at = span.end;
        });
        self.push(&body[at..], role, Style::default());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attachment_projection_preserves_boundaries_and_plain_markdown() {
        let target = "01947ffd-9b64-7000-8000-000000000000-Два слова.png";
        let source = format!("**字**\n![photo]({target})\n後\n![remote](https://example.com/a)");
        let start = source.find('!').unwrap();
        let end = source.find("\n後").unwrap();
        let view = LivePreview::with_images(&source, Some(0..source.len()), false, |index, range, url| {
            if url != target { return None; }
            assert_eq!((index, range), (1, start..end));
            Some("▧ photo".into())
        });
        assert_eq!(view.text, "**字**\n▧ photo\n後\n![remote](https://example.com/a)");
        assert_eq!(view.offsets.to_display(start + 4), start);
        assert_eq!(view.offsets.to_source(start), start);
        assert_eq!(view.offsets.to_source(start + "▧ photo".len()), end);
        assert_eq!(view.offsets.to_source(view.text.len()), source.len());
        assert!(super::super::image("![x](https://example.com/not a url)").is_none());
    }

    #[test]
    fn live_markdown_reveals_only_the_span_being_edited() {
        let source = "до **жирный** + [水](local) и *текст*";
        let end = source.len();
        let hidden = LivePreview::new(source, Some(end..end));
        assert_eq!(hidden.text, "до жирный + 水 и текст");
        let at = source.find("ир").unwrap();
        let active = LivePreview::new(source, Some(at..at));
        assert_eq!(active.text, "до **жирный** + 水 и текст");
        assert!(active.runs.iter().any(|r| r.style.bold && r.len == "жирный".len()));
        let link = source.find("local").unwrap();
        assert_eq!(LivePreview::new(source, Some(link..link + 1)).text, "до жирный + [水](local) и текст");
        assert_eq!(LivePreview::new(source, Some(0..end)).text, source);
        assert_eq!(hidden.offsets.to_source("до ".len()), source.find("**").unwrap());
        assert_eq!(hidden.offsets.to_source("до жирный".len()), source.find(" +").unwrap());
        assert_eq!(hidden.offsets.to_source(hidden.text.len()), end);
    }

    #[test]
    fn live_markdown_blocks_preserve_whitespace_and_incomplete_edits() {
        let source = " # Heading\n\n- [x] **done**\n- [ ] 待办\n> quote\n  - item\n2. next\n**unfinished\n";
        let preview = LivePreview::new(source, None);
        assert_eq!(preview.text, " Heading\n\n☑ done\n☐ 待办\n▏ quote\n  • item\n2. next\n**unfinished\n");
        assert_eq!(preview.headings, [(0, 1)]);
        assert!(preview.runs.iter().any(|r| r.role == LiveRole::Heading(1)));
        assert!(preview.runs.iter().any(|r| r.role == LiveRole::Checked && r.style.bold));
        let at = source.find("[x]").unwrap();
        assert!(LivePreview::new(source, Some(at..at)).text.contains("- [x] done"));
        assert_eq!(LivePreview::new(source, Some(0..source.len())).text, source);
        assert_eq!(LivePreview::new("**new**", Some(7..7)).text, "new");
        assert_eq!(LivePreview::new("**new**", Some(6..6)).text, "**new**");
        assert_eq!(LivePreview::new("**new", Some(5..5)).text, "**new");
    }

    #[test]
    fn live_markdown_handles_incomplete_links_without_losing_later_formatting() {
        let incomplete = "[".repeat(16_384);
        let source = format!("{incomplete}你好 **Fern** `code` http://example.test");
        let preview = LivePreview::new(&source, None);
        assert_eq!(preview.text, format!("{incomplete}你好 Fern code http://example.test"));
        assert!(preview.runs.iter().any(|r| r.style.code));
        assert!(preview.runs.iter().any(|r| r.style.link.as_deref() == Some("http://example.test")));
    }

    #[test]
    fn live_markdown_maps_unicode_carets_in_both_directions() {
        for source in [
            "## **🧑‍💻** plus ::high::\n- [ ] ~مهم~ and ~~old~~\n",
            "  > [日本語](https://example.com)\r\n\r\n    \n",
            "*a***b** and <broken> [](empty) #\n![photo](local.png)\n---",
            "# plain heading\n## another\n",
            "plain text\n🌱 [💚](url)\n  - 🧩\n# ",
        ] {
            for at in source.char_indices().map(|(i, _)| i).chain([source.len()]) {
                let preview = LivePreview::new(source, Some(at..at));
                let mut end = 0;
                for run in &preview.runs {
                    end += run.len;
                    assert!(preview.text.is_char_boundary(end));
                }
                assert_eq!(end, preview.text.len());
                let caret = preview.offsets.to_display(at);
                assert!(preview.text.is_char_boundary(caret));
                assert_eq!(preview.offsets.to_source(caret), at, "{source:?} at {at}");
                for (i, _) in preview.text.char_indices() {
                    assert!(source.is_char_boundary(preview.offsets.to_source(i)));
                }
            }
        }
    }
}
