use super::*;
use gpui::{Modifiers, TestAppContext, VisualTestContext};

#[gpui::test]
fn rich_title_keeps_labels_and_underlines_while_focused_and_preserves_urls_on_undo(cx: &mut TestAppContext) {
    cx.update(theme::init);
    let source = "[Example](https://example.test/?a=1&b=2) tail";
    let (host, cx) = cx.add_window_view(|window, cx| {
        let input = cx.new(|cx| {
            let mut input = TextInput::new(Mode::SingleLine, "", cx).with_title_links();
            input.set_text(source, cx);
            input
        });
        window.focus(&input.focus_handle(cx), cx);
        InputHost { input }
    });
    cx.simulate_resize(size(px(600.), px(200.)));
    cx.run_until_parked();
    let input = cx.update(|window, cx| {
        assert!(!window.painted_underlines().is_empty(), "focused links remain underlined");
        let input = host.read(cx).input.clone();
        assert_eq!(input.read(cx).content.as_ref(), "Example tail");
        assert_eq!(input.read(cx).text(), source);
        input
    });
    cx.update(|window, cx| input.update(cx, |input, cx| {
        input.selected_range = 3..3;
        input.replace_text_in_range(None, "新", window, cx);
        assert_eq!(input.content.as_ref(), "Exa新mple tail");
        assert_eq!(fern_core::title_links::links(input.text())[0].url, "https://example.test/?a=1&b=2");
        input.undo(&Undo, window, cx);
        assert_eq!(input.text(), source);
        assert_eq!(input.content.as_ref(), "Example tail");
        input.redo(&Redo, window, cx);
        assert_eq!(input.content.as_ref(), "Exa新mple tail");
        input.selected_range = 0..input.content.len();
        input.replace_text_in_range(None, "", window, cx);
        assert!(input.text().is_empty());
        input.undo(&Undo, window, cx);
        assert_eq!(fern_core::title_links::links(input.text()).len(), 1);
    }));
}

fn markdown_editor(cx: &mut TestAppContext) -> (Entity<TextInput>, &mut VisualTestContext) {
    cx.update(|cx| {
        theme::init(cx);
        crate::ActivePreferences::update(cx, |p| p.live_markdown = true);
    });
    let (host, cx) = cx.add_window_view(|window, cx| {
        let input = cx.new(|cx| TextInput::new(Mode::MultiLine, "", cx).with_task_markdown(cx));
        window.focus(&input.focus_handle(cx), cx);
        InputHost { input }
    });
    cx.simulate_resize(size(px(402.), px(640.)));
    cx.run_until_parked();
    (cx.update(|_, cx| host.read(cx).input.clone()), cx)
}

fn displayed_note(input: &Entity<TextInput>, cx: &mut VisualTestContext) -> String {
    cx.run_until_parked();
    cx.update(|_, cx| input.read(cx).last_layout.as_ref().unwrap().paragraphs.iter()
        .map(|p| p.line.text.as_ref()).collect::<Vec<&str>>().join("\n"))
}

#[gpui::test]
fn inline_paste_preserves_typing_order_and_cancels_on_undo_or_document_change(cx: &mut TestAppContext) {
    let (input, cx) = markdown_editor(cx);
    cx.update(|window, cx| input.update(cx, |input, cx| {
        input.set_text("До🌿", cx);
        let first = input.anchor_image();
        let second = input.anchor_image();
        input.replace_text_in_range(None, "後", window, cx);
        assert!(input.insert_note_image(&second, "B", "b.png", window, cx));
        assert!(input.insert_note_image(&first, "A", "a.png", window, cx));
        assert_eq!(input.text(), "До🌿\n![A](a.png)\n![B](b.png)\n後");
        assert_eq!(input.cursor_offset(), input.text().len());
        input.undo(&Undo, window, cx);
        assert_eq!(input.text(), "До🌿\n![B](b.png)\n後");
        input.redo(&Redo, window, cx);
        assert_eq!(input.text(), "До🌿\n![A](a.png)\n![B](b.png)\n後");
        let cancelled = input.anchor_image();
        input.undo(&Undo, window, cx);
        assert!(cancelled.cancelled());
        assert!(!input.insert_note_image(&cancelled, "C", "c.png", window, cx));
        let stale = input.anchor_image();
        input.set_text("Another task", cx);
        assert!(!input.insert_note_image(&stale, "D", "d.png", window, cx));
        assert_eq!(input.text(), "Another task");
    }));
}

#[gpui::test]
fn inline_images_are_atomic_for_keyboard_and_ime_but_editable_in_source_mode(cx: &mut TestAppContext) {
    let (input, cx) = markdown_editor(cx);
    let source = "до\n![A](a.png)\n後";
    let start = source.find('!').unwrap();
    let end = source.rfind('\n').unwrap();
    cx.update(|_, cx| {
        crate::ActivePreferences::update(cx, |p| p.live_markdown = false);
        input.update(cx, |input, cx| {
            input.set_note_images([("a.png".to_owned(), NoteImage {
                name: "Photo".to_owned(), path: None, max_height: 300.,
            })].into(), cx);
            input.set_text(source, cx);
        });
    });
    assert_eq!(displayed_note(&input, cx), "до\n▧ Photo\n後");
    cx.update(|window, cx| input.update(cx, |input, cx| {
        input.move_to(end + 1, window, cx);
        input.backspace(&Backspace, window, cx);
        assert_eq!(input.text(), "до\n後");
        input.undo(&Undo, window, cx);
        input.move_to(start - 1, window, cx);
        input.delete(&Delete, window, cx);
        assert_eq!(input.text(), "до\n後");
        input.undo(&Undo, window, cx);
        input.move_to(start, window, cx);
        input.replace_and_mark_text_in_range(None, "ni", None, window, cx);
        input.replace_text_in_range(None, "你", window, cx);
        assert_eq!(input.text(), "до\n你\n![A](a.png)\n後");
        input.undo(&Undo, window, cx);
        input.move_to(end, window, cx);
        input.replace_text_in_range(None, "ok", window, cx);
        assert_eq!(input.text(), "до\n![A](a.png)\nok\n後");
        input.undo(&Undo, window, cx);
        input.set_source_mode(true, cx);
        input.move_to(start + 2, window, cx);
        input.replace_text_in_range(None, "B", window, cx);
        assert_eq!(input.text(), "до\n![BA](a.png)\n後");
        input.set_source_mode(false, cx);
        assert_eq!(input.cursor_offset(), end + 1);
    }));
    assert_eq!(displayed_note(&input, cx), "до\n▧ Photo\n後");
}

