use std::path::{Path, PathBuf};

use gpui::{ElementId, MouseButton, Resource, SharedUri};
use ui::prelude::*;

/// Maximum preview height for image attachments in the main task detail panel.
pub(super) const ATTACHMENT_PREVIEW_MAX_HEIGHT: f32 = 220.;
/// Compact preview height cap for image attachments inside sticky note windows.
pub(super) const STICKY_ATTACHMENT_PREVIEW_MAX_HEIGHT: f32 = 140.;
/// Maximum preview height for inline Markdown images in the main task detail panel.
pub(super) const MARKDOWN_IMAGE_MAX_HEIGHT: f32 = 360.;
/// Compact preview height cap for inline Markdown images inside sticky note windows.
pub(super) const STICKY_MARKDOWN_IMAGE_MAX_HEIGHT: f32 = 200.;

/// Returns `true` when `name` has a file extension that GPUI's `ImageAssetLoader` can decode.
///
/// Uses [`Path::extension`] so extensionless filenames such as `"png"` or dotfiles such as
/// `".png"` are rejected instead of being misclassified as images.
pub(super) fn is_previewable_image(name: &str) -> bool {
    preview_image_format(name).is_some()
}

pub(super) fn preview_image_format(name: &str) -> Option<gpui::ImageFormat> {
    use gpui::ImageFormat;
    let ext = Path::new(name).extension()?.to_str()?.to_ascii_lowercase();
    Some(match ext.as_str() {
        "png" => ImageFormat::Png,
        "jpg" | "jpeg" => ImageFormat::Jpeg,
        "gif" => ImageFormat::Gif,
        "webp" => ImageFormat::Webp,
        "bmp" => ImageFormat::Bmp,
        "svg" => ImageFormat::Svg,
        "ico" => ImageFormat::Ico,
        "tif" | "tiff" => ImageFormat::Tiff,
        _ => return None,
    })
}

fn is_svg_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"))
}

fn is_svg_uri(url: &str) -> bool {
    let path_part = url
        .split(['?', '#'])
        .next()
        .unwrap_or(url);
    is_svg_extension(Path::new(path_part))
}

/// Resolves a local Markdown image target (`file://...`, absolute path, or attachment-relative
/// path) into a filesystem [`PathBuf`].
pub(super) fn resolve_markdown_image_path(url: &str, attachments_dir: Option<&Path>) -> PathBuf {
    let (raw, had_file_scheme) = strip_file_scheme(url);
    let path = PathBuf::from(raw);
    if !had_file_scheme && path.is_relative() && !has_windows_drive_prefix(raw) {
        attachments_dir.map(|dir| dir.join(&path)).unwrap_or(path)
    } else {
        path
    }
}

fn has_windows_drive_prefix(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

fn strip_file_scheme(url: &str) -> (&str, bool) {
    let Some(rest) = url
        .get(..7)
        .filter(|prefix| prefix.eq_ignore_ascii_case("file://"))
        .map(|_| &url[7..])
    else {
        return (url, false);
    };
    // Turn `file:///C:/path` into `C:/path` while preserving Unix `file:///tmp/a.png` -> `/tmp/a.png`.
    let bytes = rest.as_bytes();
    if bytes.len() >= 3 && bytes[0] == b'/' && bytes[1].is_ascii_alphabetic() && bytes[2] == b':' {
        (&rest[1..], true)
    } else {
        (rest, true)
    }
}

/// Action taken when clicking a decoded Markdown image.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum MarkdownImageTarget {
    Url(String),
    File(PathBuf),
}

