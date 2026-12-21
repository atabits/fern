//! Style task notes without ever replacing the editable Markdown buffer.

use std::{collections::HashMap, ops::Range, rc::Rc};

use fern_core::markdown::{LivePreview, LiveRole, OffsetMap};
use gpui::{
    App, FontStyle, FontWeight, Pixels, SharedString, StrikethroughStyle, TextRun, UnderlineStyle, Window, WrappedLine,
    px,
};
use theme::ActiveTheme;

use super::{TextInput, element::PreparedText, inline_image::ImageBlock};

pub(super) struct MarkdownLayout {
    pub(super) offsets: OffsetMap,
    pub(super) headings: Vec<(usize, u8)>,
    pub(super) images: HashMap<usize, ImageBlock>,
    active: Option<Range<usize>>,
}

impl MarkdownLayout {
    /// GPUI takes one font size per shaping call. Split at paragraph boundaries
    /// only for notes containing headings, reusing the runs for all other notes.
    pub(super) fn shape_with_headings(
        &self,
        display: &PreparedText,
        font_size: Pixels,
        line_height: Pixels,
        wrap_width: Option<Pixels>,
        window: &Window,
    ) -> Vec<WrappedLine> {
        let mut headings = self.headings.iter().peekable();
        let mut runs = display.runs.iter().cloned().peekable();
        let mut line_runs = Vec::new();
        let mut lines = Vec::new();
        for (index, line) in display.text.split('\n').enumerate() {
            let size = if let Some(&(_, level)) = headings.next_if(|(at, _)| *at == index) {
                let extra = match level {
                    1 => 5.,
                    2 => 3.,
                    _ => 1.,
                };
                (font_size + px(extra)).min(line_height).max(font_size)
            } else {
                font_size
            };
            // Consume the newline too. A single run may span several lines.
            line_runs.clear();
            let mut remaining = line.len() + 1;
            while remaining > 0
                && let Some(run) = runs.peek_mut()
            {
                let len = remaining.min(run.len);
                line_runs.push(TextRun { len, ..run.clone() });
                remaining -= len;
                run.len -= len;
                if run.len == 0 {
                    runs.next();
                }
            }
            if let Ok(shaped) =
                window.text_system().shape_text(SharedString::new(line), size, &line_runs, wrap_width, None)
            {
                lines.extend(shaped);
            }
        }
        lines
    }
}

pub(super) fn prepare(input: &TextInput, window: &Window, cx: &App) -> PreparedText {
    // Keep the text under the pointer still until the drag is complete.
    let active = if input.is_selecting {
        input.last_layout.as_ref().and_then(|layout| layout.markdown.as_ref()?.active.clone())
    } else if input.focus_handle.is_focused(window) && input.pending_click.is_none() {
        Some(input.marked_range.clone().unwrap_or_else(|| input.selection()))
    } else {
        None
    };
    let mut images = HashMap::new();
    let preview = LivePreview::with_images(&input.content, active.clone(), input.live_markdown, |index, source, target| {
        let image = input.note_images.get(target)?;
        images.insert(index, ImageBlock::new(target, source, image));
        Some(format!("▧ {}", image.name))
    });
    let marked = input
        .marked_range
        .as_ref()
        .map(|range| preview.offsets.to_display(range.start)..preview.offsets.to_display(range.end));
    let theme = cx.theme();
    let normal = window.text_style();
    let ink = input.text_color.unwrap_or(normal.color);
    let muted = input.placeholder_color.unwrap_or(theme.colors().text_muted);
    let accent = input.caret_color.unwrap_or(theme.colors().text_accent);
    let underline = UnderlineStyle { thickness: px(1.), color: None, wavy: false };
    let strike = StrikethroughStyle { thickness: px(1.), color: None };
    let mut runs = Vec::with_capacity(preview.runs.len());
    let mut at = 0;
    for span in preview.runs {
        let style = span.style;
        let mut font = normal.font();
        if style.bold || matches!(span.role, LiveRole::Heading(_)) {
            font.weight = FontWeight::BOLD;
        }
        if style.italic {
            font.style = FontStyle::Italic;
        }
        let color = match span.role {
            _ if style.link.is_some() => accent,
            LiveRole::Accent => accent,
            LiveRole::Checked | LiveRole::Muted => muted,
            _ => ink,
        };
        let background_color = if style.highlight {
            Some(theme.status().warning.opacity(0.35))
        } else if style.code {
            Some(input.text_color.map_or(theme.colors().element_hover, |c| c.opacity(0.1)))
        } else {
            None
        };
        let run = TextRun {
            len: span.len,
            font,
            color,
            background_color,
            underline: (style.underline || style.link.is_some()).then_some(underline),
            strikethrough: (style.strike || span.role == LiveRole::Checked).then_some(strike),
        };
        let end = at + span.len;
        // An IME composition may split a styled run. Keep both its underline
        // and the surrounding formatting, without changing source offsets.
        if let Some(marked) = &marked
            && marked.start < end
            && marked.end > at
            && !marked.is_empty()
        {
            let from = marked.start.max(at);
            let to = marked.end.min(end);
            if from > at {
                runs.push(TextRun { len: from - at, ..run.clone() });
            }
            runs.push(TextRun { len: to - from, underline: Some(underline), ..run.clone() });
            if to < end {
                runs.push(TextRun { len: end - to, ..run });
            }
        } else {
            runs.push(run);
        }
        at = end;
    }
    PreparedText {
        text: preview.text.into(),
        runs: runs.into(),
        is_placeholder: false,
        markdown: Some(Rc::new(MarkdownLayout { offsets: preview.offsets, headings: preview.headings, images, active })),
    }
}
