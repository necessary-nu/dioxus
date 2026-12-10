//! Bindings on renderers whose Rust runs outside the page: each call is a `call` operation sent
//! over the page's [`JsBridge`].

use dioxus_html::MountedData;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;

use crate::{
    JsCallError, JsHandle, JsReceiver, JsSender,
    bridge::{CallReply, JsBridge, JsModule, PageOp, WireArg, element_id},
    channel::{SinkEvent, SinkShared},
};

pub(crate) type Wire = Value;

pub(crate) fn to_wire<T: Serialize + ?Sized>(value: &T) -> Result<Wire, JsCallError> {
    serde_json::to_value(value).map_err(|err| JsCallError::Conversion(err.to_string()))
}

/// One argument of a binding call, converted once the call knows its page.
pub struct Arg(ArgKind);

enum ArgKind {
    Value(Result<Value, JsCallError>),
    Element(Option<usize>),
    Bind(Box<dyn FnOnce(&JsBridge) -> WireArg>),
}

impl Arg {
    /// A value the page receives as its JSON form.
    pub fn value<T: Serialize + ?Sized>(value: &T) -> Self {
        Self(ArgKind::Value(to_wire(value)))
    }

    /// An element the page receives as the DOM node.
    pub fn element(element: &MountedData) -> Self {
        Self(ArgKind::Element(element_id(element)))
    }

    /// A sender the page receives as `{ send(value) }`.
    pub fn sender<T: DeserializeOwned + 'static>(sender: JsSender<T>) -> Self {
        Self(ArgKind::Bind(Box::new(move |bridge| {
            let id = bridge.next_id();
            let JsSender { tx, link } = sender;
            bridge.open_channel(
                id,
                Box::new(move |value| match serde_json::from_value(value) {
                    Ok(value) => tx.unbounded_send(value).is_ok(),
                    Err(err) => {
                        tracing::error!("A binding sent a value Rust could not read: {err}");
                        true
                    }
                }),
            );
            let bridge = bridge.downgrade();
            link.on_close(move || {
                if let Some(bridge) = bridge.upgrade() {
                    bridge.close_channel(id);
                }
            });
            WireArg::Sender(id)
        })))
    }

    /// A receiver the page receives as `{ recv() }`.
    pub fn receiver<T: 'static>(receiver: JsReceiver<T>) -> Self {
        Self(ArgKind::Bind(Box::new(move |bridge| {
            let id = bridge.next_id();
            let weak = bridge.downgrade();
            SinkShared::bind(&receiver.shared, move |event| {
                let Some(bridge) = weak.upgrade() else {
                    return;
                };
                match event {
                    SinkEvent::Push(value) => bridge.post(&PageOp::Push { channel: id, value }),
                    SinkEvent::Close => bridge.post(&PageOp::Close { channel: id }),
                }
            });
            WireArg::Receiver(id)
        })))
    }
}

/// What the page answered to a binding call.
pub struct Reply {
    bridge: JsBridge,
    reply: CallReply,
}

/// Call `export` of `module` in the current scope's page.
pub async fn call(
    module: &'static JsModule,
    export: &'static str,
    args: Vec<Arg>,
) -> Result<Reply, JsCallError> {
    let bridge = JsBridge::current().ok_or(JsCallError::Unsupported)?;
    let mut wire = Vec::with_capacity(args.len());
    for Arg(arg) in args {
        wire.push(match arg {
            ArgKind::Value(value) => WireArg::Value(value?),
            ArgKind::Element(Some(id)) => WireArg::Element(id),
            ArgKind::Element(None) => {
                return Err(JsCallError::Conversion(
                    "the MountedData does not belong to this page".to_string(),
                ));
            }
            ArgKind::Bind(bind) => bind(&bridge),
        });
    }
    let module = module.register();
    let reply = bridge
        .request(|request| PageOp::Call {
            request,
            module,
            export,
            args: wire,
        })
        .await?;
    let reply =
        serde_json::from_value(reply).map_err(|err| JsCallError::Conversion(err.to_string()))?;
    Ok(Reply { bridge, reply })
}

impl Reply {
    /// The answer as a `T`.
    pub fn value<T: DeserializeOwned>(self) -> Result<T, JsCallError> {
        match self.reply {
            CallReply::Value(value) => serde_json::from_value(value)
                .map_err(|err| JsCallError::Conversion(err.to_string())),
            CallReply::Handle(handle) => {
                drop(self.handle_for(handle));
                Err(JsCallError::Conversion(
                    "the binding returned a function where Rust expected a value".to_string(),
                ))
            }
        }
    }

    /// Ignore the answer. A function the binding returned is disposed right away.
    pub fn unit(self) -> Result<(), JsCallError> {
        if let CallReply::Handle(handle) = self.reply {
            drop(self.handle_for(handle));
        }
        Ok(())
    }

    /// The function the binding returned, as a handle that disposes it when dropped.
    pub fn handle(self) -> Result<JsHandle, JsCallError> {
        match self.reply {
            CallReply::Handle(handle) => Ok(self.handle_for(handle)),
            CallReply::Value(_) => Err(JsCallError::Conversion(
                "a binding returning JsHandle must return a function".to_string(),
            )),
        }
    }

    fn handle_for(&self, handle: u64) -> JsHandle {
        let bridge = self.bridge.downgrade();
        JsHandle::new(move || {
            if let Some(bridge) = bridge.upgrade() {
                bridge.post(&PageOp::Dispose { handle });
            }
        })
    }
}