/// Determines the click target for a Markdown image without performing blocking filesystem I/O.
///
/// Local files are only eligible to open via the system shell if they also carry a previewable
/// image extension, preventing polyglot non-image files (e.g. `.html` with a GIF header) from
/// being executed when clicked.
pub(super) fn markdown_image_source_and_target(
    url: &str,
    attachments_dir: Option<&Path>,
) -> (Resource, f32, Option<MarkdownImageTarget>) {
    if is_http_url(url) {
        let scale = if is_svg_uri(url) {
            gpui::SMOOTH_SVG_SCALE_FACTOR
        } else {
            1.0
        };
        (
            Resource::Uri(SharedUri::from(url.to_owned())),
            scale,
            Some(MarkdownImageTarget::Url(url.to_owned())),
        )
    } else {
        let path = resolve_markdown_image_path(url, attachments_dir);
        let scale = if is_svg_extension(&path) {
            gpui::SMOOTH_SVG_SCALE_FACTOR
        } else {
            1.0
        };
        let target = path
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| is_previewable_image(name))
            .map(|_| MarkdownImageTarget::File(path.clone()));
        (Resource::from(path), scale, target)
    }
}

fn is_http_url(url: &str) -> bool {
    url.get(..7).is_some_and(|p| p.eq_ignore_ascii_case("http://"))
        || url.get(..8).is_some_and(|p| p.eq_ignore_ascii_case("https://"))
}

/// Computes `(max_width_px, max_height_px, aspect_ratio)` for an image of
/// `(intrinsic_w, intrinsic_h)` so that Taffy lays it out responsively with:
/// - no upscaling beyond logical dimensions (`intrinsic / scale_divisor`),
/// - height never exceeding `max_height`,
/// - `max_width / max_height == aspect_ratio` so both `W >= max_width` and `W < max_width`
///   produce exact aspect-ratio dimensions with zero letterboxing.
pub(super) fn fitted_image_box(
    intrinsic_w: f32,
    intrinsic_h: f32,
    max_height: f32,
    scale_divisor: f32,
) -> Option<(f32, f32, f32)> {
    if !(intrinsic_w > 0.0
        && intrinsic_h > 0.0
        && max_height > 0.0
        && scale_divisor > 0.0
        && intrinsic_w.is_finite()
        && intrinsic_h.is_finite())
    {
        return None;
    }
    let logical_w = intrinsic_w / scale_divisor;
    let logical_h = intrinsic_h / scale_divisor;
    let aspect_ratio = logical_w / logical_h;
    if !aspect_ratio.is_finite() || aspect_ratio <= 0.0 {
        return None;
    }
    let fitted_max_h = logical_h.min(max_height);
    let fitted_max_w = logical_w.min(max_height * aspect_ratio);
    Some((fitted_max_w, fitted_max_h, aspect_ratio))
}

/// Evicts a cached [`gpui::ImageAssetLoader`] entry for `path` (e.g. after deleting an attachment).
pub(super) fn evict_image_asset(path: &Path, cx: &mut App) {
    let resource = Resource::from(path.to_path_buf());
    cx.remove_asset::<gpui::ImageAssetLoader>(&resource);
}

#[cfg(test)]
pub(super) struct TestOpenedPaths(pub(super) std::rc::Rc<std::cell::RefCell<Vec<PathBuf>>>);

#[cfg(test)]
impl gpui::Global for TestOpenedPaths {}

/// Opens `path` with the OS default application (or records it in [`TestOpenedPaths`] during tests).
pub(super) fn open_path_with_system(path: &Path, cx: &mut App) {
    #[cfg(test)]
    if let Some(recorded) = cx.try_global::<TestOpenedPaths>() {
        recorded.0.borrow_mut().push(path.to_path_buf());
        return;
    }
    cx.open_with_system(path);
}

/// Evicts failed [`gpui::ImageAssetLoader`] entries for current attachments so files that arrive
/// asynchronously via sync can render once downloaded without waiting for an app restart.
pub(super) fn retry_failed_attachment_images(
    attachments: &[fern_core::Attachment],
    attachments_dir: Option<&Path>,
    cx: &mut App,
) {
    let Some(dir) = attachments_dir else {
        return;
    };
    for attachment in attachments {
        if !is_previewable_image(&attachment.name) {
            continue;
        }
        let resource = Resource::from(attachment.path(dir));
        if matches!(cx.fetch_asset::<gpui::ImageAssetLoader>(&resource), Some(Err(_))) {
            cx.remove_asset::<gpui::ImageAssetLoader>(&resource);
        }
    }
}

