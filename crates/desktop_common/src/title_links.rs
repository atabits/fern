//! Shared task-title preview with browser links and a hover editor.
use std::rc::Rc;

use fern_core::title_links::{self, TitleLink};
use gpui::{ClipboardItem, Entity, Focusable, HighlightStyle, InteractiveText, MouseButton, Render, StyledText, UnderlineStyle};
use ui::prelude::*;
use ui::{Button, ButtonVariant, Placement, PopoverAttachment, popover};

use crate::text_input::{Cancelled, Mode, Submitted, TextInput};

/// The caller must compare `original` against the current title before saving.
pub type OnChange = Rc<dyn Fn(&str, String, &mut App)>;

struct Editor {
    link: TitleLink,
    label: Entity<TextInput>,
    url: Entity<TextInput>,
}

struct TitlePreview {
    source: String,
    links: Vec<TitleLink>,
    read_only: bool,
    wrap: bool,
    hovered: Option<usize>,
    over_text: bool,
    over_card: bool,
    hover_dismiss: Option<gpui::Task<()>>,
    copied: bool,
    copied_reset: Option<gpui::Task<()>>,
    suppress_hover: bool,
    editor: Option<Editor>,
    on_change: OnChange,
}

/// `key` is unique per task and surface (list/detail). State lives only with that element.
#[derive(IntoElement)]
pub struct TitleLinks {
    key: SharedString,
    source: String,
    read_only: bool,
    wrap: bool,
    on_change: OnChange,
}

pub fn render(
    key: SharedString,
    source: &str,
    read_only: bool,
    wrap: bool,
    on_change: OnChange,
) -> TitleLinks {
    TitleLinks { key, source: source.to_owned(), read_only, wrap, on_change }
}

impl RenderOnce for TitleLinks {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { key, source, read_only, wrap, on_change } = self;
        let preview = window.use_keyed_state(key, cx, |_, _| TitlePreview {
            source: source.clone(),
            links: title_links::links(&source),
            read_only,
            wrap,
            hovered: None,
            over_text: false,
            over_card: false,
            hover_dismiss: None,
            copied: false,
            copied_reset: None,
            suppress_hover: false,
            editor: None,
            on_change: on_change.clone(),
        });
        preview.update(cx, |this, _| {
            if this.source != source {
                this.source = source.clone();
                this.links = title_links::links(&source);
                this.hovered = None;
                this.hover_dismiss = None;
                this.over_card = false;
                this.editor = None;
                this.copied = false;
                this.copied_reset = None;
                this.suppress_hover = false;
            }
            this.read_only = read_only;
            this.wrap = wrap;
            this.on_change = on_change;
            if read_only {
                this.editor = None;
            }
        });
        preview.into_any_element()
    }
}

impl TitlePreview {
    fn copy_link(&mut self, url: String, cx: &mut Context<Self>) {
        cx.stop_propagation();
        cx.write_to_clipboard(ClipboardItem::new_string(url));
        self.hovered = None;
        self.over_card = false;
        self.hover_dismiss = None;
        self.suppress_hover = true;
        self.copied = true;
        self.copied_reset = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(1500)).await;
            this.update(cx, |this, cx| {
                this.copied = false;
                this.copied_reset = None;
                cx.notify();
            }).ok();
        }));
        cx.notify();
    }

    fn hover_surface(&mut self, card: bool, on: bool, cx: &mut Context<Self>) {
        if card {
            self.over_card = on;
        } else {
            self.over_text = on;
            if !on {
                self.suppress_hover = false;
            }
        }
        self.hover_dismiss = None;
        if !self.over_text && !self.over_card && self.editor.is_none() {
            // Deferred popovers have their own hitbox. Give the pointer time to enter it
            // before dismissing, rather than treating a text mouse-leave as a card leave.
            self.hover_dismiss = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(std::time::Duration::from_millis(150)).await;
                this.update(cx, |this, cx| {
                    if !this.over_text && !this.over_card && this.editor.is_none() {
                        this.hovered = None;
                        cx.notify();
                    }
                }).ok();
            }));
        }
    }

    fn begin_edit(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.read_only {
            return;
        }
        let Some(link) = self.links.get(index).cloned() else { return };
        let label = cx.new(|cx| {
            let mut input = TextInput::new(Mode::SingleLine, "", cx);
            input.set_text(link.label.clone(), cx);
            input
        });
        let url = cx.new(|cx| {
            let mut input = TextInput::new(Mode::SingleLine, "", cx);
            input.set_text(link.url.clone(), cx);
            input
        });
        for input in [&label, &url] {
            cx.subscribe(input, |this, _, _: &Submitted, cx| this.commit(false, cx)).detach();
            cx.subscribe(input, |this, _, _: &Cancelled, cx| {
                this.editor = None;
                this.hovered = None;
                cx.notify();
            }).detach();
            cx.subscribe(input, |_, _, _: &crate::text_input::Changed, cx| cx.notify()).detach();
        }
        window.focus(&label.focus_handle(cx), cx);
        self.editor = Some(Editor { link, label, url });
        cx.notify();
    }

    fn commit(&mut self, unlink: bool, cx: &mut Context<Self>) {
        if self.read_only {
            return;
        }
        let Some(editor) = &self.editor else { return };
        let label = editor.label.read(cx).text();
        let url = editor.url.read(cx).text();
        let Some(updated) = title_links::replace(
            &self.source,
            &editor.link,
            if unlink { &editor.link.label } else { label },
            (!unlink).then_some(url),
        ) else { return };
        (self.on_change)(&self.source, updated, cx);
        self.editor = None;
        self.hovered = None;
        cx.notify();
    }
}

