//! The host side of the page protocol used by renderers whose Rust code runs outside the page:
//! desktop, mobile and LiveView.
//!
//! The host never sends the page JavaScript source. It sends operation messages, JSON objects with an
//! `op` field, to the fixed dispatcher in the interpreter (`window.interpreter.dispatch`). Operations
//! that answer carry a `request` id, and the page replies through its IPC channel with
//! `{"method": "js", "params": {"request": id, "ok": value}}` or `{"request": id, "err": message}`.
//! Values a binding's [`JsSender`](crate::JsSender) emits arrive the same way as
//! `{"channel": id, "value": value}`.
//!
//! The JavaScript a `#[js]` binding runs is registered here when the binding is first called and
//! served by the renderer at [`MODULE_PATH`], so the page loads it with `import()` like any other
//! script.

use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    future::Future,
    pin::Pin,
    rc::{Rc, Weak},
    sync::Mutex,
    task::{Context, Poll},
};

use dioxus_html::{
    EventData, MountedData, MountedError, MountedResult, PlatformEventData, RenderedElementBacking,
    ScrollBehavior, ScrollToOptions, WindowMetrics,
    geometry::{PixelsRect, PixelsSize, PixelsVector2D},
};
use dioxus_vdom::{ElementId, Runtime, ScopeId};
use futures_channel::oneshot;
use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;

use crate::JsCallError;

/// Delivers operation messages to the page.
pub trait JsTransport: 'static {
    /// Hand `message`, the JSON text of one operation, to the page's `window.interpreter.dispatch`.
    fn post(&self, message: String);
}

/// The host's connection to one page. Renderers create one per page and provide it as a root context.
#[derive(Clone)]
pub struct JsBridge {
    inner: Rc<Inner>,
}

struct Inner {
    transport: Box<dyn JsTransport>,
    next_id: Cell<u64>,
    requests: RefCell<FxHashMap<u64, oneshot::Sender<Result<Value, JsCallError>>>>,
    channels: RefCell<FxHashMap<u64, ChannelCallback>>,
}

/// Receives the values the page sends on a channel; returns false once nobody is listening.
type ChannelCallback = Box<dyn FnMut(Value) -> bool>;

/// A message the page sent back through its IPC channel under the `js` method.
#[derive(Deserialize, Debug)]
pub struct FromPage {
    request: Option<u64>,
    channel: Option<u64>,
    #[serde(default)]
    ok: Value,
    err: Option<String>,
    #[serde(default)]
    value: Value,
}

impl JsBridge {
    /// Create a bridge that posts operations through `transport`.
    pub fn new(transport: impl JsTransport) -> Self {
        Self {
            inner: Rc::new(Inner {
                transport: Box::new(transport),
                next_id: Cell::new(0),
                requests: Default::default(),
                channels: Default::default(),
            }),
        }
    }

    /// The bridge of the page the current scope renders into, if its renderer has one.
    pub fn current() -> Option<Self> {
        let runtime = Runtime::try_current()?;
        let scope = runtime.try_current_scope_id().unwrap_or(ScopeId::ROOT);
        runtime.consume_context::<Self>(scope)
    }

    /// Post an operation that does not answer.
    pub fn post(&self, op: &impl Serialize) {
        self.inner.post(op);
    }

    /// Post an operation built around a fresh request id, and wait for the page's answer.
    pub fn request<M: Serialize>(&self, op: impl FnOnce(u64) -> M) -> PendingReply {
        let id = self.inner.next_id();
        let (tx, rx) = oneshot::channel();
        self.inner.requests.borrow_mut().insert(id, tx);
        self.inner.post(&op(id));
        PendingReply {
            bridge: Rc::downgrade(&self.inner),
            id,
            rx,
        }
    }

