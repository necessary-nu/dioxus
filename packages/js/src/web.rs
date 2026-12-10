//! Bindings on web: the macro imports the binding's JavaScript with wasm-bindgen, and these helpers
//! convert its arguments and results.

use dioxus_html::MountedData;
use js_sys::Promise;
use serde::{Serialize, de::DeserializeOwned};
use wasm_bindgen::{JsCast, JsValue, closure::Closure, prelude::wasm_bindgen};
use wasm_bindgen_futures::JsFuture;

use crate::{
    JsCallError, JsHandle, JsReceiver, JsSender,
    channel::{SinkEvent, SinkShared},
};

pub(crate) type Wire = JsValue;

pub(crate) fn to_wire<T: Serialize + ?Sized>(value: &T) -> Result<Wire, JsCallError> {
    to_js(value)
}

#[wasm_bindgen(module = "/src/web.js")]
extern "C" {
    type ChannelEnd;

    fn sender(deliver: &Closure<dyn FnMut(JsValue)>) -> ChannelEnd;
    fn receiver() -> ChannelEnd;

    #[wasm_bindgen(method, getter)]
    fn handle(this: &ChannelEnd) -> JsValue;
    #[wasm_bindgen(method)]
    fn push(this: &ChannelEnd, value: JsValue);
    #[wasm_bindgen(method)]
    fn close(this: &ChannelEnd);
}

/// A value the binding receives as its JSON form: objects for structs and maps, arrays for
/// sequences.
pub fn to_js<T: Serialize + ?Sized>(value: &T) -> Result<JsValue, JsCallError> {
    value
        .serialize(&serde_wasm_bindgen::Serializer::json_compatible())
        .map_err(|err| JsCallError::Conversion(err.to_string()))
}

/// An element the binding receives as the DOM node.
pub fn element_to_js(element: &MountedData) -> Result<JsValue, JsCallError> {
    element
        .downcast::<web_sys::Element>()
        .map(|element| element.clone().into())
        .ok_or_else(|| {
            JsCallError::Conversion("the MountedData does not belong to this page".to_string())
        })
}

/// A sender the binding receives as `{ send(value) }`.
pub fn sender_to_js<T: DeserializeOwned + 'static>(sender: JsSender<T>) -> JsValue {
    let JsSender { tx, link } = sender;
    let deliver = Closure::<dyn FnMut(JsValue)>::new(move |value: JsValue| {
        match serde_wasm_bindgen::from_value(value) {
            Ok(value) => _ = tx.unbounded_send(value),
            Err(err) => tracing::error!("A binding sent a value Rust could not read: {err}"),
        }
    });
    let end = self::sender(&deliver);
    let handle = end.handle();
    link.on_close(move || {
        end.close();
        drop(deliver);
    });
    handle
}

/// A receiver the binding receives as `{ recv() }`.
pub fn receiver_to_js<T: 'static>(receiver: JsReceiver<T>) -> JsValue {
    let end = self::receiver();
    let handle = end.handle();
    SinkShared::bind(&receiver.shared, move |event| match event {
        SinkEvent::Push(value) => end.push(value),
        SinkEvent::Close => end.close(),
    });
    handle
}

/// Wait for what the binding returned, whether a promise or a plain value.
pub async fn settle(result: Result<JsValue, JsValue>) -> Result<JsValue, JsCallError> {
    let value = result.map_err(exception)?;
    JsFuture::from(Promise::resolve(&value))
        .await
        .map_err(exception)
}

fn exception(err: JsValue) -> JsCallError {
    let message = match err.dyn_ref::<js_sys::Error>() {
        Some(err) => String::from(err.message()),
        None => err.as_string().unwrap_or_else(|| format!("{err:?}")),
    };
    JsCallError::Exception(message)
}

/// The binding's result as a `T`.
pub fn from_js<T: DeserializeOwned>(value: JsValue) -> Result<T, JsCallError> {
    serde_wasm_bindgen::from_value(value).map_err(|err| JsCallError::Conversion(err.to_string()))
}

/// Ignore the binding's result. A function it returned is not called: on web nothing else holds it.
pub fn unit_from_js(_value: JsValue) -> Result<(), JsCallError> {
    Ok(())
}

/// The function the binding returned, as a handle that calls it when dropped.
pub fn handle_from_js(value: JsValue) -> Result<JsHandle, JsCallError> {
    let dispose: js_sys::Function = value.dyn_into().map_err(|_| {
        JsCallError::Conversion("a binding returning JsHandle must return a function".to_string())
    })?;
    Ok(JsHandle::new(move || {
        if let Err(err) = dispose.call0(&JsValue::NULL) {
            tracing::error!("A binding's cleanup threw: {}", exception(err));
        }
    }))
}
