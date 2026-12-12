use agents::automations::RunStatus;
use gpui_kit::*;
use theme::*;

/// The status in words.
pub fn label(status: RunStatus) -> &'static str {
    match status {
        RunStatus::Waiting => "Needs you",
        RunStatus::Running | RunStatus::Pending => "Working",
        RunStatus::Succeeded => "Done",
        RunStatus::Failed => "Failed",
        RunStatus::Skipped => "Skipped",
        RunStatus::Cancelled => "Stopped",
        RunStatus::Held => "Held",
        RunStatus::Unknown => "",
    }
}

/// The colour of the status's mark.
pub fn tone(status: RunStatus) -> Token {
    match status {
        RunStatus::Waiting => WAITING,
        RunStatus::Running | RunStatus::Pending => WORKING,
        RunStatus::Succeeded => SUCCESS_TEXT,
        RunStatus::Failed => FAILED,
        RunStatus::Skipped | RunStatus::Cancelled | RunStatus::Held | RunStatus::Unknown => TEXT_4,
    }
}

/// The status as a `size`-px mark; `id` keeps each spinner's animation apart.
pub fn glyph(status: RunStatus, size: f32, id: impl Into<ElementId>) -> AnyElement {
    let color = tone(status);
    match status {
        RunStatus::Waiting => {
            let dot = (size * 0.57).round();
            let halo = (size >= 14.).then(|| ui::ring(WAITING_BG, 2.5));
            div()
                .size(px(size))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .child(ui::dot(dot, color).shadow(halo.into_iter().collect::<Vec<_>>()))
                .into_any_element()
        }
        RunStatus::Running | RunStatus::Pending => gradient_spinner(id, size).into_any_element(),
        RunStatus::Succeeded => ui::seal(size).into_any_element(),
        RunStatus::Failed => icon("x-bold", size, color).into_any_element(),
        RunStatus::Skipped | RunStatus::Unknown => icon("run-skipped", size, color).into_any_element(),
        RunStatus::Cancelled => icon("run-cancelled", size, color).into_any_element(),
        RunStatus::Held => icon("status-paused", size, color).into_any_element(),
    }
}