enum FittedImageMode {
    AttachmentPreview {
        preview_bg: Hsla,
        border_color: Hsla,
    },
    MarkdownBlock {
        wrap_id: ElementId,
        alt: SharedString,
        muted: Hsla,
        open_target: Option<MarkdownImageTarget>,
        activate: Option<super::note_images::ActivateImage>,
    },
}

/// An asynchronous, aspect-ratio-preserving image element backed by GPUI's
/// [`gpui::ImageAssetLoader`].
///
/// Unlike bare `gpui::img(path).max_w_full().max_h(...)` — where GPUI assigns definite intrinsic
/// width *and* height, causing Taffy to leave vertical/horizontal letterboxing when one axis
/// clamps — `FittedImage` resolves intrinsic dimensions from the cached [`gpui::RenderImage`]
/// inside `request_layout` and sizes the image box via `w_full().max_w(...).aspect_ratio(...)`.
/// It also avoids rendering chrome or attaching click handlers when the file is missing or fails
/// to decode.
pub(super) struct FittedImage {
    id: ElementId,
    img_id: ElementId,
    resource: Resource,
    scale_divisor: f32,
    max_height: f32,
    corner_radius: Pixels,
    mode: FittedImageMode,
}

impl FittedImage {
    pub(super) fn attachment_preview(
        att_id: fern_core::Id,
        name: &str,
        path: PathBuf,
        max_height: f32,
        preview_bg: Hsla,
        border_color: Hsla,
    ) -> Self {
        let scale_divisor = if is_svg_extension(Path::new(name)) {
            gpui::SMOOTH_SVG_SCALE_FACTOR
        } else {
            1.0
        };
        Self {
            id: SharedString::from(format!("attachment-preview-{att_id}")).into(),
            img_id: SharedString::from(format!("attachment-img-{att_id}")).into(),
            resource: Resource::from(path),
            scale_divisor,
            max_height,
            corner_radius: px(4.),
            mode: FittedImageMode::AttachmentPreview {
                preview_bg,
                border_color,
            },
        }
    }

    pub(super) fn linked(mut self, target: Option<(PathBuf, super::note_images::ActivateImage)>) -> Self {
        if let Some((path, callback)) = target
            && let FittedImageMode::MarkdownBlock { open_target, activate, .. } = &mut self.mode
        {
            self.resource = Resource::from(path);
            *open_target = None;
            *activate = Some(callback);
        }
        self
    }

    pub(super) fn markdown_block(
        ix: usize,
        url: &str,
        alt: SharedString,
        muted: Hsla,
        max_height: f32,
        attachments_dir: Option<&Path>,
    ) -> Self {
        let (resource, scale_divisor, open_target) =
            markdown_image_source_and_target(url, attachments_dir);
        Self {
            id: ("md-image-host", ix).into(),
            img_id: ("md-image", ix).into(),
            resource,
            scale_divisor,
            max_height,
            corner_radius: px(6.),
            mode: FittedImageMode::MarkdownBlock {
                wrap_id: ("md-image-wrap", ix).into(),
                alt,
                muted,
                open_target,
                activate: None,
            },
        }
    }
}