#[gpui::test]
fn live_markdown_renders_while_typing_and_observes_preference_changes(cx: &mut TestAppContext) {
    let (input, cx) = markdown_editor(cx);
    cx.simulate_input("## Test\n**bold");
    assert_eq!(displayed_note(&input, cx), "Test\n**bold");
    cx.simulate_input("**");
    assert_eq!(displayed_note(&input, cx), "Test\nbold");
    cx.update(|window, cx| {
        let input = input.read(cx);
        let prepared = markdown::prepare(input, window, cx);
        assert!(prepared.runs.iter().any(|r| r.len == 4 && r.font.weight == gpui::FontWeight::BOLD));
        assert_eq!(input.text(), "## Test\n**bold**");
        assert!(input.focus_handle.is_focused(window));
    });
    cx.simulate_input(" and [link](https://example.test)\n- [x] done\n- [ ] next");
    assert_eq!(displayed_note(&input, cx), "Test\nbold and link\n☑ done\n☐ next");
    let source = cx.update(|window, cx| {
        assert!(!window.painted_underlines().is_empty());
        crate::ActivePreferences::update(cx, |p| p.live_markdown = false);
        input.read(cx).text().to_owned()
    });
    assert_eq!(displayed_note(&input, cx), source);
    cx.update(|_, cx| crate::ActivePreferences::update(cx, |p| p.live_markdown = true));
    assert_eq!(displayed_note(&input, cx), "Test\nbold and link\n☑ done\n☐ next");
    cx.update(|_, cx| assert_eq!(input.read(cx).selection(), source.len()..source.len()));
}

#[gpui::test]
fn live_markdown_click_ime_and_history_edit_the_source(cx: &mut TestAppContext) {
    let (input, cx) = markdown_editor(cx);
    let source = "🌱 [Fern](https://example.test) **hello**\n\n- [ ] 中文";
    cx.simulate_input(source);
    assert_eq!(displayed_note(&input, cx), "🌱 Fern hello\n\n☐ 中文");
    let index = source.find("llo").unwrap();
    let utf16 = source[..index].encode_utf16().count();
    let position = cx.update(|window, cx| input.update(cx, |input, cx| {
        let bounds = input.bounds_for_range(utf16..utf16, Bounds::default(), window, cx).unwrap();
        let pos = bounds.center() + point(px(0.1), px(0.));
        assert_eq!(input.character_index_for_point(pos, window, cx), Some(utf16));
        pos
    }));
    cx.simulate_click(position, Modifiers::default());
    assert_eq!(displayed_note(&input, cx), "🌱 Fern **hello**\n\n☐ 中文");
    cx.update(|window, cx| input.update(cx, |input, cx| {
        assert_eq!(input.selection(), index..index);
        input.replace_and_mark_text_in_range(None, "ni", None, window, cx);
    }));
    assert_eq!(displayed_note(&input, cx), "🌱 Fern **henillo**\n\n☐ 中文");
    cx.update(|window, cx| input.update(cx, |input, cx| {
        assert_eq!(input.marked_text_range(window, cx), Some(utf16..utf16 + 2));
        input.replace_text_in_range(None, "你", window, cx);
        assert_eq!(input.text(), source.replace("hello", "he你llo"));
        input.undo(&Undo, window, cx);
        assert_eq!(input.text(), source);
        input.redo(&Redo, window, cx);
        assert_eq!(input.text(), source.replace("hello", "he你llo"));
        input.select_all(&SelectAll, window, cx);
    }));
    assert_eq!(displayed_note(&input, cx), source.replace("hello", "he你llo"));
}

#[gpui::test]
fn live_markdown_keeps_wrapped_lines_still_while_dragging(cx: &mut TestAppContext) {
    let (input, cx) = markdown_editor(cx);
    let source = "# Заголовок\nA long line of text in a narrow task card with a wrapped **selection** here.";
    cx.simulate_input(source);
    let folded = displayed_note(&input, cx);
    let start = source.find("election").unwrap();
    let end = start + 5;
    let (from, to) = cx.update(|_, cx| {
        let layout = input.read(cx).last_layout.as_ref().unwrap();
        assert!(layout.paragraphs[0].line.font_size() > layout.paragraphs[1].line.font_size());
        let pos = |at| layout.origin() + layout.position_for_offset(at) + point(px(0.1), layout.line_height * 0.5);
        assert!(pos(start).y > pos(0).y + layout.line_height);
        (pos(start), pos(end))
    });
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    assert_eq!(displayed_note(&input, cx), folded);
    cx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::default());
    assert_eq!(displayed_note(&input, cx), folded);
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    assert!(displayed_note(&input, cx).contains("**selection**"));
    cx.update(|_, cx| assert_eq!(input.read(cx).selection(), start..end));
    cx.simulate_input("X");
    cx.update(|_, cx| assert_eq!(input.read(cx).text(), source.replace("selection", "sXion")));
}

