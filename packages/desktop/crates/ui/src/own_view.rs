use gpui_kit::*;
use std::rc::Rc;

/// `content` drawn by a view of its own, kept under `id`, so an animation in it redraws only that view at each step.
/// The view keeps the `content` it was first given: whatever `content` depends on belongs in `id`.
pub fn own_view(id: impl Into<ElementId>, content: impl Fn() -> AnyElement + 'static) -> OwnView {
    OwnView { id: id.into(), content: Rc::new(content) }
}

pub struct OwnView {
    id: ElementId,
    content: Rc<dyn Fn() -> AnyElement>,
}

struct Content(Rc<dyn Fn() -> AnyElement>);

impl Render for Content {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        (self.0)()
    }
}

impl Element for OwnView {
    type RequestLayoutState = AnyElement;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, AnyElement) {
        let content = self.content.clone();
        let mut view = window.use_keyed_state(self.id.clone(), cx, |_, _| Content(content)).into_any_element();
        (view.request_layout(window, cx), view)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        view: &mut AnyElement,
        window: &mut Window,
        cx: &mut App,
    ) {
        view.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        view: &mut AnyElement,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        view.paint(window, cx);
    }
}
