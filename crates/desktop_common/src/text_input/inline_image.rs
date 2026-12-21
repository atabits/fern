//! Task-note images stay in the Markdown source. File I/O may complete after more
//! typing, so remember paste positions without putting pending tokens in SQLite.

use std::{
    cell::{Cell, OnceCell, RefCell},
    collections::HashMap,
    ops::Range,
    path::PathBuf,
    rc::{Rc, Weak},
};

use super::TextInput;
use gpui::{Context, EventEmitter, SharedString, Window};

#[derive(Clone, PartialEq)]
pub struct NoteImage {
    pub path: Option<PathBuf>,
    pub name: String,
    pub max_height: f32,
}

pub struct ImageActivated {
    pub target: String,
    pub menu: bool,
}

impl EventEmitter<ImageActivated> for TextInput {}

pub struct ImageAnchor {
    position: Cell<(usize, usize)>,
    original: SharedString,
    cancelled: Cell<bool>,
    detached: OnceCell<Rc<RefCell<DetachedPastes>>>,
}

// Shared only among the outstanding images for the departing task. Weak
// anchors keep this from retaining completed jobs or the editor itself.
struct DetachedPastes {
    source: SharedString,
    pending: Vec<Weak<ImageAnchor>>,
}

impl ImageAnchor {
    pub fn cancelled(&self) -> bool {
        self.cancelled.get()
    }

    /// The store must compare the original source before applying this change.
    /// If it changed elsewhere, the prepared file is still a valid attachment.
    pub fn detached_change(
        self: &Rc<Self>,
        alt: &str,
        target: &str,
    ) -> Option<(SharedString, SharedString)> {
        let mut doc = self.detached.get()?.borrow_mut();
        let source = doc.source.clone();
        let (next, _) = self.splice(&source, &(0..0), &mut doc.pending, alt, target)?;
        doc.source = next.into();
        Some((source, doc.source.clone()))
    }

    fn splice(
        self: &Rc<Self>,
        source: &str,
        selection: &Range<usize>,
        pending: &mut Vec<Weak<Self>>,
        alt: &str,
        target: &str,
    ) -> Option<(String, Range<usize>)> {
        let index = pending
            .iter()
            .position(|w| w.ptr_eq(&Rc::downgrade(self)))?;
        let (start, end) = self.position.get();
        let before = &source[..start];
        let after = &source[end..];
        let prefix = if before.is_empty() || before.ends_with('\n') {
            ""
        } else {
            "\n"
        };
        let suffix = if after.starts_with('\n') { "" } else { "\n" };
        let alt = alt.replace(['[', ']', '\r', '\n'], " ");
        let snippet = format!("{prefix}![{alt}]({target}){suffix}");
        let caret = start + snippet.len() + usize::from(suffix.is_empty());
        let shift = |pos: usize| {
            if pos < start {
                pos
            } else if pos <= end {
                caret
            } else {
                pos - (end - start) + snippet.len()
            }
        };
        let selection = shift(selection.start)..shift(selection.end);
        let text = format!("{before}{snippet}{after}");
        pending.remove(index);
        for (i, other) in pending.iter().enumerate() {
            let Some(other) = other.upgrade() else {
                continue;
            };
            let (a, b) = other.position.get();
            let translate = |pos| {
                if pos >= start && pos <= end && i < index {
                    start
                } else {
                    shift(pos)
                }
            };
            other.position.set((translate(a), translate(b)));
        }
        Some((text, selection))
    }
}

impl TextInput {
    pub fn set_note_images(&mut self, images: HashMap<String, NoteImage>, cx: &mut Context<Self>) {
        if self.note_images != images {
            self.note_images = images;
            if self.note_images.is_empty() {
                self.source_mode = false;
            }
            self.selected_range = self.image_selection(self.selected_range.clone());
            self.last_layout = None;
            cx.notify();
        }
    }

    /// Undo may restore an unlinked file while it still exists, but never revive
    /// a stale reference after an explicit, confirmed attachment deletion.
    pub fn forget_image_history(&mut self, target: &str) {
        let contains = |text: &SharedString| {
            text.lines().any(|line| {
                fern_core::markdown::image(line.trim()).is_some_and(|(_, url)| url == target)
            })
        };
        self.undo_stack.retain(|(text, _)| !contains(text));
        self.redo_stack.retain(|(text, _)| !contains(text));
    }

