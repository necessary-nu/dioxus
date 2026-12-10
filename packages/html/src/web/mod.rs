//! `web-sys` implementations of the event data traits, used by the web renderer.

use crate::{BeforeInputData, ClipboardData, DragData, FormData, ImageData, PlatformEventData};
use before_input::WebBeforeInputData;
use clipboard::WebClipboardData;
use form::WebFormData;
use load::WebImageEvent;
use wasm_bindgen::JsCast;
use web_sys::{Element, Event};

mod animation;
mod before_input;
mod cancel;
mod clipboard;
mod composition;
mod data_transfer;
mod drag;
mod file;
mod files;
mod focus;
mod form;
mod keyboard;
mod load;
mod media;
mod mounted;
mod mouse;
mod pointer;
mod resize;
mod scroll;
mod selection;
mod toggle;
mod touch;
mod transition;
mod visible;
mod wheel;

pub use data_transfer::*;
pub use files::*;

/// A wrapper for the websys event that allows us to give it the impls from dioxus-html
pub(crate) struct Synthetic<T: 'static> {
    /// The inner web sys event that the synthetic event wraps
    pub event: T,
}

impl<T: 'static> Synthetic<T> {
    /// Create a new synthetic event from a web sys event
    pub fn new(event: T) -> Self {
        Self { event }
    }
}

#[inline(always)]
fn web_event(event: &PlatformEventData) -> Option<&GenericWebSysEvent> {
    event.downcast::<GenericWebSysEvent>()
}

/// Read the textual value of an editable element.
///
/// Mirrors what the wasm renderer reports for `value` across the input-shaped events
/// (`oninput`, `onchange`, `onbeforeinput`, …): the element's `value` for
/// `<input>`/`<textarea>`/`<select>` (with checkboxes coerced to `"true"`/`"false"`),
/// falling back to `textContent` for `contenteditable` elements. Returns `None` only
/// when the target is none of these.
pub(crate) fn editable_element_value(element: &Element) -> Option<String> {
    element
        .dyn_ref()
        .map(
            |input: &web_sys::HtmlInputElement| match input.type_().as_str() {
                // todo: special case more input types
                "checkbox" => match input.checked() {
                    true => "true".to_string(),
                    false => "false".to_string(),
                },
                _ => input.value(),
            },
        )
        .or_else(|| {
            element
                .dyn_ref()
                .map(|input: &web_sys::HtmlTextAreaElement| input.value())
        })
        // select elements are NOT input events - because - why woudn't they be??
        .or_else(|| {
            element
                .dyn_ref()
                .map(|input: &web_sys::HtmlSelectElement| input.value())
        })
        .or_else(|| {
            element
                .dyn_ref::<web_sys::HtmlElement>()
                .and_then(|el| el.text_content())
        })
}

macro_rules! with_web_event_converters {
    ($macro:ident) => {
        $macro! {
            convert_animation_data(AnimationData) => web_sys::AnimationEvent;
            convert_before_input_data(BeforeInputData) => web_sys::InputEvent => |event| {
                let event = web_event(event)?;
                Some(BeforeInputData::new(WebBeforeInputData::new(
                    event.element.clone(),
                    event.raw.clone().unchecked_into::<web_sys::InputEvent>(),
                )))
            };
            convert_cancel_data(CancelData) => web_sys::Event;
            convert_clipboard_data(ClipboardData) => web_sys::ClipboardEvent => |event| {
                let event = web_event(event)?;
                Some(ClipboardData::new(WebClipboardData::new(
                    event.raw.clone().unchecked_into::<web_sys::ClipboardEvent>(),
                )))
            };
            convert_composition_data(CompositionData) => web_sys::CompositionEvent;
            convert_drag_data(DragData) => web_sys::DragEvent => |event| {
                let event = web_event(event)?;
                Some(DragData::new(Synthetic::new(
                    event.raw.clone().unchecked_into::<web_sys::DragEvent>(),
                )))
            };
            convert_focus_data(FocusData) => web_sys::FocusEvent;
            convert_form_data(FormData) => web_sys::Event => |event| {
                let event = web_event(event)?;
                Some(FormData::new(WebFormData::new(event.element.clone(), event.raw.clone())))
            };
            convert_image_data(ImageData) => web_sys::Event => |event| {
                let event = web_event(event)?;
                Some(ImageData::new(WebImageEvent::new(
                    event.raw.clone(),
                    event.raw.type_() == "error",
                )))
            };
            convert_keyboard_data(KeyboardData) => web_sys::KeyboardEvent;
            convert_media_data(MediaData) => web_sys::Event;
            convert_mounted_data(MountedData) => web_sys::Element => |event| {
                let element = event.downcast::<web_sys::Element>()?;
                Some(Synthetic::new(element.clone()).into())
            };
            convert_mouse_data(MouseData) => web_sys::MouseEvent;
            convert_pointer_data(PointerData) => web_sys::PointerEvent;
            convert_resize_data(ResizeData) => web_sys::CustomEvent => |event| {
                let event = web_event(event)?;
                Some(Synthetic::<web_sys::ResizeObserverEntry>::from(event.raw.clone()).into())
            };
            convert_scroll_data(ScrollData) => web_sys::Event;
            convert_selection_data(SelectionData) => web_sys::Event;
            convert_toggle_data(ToggleData) => web_sys::Event;
            convert_touch_data(TouchData) => web_sys::TouchEvent;
            convert_transition_data(TransitionData) => web_sys::TransitionEvent;
            convert_visible_data(VisibleData) => web_sys::CustomEvent => |event| {
                let event = web_event(event)?;
                Some(Synthetic::<web_sys::IntersectionObserverEntry>::from(event.raw.clone()).into())
            };
            convert_wheel_data(WheelData) => web_sys::WheelEvent;
        }
    };
}

