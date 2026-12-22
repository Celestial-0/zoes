#[cfg(feature = "gpui-fast")]
extern crate gpui_fast as gpui;

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use gpui::{Context, IntoElement, ParentElement as _, Render, TestAppContext, Window, div};
use gpui_base::{
    TextViewStyle,
    text::editor_host::{BlockNode, FlowPosition, LinkMark, RenderContext, parse_markdown},
};

struct ExternalText {
    blocks: Vec<(u64, BlockNode)>,
    context: RenderContext,
}

impl Render for ExternalText {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let blocks: Vec<_> = self.blocks.iter().map(|(_, block)| block).collect();
        div().children(self.blocks.iter().enumerate().map(|(ix, (id, block))| {
            block.render_with_id(
                ("external-block", *id),
                FlowPosition::at(&blocks, ix, ix + 1 == blocks.len()),
                &self.context,
                window,
                cx,
            )
        }))
    }
}

/// Compile and render as an outside consumer: no private node/context access.
#[gpui::test]
fn external_host_uses_local_rendering_services(cx: &mut TestAppContext) {
    let highlights = Arc::new(AtomicUsize::new(0));
    let images = Arc::new(AtomicUsize::new(0));
    let context = RenderContext::new(TextViewStyle::default())
        .with_code_block_highlighter({
            let highlights = highlights.clone();
            move |block| {
                assert_eq!(block.lang().as_deref(), Some("rust"));
                highlights.fetch_add(1, Ordering::SeqCst);
                Vec::new()
            }
        })
        .with_image_source({
            let images = images.clone();
            move |uri| {
                images.fetch_add(1, Ordering::SeqCst);
                uri.clone().into()
            }
        })
        .on_link_click(|_, _, _, _| {})
        .with_link_reference(
            "target",
            LinkMark {
                url: "https://example.com".into(),
                ..Default::default()
            },
        );
    cx.update(gpui_base::init);
    let blocks = parse_markdown(
        "```rust\nfn main() {}\n```\n\n![image](test://image)\n\n[reference][target]\n\n[target]: https://example.com\n",
        Default::default(),
    )
    .unwrap();
    // Allocate identity once when importing this immutable fixture, not in render.
    let blocks = blocks
        .into_iter()
        .enumerate()
        .map(|(ix, block)| (ix as u64 + 100, block))
        .collect();
    let (_, vcx) = cx.add_window_view(move |_, _| ExternalText { blocks, context });
    vcx.run_until_parked();
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    assert!(highlights.load(Ordering::SeqCst) > 0);
    assert!(images.load(Ordering::SeqCst) > 0);
}

/// A split changes the list's path. Its old nodes can still be alive when
/// the same document returns to the wide pane. Count painted underlines so
/// this checks the actual lines, even when the row's height is correct.
#[gpui::test]
fn closing_a_split_restores_the_paragraphs_original_lines(cx: &mut TestAppContext) {
    use gpui::{
        AppContext as _, Entity, InteractiveElement as _, ListAlignment, ListState, Styled as _,
        list, px,
    };
    use gpui_base::text::{TextView, TextViewState};

    struct Chat {
        doc: Entity<TextViewState>,
        list: ListState,
        split: bool,
    }

    impl Render for Chat {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let doc = self.doc.clone();
            div()
                .id(if self.split { "split" } else { "single" })
                .w(px(if self.split { 160. } else { 540. }))
                .h(px(400.))
                .child(
                    list(self.list.clone(), move |_, _, _| {
                        let style = TextViewStyle::default().with_link_underline(gpui::black());
                        div()
                            .w_full()
                            .child(TextView::new(&doc).style(style))
                            .into_any_element()
                    })
                    .size_full(),
                )
        }
    }

    cx.update(gpui_base::init);
    let (chat, cx) = cx.add_window_view(|_, cx| Chat {
        doc: cx.new(|cx| {
            TextViewState::markdown(
                "[A paragraph that fits in the full pane](https://example.org)",
                cx,
            )
        }),
        list: ListState::new(1, ListAlignment::Top, px(0.)),
        split: false,
    });
    for split in [false, true, false, true, false] {
        chat.update(cx, |chat, cx| {
            chat.split = split;
            cx.notify();
        });
        cx.run_until_parked();
        let lines = cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            window.painted_underlines().len()
        });
        if split {
            assert!(lines > 1);
        } else {
            assert_eq!(lines, 1);
        }
    }
}