#[gpui::test]
fn live_markdown_arrows_reveal_markers_and_skip_hidden_link_targets(cx: &mut TestAppContext) {
    let (input, cx) = markdown_editor(cx);
    let source = "[Fern](https://example.test/long) 文\n**Fern** 文";
    cx.simulate_input(source);
    assert_eq!(displayed_note(&input, cx), "Fern 文\nFern 文");
    cx.update(|window, cx| input.update(cx, |input, cx| input.up(&Up, window, cx)));
    cx.run_until_parked();
    cx.update(|window, cx| input.update(cx, |input, cx| {
        let end = source.find('\n').unwrap();
        assert_eq!(input.selection(), end..end);
        input.move_to(source.len() - " 文".len(), window, cx);
    }));
    assert_eq!(displayed_note(&input, cx), "Fern 文\nFern 文");
    cx.update(|window, cx| input.update(cx, |input, cx| input.left(&Left, window, cx)));
    assert_eq!(displayed_note(&input, cx), "Fern 文\n**Fern** 文");
    cx.update(|window, cx| input.update(cx, |input, cx| input.right(&Right, window, cx)));
    assert_eq!(displayed_note(&input, cx), "Fern 文\nFern 文");
    cx.update(|_, cx| assert_eq!(input.read(cx).text(), source));
}

#[gpui::test]
fn live_markdown_checkboxes_preserve_selection_and_undo(cx: &mut TestAppContext) {
    let (input, cx) = markdown_editor(cx);
    let source = "## List\n- [ ] **проверить**\nend";
    cx.simulate_input(source);
    assert_eq!(displayed_note(&input, cx), "List\n☐ проверить\nend");
    let pos = cx.update(|_, cx| {
        let layout = input.read(cx).last_layout.as_ref().unwrap();
        layout.origin() + layout.position_for_offset(source.find('-').unwrap()) + point(px(3.), layout.line_height * 0.5)
    });
    cx.simulate_click(pos, Modifiers::default());
    assert_eq!(displayed_note(&input, cx), "List\n☑ проверить\nend");
    cx.update(|window, cx| input.update(cx, |input, cx| {
        assert_eq!(input.text(), source.replace("[ ]", "[x]"));
        assert_eq!(input.selection(), source.len()..source.len());
        input.undo(&Undo, window, cx);
        assert_eq!(input.text(), source);
        let at = source.find("[ ]").unwrap();
        input.move_to(at, window, cx);
    }));
    assert_eq!(displayed_note(&input, cx), "List\n- [ ] проверить\nend");
    cx.simulate_click(pos, Modifiers::default());
    cx.update(|_, cx| assert_eq!(input.read(cx).text(), source));
}

struct InputHost {
    input: Entity<TextInput>,
}

impl Render for InputHost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        // Deliberately no parent overflow clipping: the input owns its viewport.
        div()
            .flex()
            .items_start()
            .w_full()
            .p(px(12.))
            .text_size(px(16.))
            .line_height(px(24.))
            .child(self.input.clone())
    }
}

fn setup(cx: &mut TestAppContext, mode: Mode) -> (Entity<TextInput>, &mut VisualTestContext) {
    cx.update(theme::init);
    let (host, cx) = cx.add_window_view(|window, cx| {
        let input = cx.new(|cx| TextInput::new(mode, "A placeholder", cx));
        window.focus(&input.focus_handle(cx), cx);
        InputHost { input }
    });
    cx.simulate_resize(size(px(200.), px(2000.)));
    cx.run_until_parked();
    let input = cx.update(|_, cx| host.read(cx).input.clone());
    (input, cx)
}

fn assert_caret_visible(input: &Entity<TextInput>, cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| {
        input.update(cx, |input, cx| {
            let layout = input.last_layout.as_ref().unwrap();
            let bounds = layout.bounds;
            let offset = input.offset_to_utf16(input.cursor_offset());
            let caret = input
                .bounds_for_range(offset..offset, bounds, window, cx)
                .unwrap();
            assert!(
                caret.left() >= bounds.left() - px(0.01),
                "{caret:?} outside {bounds:?}"
            );
            assert!(
                caret.right() + CARET_WIDTH <= bounds.right() + px(0.01),
                "{caret:?} outside {bounds:?}"
            );
            assert!(caret.top() >= bounds.top());
            assert!(caret.bottom() <= bounds.bottom() + px(0.01));
        });
    });
}

fn assert_paint_is_clipped(input: &Entity<TextInput>, cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| {
        let bounds = input
            .read(cx)
            .last_layout
            .as_ref()
            .unwrap()
            .bounds
            .scale(window.scale_factor());
        let quads = window.painted_quads();
        assert!(!quads.is_empty());
        for quad in quads {
            assert_eq!(quad.content_mask.bounds, bounds);
        }
        for underline in window.painted_underlines() {
            assert_eq!(underline.content_mask.bounds, bounds);
        }
    });
}

#[test]
fn masked_text_counts_unicode_chars_not_utf8_bytes() {
    let text = "s3cret-é漢🙂";
    let masked = masked_text(text);
    assert_eq!(masked.len(), text.chars().count());
    assert_eq!(masked.len(), 10);
    assert!(masked.chars().all(|c| c == '*'));
}