macro_rules! expand_web_event_converter {
    (
        $(
            $converter:ident($data:ident) => $web_ty:ty $(=> |$event:ident| $body:block)?;
        )*
    ) => {
        macro_rules! web_event_type_matches {
            $(
                ($event_name:ident, $converter) => {
                    $event_name.is_instance_of::<$web_ty>()
                };
            )*
        }

        $(
            expand_web_event_converter!(@fn $converter, $data, $web_ty $(, $event, $body)?);
        )*
    };

    (@fn $converter:ident, $data:ident, $web_ty:ty) => {
        /// Convert an event from the web renderer, or return `None` if `event` came from elsewhere.
        pub(crate) fn $converter(event: &PlatformEventData) -> Option<crate::$data> {
            let event = web_event(event)?;
            Some(Synthetic::new(event.raw.clone().unchecked_into::<$web_ty>()).into())
        }
    };

    (@fn $converter:ident, $data:ident, $web_ty:ty, $event:ident, $body:block) => {
        /// Convert an event from the web renderer, or return `None` if `event` came from elsewhere.
        pub(crate) fn $converter($event: &PlatformEventData) -> Option<crate::$data> $body
    };
}

with_web_event_converters!(expand_web_event_converter);

macro_rules! expand_web_event_changes {
    (
        enum Event {
            $(
                #[convert = $converter:ident]
                #[events = [
                    $(
                        $( #[$attr:meta] )*
                        $name:ident => $raw:ident,
                    )*
                ]]
                $(#[raw = [$($raw_only:ident),* $(,)?]])?
                $group:ident($data:ident),
            )*
        }
    ) => {
        #[doc(hidden)]
        pub fn event_type_matches(name: &str, event: &web_sys::Event) -> bool {
            let m = match name {
                $(
                    $( stringify!($raw) )|* $($(| stringify!($raw_only))*)? => {
                        web_event_type_matches!(event, $converter)
                    }
                )*
                _ => true,
            };
            if !m {
                tracing::warn!("Ignoring \"{name}\": not the expected type: {event:?}");
            }
            m
        }
    };
}

crate::with_html_event_groups!(expand_web_event_changes);

/// A extension trait for web-sys events that provides a way to get the event as a web-sys event.
pub trait WebEventExt {
    /// The web specific event type
    type WebEvent;

    /// Try to downcast this event as a `web-sys` event.
    fn try_as_web_event(&self) -> Option<Self::WebEvent>;

    /// Downcast this event as a `web-sys` event.
    #[inline(always)]
    fn as_web_event(&self) -> Self::WebEvent
    where
        Self::WebEvent: 'static,
    {
        self.try_as_web_event().unwrap_or_else(|| {
            panic!(
                "Error downcasting to `web-sys`, event should be a {}.",
                std::any::type_name::<Self::WebEvent>()
            )
        })
    }
}

struct GenericWebSysEvent {
    raw: Event,
    element: Element,
}

// todo: some of these events are being casted to the wrong event type.
// We need tests that simulate clicks/etc and make sure every event type works.
#[doc(hidden)]
pub fn virtual_event_from_websys_event(
    event: web_sys::Event,
    target: Element,
) -> PlatformEventData {
    PlatformEventData::new(Box::new(GenericWebSysEvent {
        raw: event,
        element: target,
    }))
}
