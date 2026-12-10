//! The host side of the page protocol used by renderers whose Rust code runs outside the page:
//! desktop, mobile and LiveView.
//!
//! The host never sends the page JavaScript source. It sends operation messages, JSON objects with an
//! `op` field, to the fixed dispatcher in the interpreter (`window.interpreter.dispatch`). Operations
//! that answer carry a `request` id, and the page replies through its IPC channel with
//! `{"method": "js", "params": {"request": id, "ok": value}}` or `{"request": id, "err": message}`.

use std::{
    cell::{Cell, RefCell},
    future::Future,
    pin::Pin,
    rc::{Rc, Weak},
    task::{Context, Poll},
};

use dioxus_html::{
    MountedError, MountedResult, RenderedElementBacking, ScrollBehavior,
    ScrollToOptions,
    geometry::{PixelsRect, PixelsSize, PixelsVector2D},
};
use dioxus_vdom::ElementId;
use futures_channel::oneshot;
use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;

use crate::JsError;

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
    requests: RefCell<FxHashMap<u64, oneshot::Sender<Result<Value, JsError>>>>,
}

/// A message the page sent back through its IPC channel under the `js` method.
#[derive(Deserialize, Debug)]
pub struct FromPage {
    request: Option<u64>,
    #[serde(default)]
    ok: Value,
    err: Option<String>,
}

impl JsBridge {
    /// Create a bridge that posts operations through `transport`.
    pub fn new(transport: impl JsTransport) -> Self {
        Self {
            inner: Rc::new(Inner {
                transport: Box::new(transport),
                next_id: Cell::new(0),
                requests: Default::default(),
            }),
        }
    }

    /// The bridge of the page the current component renders into, if its renderer has one.
    pub fn current() -> Option<Self> {
        dioxus_vdom::try_consume_context::<Self>()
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
                    Some(err) => Err(JsError::Exception(err)),
                    None => Ok(message.ok),
                };
                _ = sender.send(result);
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
    rx: oneshot::Receiver<Result<Value, JsError>>,
}

impl Future for PendingReply {
    type Output = Result<Value, JsError>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        Pin::new(&mut self.rx)
            .poll(cx)
            .map(|reply| reply.unwrap_or(Err(JsError::Disconnected)))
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
            let reply = reply.ok_or(JsError::Disconnected).map_err(failed)?;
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Default)]
    struct Recorder(Rc<RefCell<Vec<Value>>>);

    impl JsTransport for Recorder {
        fn post(&self, message: String) {
            self.0.borrow_mut().push(serde_json::from_str(&message).unwrap());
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
        bridge.receive(reply(serde_json::json!({ "request": ids[0], "err": "boom" })));

        let first = futures_util::FutureExt::now_or_never(first).unwrap();
        let second = futures_util::FutureExt::now_or_never(second).unwrap();
        assert_eq!(first, Err(JsError::Exception("boom".into())));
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
        assert_eq!(result, Err(JsError::Disconnected));
    }
}