#[gpui::test]
fn long_single_line_text_scrolls_without_losing_content_or_selection(cx: &mut TestAppContext) {
    let (input, cx) = setup(cx, Mode::SingleLine);
    for text in [
        "A long task title with spaces ".repeat(30),
        "x".repeat(400),
        "漢字仮名".repeat(100),
        "👩‍💻🙂e\u{301}".repeat(60),
    ] {
        cx.update(|window, cx| input.update(cx, |input, cx| input.clear(window, cx)));
        cx.simulate_input(&text);
        assert_caret_visible(&input, cx);
        assert_paint_is_clipped(&input, cx);
        cx.update(|window, cx| {
            input.update(cx, |input, cx| {
                assert_eq!(input.text(), text);
                assert!(input.last_layout.as_ref().unwrap().scroll_left > px(0.));
                input.home(&Home, window, cx);
            })
        });
        assert_caret_visible(&input, cx);
        cx.update(|window, cx| {
            input.update(cx, |input, cx| {
                assert_eq!(input.selection(), 0..0);
                assert_eq!(input.last_layout.as_ref().unwrap().scroll_left, px(0.));
                input.end(&End, window, cx);
            })
        });
        assert_caret_visible(&input, cx);
        cx.update(|window, cx| {
            input.update(cx, |input, cx| {
                assert_eq!(input.selection(), text.len()..text.len());
                input.select_to(0, window, cx);
            })
        });
        assert_caret_visible(&input, cx);
        assert_paint_is_clipped(&input, cx);
        cx.update(|window, cx| {
            input.update(cx, |input, cx| {
                assert!(input.selection_reversed);
                input.copy(&Copy, window, cx);
                assert_eq!(cx.read_from_clipboard().unwrap().text().unwrap(), text);
                input.cut(&Cut, window, cx);
                assert!(input.text().is_empty());
                input.paste(&Paste, window, cx);
                assert_eq!(input.text(), text);
            })
        });
        assert_caret_visible(&input, cx);
        cx.update(|window, cx| {
            input.update(cx, |input, cx| {
                input.left(&Left, window, cx);
                let last_grapheme = text.grapheme_indices(true).next_back().unwrap().0;
                assert_eq!(input.selection(), last_grapheme..last_grapheme);
            })
        });
        assert_caret_visible(&input, cx);
    }
}

#[gpui::test]
fn scrolled_input_mouse_and_ime_use_the_visible_text_coordinates(cx: &mut TestAppContext) {
    let (input, cx) = setup(cx, Mode::SingleLine);
    let text = "A task with an increasingly long title ".repeat(20) + "漢字🙂abc";
    cx.simulate_input(&text);
    assert_caret_visible(&input, cx);
    let offset = text.len() - 2;
    let position = cx.update(|window, cx| {
        input.update(cx, |input, cx| {
            let layout = input.last_layout.as_ref().unwrap();
            let position =
                layout.origin() + layout.position_for_offset(offset) + point(px(0.1), px(12.));
            assert_eq!(input.index_for_mouse_position(position), offset);
            assert_eq!(
                input.character_index_for_point(position, window, cx),
                Some(input.offset_to_utf16(offset))
            );
            position
        })
    });
    cx.simulate_click(position, Modifiers::default());
    cx.update(|window, cx| {
        input.update(cx, |input, cx| {
            assert_eq!(input.selection(), offset..offset);
            input.end(&End, window, cx);
            input.replace_and_mark_text_in_range(None, "日本🙂", Some(4..4), window, cx);
            assert_eq!(
                input.marked_text_range(window, cx),
                Some(text.encode_utf16().count()..text.encode_utf16().count() + 4)
            );
        })
    });
    assert_caret_visible(&input, cx);
    assert_paint_is_clipped(&input, cx);
    cx.update(|window, cx| {
        input.update(cx, |input, cx| {
            input.replace_text_in_range(None, "日本語", window, cx);
            assert_eq!(input.text(), text + "日本語");
            assert!(input.marked_text_range(window, cx).is_none());
        })
    });
    assert_caret_visible(&input, cx);
}

#[gpui::test]
fn input_viewport_tracks_resize_and_returns_to_the_start_after_clear(cx: &mut TestAppContext) {
    let (input, cx) = setup(cx, Mode::SingleLine);
    cx.simulate_input(&"a".repeat(50));
    assert_caret_visible(&input, cx);
    for width in [120., 700., 150.] {
        cx.simulate_resize(size(px(width), px(2000.)));
        assert_caret_visible(&input, cx);
        assert_paint_is_clipped(&input, cx);
        cx.update(|_, cx| {
            let scroll = input.read(cx).last_layout.as_ref().unwrap().scroll_left;
            if width == 700. {
                assert_eq!(scroll, px(0.));
            } else {
                assert!(scroll > px(0.));
            }
        });
    }
    cx.update(|window, cx| {
        input.update(cx, |input, cx| {
            input.clear(window, cx);
            input.set_placeholder("A placeholder longer than the field can display", cx);
        })
    });
    assert_caret_visible(&input, cx);
    assert_paint_is_clipped(&input, cx);
    cx.update(|_, cx| {
        assert_eq!(
            input.read(cx).last_layout.as_ref().unwrap().scroll_left,
            px(0.)
        );
    });
}

