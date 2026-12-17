//! The five marks of a step or check: done, failed, now, next and look.

use gpui_kit::*;
use theme::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepMark {
    Done,
    Failed,
    Now,
    Next,
    Look,
}

impl StepMark {
    /// A worker step's mark by its state: "done", "fail", "cur" or "todo".
    pub fn of(state: &str) -> Self {
        match state {
            "done" => StepMark::Done,
            "fail" => StepMark::Failed,
            "cur" => StepMark::Now,
            _ => StepMark::Next,
        }
    }
}

fn ring(size: f32, color: Token) -> Div {
    div().size(px(size)).flex_none().flex().items_center().justify_center().rounded_full().border(px(size / 12.)).border_color(color)
}

pub fn step_mark(mark: StepMark, size: f32) -> Div {
    match mark {
        StepMark::Done => crate::seal(size),
        StepMark::Failed => {
            div().size(px(size)).flex_none().flex().items_center().justify_center().rounded_full().bg(FAILED).child(icon("x-bold", size * 0.6, WHITE))
        }
        StepMark::Now => ring(size, TEXT).child(div().size(px(size / 3.)).rounded_full().bg(TEXT)),
        StepMark::Next => ring(size, SEPARATOR_STRONG),
        StepMark::Look => ring(size, WAITING_TEXT)
            .child(div().text_size(px(size * 0.7)).line_height(px(size * 0.7)).font_weight(FontWeight::BOLD).text_color(WAITING_TEXT).child("!")),
    }
}

#[cfg(test)]
mod tests {
    use super::StepMark;

    #[test]
    fn a_step_state_reads_as_its_mark_and_anything_else_is_still_to_do() {
        let marks: Vec<StepMark> = ["done", "fail", "cur", "todo", ""].into_iter().map(StepMark::of).collect();
        assert_eq!(marks, [StepMark::Done, StepMark::Failed, StepMark::Now, StepMark::Next, StepMark::Next]);
    }
}