impl IntoElement for FittedImage {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for FittedImage {
    type RequestLayoutState = AnyElement;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&gpui::GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (gpui::LayoutId, Self::RequestLayoutState) {
        let loaded = window
            .use_asset::<gpui::ImageAssetLoader>(&self.resource, cx)
            .and_then(Result::ok)
            .filter(|img| img.frame_count() > 0)
            .and_then(|img| {
                let dims = img.size(0);
                let (max_w, max_h, ratio) = fitted_image_box(
                    dims.width.0 as f32,
                    dims.height.0 as f32,
                    self.max_height,
                    self.scale_divisor,
                )?;
                Some((img, max_w, max_h, ratio))
            });

        let mut child: AnyElement = match (&self.mode, loaded) {
            (
                FittedImageMode::AttachmentPreview {
                    preview_bg,
                    border_color,
                },
                Some((render_image, max_w, max_h, ratio)),
            ) => div()
                .w_full()
                .bg(*preview_bg)
                .p_1p5()
                .border_b_1()
                .border_color(*border_color)
                .flex()
                .justify_center()
                .items_center()
                .when(cfg!(test), |el| {
                    el.debug_selector(|| "task-attachment-preview".to_owned())
                })
                .child(
                    div()
                        .w_full()
                        .min_w_0()
                        .max_w(px(max_w))
                        .max_h(px(max_h))
                        .aspect_ratio(ratio)
                        .rounded(self.corner_radius)
                        .overflow_hidden()
                        .when(cfg!(test), |el| {
                            el.debug_selector(|| "task-attachment-preview-img".to_owned())
                        })
                        .child(
                            gpui::img(gpui::ImageSource::Render(render_image))
                                .id(self.img_id.clone())
                                .size_full()
                                .rounded(self.corner_radius)
                                .object_fit(gpui::ObjectFit::Contain),
                        ),
                )
                .into_any_element(),
            (FittedImageMode::AttachmentPreview { .. }, None) => gpui::Empty.into_any_element(),
            (
                FittedImageMode::MarkdownBlock {
                    wrap_id,
                    open_target,
                    activate,
                    ..
                },
                Some((render_image, max_w, max_h, ratio)),
            ) => {
                let open_target = open_target.clone();
                div()
                    .flex_none()
                    .flex()
                    .min_w_0()
                    .w_full()
                    .items_start()
                    .child(
                        div()
                            .id(wrap_id.clone())
                            .when(cfg!(test), |el| {
                                el.debug_selector(|| "task-markdown-image".to_owned())
                            })
                            .w_full()
                            .min_w_0()
                            .max_w(px(max_w))
                            .max_h(px(max_h))
                            .aspect_ratio(ratio)
                            .rounded(self.corner_radius)
                            .overflow_hidden()
                            .when_some(activate.clone(), |el, handler| {
                                let menu = handler.clone();
                                el.cursor_pointer()
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                    .on_mouse_down(MouseButton::Right, move |_, window, cx| {
                                        cx.stop_propagation();
                                        menu(true, window, cx);
                                    })
                                    .on_click(move |_, window, cx| {
                                        cx.stop_propagation();
                                        handler(false, window, cx);
                                    })
                            })
                            .when_some(open_target, |el, target| {
                                el.cursor_pointer()
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation();
                                    })
                                    .on_click(move |_, _, cx| {
                                        cx.stop_propagation();
                                        match &target {
                                            MarkdownImageTarget::Url(url) => cx.open_url(url),
                                            MarkdownImageTarget::File(path) => {
                                                open_path_with_system(path, cx);
                                            }
                                        }
                                    })
                            })
                            .child(
                                gpui::img(gpui::ImageSource::Render(render_image))
                                    .id(self.img_id.clone())
                                    .size_full()
                                    .rounded(self.corner_radius)
                                    .object_fit(gpui::ObjectFit::Contain),
                            ),
                    )
                    .into_any_element()
            }
            (
                FittedImageMode::MarkdownBlock { alt, muted, .. },
                None,
            ) => div()
                .when(cfg!(test), |el| {
                    el.debug_selector(|| "task-markdown-image-fallback".to_owned())
                })
                .text_color(*muted)
                .child(alt.clone())
                .into_any_element(),
        };