#[gpui::test]
fn long_tokens_wrap_and_keep_the_caret_inside_multiline_inputs(cx: &mut TestAppContext) {
    for mode in [Mode::Wrapped, Mode::MultiLine] {
        let (input, cx) = setup(cx, mode);
        for token in ["abcdefghijklmno", "漢字仮名交じり文", "👩‍💻🙂e\u{301}"] {
            let text = if mode == Mode::MultiLine {
                token.repeat(12) + "\n" + &token.repeat(8)
            } else {
                token.repeat(20)
            };
            cx.update(|_, cx| input.update(cx, |input, cx| input.set_text(text.clone(), cx)));
            cx.simulate_resize(size(px(200.), px(2000.)));
            assert_caret_visible(&input, cx);
            assert_paint_is_clipped(&input, cx);
            let narrow_height = cx.update(|_, cx| {
                let input = input.read(cx);
                assert_eq!(input.text(), text);
                let layout = input.last_layout.as_ref().unwrap();
                assert_eq!(layout.scroll_left, px(0.));
                assert!(layout.bounds.size.height > layout.line_height);
                for (offset, _) in text.grapheme_indices(true) {
                    assert!(
                        layout.position_for_offset(offset).x + CARET_WIDTH
                            <= layout.bounds.size.width + px(0.01)
                    );
                }
                layout.bounds.size.height
            });
            cx.simulate_resize(size(px(500.), px(2000.)));
            assert_caret_visible(&input, cx);
            cx.update(|_, cx| {
                let layout = input.read(cx).last_layout.as_ref().unwrap();
                assert!(
                    layout.bounds.size.height < narrow_height,
                    "{mode:?} {token:?}: {narrow_height:?} -> {:?}, width {:?}",
                    layout.bounds.size.height,
                    layout.bounds.size.width
                );
            });
        }
    }
}

#[gpui::test]
#[allow(clippy::single_range_in_vec_init)]
fn recognised_text_highlights_and_selection_share_the_input_clip(cx: &mut TestAppContext) {
    let (input, cx) = setup(cx, Mode::SingleLine);
    let text = "tomorrow ".repeat(40);
    cx.simulate_input(&text);
    cx.update(|_, cx| {
        input.update(cx, |input, cx| {
            input.set_highlights(vec![0..text.len()], cx);
        })
    });
    assert_paint_is_clipped(&input, cx);
    cx.update(|window, cx| input.update(cx, |input, cx| input.select_all(&SelectAll, window, cx)));
    assert_paint_is_clipped(&input, cx);
}

#[gpui::test]
fn scrolled_masked_text_hit_testing_keeps_unicode_graphemes_intact(cx: &mut TestAppContext) {
    let (input, cx) = setup(cx, Mode::SingleLine);
    let prefix = "password".repeat(30);
    for suffix in ["🙂", "漢", "e\u{301}", "👩‍💻"] {
        let text = prefix.clone() + suffix;
        cx.update(|_, cx| {
            input.update(cx, |input, cx| {
                input.masked = true;
                input.set_text(text.clone(), cx);
            })
        });
        assert_caret_visible(&input, cx);
        let suffix_chars = suffix.chars().count();
        let position = cx.update(|window, cx| {
            input.update(cx, |input, cx| {
                let layout = input.last_layout.as_ref().unwrap();
                assert_eq!(layout.paragraphs[0].line.len(), text.chars().count());
                // For multi-scalar graphemes (e.g. e + combining acute, ZWJ emoji), clicking on
                // the inner '*' must snap to a grapheme boundary; for single-scalar glyphs, click
                // on the left edge of its single '*'.
                let display_idx = if suffix_chars > 1 { prefix.len() + 1 } else { prefix.len() };
                let position = layout.origin()
                    + layout.position_for_offset(display_idx)
                    + point(px(0.), px(12.));
                assert_eq!(input.index_for_mouse_position(position), prefix.len());
                assert_eq!(
                    input.character_index_for_point(position, window, cx),
                    Some(prefix.len())
                );
                position
            })
        });
        cx.simulate_click(position, Modifiers::default());
        cx.simulate_input("x");
        cx.update(|_, cx| assert_eq!(input.read(cx).text(), prefix.clone() + "x" + suffix));
        assert_caret_visible(&input, cx);
    }
}

#[test]
fn markdown_list_continuation_handles_bullets_checklists_quotes_and_numbers() {
    assert_eq!(markdown_list_continuation("- [ ] Buy milk"), Some(ListEnter::Continue("- [ ] ".into())));
    assert_eq!(markdown_list_continuation("- [x] Done item"), Some(ListEnter::Continue("- [ ] ".into())));
    assert_eq!(markdown_list_continuation("- [ ] "), Some(ListEnter::ClearLine));
    assert_eq!(markdown_list_continuation("  - Nested"), Some(ListEnter::Continue("  - ".into())));
    assert_eq!(markdown_list_continuation("* Bullet"), Some(ListEnter::Continue("* ".into())));
    assert_eq!(markdown_list_continuation("- "), Some(ListEnter::ClearLine));
    assert_eq!(markdown_list_continuation("> Quote"), Some(ListEnter::Continue("> ".into())));
    assert_eq!(markdown_list_continuation("1. First"), Some(ListEnter::Continue("2. ".into())));
    assert_eq!(markdown_list_continuation("9. "), Some(ListEnter::ClearLine));
    assert_eq!(markdown_list_continuation("Plain text"), None);
}

#[test]
fn adjust_lines_indent_indents_and_outdents_single_and_multiple_lines() {
    let (out, sel) = adjust_lines_indent("- item", 4..4, true);
    assert_eq!(out, "  - item");
    assert_eq!(sel, 6..6);

    let (out, sel) = adjust_lines_indent("  - item", 6..6, false);
    assert_eq!(out, "- item");
    assert_eq!(sel, 4..4);

    let (out, sel) = adjust_lines_indent("- a\n- b", 1..6, true);
    assert_eq!(out, "  - a\n  - b");
    assert_eq!(sel, 3..10);

    let (out, sel) = adjust_lines_indent("  a\n  b", 2..7, false);
    assert_eq!(out, "a\nb");
    assert_eq!(sel, 0..3);

    // Trailing newline at end of selection should not indent the next untouched line.
    let (out, sel) = adjust_lines_indent("a\nb", 0..2, true);
    assert_eq!(out, "  a\nb");
    assert_eq!(sel, 2..4);
}