    pub fn set_source_mode(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.source_mode = enabled;
        self.selected_range = self.image_selection(self.selected_range.clone());
        self.last_layout = None;
        cx.notify();
    }

    pub fn source_mode(&self) -> bool {
        self.source_mode
    }

    /// Only a user task switch may finish an insertion off-screen. A reload
    /// from sync, a cancelled draft or an undo must invalidate stale positions.
    pub fn detach_image_pastes(&mut self) {
        if self.pending_images.is_empty() || self.read_only || self.marked_range.is_some() {
            return;
        }
        let doc = Rc::new(RefCell::new(DetachedPastes {
            source: self.content.clone(),
            pending: std::mem::take(&mut self.pending_images),
        }));
        for anchor in doc.borrow().pending.iter().filter_map(Weak::upgrade) {
            let _ = anchor.detached.set(doc.clone());
        }
    }

    pub fn anchor_image(&mut self) -> Rc<ImageAnchor> {
        self.pending_images.retain(|weak| weak.strong_count() > 0);
        let anchor = Rc::new(ImageAnchor {
            original: self.content.clone(),
            position: Cell::new((self.selected_range.start, self.selected_range.end)),
            cancelled: Cell::new(false),
            detached: OnceCell::new(),
        });
        self.pending_images.push(Rc::downgrade(&anchor));
        anchor
    }

    pub(super) fn cancel_pending_image(&mut self) -> bool {
        self.pending_images.retain(|weak| weak.strong_count() > 0);
        if let Some(anchor) = self.pending_images.last().and_then(Weak::upgrade)
            && anchor.original == self.content
        {
            self.pending_images.pop();
            anchor.cancelled.set(true);
            return true;
        }
        false
    }

    /// Typing at the paste position belongs after the image. If a selection
    /// was replaced meanwhile, never overwrite its replacement with the image.
    pub(super) fn track_image_edits(&mut self, edit: &Range<usize>, len: usize) {
        self.pending_images.retain(|weak| {
            let Some(anchor) = weak.upgrade() else {
                return false;
            };
            let (start, end) = anchor.position.get();
            if edit.start < start && edit.end <= start {
                anchor
                    .position
                    .set((start - edit.len() + len, end - edit.len() + len));
            } else if edit.start <= start && edit.end >= end {
                anchor.position.set((edit.start, edit.start));
            } else if edit.start < end && edit.end > start {
                return false;
            }
            true
        });
    }

    /// Complete one paste in invocation order, even if a later, smaller image
    /// finished encoding first. A document reload invalidates all old positions.
    pub fn insert_note_image(
        &mut self,
        anchor: &Rc<ImageAnchor>,
        alt: &str,
        target: &str,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.read_only || self.marked_range.is_some() {
            return false;
        }
        let Some((text, selection)) = anchor.splice(
            &self.content,
            &self.selected_range,
            &mut self.pending_images,
            alt,
            target,
        ) else {
            return false;
        };
        let pending = std::mem::take(&mut self.pending_images);
        self.edit(text, selection, window, cx);
        self.pending_images = pending;
        true
    }
}

use gpui::{App, Bounds, Pixels, Point, RenderImage, Resource, Size, point, px, size};
use std::sync::Arc;

pub(super) struct ImageBlock {
    target: String,
    source: Range<usize>,
    image: NoteImage,
    decoded: Option<Arc<RenderImage>>,
}

impl ImageBlock {
    pub(super) fn new(target: &str, source: Range<usize>, image: &NoteImage) -> Self {
        Self {
            target: target.to_owned(),
            source,
            image: image.clone(),
            decoded: None,
        }
    }

    pub(super) fn load(&mut self, window: &mut Window, cx: &mut App) {
        if let Some(path) = self.image.path.as_ref() {
            self.decoded = window
                .use_asset::<gpui::ImageAssetLoader>(&Resource::from(path.clone()), cx)
                .and_then(Result::ok)
                .filter(|image| image.frame_count() > 0);
        }
    }

