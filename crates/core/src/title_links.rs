//! Source-preserving links in task titles. Offsets are UTF-8 byte offsets.
use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TitleLink {
    pub source: Range<usize>,
    pub label: String,
    pub url: String,
}

/// Titles may launch web pages or a mail composer, never local files or executable schemes.
pub fn is_openable(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    !url.chars().any(char::is_control)
        && ((lower.starts_with("https://") && url.len() > 8)
            || (lower.starts_with("http://") && url.len() > 7)
            || (lower.starts_with("mailto:") && url.len() > 7))
}

fn unescape(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            if let Some(next) = chars.next() {
                if next.is_ascii_punctuation() {
                    out.push(next);
                } else {
                    out.push('\\');
                    out.push(next);
                }
            } else {
                out.push(ch);
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn closing(text: &str, start: usize, open: u8, close: u8) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut depth = 1;
    let mut at = start + 1;
    while at < bytes.len() {
        match bytes[at] {
            b'\\' => at += 1,
            ch if ch == open => depth += 1,
            ch if ch == close => {
                depth -= 1;
                if depth == 0 {
                    return Some(at);
                }
            }
            b'\n' => return None,
            _ => {}
        }
        at += 1;
    }
    None
}

pub fn links(text: &str) -> Vec<TitleLink> {
    let mut links = Vec::new();
    let bytes = text.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'\\' {
            at += 1;
            if bytes.get(at) == Some(&b'[')
                && let Some(label_end) = closing(text, at, b'[', b']')
                && bytes.get(label_end + 1) == Some(&b'(')
                && let Some(end) = closing(text, label_end + 1, b'(', b')')
            {
                at = end + 1;
                continue;
            }
            if at < bytes.len() {
                at += text[at..].chars().next().map_or(0, char::len_utf8);
            }
            continue;
        }
        if bytes[at] == b'['
            && let Some(label_end) = closing(text, at, b'[', b']')
            && bytes.get(label_end + 1) == Some(&b'(')
            && closing(text, label_end + 1, b'(', b')').is_none()
        {
            break;
        }
        // Literal code and images are not title hyperlinks.
        if bytes[at] == b'`' {
            let count = bytes[at..].iter().take_while(|&&b| b == b'`').count();
            let marker = "`".repeat(count);
            if let Some(end) = text[at + count..].find(&marker) {
                at += count + end + count;
                continue;
            }
        }
        if bytes[at] == b'['
            && let Some(label_end) = closing(text, at, b'[', b']')
            && bytes.get(label_end + 1) == Some(&b'(')
            && let Some(end) = closing(text, label_end + 1, b'(', b')')
        {
            if at == 0 || bytes[at - 1] != b'!' {
                let raw = text[label_end + 2..end].trim();
                let raw = raw.strip_prefix('<').and_then(|s| s.strip_suffix('>')).unwrap_or(raw);
                let url = unescape(raw);
                if is_openable(&url) && !url.contains(char::is_whitespace) {
                    let label = unescape(&text[at + 1..label_end]);
                    links.push(TitleLink {
                        source: at..end + 1,
                        label: if label.is_empty() { url.clone() } else { label },
                        url,
                    });
                }
            }
            at = end + 1;
            continue;
        }
        let rest = &text[at..];
        if rest.starts_with("https://") || rest.starts_with("http://") {
            let len = rest.find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '`')).unwrap_or(rest.len());
            let mut url = rest[..len].trim_end_matches(['.', ',', ';', ':', '!', '?', '，', '。', '；', '！', '？']);
            while url.ends_with(')') && url.matches(')').count() > url.matches('(').count() {
                url = &url[..url.len() - 1];
            }
            if is_openable(url) {
                links.push(TitleLink { source: at..at + url.len(), label: url.to_owned(), url: url.to_owned() });
            }
            at += len;
            continue;
        }
        at += text[at..].chars().next().map_or(1, char::len_utf8);
    }
    links
}

/// Replace just this link; surrounding Markdown and all other links remain byte-for-byte intact.
/// `None` removes the hyperlink but keeps its visible text.
pub fn replace(text: &str, link: &TitleLink, label: &str, url: Option<&str>) -> Option<String> {
    if !links(text).contains(link) {
        return None;
    }
    let escape = |s: &str| {
        s.chars().flat_map(|ch| {
            if matches!(ch, '\\' | '[' | ']' | '(' | ')' | '`' | '*' | '_' | '~' | '!') {
                vec!['\\', ch]
            } else {
                vec![ch]
            }
        }).collect::<String>()
    };
    let replacement = if let Some(url) = url {
        let url = url.trim();
        if !is_openable(url) || url.contains(char::is_whitespace) || label.trim().is_empty() {
            return None;
        }
        format!("[{}]({})", escape(label), escape(url))
    } else {
        label.to_owned()
    };
    Some(format!("{}{}{}", &text[..link.source.start], replacement, &text[link.source.end..]))
}

/// Editable visible title, with link destinations kept outside the text buffer.
/// Unchanged links retain their exact source spelling for sync.
#[derive(Clone, Debug, Default)]
pub struct TitleDocument {
    pub visible: String,
    pub spans: Vec<(Range<usize>, TitleLink)>,
    source: String,
}

impl TitleDocument {
    pub fn new(source: &str) -> Self {
        let mut doc = Self { source: source.to_owned(), ..Self::default() };
        let mut at = 0;
        for link in links(source) {
            doc.visible.push_str(&source[at..link.source.start]);
            let start = doc.visible.len();
            doc.visible.push_str(&link.label);
            at = link.source.end;
            doc.spans.push((start..doc.visible.len(), link));
        }
        doc.visible.push_str(&source[at..]);
        doc
    }