    /// Route a message the page sent under the `js` IPC method.
    pub fn receive(&self, message: FromPage) {
        if let Some(request) = message.request {
            let sender = self.inner.requests.borrow_mut().remove(&request);
            if let Some(sender) = sender {
                let result = match message.err {
                    Some(err) => Err(JsCallError::Exception(err)),
                    None => Ok(message.ok),
                };
                _ = sender.send(result);
            }
        }

        if let Some(channel) = message.channel {
            // The callback may post operations itself, so it runs outside the borrow.
            let callback = self.inner.channels.borrow_mut().remove(&channel);
            if let Some(mut callback) = callback {
                if callback(message.value) {
                    self.inner.channels.borrow_mut().insert(channel, callback);
                } else {
                    self.post(&PageOp::Close { channel });
                }
            }
        }
    }

    /// Ask the page to append an element to `<head>`.
    pub fn create_head_element(
        &self,
        tag: &str,
        attributes: &[(&str, String)],
        contents: Option<&str>,
    ) {
        self.post(&PageOp::Head {
            tag,
            attributes,
            contents,
        });
    }

    /// The backing for a `MountedData` whose element lives in this bridge's page.
    pub fn element(&self, id: ElementId) -> BridgeElement {
        BridgeElement {
            id,
            bridge: Rc::downgrade(&self.inner),
        }
    }
}

impl JsBridge {
    pub(crate) fn downgrade(&self) -> WeakBridge {
        WeakBridge(Rc::downgrade(&self.inner))
    }

    pub(crate) fn next_id(&self) -> u64 {
        self.inner.next_id()
    }

    /// Register a channel whose values the page sends with `{"channel": id, "value": ..}`. The
    /// callback returns false once nobody is listening, which closes the channel.
    pub(crate) fn open_channel(&self, id: u64, callback: ChannelCallback) {
        self.inner.channels.borrow_mut().insert(id, callback);
    }

    pub(crate) fn close_channel(&self, id: u64) {
        self.inner.channels.borrow_mut().remove(&id);
        self.post(&PageOp::Close { channel: id });
    }
}

impl JsBridge {
    /// Report every `event` on the page's `target` (`"window"` or `"document"`) to `callback`, as
    /// the interpreter serializes it, until the returned listener is dropped.
    pub fn listen(
        &self,
        target: &str,
        event: &str,
        mut callback: impl FnMut(Value) + 'static,
    ) -> BridgeListener {
        let channel = self.next_id();
        self.open_channel(
            channel,
            Box::new(move |value| {
                callback(value);
                true
            }),
        );
        self.post(&PageOp::Listen {
            target,
            event,
            channel,
        });
        BridgeListener {
            bridge: self.downgrade(),
            channel,
        }
    }
}

/// A listener [`JsBridge::listen`] attached. Dropping it removes the listener from the page.
pub struct BridgeListener {
    bridge: WeakBridge,
    channel: u64,
}

impl Drop for BridgeListener {
    fn drop(&mut self) {
        if let Some(bridge) = self.bridge.upgrade() {
            bridge.close_channel(self.channel);
        }
    }
}

/// Read an event the page reported for a global listener. Events whose data Dioxus does not model,
/// such as `resize`, carry no data.
pub fn global_event(event: &str, value: Value) -> dioxus_vdom::Event<PlatformEventData> {
    let data = EventData::from_json(event, &value)
        .ok()
        .and_then(|data| data.into_any().downcast::<PlatformEventData>().ok())
        .unwrap_or_else(|| Rc::new(PlatformEventData::new(Box::new(()))));
    dioxus_vdom::Event::new(data, false)
}

/// A bridge reference that does not keep the page's state alive.
#[derive(Clone)]
pub(crate) struct WeakBridge(Weak<Inner>);

impl WeakBridge {
    pub(crate) fn upgrade(&self) -> Option<JsBridge> {
        self.0.upgrade().map(|inner| JsBridge { inner })
    }
}

impl Inner {
    fn next_id(&self) -> u64 {
        let id = self.next_id.get();
        self.next_id.set(id + 1);
        id
    }