impl Render for TitlePreview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let colors = theme.colors();
        let link_color = theme.status().info;
        let border = colors.border;
        let strings = crate::i18n::t(cx);
        let mut visible = String::new();
        let mut ranges = Vec::new();
        let mut source_at = 0;
        for link in &self.links {
            visible.push_str(&self.source[source_at..link.source.start]);
            let start = visible.len();
            visible.push_str(&link.label);
            ranges.push(start..visible.len());
            source_at = link.source.end;
        }
        visible.push_str(&self.source[source_at..]);
        let highlights = ranges.iter().cloned().map(|range| (range, HighlightStyle {
            color: Some(link_color),
            underline: Some(UnderlineStyle { thickness: px(1.), color: Some(link_color), wavy: false }),
            ..Default::default()
        })).collect::<Vec<_>>();
        let styled = StyledText::new(visible).with_highlights(highlights);
        let layout = styled.layout().clone();
        let click_layout = layout.clone();
        let click_ranges = ranges.clone();
        let links = self.links.clone();
        let text = InteractiveText::new("title-link-text", styled).on_click(ranges.clone(), |_, _, _| {});
        let body = div()
            .id("title-link-body")
            .debug_selector(|| "title-link-body".to_owned())
            .min_w_0()
            .when(!self.wrap, |el| el.truncate())
            .child(text)
            .on_mouse_move(cx.listener(move |this, event: &gpui::MouseMoveEvent, _, cx| {
                if this.editor.is_some() || this.copied || this.suppress_hover {
                    return;
                }
                let at = layout.index_for_position(event.position).ok();
                let hovered = at.and_then(|at| ranges.iter().position(|range| range.contains(&at)));
                if this.hovered != hovered {
                    this.hovered = hovered;
                    cx.notify();
                }
            }))
            .on_click(move |event, _, cx| {
                if event.modifiers().shift || event.modifiers().secondary() || cx.has_active_drag() {
                    return;
                }
                let Ok(at) = click_layout.index_for_position(event.position()) else { return };
                if let Some(index) = click_ranges.iter().position(|range| range.contains(&at)) {
                    cx.stop_propagation();
                    if title_links::is_openable(&links[index].url) {
                        cx.open_url(&links[index].url);
                    }
                }
            });
        let mut root = div()
            .id("title-link-preview")
            .relative()
            .min_w_0()
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| this.hover_surface(false, *hovered, cx)))
            .child(body);

        if let Some(editor) = &self.editor {
            let valid = title_links::replace(
                &self.source, &editor.link, editor.label.read(cx).text(),
                Some(editor.url.read(cx).text()),
            ).is_some();
            let field = |input: Entity<TextInput>| {
                div().w_full().h(px(32.)).px_2().flex().items_center()
                    .rounded(px(5.)).border_1().border_color(border)
                    .overflow_hidden().child(input)
            };
            let menu = popover(cx)
                .id("title-link-editor")
                .w(px(320.)).p_3().gap_2()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(|_, _, cx| cx.stop_propagation())
                .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                    this.editor = None;
                    this.hovered = None;
                    cx.notify();
                }))
                .child(Label::new(strings.link_edit_title).weight(gpui::FontWeight::SEMIBOLD))
                .child(Label::new(strings.link_text).size(LabelSize::Small).color(Color::Muted))
                .child(field(editor.label.clone()))
                .child(Label::new(strings.link_url).size(LabelSize::Small).color(Color::Muted))
                .child(field(editor.url.clone()))
                .child(h_flex().gap_2()
                    .child(Button::new("title-link-unlink", strings.link_remove)
                        .variant(ButtonVariant::Ghost)
                        .on_click(cx.listener(|this, _, _, cx| this.commit(true, cx))))
                    .child(div().flex_1())
                    .child(Button::new("title-link-cancel", strings.cancel)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.editor = None;
                            this.hovered = None;
                            cx.notify();
                        })))
                    .child(Button::new("title-link-save", strings.confirm)
                        .variant(ButtonVariant::Primary).disabled(!valid)
                        .on_click(cx.listener(|this, _, _, cx| this.commit(false, cx)))));
            root = root.child(PopoverAttachment::new(Placement::BelowLeft, menu));
        } else if let Some(index) = self.hovered
            && let Some(link) = self.links.get(index)
        {
            let url = link.url.clone();
            let menu = popover(cx).id("title-link-hover-card").flex_row().items_center().gap_1()
                .debug_selector(|| "title-link-hover-card".to_owned())
                .w(px(if self.read_only { 40. } else { 72. }))
                .on_hover(cx.listener(|this, hovered: &bool, _, cx| this.hover_surface(true, *hovered, cx)))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(|_, _, cx| cx.stop_propagation())
                .when(!self.read_only, |el| el.child(
                    div().debug_selector(|| "title-link-edit".to_owned()).child(
                        IconButton::new("title-link-edit", IconName::Pencil)
                            .tooltip(Tooltip::text(strings.edit))
                            .on_click(cx.listener(move |this, _, window, cx| this.begin_edit(index, window, cx))),
                    ),
                ))
                .child(div().debug_selector(|| "title-link-copy".to_owned()).child(
                    IconButton::new("title-link-copy", IconName::Copy)
                        .tooltip(Tooltip::text(strings.copy_link))
                        .on_click(cx.listener(move |this, _, _, cx| this.copy_link(url.clone(), cx))),
                ));
            // No gap between text and hover card: the pointer can reach the buttons.
            root = root.child(div().absolute().top(gpui::relative(1.)).left_0().child(
                gpui::deferred(gpui::anchored().anchor(gpui::Anchor::TopLeft)
                    .snap_to_window_with_margin(px(8.)).child(menu)).priority(3),
            ));
        }
        if self.copied {
            let viewport = window.viewport_size();
            root = root.child(gpui::deferred(
                gpui::anchored()
                    .position(gpui::point(px(0.), viewport.height - px(40.)))
                    .anchor(gpui::Anchor::BottomLeft)
                    .child(
                        div()
                            .w(viewport.width)
                            .flex()
                            .justify_center()
                            .child(
                                div()
                                    .debug_selector(|| "title-link-copied".to_owned())
                                    .px_4()
                                    .py_2()
                                    .rounded(px(8.))
                                    .bg(colors.elevated_surface_background)
                                    .border_1()
                                    .border_color(colors.border)
                                    .shadow_md()
                                    .text_color(colors.text)
                                    .text_size(px(13.))
                                    .font_weight(gpui::FontWeight::NORMAL)
                                    .child(strings.summary_copied),
                            ),
                    ),
            ).priority(4));
        }
        root
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use gpui::{Modifiers, TestAppContext, point, size};
    use super::*;

    #[gpui::test]
    fn hover_card_is_reachable_and_copies_the_url_not_markdown(cx: &mut TestAppContext) {
        cx.update(theme::init);
        let source = "[Example](https://example.test/path?a=1&b=2)";
        let (view, cx) = cx.add_window_view(|_, _| TitlePreview {
            source: source.to_owned(),
            links: title_links::links(source),
            read_only: false,
            wrap: false,
            hovered: None,
            over_text: false,
            over_card: false,
            hover_dismiss: None,
            copied: false,
            copied_reset: None,
            suppress_hover: false,
            editor: None,
            on_change: Rc::new(|_, _, _| panic!("copy must not modify the title")),
        });
        cx.simulate_resize(size(px(600.), px(400.)));
        cx.run_until_parked();
        let body = cx.debug_bounds("title-link-body").unwrap();
        cx.simulate_mouse_move(point(body.left() + px(10.), body.center().y), None, Modifiers::default());
        cx.run_until_parked();
        cx.update(|_, cx| assert_eq!(view.read(cx).hovered, Some(0)));
        let copy = cx.debug_bounds("title-link-copy").unwrap();
        assert!(cx.debug_bounds("title-link-hover-card").unwrap().size.width <= px(80.),
            "hover actions must not contain a URL label");
        cx.simulate_mouse_move(copy.center(), None, Modifiers::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("title-link-copy").is_some(), "hover card must stay open while moving onto it");
        cx.simulate_click(copy.center(), Modifiers::default());
        cx.update(|_, cx| {
            assert_eq!(cx.read_from_clipboard().unwrap().text().unwrap(), "https://example.test/path?a=1&b=2");
            assert!(view.read(cx).editor.is_none());
            assert!(view.read(cx).copied);
            assert!(view.read(cx).hovered.is_none());
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("title-link-copy").is_none());
        assert!(cx.debug_bounds("title-link-copied").is_some());
    }

    #[gpui::test]
    fn editor_changes_one_link_and_unlink_keeps_visible_text(cx: &mut TestAppContext) {
        cx.update(theme::init);
        let saved = Rc::new(RefCell::new(Vec::new()));
        let source = "before [one](https://one.test) and [two](https://two.test)";
        let (view, cx) = cx.add_window_view(|_, _| TitlePreview {
            source: source.to_owned(),
            links: title_links::links(source),
            read_only: false,
            wrap: true,
            hovered: None,
            over_text: false,
            over_card: false,
            hover_dismiss: None,
            copied: false,
            copied_reset: None,
            suppress_hover: false,
            editor: None,
            on_change: {
                let saved = saved.clone();
                Rc::new(move |original, updated, _| saved.borrow_mut().push((original.to_owned(), updated)))
            },
        });
        cx.simulate_resize(size(px(600.), px(400.)));
        cx.update(|window, cx| view.update(cx, |view, cx| {
            view.begin_edit(0, window, cx);
            let editor = view.editor.as_ref().unwrap();
            editor.label.update(cx, |input, cx| input.set_text("new label", cx));
            editor.url.update(cx, |input, cx| input.set_text("https://new.test/?a=1&b=2", cx));
            view.commit(false, cx);
        }));
        assert_eq!(saved.borrow()[0].0, source);
        assert_eq!(saved.borrow()[0].1, "before [new label](https://new.test/?a=1&b=2) and [two](https://two.test)");
        cx.update(|window, cx| view.update(cx, |view, cx| {
            view.begin_edit(1, window, cx);
            view.commit(true, cx);
            view.read_only = true;
            view.begin_edit(0, window, cx);
            assert!(view.editor.is_none());
        }));
        assert_eq!(saved.borrow()[1].1, "before [one](https://one.test) and two");
        assert_eq!(saved.borrow().len(), 2);
    }

    #[gpui::test]
    fn invalid_url_does_not_save_or_close_editor(cx: &mut TestAppContext) {
        cx.update(theme::init);
        let source = "[one](https://one.test)";
        let (view, cx) = cx.add_window_view(|_, _| TitlePreview {
            source: source.to_owned(),
            links: title_links::links(source),
            read_only: false,
            wrap: true,
            hovered: None,
            over_text: false,
            over_card: false,
            hover_dismiss: None,
            copied: false,
            copied_reset: None,
            suppress_hover: false,
            editor: None,
            on_change: Rc::new(|_, _, _| panic!("invalid URL must not be saved")),
        });
        cx.update(|window, cx| view.update(cx, |view, cx| {
            view.begin_edit(0, window, cx);
            view.editor.as_ref().unwrap().url.update(cx, |input, cx| input.set_text("javascript:alert(1)", cx));
            view.commit(false, cx);
            assert!(view.editor.is_some());
        }));
    }
}