        let layout_id = child.request_layout(window, cx);
        (layout_id, child)
    }

    fn prepaint(
        &mut self,
        _id: Option<&gpui::GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        _bounds: gpui::Bounds<Pixels>,
        child: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        child.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _id: Option<&gpui::GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        _bounds: gpui::Bounds<Pixels>,
        child: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        child.paint(window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_previewable_image_extensions_strictly() {
        for name in [
            "photo.png",
            "SHOT.JPG",
            "pic.jpeg",
            "anim.gif",
            "hero.WebP",
            "raw.bmp",
            "icon.svg",
            "favicon.ico",
            "scan.tif",
            "scan.TIFF",
            "nested/dir/photo.PNG",
        ] {
            assert!(is_previewable_image(name), "expected {name} to be previewable");
        }
        for name in [
            "report.pdf",
            "archive.zip",
            "notes.txt",
            "README",
            "png",
            "svg",
            "JPG",
            ".png",
            ".svg",
            "photo.png.bak",
            "photo.png.",
            "dir/png",
            "",
        ] {
            assert!(
                !is_previewable_image(name),
                "expected {name} not to be previewable"
            );
        }
    }

    #[test]
    fn resolves_markdown_paths_and_rejects_non_image_open_targets() {
        let dir = Path::new("/tmp/fern-attachments");
        assert_eq!(
            resolve_markdown_image_path("shot.png", Some(dir)),
            dir.join("shot.png")
        );
        assert_eq!(
            resolve_markdown_image_path("file:///tmp/shot.png", Some(dir)),
            PathBuf::from("/tmp/shot.png")
        );
        assert_eq!(
            resolve_markdown_image_path("file:///C:/Users/demo/shot.png", Some(dir)),
            PathBuf::from("C:/Users/demo/shot.png")
        );

        let (_, _, url_target) =
            markdown_image_source_and_target("https://example.com/a.png", Some(dir));
        assert_eq!(
            url_target,
            Some(MarkdownImageTarget::Url("https://example.com/a.png".to_owned()))
        );

        let (_, svg_scale, svg_target) =
            markdown_image_source_and_target("icon.svg", Some(dir));
        assert_eq!(svg_scale, gpui::SMOOTH_SVG_SCALE_FACTOR);
        assert_eq!(
            svg_target,
            Some(MarkdownImageTarget::File(dir.join("icon.svg")))
        );

        // Polyglot / non-image local files must never produce an open_with_system target.
        for unsafe_ref in ["notes.txt", "file:///C:/Windows/calc.exe", "evil.html", "png"] {
            let (_, _, target) = markdown_image_source_and_target(unsafe_ref, Some(dir));
            assert_eq!(target, None, "expected no open target for {unsafe_ref}");
        }
    }

    #[test]
    fn fitted_image_box_preserves_aspect_ratio_without_upscaling() {
        // Wide 1200x300 (4:1), capped at 220px height -> max box 880x220.
        let (max_w, max_h, ratio) = fitted_image_box(1200., 300., 220., 1.).unwrap();
        assert!((max_w - 880.).abs() < 1e-3);
        assert!((max_h - 220.).abs() < 1e-3);
        assert!((ratio - 4.).abs() < 1e-6);

        // Tall 300x1200 (1:4), capped at 220px height -> max box 55x220.
        let (max_w, max_h, ratio) = fitted_image_box(300., 1200., 220., 1.).unwrap();
        assert!((max_w - 55.).abs() < 1e-3);
        assert!((max_h - 220.).abs() < 1e-3);
        assert!((ratio - 0.25).abs() < 1e-6);

        // Small 48x48 stays 48x48 (never upscaled or vertically stretched).
        let (max_w, max_h, ratio) = fitted_image_box(48., 48., 220., 1.).unwrap();
        assert!((max_w - 48.).abs() < 1e-3);
        assert!((max_h - 48.).abs() < 1e-3);
        assert!((ratio - 1.).abs() < 1e-6);

        // SVG rasterized at 2x (480x240 for logical 240x120) scales back to 240x120.
        let (max_w, max_h, ratio) = fitted_image_box(480., 240., 220., 2.).unwrap();
        assert!((max_w - 240.).abs() < 1e-3);
        assert!((max_h - 120.).abs() < 1e-3);
        assert!((ratio - 2.).abs() < 1e-6);

        assert!(fitted_image_box(0., 100., 220., 1.).is_none());
        assert!(fitted_image_box(100., 0., 220., 1.).is_none());
    }
}