    fn post(&self, op: &impl Serialize) {
        match serde_json::to_string(op) {
            Ok(message) => self.transport.post(message),
            Err(err) => tracing::error!("Failed to serialize a page operation: {err}"),
        }
    }
}

/// The page's answer to [`JsBridge::request`].
pub struct PendingReply {
    bridge: Weak<Inner>,
    id: u64,
    rx: oneshot::Receiver<Result<Value, JsCallError>>,
}

impl Future for PendingReply {
    type Output = Result<Value, JsCallError>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        Pin::new(&mut self.rx)
            .poll(cx)
            .map(|reply| reply.unwrap_or(Err(JsCallError::Disconnected)))
    }
}

impl Drop for PendingReply {
    fn drop(&mut self) {
        if let Some(inner) = self.bridge.upgrade() {
            inner.requests.borrow_mut().remove(&self.id);
        }
    }
}

/// The operations every bridge page understands. Renderers add their own under other `op` names.
#[derive(Serialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub(crate) enum PageOp<'a> {
    Head {
        tag: &'a str,
        attributes: &'a [(&'a str, String)],
        contents: Option<&'a str>,
    },
    Element {
        request: u64,
        id: usize,
        query: ElementQuery,
    },
    Call {
        request: u64,
        module: String,
        export: &'a str,
        args: Vec<WireArg>,
    },
    Push {
        channel: u64,
        value: Value,
    },
    Close {
        channel: u64,
    },
    Dispose {
        handle: u64,
    },
    Listen {
        target: &'a str,
        event: &'a str,
        channel: u64,
    },
}

/// An argument of a binding call as it travels to the page.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum WireArg {
    Value(Value),
    Element(usize),
    Sender(u64),
    Receiver(u64),
}

/// What a binding call answered: a value, or a function the page kept as a handle.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum CallReply {
    Value(#[serde(default)] Value),
    Handle(u64),
}

#[derive(Serialize)]
#[serde(tag = "method", rename_all = "camelCase")]
pub(crate) enum ElementQuery {
    ScrollOffset,
    ScrollSize,
    ClientRect,
    ScrollTo {
        options: ScrollToOptions,
    },
    Scroll {
        x: f64,
        y: f64,
        behavior: ScrollBehavior,
    },
    Focus {
        focus: bool,
    },
    SetPointerCapture {
        pointer: i32,
    },
    ReleasePointerCapture {
        pointer: i32,
    },
    ShowModal,
    Close,
    Click,
    ImageComplete,
    WindowMetrics,
}

/// A mounted element in a bridge page. Its methods are element queries answered by the page.
#[derive(Clone)]
pub struct BridgeElement {
    id: ElementId,
    bridge: Weak<Inner>,
}

impl BridgeElement {
    /// The id the renderer gave this element.
    pub fn id(&self) -> ElementId {
        self.id
    }

    fn query<T: DeserializeOwned + 'static>(
        &self,
        query: ElementQuery,
    ) -> Pin<Box<dyn Future<Output = MountedResult<T>>>> {
        let reply = self.bridge.upgrade().map(|inner| {
            JsBridge { inner }.request(|request| PageOp::Element {
                request,
                id: self.id.raw(),
                query,
            })
        });
        Box::pin(async move {
            let reply = reply.ok_or(JsCallError::Disconnected).map_err(failed)?;
            match reply.await.map_err(failed)? {
                // The page answers null when the id no longer names an element.
                Value::Null => Err(failed(ElementGone)),
                value => serde_json::from_value(value).map_err(failed),
            }
        })
    }

    fn command(&self, query: ElementQuery) -> Pin<Box<dyn Future<Output = MountedResult<()>>>> {
        let reply = self.query::<bool>(query);
        Box::pin(async move {
            match reply.await? {
                true => Ok(()),
                false => Err(failed(ElementGone)),
            }
        })
    }
}

fn failed(err: impl std::error::Error + 'static) -> MountedError {
    MountedError::OperationFailed(Box::new(err))
}

#[derive(Debug)]
struct ElementGone;