#[gpui::test]
#[allow(clippy::single_range_in_vec_init)]
fn highlights_are_normalized_and_cleared_on_edits_undo_and_redo(cx: &mut TestAppContext) {
    let (input, cx) = setup(cx, Mode::SingleLine);
    // Multi-byte UTF-8: "Привет мир"
    let text = "Привет мир";
    cx.simulate_input(text);

    // Unsorted, overlapping, mid-char-boundary, inverted, and out-of-bounds ranges.
    cx.update(|_, cx| {
        input.update(cx, |input, cx| {
            #[allow(clippy::reversed_empty_ranges)]
            let ranges = vec![10..5, 13..999, 1..5, 3..8];
            input.set_highlights(ranges, cx);
            // Every stored range must be strictly increasing, non-overlapping, on char boundaries, and in-bounds.
            let mut prev_end = 0;
            for r in &input.highlights {
                assert!(r.start < r.end);
                assert!(r.start >= prev_end);
                assert!(r.end <= input.text().len());
                assert!(input.text().is_char_boundary(r.start));
                assert!(input.text().is_char_boundary(r.end));
                prev_end = r.end;
            }
            assert!(!input.highlights.is_empty());
        });
    });
    cx.run_until_parked();

    // replace_text_in_range clears highlights so shortening text cannot panic display_runs().
    cx.update(|window, cx| {
        input.update(cx, |input, cx| {
            input.select_all(&SelectAll, window, cx);
            input.replace_text_in_range(None, "x", window, cx);
            assert!(input.highlights.is_empty());
        });
    });
    cx.run_until_parked();

    // edit() clears highlights.
    cx.update(|window, cx| {
        input.update(cx, |input, cx| {
            input.set_highlights(Vec::from([0..1]), cx);
            input.edit("ab".into(), 2..2, window, cx);
            assert!(input.highlights.is_empty());
        });
    });
    cx.run_until_parked();

    // undo() and redo() clear highlights.
    cx.update(|window, cx| {
        input.update(cx, |input, cx| {
            input.set_highlights(Vec::from([0..2]), cx);
            input.undo(&Undo, window, cx);
            assert!(input.highlights.is_empty());
            input.set_highlights(Vec::from([0..1]), cx);
            input.redo(&Redo, window, cx);
            assert!(input.highlights.is_empty());
        });
    });
    cx.run_until_parked();
}

#[gpui::test]
#[allow(clippy::reversed_empty_ranges)]
fn inverted_utf16_ranges_do_not_panic(cx: &mut TestAppContext) {
    let (input, cx) = setup(cx, Mode::SingleLine);
    cx.simulate_input("hello🙂world");
    cx.update(|window, cx| {
        input.update(cx, |input, cx| {
            let mut actual = None;
            let got = input.text_for_range(8..2, &mut actual, window, cx);
            assert_eq!(got.as_deref(), Some("llo🙂w"));
            assert_eq!(actual, Some(2..8));

            input.set_selected_text_range(7..1, window, cx);
            assert!(input.selection().start <= input.selection().end);

            input.replace_text_in_range(Some(7..2), "X", window, cx);
            assert_eq!(input.text(), "heXworld");
        });
    });
    cx.run_until_parked();
}

#[gpui::test]
fn paste_normalizes_crlf_and_cr_line_endings(cx: &mut TestAppContext) {
    let (multi, cx) = setup(cx, Mode::MultiLine);
    cx.update(|window, cx| {
        cx.write_to_clipboard(ClipboardItem::new_string("line1\r\nline2\rline3".into()));
        multi.update(cx, |input, cx| input.paste(&Paste, window, cx));
        assert_eq!(multi.read(cx).text(), "line1\nline2\nline3");
        assert!(!multi.read(cx).text().contains('\r'));
    });
    cx.run_until_parked();

    let (single, cx) = setup(cx, Mode::SingleLine);
    cx.update(|window, cx| {
        cx.write_to_clipboard(ClipboardItem::new_string("foo\r\nbar\rbaz".into()));
        single.update(cx, |input, cx| input.paste(&Paste, window, cx));
        assert_eq!(single.read(cx).text(), "foo bar baz");
        assert!(!single.read(cx).text().contains('\r'));
    });
    cx.run_until_parked();
}

#[gpui::test]
fn mouse_click_mid_ime_clears_marked_range(cx: &mut TestAppContext) {
    let (input, cx) = setup(cx, Mode::SingleLine);
    cx.simulate_input("hello ");
    cx.update(|window, cx| {
        input.update(cx, |input, cx| {
            input.replace_and_mark_text_in_range(None, "nihao", None, window, cx);
            assert!(input.marked_text_range(window, cx).is_some());
        });
    });
    cx.run_until_parked();

    let start_pos = cx.update(|_, cx| {
        let layout = input.read(cx).last_layout.as_ref().unwrap();
        layout.origin() + layout.position_for_offset(0) + point(px(1.), px(12.))
    });
    cx.simulate_click(start_pos, Modifiers::default());
    cx.update(|window, cx| {
        input.update(cx, |input, cx| {
            assert!(input.marked_text_range(window, cx).is_none());
        });
    });
    cx.simulate_input("!");
    cx.update(|_, cx| {
        assert_eq!(input.read(cx).text(), "!hello nihao");
    });
}