    pub fn source(&self) -> &str {
        &self.source
    }

    pub fn replace_visible(&mut self, range: Range<usize>, inserted: &str) {
        let old_source = self.source.clone();
        let shifted = |offset: usize| offset - range.end + range.start + inserted.len();
        self.visible.replace_range(range.clone(), inserted);
        self.spans.retain_mut(|(span, _)| {
            if span.end <= range.start {
                return true;
            }
            if span.start >= range.end {
                *span = shifted(span.start)..shifted(span.end);
                return true;
            }
            if span.start <= range.start && range.end <= span.end {
                span.end = shifted(span.end);
            } else if span.start < range.start {
                span.end = range.start;
            } else if range.end < span.end {
                *span = range.start + inserted.len()..shifted(span.end);
            } else {
                return false;
            }
            span.start < span.end && !self.visible[span.clone()].trim().is_empty()
        });
        let mut source = String::new();
        let mut at = 0;
        for (span, link) in &mut self.spans {
            source.push_str(&self.visible[at..span.start]);
            let label = &self.visible[span.clone()];
            let start = source.len();
            if label == link.label {
                source.push_str(&old_source[link.source.clone()]);
            } else {
                // Use the source-aware serializer to escape the new label and destination.
                let original = &old_source[link.source.clone()];
                let local = TitleLink { source: 0..original.len(), ..link.clone() };
                if let Some(updated) = replace(original, &local, label, Some(&link.url)) {
                    source.push_str(&updated);
                } else {
                    source.push_str(label);
                }
            }
            link.source = start..source.len();
            link.label = label.to_owned();
            at = span.end;
        }
        source.push_str(&self.visible[at..]);
        self.source = source;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chinese_markdown_multiple_links_and_query_are_lossless() {
        let source = "前缀 [活动](https://example.org/a_(b)?x=1&y=2) 中间 [第二个](https://two.test) 后缀";
        let parsed = links(source);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].label, "活动");
        assert_eq!(parsed[0].url, "https://example.org/a_(b)?x=1&y=2");
        assert_eq!(replace(source, &parsed[0], "新的[标题]", Some("https://new.test/(x)")).as_deref(),
            Some("前缀 [新的\\[标题\\]](https://new.test/\\(x\\)) 中间 [第二个](https://two.test) 后缀"));
        assert_eq!(replace(source, &parsed[0], "活动", None).as_deref(),
            Some("前缀 活动 中间 [第二个](https://two.test) 后缀"));
    }

    #[test]
    fn ignores_code_images_escapes_and_unsafe_schemes() {
        assert!(links(r"`[code](https://a.test)` ![image](https://a.test) \[escaped](https://a.test) [bad](javascript:alert(1)) [file](file:///a)").is_empty());
        assert!(links("[broken](https://a.test").is_empty());
        for url in ["javascript:alert(1)", "file:///c:/a", "data:text/html,a", "https://a\nb"] {
            assert!(!is_openable(url));
        }
    }

    #[test]
    fn bare_urls_and_escaped_labels_round_trip() {
        let source = r"看 [a\]b](https://example.org/a\(b\)) 和 https://two.test/a_(b).";
        let parsed = links(source);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].label, "a]b");
        assert_eq!(parsed[0].url, "https://example.org/a(b)");
        assert_eq!(parsed[1].url, "https://two.test/a_(b)");
        let edited = replace(source, &parsed[0], "新(标题)", Some("https://new.test/a_(b)")).unwrap();
        assert_eq!(links(&edited)[0].url, "https://new.test/a_(b)");
        assert_eq!(links(&edited)[0].label, "新(标题)");
        assert!(replace("changed", &parsed[0], "x", None).is_none());
    }

    #[test]
    fn rich_title_edits_labels_without_exposing_or_losing_destinations() {
        let source = "前 [活动](https://a.test/?x=1&y=2) 后 [two](https://b.test)";
        let mut doc = TitleDocument::new(source);
        assert_eq!(doc.visible, "前 活动 后 two");
        assert_eq!(doc.source(), source);
        let at = doc.spans[0].0.start + "活".len();
        doc.replace_visible(at..at, "新");
        assert_eq!(doc.visible, "前 活新动 后 two");
        assert_eq!(links(doc.source())[0].label, "活新动");
        assert_eq!(links(doc.source())[0].url, "https://a.test/?x=1&y=2");
        assert!(doc.source().ends_with("[two](https://b.test)"));
        let end = doc.visible.len();
        doc.replace_visible(end..end, "!");
        assert!(doc.source().ends_with("[two](https://b.test)!"));
        let span = doc.spans[0].0.clone();
        doc.replace_visible(span, "");
        assert_eq!(links(doc.source()).len(), 1);
        assert_eq!(links(doc.source())[0].url, "https://b.test");
    }

    #[test]
    fn rich_title_cross_link_deletion_and_whole_label_replacement() {
        let mut doc = TitleDocument::new("[abc](https://a.test) / [def](https://b.test)");
        doc.replace_visible(1..7, "X");
        assert_eq!(doc.visible, "aXef");
        assert_eq!(doc.spans.iter().map(|(r, _)| &doc.visible[r.clone()]).collect::<Vec<_>>(), ["a", "ef"]);
        assert_eq!(links(doc.source()).len(), 2);
        let first = doc.spans[0].0.clone();
        doc.replace_visible(first, "新[名字]");
        assert_eq!(links(doc.source())[0].label, "新[名字]");
        assert_eq!(TitleDocument::new(doc.source()).visible, doc.visible);
    }
}