impl std::fmt::Display for ElementGone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the element is no longer in the page, or does not support this operation")
    }
}

impl std::error::Error for ElementGone {}

impl RenderedElementBacking for BridgeElement {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn get_scroll_offset(&self) -> Pin<Box<dyn Future<Output = MountedResult<PixelsVector2D>>>> {
        self.query(ElementQuery::ScrollOffset)
    }

    fn get_scroll_size(&self) -> Pin<Box<dyn Future<Output = MountedResult<PixelsSize>>>> {
        self.query(ElementQuery::ScrollSize)
    }

    fn get_client_rect(&self) -> Pin<Box<dyn Future<Output = MountedResult<PixelsRect>>>> {
        self.query(ElementQuery::ClientRect)
    }

    fn scroll_to(
        &self,
        options: ScrollToOptions,
    ) -> Pin<Box<dyn Future<Output = MountedResult<()>>>> {
        self.command(ElementQuery::ScrollTo { options })
    }

    fn scroll(
        &self,
        coordinates: PixelsVector2D,
        behavior: ScrollBehavior,
    ) -> Pin<Box<dyn Future<Output = MountedResult<()>>>> {
        self.command(ElementQuery::Scroll {
            x: coordinates.x,
            y: coordinates.y,
            behavior,
        })
    }

    fn set_focus(&self, focus: bool) -> Pin<Box<dyn Future<Output = MountedResult<()>>>> {
        self.command(ElementQuery::Focus { focus })
    }

    fn set_pointer_capture(
        &self,
        pointer_id: i32,
    ) -> Pin<Box<dyn Future<Output = MountedResult<()>>>> {
        self.command(ElementQuery::SetPointerCapture {
            pointer: pointer_id,
        })
    }

    fn release_pointer_capture(
        &self,
        pointer_id: i32,
    ) -> Pin<Box<dyn Future<Output = MountedResult<()>>>> {
        self.command(ElementQuery::ReleasePointerCapture {
            pointer: pointer_id,
        })
    }

    fn show_modal(&self) -> Pin<Box<dyn Future<Output = MountedResult<()>>>> {
        self.command(ElementQuery::ShowModal)
    }

    fn close(&self) -> Pin<Box<dyn Future<Output = MountedResult<()>>>> {
        self.command(ElementQuery::Close)
    }

    fn click(&self) -> Pin<Box<dyn Future<Output = MountedResult<()>>>> {
        self.command(ElementQuery::Click)
    }

    fn is_image_complete(&self) -> Pin<Box<dyn Future<Output = MountedResult<bool>>>> {
        self.query(ElementQuery::ImageComplete)
    }

    fn window_metrics(&self) -> Pin<Box<dyn Future<Output = MountedResult<WindowMetrics>>>> {
        self.query(ElementQuery::WindowMetrics)
    }
}

/// Where renderers serve binding modules, relative to the page's base URL: a module with id `ID` is
/// served at `{MODULE_PATH}{ID}.js` as `text/javascript`.
pub const MODULE_PATH: &str = "__dioxus/js/";

/// JavaScript a binding runs, fixed at build time.
#[doc(hidden)]
pub struct JsModule {
    hash: u64,
    source: &'static str,
}

static MODULES: Mutex<BTreeMap<u64, &'static str>> = Mutex::new(BTreeMap::new());

impl JsModule {
    #[doc(hidden)]
    pub const fn new(source: &'static str) -> Self {
        // FNV-1a: the id only has to tell modules apart and change when the source does.
        let bytes = source.as_bytes();
        let mut hash: u64 = 0xcbf29ce484222325;
        let mut i = 0;
        while i < bytes.len() {
            hash ^= bytes[i] as u64;
            hash = hash.wrapping_mul(0x100000001b3);
            i += 1;
        }
        Self { hash, source }
    }

    /// Make the module servable and return its id.
    pub(crate) fn register(&'static self) -> String {
        MODULES
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(self.hash, self.source);
        format!("{:016x}", self.hash)
    }
}