#[gpui::test]
fn ime_preedit_does_not_flood_undo_stack(cx: &mut TestAppContext) {
    let (input, cx) = setup(cx, Mode::SingleLine);
    cx.update(|window, cx| {
        input.update(cx, |input, cx| {
            input.set_text("hello ", cx);
            assert!(input.undo_stack.is_empty());

            // Simulate multi-step IME composition: n -> ni -> nih -> nihao -> commit "你好".
            for preedit in ["n", "ni", "nih", "nihao"] {
                input.replace_and_mark_text_in_range(None, preedit, None, window, cx);
            }
            assert_eq!(input.undo_stack.len(), 1);
            input.replace_text_in_range(None, "你好", window, cx);
            assert_eq!(input.text(), "hello 你好");
            assert_eq!(input.undo_stack.len(), 1);

            // A single Undo returns cleanly to pre-composition state.
            input.undo(&Undo, window, cx);
            assert_eq!(input.text(), "hello ");
            input.redo(&Redo, window, cx);
            assert_eq!(input.text(), "hello 你好");

            // Cancelling a composition back to empty does not leave a no-op undo entry.
            input.replace_and_mark_text_in_range(None, "a", None, window, cx);
            input.replace_and_mark_text_in_range(None, "", None, window, cx);
            assert_eq!(input.text(), "hello 你好");
            assert_eq!(input.undo_stack.len(), 1);
        });
    });
}

#[gpui::test]
fn enter_after_list_prefix_with_trailing_text_inserts_newline(cx: &mut TestAppContext) {
    let (input, cx) = setup(cx, Mode::MultiLine);
    cx.update(|window, cx| {
        input.update(cx, |input, cx| {
            input.set_text("- [ ] hello", cx);
            // Place caret right after "- [ ] " (before "hello").
            input.move_to(6, window, cx);
            input.enter(&Enter, window, cx);
            assert_eq!(input.text(), "- [ ] \nhello");

            // On a truly empty list prefix line, Enter still clears the prefix.
            input.set_text("- [ ] ", cx);
            input.enter(&Enter, window, cx);
            assert_eq!(input.text(), "");
        });
    });
}

#[gpui::test]
fn wire_dialog_input_handles_submit_and_cancel(cx: &mut TestAppContext) {
    struct DialogHost {
        input: Entity<TextInput>,
        submitted: Option<String>,
        cancelled: bool,
        _subs: [Subscription; 2],
    }

    impl Render for DialogHost {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().child(self.input.clone())
        }
    }

    cx.update(theme::init);
    let (host, cx) = cx.add_window_view(|window, cx| {
        let input = cx.new(|cx| TextInput::new(Mode::SingleLine, "Name", cx));
        let subs = wire_dialog_input(
            &input,
            cx,
            |this: &mut DialogHost, text, _| this.submitted = Some(text.to_owned()),
            |this: &mut DialogHost, _| this.cancelled = true,
        );
        window.focus(&input.focus_handle(cx), cx);
        DialogHost { input, submitted: None, cancelled: false, _subs: subs }
    });
    cx.run_until_parked();

    cx.update(|window, cx| {
        let input = host.read(cx).input.clone();
        input.update(cx, |input, cx| {
            input.set_text("Project X", cx);
            input.enter(&Enter, window, cx);
            input.cancel(&Cancel, window, cx);
        });
    });
    cx.update(|_, cx| {
        let dialog = host.read(cx);
        assert_eq!(dialog.submitted.as_deref(), Some("Project X"));
        assert!(dialog.cancelled);
    });
}

#[gpui::test]
fn read_only_blocks_edits_while_allowing_selection_and_copy(cx: &mut TestAppContext) {
    let (input, cx) = setup(cx, Mode::MultiLine);
    cx.update(|_, cx| {
        input.update(cx, |input, cx| {
            input.set_text("Immutable record", cx);
            input.set_read_only(true, cx);
        });
    });

    cx.simulate_input(" edited");
    cx.update(|window, cx| {
        cx.write_to_clipboard(ClipboardItem::new_string("pasted".into()));
        input.update(cx, |input, cx| {
            input.backspace(&Backspace, window, cx);
            input.delete(&Delete, window, cx);
            input.paste(&Paste, window, cx);
            input.enter(&Enter, window, cx);
            input.edit("replaced".into(), 0..8, window, cx);
            input.select_all(&SelectAll, window, cx);
            input.cut(&Cut, window, cx);
            assert_eq!(input.text(), "Immutable record");
            input.copy(&Copy, window, cx);
        });
    });
    cx.update(|_, cx| {
        assert_eq!(input.read(cx).text(), "Immutable record");
        assert_eq!(
            cx.read_from_clipboard().and_then(|c| c.text()).as_deref(),
            Some("Immutable record")
        );
    });
}

