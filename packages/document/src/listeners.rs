//! Event handlers on the page itself rather than on an element Dioxus renders.

use std::{cell::RefCell, rc::Rc};

use dioxus_html::*;
use dioxus_vdom::{Element, Event, EventHandler, Runtime, VNode, use_hook};
use dioxus_vdom_macro::Props;
use rustc_hash::FxHashMap;

/// What a global listener is attached to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListenerTarget {
    /// The page's `window`.
    Window,
    /// The page's `document`.
    Document,
}

impl ListenerTarget {
    /// The target's name in JavaScript.
    pub fn as_str(self) -> &'static str {
        match self {
            ListenerTarget::Window => "window",
            ListenerTarget::Document => "document",
        }
    }
}

/// Receives each event a global listener catches.
pub type GlobalHandler = Rc<dyn Fn(Event<PlatformEventData>)>;

/// A listener on the page's window or document. Dropping it removes the listener.
pub struct GlobalListener {
    _guard: Box<dyn std::any::Any>,
}

impl GlobalListener {
    /// Wrap whatever removes the listener when dropped.
    pub fn new(guard: impl std::any::Any) -> Self {
        Self {
            _guard: Box::new(guard),
        }
    }
}

/// How a global event's data is read from the platform's event.
trait GlobalEventData: 'static {
    fn convert(data: &PlatformEventData) -> Self;
}

impl GlobalEventData for () {
    fn convert(_: &PlatformEventData) -> Self {}
}

macro_rules! from_platform {
    ($($data:ty),*) => {
        $(
            impl GlobalEventData for $data {
                fn convert(data: &PlatformEventData) -> Self {
                    data.into()
                }
            }
        )*
    };
}

from_platform!(
    KeyboardData,
    MouseData,
    PointerData,
    WheelData,
    TouchData,
    FocusData,
    ScrollData
);

macro_rules! global_events {
    ($( $(#[$attr:meta])* $prop:ident: $data:ty = $event:literal, )*) => {
        /// Handlers for events on the page's window or document. See [`Window`] and [`Document`](fn@Document).
        #[derive(Props, Clone, PartialEq)]
        pub struct GlobalEventProps {
            $(
                $(#[$attr])*
                pub $prop: Option<EventHandler<Event<$data>>>,
            )*
        }

        impl GlobalEventProps {
            /// The events this component has a handler for.
            fn handled(&self) -> impl Iterator<Item = &'static str> + '_ {
                [$( self.$prop.is_some().then_some($event), )*].into_iter().flatten()
            }

            fn dispatch(&self, name: &str, event: Event<PlatformEventData>) {
                match name {
                    $(
                        $event => {
                            if let Some(handler) = self.$prop {
                                handler.call(event.map(|data| <$data as GlobalEventData>::convert(data)));
                            }
                        }
                    )*
                    _ => {}
                }
            }
        }
    };
}

global_events! {
    onkeydown: KeyboardData = "keydown",
    onkeyup: KeyboardData = "keyup",
    onclick: MouseData = "click",
    onmousedown: MouseData = "mousedown",
    onmousemove: MouseData = "mousemove",
    onmouseup: MouseData = "mouseup",
    onpointerdown: PointerData = "pointerdown",
    onpointermove: PointerData = "pointermove",
    onpointerup: PointerData = "pointerup",
    onpointercancel: PointerData = "pointercancel",
    onwheel: WheelData = "wheel",
    ontouchstart: TouchData = "touchstart",
    ontouchmove: TouchData = "touchmove",
    ontouchend: TouchData = "touchend",
    ontouchcancel: TouchData = "touchcancel",
    onfocus: FocusData = "focus",
    onblur: FocusData = "blur",
    onscroll: ScrollData = "scroll",
    /// The window was resized. Read the new size with [`MountedData::window_metrics`].
    onresize: () = "resize",
    /// The page was hidden or shown, as when the user switches tabs.
    onvisibilitychange: () = "visibilitychange",
}

/// Handle events on the page's `window`, such as keys pressed anywhere or the window scrolling.
///
/// Renders nothing. Each handler stays attached while the component is mounted.
///
/// ```rust, ignore
/// rsx! {
///     document::Window {
///         onkeydown: move |event| if event.key() == Key::Escape { open.set(false) },
///     }
/// }
/// ```
///
/// On web the handlers run while the browser dispatches the event, so `prevent_default` works.
/// Desktop and LiveView report the event from the page after the browser has dispatched it.
#[allow(non_snake_case)]
pub fn Window(props: GlobalEventProps) -> Element {
    use_global_listeners(ListenerTarget::Window, props);
    VNode::empty()
}

/// Handle events on the page's `document`. See [`Window`].
#[allow(non_snake_case)]
pub fn Document(props: GlobalEventProps) -> Element {
    use_global_listeners(ListenerTarget::Document, props);
    VNode::empty()
}

struct Listeners {
    props: Rc<RefCell<GlobalEventProps>>,
    attached: FxHashMap<&'static str, Option<GlobalListener>>,
}

fn use_global_listeners(target: ListenerTarget, props: GlobalEventProps) {
    let listeners = use_hook(|| {
        Rc::new(RefCell::new(Listeners {
            props: Rc::new(RefCell::new(props.clone())),
            attached: FxHashMap::default(),
        }))
    });
    let mut listeners = listeners.borrow_mut();
    // Handlers are new closures on every render, so listeners read the latest props.
    *listeners.props.borrow_mut() = props.clone();

    let handled: Vec<_> = props.handled().collect();
    listeners
        .attached
        .retain(|event, _| handled.contains(event));
    for event in handled {
        if listeners.attached.contains_key(event) {
            continue;
        }
        let runtime = Runtime::current();
        let scope = runtime.current_scope_id();
        let current = listeners.props.clone();
        let handler: GlobalHandler = Rc::new(move |data| {
            let props = current.borrow().clone();
            runtime.in_scope(scope, || props.dispatch(event, data));
        });
        let listener = crate::document().add_global_listener(target, event, handler);
        listeners.attached.insert(event, listener);
    }
}
