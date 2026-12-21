//! Display task attachments in place without changing their storage names or sync data.
use std::{collections::HashMap, path::PathBuf, rc::Rc};

use fern_core::{Attachment, Id, markdown};
use gpui::{Focusable, MouseButton, Point, WeakFocusHandle, anchored, deferred, point};
use ui::prelude::*;

use super::{PendingDelete, TaskDetail, image_preview};
use crate::{
    i18n::{self, Strings},
    text_input::NoteImage,
};

pub(super) type ActivateImage = Rc<dyn Fn(bool, &mut Window, &mut App)>;
pub(super) type ImageHandler = Rc<dyn Fn(&str) -> Option<(PathBuf, ActivateImage)>>;

pub(super) struct ImageOverlay {
    id: Id,
    menu: Option<Point<Pixels>>,
    return_focus: Option<WeakFocusHandle>,
}

pub(super) fn linked(notes: &str, target: &str) -> bool {
    notes
        .lines()
        .any(|line| markdown::image(line.trim()).is_some_and(|(_, url)| url == target))
}

/// Keep the binary and any other targets, including targets with a matching prefix.
/// Preserve unrelated whitespace and line endings verbatim.
fn unlink(notes: &str, target: &str) -> (String, usize) {
    let mut text = String::with_capacity(notes.len());
    let mut caret = None;
    for line in notes.split_inclusive('\n') {
        if markdown::image(line.trim()).is_some_and(|(_, url)| url == target) {
            caret.get_or_insert(text.len());
        } else {
            text.push_str(line);
        }
    }
    (text, caret.unwrap_or(notes.len()))
}

pub(super) fn inline_file(attachment: &Attachment) -> bool {
    image_preview::is_previewable_image(&attachment.name)
        && !attachment.name.contains(['/', '\\', '\0', '\n', '\r'])
}

impl TaskDetail {
    pub(super) fn attachment_path(&self, file: &Attachment) -> Option<PathBuf> {
        if let Some(draft) = &self.session.draft {
            draft
                .attachments
                .iter()
                .find(|a| a.metadata().id == file.id)
                .map(|a| a.path().to_owned())
        } else {
            self.session
                .attachments_dir
                .as_ref()
                .map(|dir| file.path(dir))
        }
    }

    pub(super) fn sync_note_images(&mut self, cx: &mut Context<Self>) {
        let max_height = if self.sticky_style.is_some() {
            image_preview::STICKY_MARKDOWN_IMAGE_MAX_HEIGHT
        } else {
            image_preview::MARKDOWN_IMAGE_MAX_HEIGHT
        };
        let images = self
            .session
            .attachments
            .iter()
            .filter(|a| inline_file(a))
            .map(|a| {
                (
                    a.storage_name(),
                    NoteImage {
                        path: self.attachment_path(a),
                        name: a.name.clone(),
                        max_height,
                    },
                )
            })
            .collect();
        self.notes
            .update(cx, |input, cx| input.set_note_images(images, cx));
        if self
            .image_overlay
            .as_ref()
            .is_some_and(|overlay| !self.session.attachments.iter().any(|a| a.id == overlay.id))
        {
            self.image_overlay = None;
        }
    }

    pub(super) fn image_handler(&self, cx: &Context<Self>) -> ImageHandler {
        let files: HashMap<_, _> = self
            .session
            .attachments
            .iter()
            .filter(|a| inline_file(a))
            .filter_map(|a| Some((a.storage_name(), (a.id, self.attachment_path(a)?))))
            .collect();
        let view = cx.weak_entity();
        Rc::new(move |target| {
            let (id, path) = files.get(target)?.clone();
            let view = view.clone();
            Some((
                path,
                Rc::new(move |menu, window, cx| {
                    view.update(cx, |this, cx| this.open_note_image(id, menu, window, cx))
                        .ok();
                }),
            ))
        })
    }

    pub(super) fn image_in_notes(&self, target: &str, cx: &App) -> bool {
        linked(self.notes.read(cx).text(), target)
    }

    pub(super) fn forget_image_history(&self, file: &Attachment, cx: &mut Context<Self>) {
        let target = file.storage_name();
        self.notes
            .update(cx, |input, _| input.forget_image_history(&target));
    }

    pub(super) fn toggle_image_link(
        &mut self,
        id: Id,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_read_only() {
            return;
        }
        let Some(file) = self
            .session
            .attachments
            .iter()
            .find(|a| a.id == id && inline_file(a))
        else {
            return;
        };
        let target = file.storage_name();
        self.notes.update(cx, |input, cx| {
            if linked(input.text(), &target) {
                let (text, caret) = unlink(input.text(), &target);
                input.edit(text, caret..caret, window, cx);
            } else {
                let anchor = input.anchor_image();
                input.insert_note_image(&anchor, &file.name, &target, window, cx);
            }
        });
        window.focus(&self.notes.focus_handle(cx), cx);
        cx.notify();
    }