#[gpui::test]
fn right_click_context_menu_supports_cut_copy_paste_select_all_and_escape(cx: &mut TestAppContext) {
    cx.update(|cx| {
        theme::init(cx);
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let (input, cx) = cx.add_window_view(|window, cx| {
        let mut input = TextInput::new(Mode::SingleLine, "Type here", cx).without_cancel();
        input.set_text("Hello world", cx);
        window.focus(&input.focus_handle(cx), cx);
        input
    });
    cx.simulate_resize(size(px(400.), px(260.)));
    cx.run_until_parked();

    // Right-clicking opens the edit context menu and Escape closes it even on `without_cancel()` inputs.
    cx.update(|window, cx| {
        input.update(cx, |input, cx| {
            input.open_context_menu(point(px(20.), px(20.)), window, cx);
        });
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("text-input-context-menu").is_some());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("text-input-context-menu").is_none());

    // Select All + Copy via context menu.
    cx.update(|window, cx| {
        input.update(cx, |input, cx| {
            input.open_context_menu(point(px(20.), px(20.)), window, cx);
        });
    });
    cx.run_until_parked();
    let select_all = cx.debug_bounds("text-input-menu-select-all").unwrap().center();
    cx.simulate_click(select_all, gpui::Modifiers::default());
    cx.run_until_parked();
    cx.update(|_, cx| assert_eq!(input.read(cx).selection(), 0..11));

    cx.update(|window, cx| {
        input.update(cx, |input, cx| {
            input.open_context_menu(point(px(20.), px(20.)), window, cx);
        });
    });
    cx.run_until_parked();
    let copy_btn = cx.debug_bounds("text-input-menu-copy").unwrap().center();
    cx.simulate_click(copy_btn, gpui::Modifiers::default());
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert_eq!(
            cx.read_from_clipboard().and_then(|c| c.text()).as_deref(),
            Some("Hello world")
        );
    });

    // Cut removes the selected text, then Paste restores it.
    cx.update(|window, cx| {
        input.update(cx, |input, cx| {
            input.open_context_menu(point(px(20.), px(20.)), window, cx);
        });
    });
    cx.run_until_parked();
    let cut_btn = cx.debug_bounds("text-input-menu-cut").unwrap().center();
    cx.simulate_click(cut_btn, gpui::Modifiers::default());
    cx.run_until_parked();
    cx.update(|_, cx| assert_eq!(input.read(cx).text(), ""));

    cx.update(|window, cx| {
        input.update(cx, |input, cx| {
            input.open_context_menu(point(px(20.), px(20.)), window, cx);
        });
    });
    cx.run_until_parked();
    let paste_btn = cx.debug_bounds("text-input-menu-paste").unwrap().center();
    cx.simulate_click(paste_btn, gpui::Modifiers::default());
    cx.run_until_parked();
    cx.update(|_, cx| assert_eq!(input.read(cx).text(), "Hello world"));
}

#[gpui::test]
fn paste_emits_image_and_files_when_opted_in(cx: &mut TestAppContext) {
    struct Host {
        input: Entity<TextInput>,
        images: Vec<gpui::ImageFormat>,
        files: Vec<PathBuf>,
        _subs: [Subscription; 2],
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().child(self.input.clone())
        }
    }

    cx.update(theme::init);
    let (host, cx) = cx.add_window_view(|window, cx| {
        let input = cx.new(|cx| TextInput::new(Mode::MultiLine, "Notes", cx).intercept_image_paste());
        let sub_img = cx.subscribe(&input, |this: &mut Host, _, ImagePasted(img), _| {
            this.images.push(img.format());
        });
        let sub_files = cx.subscribe(&input, |this: &mut Host, _, FilesPasted(paths), _| {
            this.files.extend(paths.iter().cloned());
        });
        window.focus(&input.focus_handle(cx), cx);
        Host {
            input,
            images: Vec::new(),
            files: Vec::new(),
            _subs: [sub_img, sub_files],
        }
    });

    // Clipboard image without text emits ImagePasted.
    let img = gpui::Image::from_bytes(gpui::ImageFormat::Png, vec![1, 2, 3, 4]);
    cx.update(|window, cx| {
        cx.write_to_clipboard(ClipboardItem {
            entries: vec![ClipboardEntry::Image(img.clone())],
        });
        let input = host.read(cx).input.clone();
        input.update(cx, |input, cx| input.paste(&Paste, window, cx));
    });
    cx.update(|_, cx| {
        assert_eq!(host.read(cx).images, vec![gpui::ImageFormat::Png]);
        assert!(host.read(cx).input.read(cx).text().is_empty());
    });

    // Clipboard external file paths without text emit FilesPasted.
    let file_path = PathBuf::from("photo.png");
    cx.update(|window, cx| {
        cx.write_to_clipboard(ClipboardItem {
            entries: vec![ClipboardEntry::ExternalPaths(gpui::ExternalPaths(
                vec![file_path.clone()].into(),
            ))],
        });
        let input = host.read(cx).input.clone();
        input.update(cx, |input, cx| input.paste(&Paste, window, cx));
    });
    cx.update(|_, cx| {
        assert_eq!(host.read(cx).files, vec![file_path]);
    });

    // Non-empty text still pastes as text even if an image entry is also present.
    cx.update(|window, cx| {
        cx.write_to_clipboard(ClipboardItem {
            entries: vec![
                ClipboardEntry::String(gpui::ClipboardString::new("plain text".into())),
                ClipboardEntry::Image(img),
            ],
        });
        let input = host.read(cx).input.clone();
        input.update(cx, |input, cx| input.paste(&Paste, window, cx));
    });
    cx.update(|_, cx| {
        assert_eq!(host.read(cx).input.read(cx).text(), "plain text");
        assert_eq!(host.read(cx).images.len(), 1);
    });
}

#[test]
fn clipboard_prefers_png_to_a_second_copy_as_a_bitmap() {
    let png = gpui::Image::from_bytes(gpui::ImageFormat::Png, vec![1, 2, 3]);
    let item = ClipboardItem {
        entries: vec![
            ClipboardEntry::Image(gpui::Image::from_bytes(gpui::ImageFormat::Bmp, vec![4, 5])),
            ClipboardEntry::Image(png.clone()),
        ],
    };
    assert!(matches!(clipboard_paste_payload(item, true), Some(PastePayload::Image(image)) if image == png));
}
