//! Draws an element larger or smaller than the rest of the window.

use std::panic::Location;

use gpui_kit::*;

/// Everything in it that is measured in rems follows the factor.
pub struct Scaled {
    factor: f32,
    child: AnyElement,
}

/// With a factor of 1, a rem is 16 pixels, whatever the size of the text in the window.
pub fn scaled(factor: f32, child: impl IntoElement) -> Scaled {
    Scaled { factor, child: child.into_any_element() }
}

/// A length that a project gives in pixels.
pub fn unit(pixels: f32) -> Rems {
    rems(pixels / 16.0)
}

impl Scaled {
    fn inside<R>(
        &mut self,
        window: &mut Window,
        act: impl FnOnce(&mut AnyElement, &mut Window) -> R,
    ) -> R {
        let child = &mut self.child;
        window.with_rem_size(Some(px(16.0 * self.factor)), |window| act(child, window))
    }
}

impl Element for Scaled {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.inside(window, |child, window| child.request_layout(window, cx)), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.inside(window, |child, window| _ = child.prepaint(window, cx));
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.inside(window, |child, window| child.paint(window, cx));
    }
}
