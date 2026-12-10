use std::{
    cell::RefCell,
    collections::VecDeque,
    marker::PhantomData,
    pin::Pin,
    rc::Rc,
    task::{Context, Poll},
};

use futures_channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use futures_util::{Stream, StreamExt};
use serde::Serialize;

use crate::{JsCallError, platform::Wire};

/// Lets a binding's JavaScript send values to Rust.
///
/// Pass it as a binding argument and the JavaScript receives an object with a `send(value)` method.
/// The values arrive, converted to `T`, on the [`JsStream`] created alongside it.
///
/// ```rust, ignore
/// #[dioxus::js("(events) => { window.onresize = () => events.send(window.innerWidth); }")]
/// async fn watch_width(events: JsSender<f64>) -> Result<(), JsCallError>;
///
/// let (sender, mut widths) = JsSender::new();
/// watch_width(sender).await?;
/// while let Some(width) = widths.next().await { /* .. */ }
/// ```
pub struct JsSender<T> {
    pub(crate) tx: UnboundedSender<T>,
    pub(crate) link: Rc<StreamLink>,
}

/// The values JavaScript sends through the paired [`JsSender`].
///
/// Dropping the stream stops the JavaScript side's `send` from delivering anything.
pub struct JsStream<T> {
    rx: UnboundedReceiver<T>,
    link: Rc<StreamLink>,
}

/// What dropping a [`JsStream`] has to undo once its sender is bound to a page.
#[derive(Default)]
pub(crate) struct StreamLink {
    close: RefCell<Option<Box<dyn FnOnce()>>>,
}

impl StreamLink {
    pub(crate) fn on_close(&self, close: impl FnOnce() + 'static) {
        *self.close.borrow_mut() = Some(Box::new(close));
    }
}

impl<T> JsSender<T> {
    /// Create a sender to pass to a binding, and the stream its values arrive on.
    #[allow(clippy::new_ret_no_self)]
    pub fn new() -> (JsSender<T>, JsStream<T>) {
        let (tx, rx) = unbounded();
        let link = Rc::new(StreamLink::default());
        (
            JsSender {
                tx,
                link: link.clone(),
            },
            JsStream { rx, link },
        )
    }
}

impl<T> JsStream<T> {
    /// Wait for the next value. Returns `None` once the page goes away.
    pub async fn next(&mut self) -> Option<T> {
        self.rx.next().await
    }
}

impl<T> Stream for JsStream<T> {
    type Item = T;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<T>> {
        self.rx.poll_next_unpin(cx)
    }
}

impl<T> Drop for JsStream<T> {
    fn drop(&mut self) {
        if let Some(close) = self.link.close.borrow_mut().take() {
            close();
        }
    }
}

/// Lets a binding's JavaScript receive values from Rust.
///
/// Pass it as a binding argument and the JavaScript receives an object whose `recv()` returns a
/// promise of the next value sent with the [`JsSink`] created alongside it, or of `undefined` once
/// the sink is dropped.
///
/// ```rust, ignore
/// #[dioxus::js("async (commands) => { let c; while ((c = await commands.recv()) !== undefined) run(c); }")]
/// async fn run_commands(commands: JsReceiver<String>) -> Result<(), JsCallError>;
///
/// let (receiver, sink) = JsReceiver::new();
/// spawn(run_commands(receiver));
/// sink.send("start".to_string())?;
/// ```
pub struct JsReceiver<T> {
    pub(crate) shared: Rc<RefCell<SinkShared>>,
    _value: PhantomData<fn(T)>,
}

/// Sends values to the JavaScript holding the paired [`JsReceiver`].
pub struct JsSink<T> {
    shared: Rc<RefCell<SinkShared>>,
    _value: PhantomData<fn(T)>,
}

/// Values sent before the receiver reaches a page wait here, and are delivered when it does.
#[derive(Default)]
pub(crate) struct SinkShared {
    queue: VecDeque<Wire>,
    closed: bool,
    target: Option<Box<dyn Fn(SinkEvent)>>,
}

pub(crate) enum SinkEvent {
    Push(Wire),
    Close,
}

impl SinkShared {
    /// Deliver queued values to `target`, and everything sent from now on.
    pub(crate) fn bind(shared: &RefCell<Self>, target: impl Fn(SinkEvent) + 'static) {
        let (queue, closed) = {
            let mut shared = shared.borrow_mut();
            (std::mem::take(&mut shared.queue), shared.closed)
        };
        for value in queue {
            target(SinkEvent::Push(value));
        }
        if closed {
            target(SinkEvent::Close);
        } else {
            shared.borrow_mut().target = Some(Box::new(target));
        }
    }
}

impl<T> JsReceiver<T> {
    /// Create a receiver to pass to a binding, and the sink that feeds it.
    #[allow(clippy::new_ret_no_self)]
    pub fn new() -> (JsReceiver<T>, JsSink<T>) {
        let shared = Rc::new(RefCell::new(SinkShared::default()));
        (
            JsReceiver {
                shared: shared.clone(),
                _value: PhantomData,
            },
            JsSink {
                shared,
                _value: PhantomData,
            },
        )
    }
}

impl<T: Serialize> JsSink<T> {
    /// Send a value to the JavaScript. Values sent before the receiver is passed to a binding are
    /// delivered once it is.
    pub fn send(&self, value: T) -> Result<(), JsCallError> {
        let value = crate::platform::to_wire(&value)?;
        let mut shared = self.shared.borrow_mut();
        match &shared.target {
            Some(target) => target(SinkEvent::Push(value)),
            None => shared.queue.push_back(value),
        }
        Ok(())
    }
}

impl<T> Drop for JsSink<T> {
    fn drop(&mut self) {
        let mut shared = self.shared.borrow_mut();
        shared.closed = true;
        if let Some(target) = shared.target.take() {
            target(SinkEvent::Close);
        }
    }
}