    pub(super) fn fitted_size(&self, width: Pixels) -> Option<Size<Pixels>> {
        let image = self.decoded.as_ref()?;
        let intrinsic = image.size(0);
        let w = intrinsic.width.0 as f32;
        let h = intrinsic.height.0 as f32;
        if w <= 0. || h <= 0. || width <= px(0.) {
            return None;
        }
        let scale = if self.image.name.to_ascii_lowercase().ends_with(".svg") {
            gpui::SMOOTH_SVG_SCALE_FACTOR
        } else {
            1.
        };
        let fit = (1. / scale)
            .min(f32::from(width) / w)
            .min(self.image.max_height / h);
        Some(size(px(w * fit), px(h * fit)))
    }

    pub(super) fn place(&self, width: Pixels) -> Option<PlacedImage> {
        Some(PlacedImage {
            size: self.fitted_size(width)?,
            source: self.source.clone(),
            target: self.target.clone(),
            image: self.decoded.clone()?,
        })
    }
}

pub(super) struct PlacedImage {
    pub(super) size: Size<Pixels>,
    pub(super) source: Range<usize>,
    target: String,
    image: Arc<RenderImage>,
}

impl PlacedImage {
    pub(super) fn paint(&self, origin: Point<Pixels>, window: &mut Window) {
        let bounds = Bounds::new(origin, self.size);
        window
            .paint_image(
                bounds,
                bounds,
                gpui::Corners::all(px(5.)),
                self.image.clone(),
                0,
                false,
            )
            .ok();
    }
}

impl TextInput {
    pub(super) fn projects_markdown(&self) -> bool {
        !self.source_mode && (self.live_markdown || !self.note_images.is_empty())
    }

    pub(super) fn activate_image(
        &self,
        position: Point<Pixels>,
        menu: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        if let Some(layout) = &self.last_layout {
            for paragraph in &layout.paragraphs {
                if let Some(image) = &paragraph.image
                    && Bounds::new(layout.origin() + point(px(0.), paragraph.top), image.size)
                        .contains(&position)
                    && self.note_images.contains_key(&image.target)
                {
                    cx.emit(ImageActivated {
                        target: image.target.clone(),
                        menu,
                    });
                    return true;
                }
            }
        }
        false
    }

    /// Resolve from current source, not a prior frame. Adjacent keypresses can
    /// arrive before layout catches up.
    pub(super) fn image_line(&self, at: usize) -> Option<Range<usize>> {
        if self.source_mode || self.note_images.is_empty() {
            return None;
        }
        let start = self.content[..at].rfind('\n').map_or(0, |n| n + 1);
        let end = self.content[at..]
            .find('\n')
            .map_or(self.content.len(), |n| at + n);
        let (_, url) = fern_core::markdown::image(self.content[start..end].trim())?;
        self.note_images.contains_key(url).then_some(start..end)
    }

    pub(super) fn image_selection(&self, range: Range<usize>) -> Range<usize> {
        let start = self.snap_image(range.start, range.is_empty());
        start..self.snap_image(range.end, true)
    }

    // Preserve a standalone line when an edit abuts an image. The inserted
    // separators are outside the IME composition and the resulting caret.
    pub(super) fn image_separators(
        &self,
        range: &Range<usize>,
        text: &str,
    ) -> (&'static str, &'static str) {
        if self.note_images.is_empty() || self.source_mode {
            return ("", "");
        }
        let before = &self.content[..range.start];
        let after = &self.content[range.end..];
        let left = self
            .image_line(range.start)
            .is_some_and(|r| r.end == range.start);
        let right = self
            .image_line(range.end)
            .is_some_and(|r| r.start == range.end);
        let add_before = left
            && if text.is_empty() {
                !after.is_empty() && !after.starts_with('\n')
            } else {
                !text.starts_with('\n')
            };
        let add_after = right
            && if text.is_empty() {
                !add_before && !before.is_empty() && !before.ends_with('\n')
            } else {
                !text.ends_with('\n')
            };
        (
            if add_before { "\n" } else { "" },
            if add_after { "\n" } else { "" },
        )
    }

    pub(super) fn snap_image(&self, offset: usize, forward: bool) -> usize {
        if let Some(range) = self.image_line(offset)
            && range.start < offset
            && offset < range.end
        {
            if forward { range.end } else { range.start }
        } else {
            offset
        }
    }
}