/// The source of the binding module requested at `{MODULE_PATH}{file}`, where `file` is `{id}.js`.
///
/// A module becomes available when a binding that uses it is first called, which is always before
/// the page asks for it.
pub fn module_source(file: &str) -> Option<&'static str> {
    let id = file.strip_suffix(".js")?;
    if id.len() != 16 {
        return None;
    }
    let hash = u64::from_str_radix(id, 16).ok()?;
    MODULES
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get(&hash)
        .copied()
}

/// Find the bridge element behind a `MountedData`, for passing it to a binding.
pub(crate) fn element_id(element: &MountedData) -> Option<usize> {
    element.downcast::<BridgeElement>().map(|el| el.id.raw())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Default)]
    struct Recorder(Rc<RefCell<Vec<Value>>>);

    impl JsTransport for Recorder {
        fn post(&self, message: String) {
            self.0
                .borrow_mut()
                .push(serde_json::from_str(&message).unwrap());
        }
    }

    fn reply(value: Value) -> FromPage {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn requests_resolve_by_id() {
        let recorder = Recorder::default();
        let bridge = JsBridge::new(recorder.clone());

        let first = bridge.request(|request| serde_json::json!({ "op": "a", "request": request }));
        let second = bridge.request(|request| serde_json::json!({ "op": "b", "request": request }));
        let ids: Vec<u64> = recorder
            .0
            .borrow()
            .iter()
            .map(|op| op["request"].as_u64().unwrap())
            .collect();

        bridge.receive(reply(serde_json::json!({ "request": ids[1], "ok": 2 })));
        bridge.receive(reply(
            serde_json::json!({ "request": ids[0], "err": "boom" }),
        ));

        let first = futures_util::FutureExt::now_or_never(first).unwrap();
        let second = futures_util::FutureExt::now_or_never(second).unwrap();
        assert_eq!(first, Err(JsCallError::Exception("boom".into())));
        assert_eq!(second, Ok(serde_json::json!(2)));
    }

    #[test]
    fn dropped_requests_ignore_late_replies() {
        let bridge = JsBridge::new(Recorder::default());
        let pending = bridge.request(|request| serde_json::json!({ "request": request }));
        drop(pending);
        assert!(bridge.inner.requests.borrow().is_empty());
        bridge.receive(reply(serde_json::json!({ "request": 0, "ok": 1 })));
    }

    #[test]
    fn requests_fail_when_the_page_goes_away() {
        let bridge = JsBridge::new(Recorder::default());
        let pending = bridge.request(|request| serde_json::json!({ "request": request }));
        drop(bridge);
        let result = futures_util::FutureExt::now_or_never(pending).unwrap();
        assert_eq!(result, Err(JsCallError::Disconnected));
    }

    #[test]
    fn channels_close_when_their_listener_is_gone() {
        let recorder = Recorder::default();
        let bridge = JsBridge::new(recorder.clone());
        let seen = Rc::new(RefCell::new(Vec::new()));
        let channel = bridge.next_id();
        bridge.open_channel(
            channel,
            Box::new({
                let seen = seen.clone();
                move |value| {
                    seen.borrow_mut().push(value);
                    seen.borrow().len() < 2
                }
            }),
        );

        for value in 0..3 {
            bridge.receive(reply(
                serde_json::json!({ "channel": channel, "value": value }),
            ));
        }

        assert_eq!(*seen.borrow(), [serde_json::json!(0), serde_json::json!(1)]);
        assert_eq!(
            recorder.0.borrow().as_slice(),
            [serde_json::json!({ "op": "close", "channel": channel })]
        );
    }

    #[test]
    fn module_ids_round_trip() {
        static MODULE: JsModule = JsModule::new("export const answer = 42;");
        let id = MODULE.register();
        assert_eq!(module_source(&format!("{id}.js")), Some(MODULE.source));
        assert_eq!(module_source("nope.js"), None);
        assert_eq!(module_source(&id), None);
    }
}