    pub(super) fn open_note_image(
        &mut self,
        id: Id,
        menu: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(file) = self
            .session
            .attachments
            .iter()
            .find(|a| a.id == id && inline_file(a))
        else {
            return;
        };
        if self.attachment_path(file).is_none() {
            if let Some(bridge) = cx
                .try_global::<desktop_common::sync::CloudAttachmentBridge>()
                .cloned()
            {
                (bridge.open)(file.storage_name(), file.name.clone(), cx);
            }
            return;
        }
        let return_focus = window.focused(cx).map(|f| f.downgrade());
        self.image_overlay = Some(ImageOverlay {
            id,
            menu: menu.then(|| window.mouse_position()),
            return_focus,
        });
        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub(super) fn dismiss_image(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(overlay) = self.image_overlay.take() else {
            return false;
        };
        if let Some(handle) = overlay.return_focus.and_then(|h| h.upgrade()) {
            window.focus(&handle, cx);
        }
        cx.notify();
        true
    }

    pub(super) fn render_attachment_header(
        &self,
        strings: &'static Strings,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let source = self.notes.read(cx).source_mode();
        let images = self.session.attachments.iter().any(inline_file);
        h_flex()
            .w_full()
            .min_w_0()
            .gap_1()
            .child(
                h_flex()
                    .id("files-toggle")
                    .role(gpui::Role::Button)
                    .aria_label(strings.attachment)
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.files_collapsed = !this.files_collapsed;
                        cx.notify();
                    }))
                    .child(
                        Icon::new(if self.files_collapsed {
                            IconName::ChevronRight
                        } else {
                            IconName::ChevronDown
                        })
                        .size(IconSize::XSmall)
                        .color(Color::Muted),
                    )
                    .child(
                        Label::new(format!(
                            "{} · {}",
                            strings.attachment,
                            self.session.attachments.len()
                        ))
                        .size(LabelSize::Small)
                        .color(Color::Muted)
                        .truncate(),
                    ),
            )
            .when(!self.is_read_only() && (images || source), |el| {
                el.child(
                    h_flex()
                        .id("note-markdown-source")
                        .debug_selector(|| "note-markdown-source".to_owned())
                        .role(gpui::Role::Button)
                        .aria_label(strings.markdown_source)
                        .gap_1()
                        .px_1()
                        .py_0p5()
                        .rounded(px(4.))
                        .cursor_pointer()
                        .tooltip(Tooltip::text(strings.markdown_source))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.notes
                                .update(cx, |input, cx| input.set_source_mode(!source, cx));
                            window.focus(&this.notes.focus_handle(cx), cx);
                            cx.notify();
                        }))
                        .child(
                            Icon::new(if source {
                                IconName::Eye
                            } else {
                                IconName::Code
                            })
                            .size(IconSize::Small)
                            .color(Color::Muted),
                        )
                        .child(
                            Label::new("Markdown")
                                .size(LabelSize::Small)
                                .color(if source { Color::Accent } else { Color::Muted }),
                        ),
                )
            })
    }

    fn read_note_image(&mut self, file: Attachment, copy: bool, cx: &mut Context<Self>) {
        let Some(path) = self.attachment_path(&file) else {
            return;
        };
        let copy_format = copy
            .then(|| image_preview::preview_image_format(&file.name))
            .flatten();
        let read = cx.background_spawn(async move {
            use std::io::Read as _;
            let mut data = Vec::new();
            std::fs::File::open(path)?
                .take(fern_core::attachment::MAX_ATTACHMENT_BYTES + 1)
                .read_to_end(&mut data)?;
            fern_core::attachment::check_attachment_size(data.len() as u64)?;
            #[cfg(all(target_os = "linux", not(test)))]
            if let Some(format) = copy_format {
                super::clipboard_image::copy_linux(format, data)?;
                return Ok(None);
            }
            anyhow::Ok(Some(data))
        });
        cx.spawn(async move |this, cx| {
            let data = read.await;
            this.update(cx, |this, cx| {
                if !this.session.attachments.iter().any(|a| a.id == file.id) {
                    return;
                }
                let result = data.map(|data| {
                    let Some(data) = data else { return };
                    if let Some(format) = copy_format {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_image(
                            &gpui::Image::from_bytes(format, data),
                        ));
                    } else {
                        desktop_common::export::save_as(
                            file.name.clone(),
                            data,
                            cx,
                            |this, result, cx| {
                                if let Some(Err(error)) = result {
                                    this.session.attachment_errors.push(error.to_string());
                                    cx.notify();
                                }
                            },
                        );
                    }
                });
                if let Err(error) = result {
                    this.session.attachment_errors.push(
                        i18n::t(cx)
                            .attachment_failed
                            .replace("{file}", &file.name)
                            .replace(
                                "{error}",
                                &crate::sync::attachment_error(&error, i18n::t(cx)),
                            ),
                    );
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn render_image_overlay(
        &self,
        overlay: &ImageOverlay,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let strings = i18n::t(cx);
        let id = overlay.id;
        let Some(file) = self.session.attachments.iter().find(|a| a.id == id) else {
            return gpui::Empty.into_any_element();
        };
        let Some(path) = self.attachment_path(file) else {
            return gpui::Empty.into_any_element();
        };
        let copy = file.clone();
        let save = file.clone();
        let linked = self.image_in_notes(&file.storage_name(), cx);
        let label = if linked {
            strings.keep_as_attachment
        } else {
            strings.insert_in_notes
        };
        let toggle_icon = if linked {
            IconName::Paperclip
        } else {
            IconName::Image
        };
        if let Some(position) = overlay.menu {
            let delete = file.clone();
            let item = |id: &'static str, icon, label: &'static str| {
                ListItem::new(id)
                    .start_slot(Icon::new(icon).size(IconSize::Small))
                    .child(Label::new(label).truncate())
            };
            let menu = ui::popover(cx)
                .id("note-image-menu")
                .occlude()
                .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                .debug_selector(|| "note-image-menu".to_owned())
                .min_w(px(186.))
                .max_w(px(310.))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                    this.dismiss_image(window, cx);
                }))
                .child(
                    item("image-copy", IconName::Copy, strings.copy).on_click(cx.listener(
                        move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.dismiss_image(window, cx);
                            this.read_note_image(copy.clone(), true, cx);
                        },
                    )),
                )
                .child(
                    item("image-save", IconName::ArrowDown, strings.save).on_click(cx.listener(
                        move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.dismiss_image(window, cx);
                            this.read_note_image(save.clone(), false, cx);
                        },
                    )),
                )
                .when(!self.is_read_only(), |menu| {
                    menu.child(
                        item("image-toggle", toggle_icon, label).on_click(cx.listener(
                            move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.dismiss_image(window, cx);
                                this.toggle_image_link(id, window, cx);
                            },
                        )),
                    )
                })
                .when(!linked && !self.is_read_only(), |menu| {
                    menu.child(
                        item("image-delete", IconName::Trash, strings.delete).on_click(
                            cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.dismiss_image(window, cx);
                                this.request_remove_file(delete.clone(), window, cx);
                            }),
                        ),
                    )
                });
            return deferred(
                anchored()
                    .position(position)
                    .snap_to_window_with_margin(px(8.))
                    .child(menu),
            )
            .with_priority(3)
            .into_any_element();
        }
        let viewport = window.viewport_size();
        let toolbar = h_flex()
            .px_2()
            .py_1()
            .gap_1()
            .rounded(px(8.))
            .bg(cx.theme().colors().elevated_surface_background)
            .child(
                IconButton::new("viewer-copy", IconName::Copy)
                    .aria_label(strings.copy)
                    .tooltip(Tooltip::text(strings.copy))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.read_note_image(copy.clone(), true, cx);
                    })),
            )
            .child(
                IconButton::new("viewer-save", IconName::ArrowDown)
                    .aria_label(strings.save)
                    .tooltip(Tooltip::text(strings.save))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.read_note_image(save.clone(), false, cx);
                    })),
            )
            .when(!self.is_read_only(), |el| {
                el.child(
                    IconButton::new("viewer-link", toggle_icon)
                        .aria_label(label)
                        .tooltip(Tooltip::text(label))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.dismiss_image(window, cx);
                            this.toggle_image_link(id, window, cx);
                        })),
                )
            })
            .child(
                IconButton::new("viewer-close", IconName::X)
                    .aria_label(strings.close)
                    .tooltip(Tooltip::text(strings.close))
                    .on_click(cx.listener(|this, _, window, cx| {
                        cx.stop_propagation();
                        this.dismiss_image(window, cx);
                    })),
            );
        let panel = v_flex()
            .id("note-image-viewer")
            .debug_selector(|| "note-image-viewer".to_owned())
            .w(viewport.width)
            .h(viewport.height)
            .items_center()
            .p_3()
            .gap_2()
            .occlude()
            .bg(gpui::black().opacity(0.85))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.dismiss_image(window, cx);
            }))
            .child(
                gpui::img(path)
                    .id("viewer-image")
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .object_fit(gpui::ObjectFit::Contain),
            )
            .child(toolbar);
        deferred(anchored().position(point(px(0.), px(0.))).child(panel))
            .with_priority(3)
            .into_any_element()
    }

    pub(super) fn request_remove_file(
        &mut self,
        file: Attachment,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_read_only()
            || self.image_in_notes(&file.storage_name(), cx)
            || !self.session.attachments.iter().any(|a| a.id == file.id)
        {
            return;
        }
        if let Some(draft) = &mut self.session.draft {
            if let Some(prepared) = draft
                .attachments
                .iter()
                .find(|prepared| prepared.metadata().id == file.id)
            {
                image_preview::evict_image_asset(prepared.path(), cx);
            }
            draft
                .attachments
                .retain(|prepared| prepared.metadata().id != file.id);
            self.forget_image_history(&file, cx);
            self.sync_attachments(cx);
            cx.notify();
        } else {
            self.request_delete(PendingDelete::Attachment(file), window, cx);
        }
    }
}
