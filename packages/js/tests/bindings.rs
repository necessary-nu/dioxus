#![cfg_attr(target_arch = "wasm32", allow(dead_code))]
//! Bindings declared every way the macro accepts. On native the tests drive them against a fake
//! page; on wasm32 they only have to compile.

use dioxus_html::MountedData;
use dioxus_js::{JsCallError, JsHandle, JsReceiver, JsSender, js};
use serde::Serialize;

#[derive(Serialize)]
struct Options {
    zoom: u64,
    labels: Vec<String>,
}

#[js("(a, b) => a + b", crate = dioxus_js)]
async fn add(a: f64, b: f64) -> Result<f64, JsCallError>;

/// Any error that converts from `JsCallError` works, including `Result<T>` aliases.
#[derive(Debug, PartialEq)]
struct AppError(JsCallError);

impl From<JsCallError> for AppError {
    fn from(err: JsCallError) -> Self {
        AppError(err)
    }
}

type AppResult<T, E = AppError> = Result<T, E>;

#[js("(text) => text.length", crate = dioxus_js)]
async fn length(text: String) -> AppResult<u32>;

#[js(module = "/tests/module.js", crate = dioxus_js)]
extern "C" {
    async fn greet(name: &str) -> Result<String, JsCallError>;

    #[js(name = "watch")]
    async fn watch_clicks(
        target: &MountedData,
        events: JsSender<u32>,
        commands: JsReceiver<String>,
    ) -> Result<JsHandle, JsCallError>;

    async fn configure(options: &Options) -> Result<(), JsCallError>;
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use super::*;
    use dioxus_js::bridge::{FromPage, JsBridge, JsTransport, module_source};
    use dioxus_vdom::{Element, ScopeId, VNode, VirtualDom, provide_context, spawn};
    use serde_json::{Value, json};
    use std::{cell::RefCell, future::Future, rc::Rc, time::Duration};

    #[derive(Clone, Default)]
    struct Page(Rc<RefCell<Vec<Value>>>);

    impl JsTransport for Page {
        fn post(&self, message: String) {
            self.0
                .borrow_mut()
                .push(serde_json::from_str(&message).unwrap());
        }
    }

    impl Page {
        fn take(&self) -> Vec<Value> {
            std::mem::take(&mut self.0.borrow_mut())
        }
    }

    fn empty() -> Element {
        VNode::empty()
    }

    struct Harness {
        dom: VirtualDom,
        page: Page,
        bridge: JsBridge,
    }

    impl Harness {
        fn new() -> Self {
            let page = Page::default();
            let bridge = JsBridge::new(page.clone());
            let dom = VirtualDom::new(empty);
            dom.in_scope(ScopeId::ROOT, || provide_context(bridge.clone()));
            Self { dom, page, bridge }
        }

        fn spawn<T: 'static>(
            &self,
            call: impl Future<Output = T> + 'static,
        ) -> Rc<RefCell<Option<T>>> {
            let result = Rc::new(RefCell::new(None));
            let slot = result.clone();
            self.dom.in_scope(ScopeId::ROOT, || {
                spawn(async move {
                    *slot.borrow_mut() = Some(call.await);
                })
            });
            result
        }

        async fn settle(&mut self) {
            _ = tokio::time::timeout(Duration::from_millis(50), self.dom.wait_for_work()).await;
        }

        fn reply(&self, message: Value) {
            self.bridge
                .receive(serde_json::from_value::<FromPage>(message).unwrap());
        }
    }

    #[tokio::test]
    async fn inline_bindings_call_a_served_module() {
        let mut harness = Harness::new();
        let result = harness.spawn(add(1.5, 2.0));
        harness.settle().await;

        let ops = harness.page.take();
        assert_eq!(ops.len(), 1);
        let call = &ops[0];
        assert_eq!(call["op"], "call");
        assert_eq!(call["export"], "__dioxus_js");
        assert_eq!(call["args"], json!([{ "value": 1.5 }, { "value": 2.0 }]));
        let file = format!("{}.js", call["module"].as_str().unwrap());
        assert_eq!(
            module_source(&file),
            Some("export const __dioxus_js = ((a, b) => a + b);\n")
        );

        harness.reply(json!({ "request": call["request"], "ok": { "value": 3.5 } }));
        harness.settle().await;
        assert_eq!(*result.borrow(), Some(Ok(3.5)));
    }

    #[tokio::test]
    async fn module_bindings_call_their_export() {
        let mut harness = Harness::new();
        let greeting = harness.spawn(greet("dioxus"));
        let configured = harness.spawn(async {
            let options = Options {
                zoom: u64::MAX,
                labels: vec!["a".into()],
            };
            configure(&options).await
        });
        harness.settle().await;

        let ops = harness.page.take();
        assert_eq!(ops[0]["export"], "greet");
        assert_eq!(ops[0]["args"], json!([{ "value": "dioxus" }]));
        assert_eq!(ops[1]["export"], "configure");
        assert_eq!(
            ops[1]["args"],
            json!([{ "value": { "zoom": u64::MAX, "labels": ["a"] } }])
        );
        let file = format!("{}.js", ops[0]["module"].as_str().unwrap());
        assert_eq!(module_source(&file), Some(include_str!("module.js")));

        harness.reply(json!({ "request": ops[0]["request"], "ok": { "value": "hello dioxus" } }));
        harness.reply(json!({ "request": ops[1]["request"], "err": "no" }));
        harness.settle().await;
        assert_eq!(*greeting.borrow(), Some(Ok("hello dioxus".to_string())));
        assert_eq!(
            *configured.borrow(),
            Some(Err(JsCallError::Exception("no".to_string())))
        );
    }

    #[tokio::test]
    async fn results_must_match_the_rust_type() {
        let mut harness = Harness::new();
        let result = harness.spawn(add(1.0, 2.0));
        harness.settle().await;
        let request = harness.page.take()[0]["request"].clone();
        harness.reply(json!({ "request": request, "ok": { "value": "three" } }));
        harness.settle().await;
        assert!(matches!(
            *result.borrow(),
            Some(Err(JsCallError::Conversion(_)))
        ));
    }

    #[tokio::test]
    async fn channels_and_handles() {
        let mut harness = Harness::new();
        let element = MountedData::new(harness.bridge.element(dioxus_vdom::ElementId::from_raw(7)));
        let (events, mut clicks) = JsSender::<u32>::new();
        let (commands, sink) = JsReceiver::<String>::new();
        // Sent before the call: delivered once the receiver reaches the page.
        sink.send("first".to_string()).unwrap();
        let handle = harness.spawn(async move { watch_clicks(&element, events, commands).await });
        harness.settle().await;

        let ops = harness.page.take();
        let call = ops.iter().find(|op| op["op"] == "call").unwrap();
        assert_eq!(call["export"], "watch");
        let args = call["args"].as_array().unwrap();
        assert_eq!(args[0], json!({ "element": 7 }));
        let events_channel = args[1]["sender"].as_u64().unwrap();
        let commands_channel = args[2]["receiver"].as_u64().unwrap();
        assert!(
            ops.contains(&json!({ "op": "push", "channel": commands_channel, "value": "first" }))
        );

        harness.reply(json!({ "request": call["request"], "ok": { "handle": 4 } }));
        harness.settle().await;
        let handle = handle.borrow_mut().take().unwrap().unwrap();

        harness.reply(json!({ "channel": events_channel, "value": 1 }));
        assert_eq!(clicks.next().await, Some(1));

        sink.send("second".to_string()).unwrap();
        drop(sink);
        drop(handle);
        drop(clicks);
        assert_eq!(
            harness.page.take(),
            [
                json!({ "op": "push", "channel": commands_channel, "value": "second" }),
                json!({ "op": "close", "channel": commands_channel }),
                json!({ "op": "dispose", "handle": 4 }),
                json!({ "op": "close", "channel": events_channel }),
            ]
        );
    }

    #[tokio::test]
    async fn bindings_return_any_error_that_converts() {
        let mut dom = VirtualDom::new(empty);
        let result = Rc::new(RefCell::new(None));
        let slot = result.clone();
        dom.in_scope(ScopeId::ROOT, || {
            spawn(async move { *slot.borrow_mut() = Some(length("four".into()).await) })
        });
        _ = tokio::time::timeout(Duration::from_millis(50), dom.wait_for_work()).await;
        assert_eq!(
            *result.borrow(),
            Some(Err(AppError(JsCallError::Unsupported)))
        );
    }

    #[tokio::test]
    async fn bindings_need_a_page() {
        let mut dom = VirtualDom::new(empty);
        let result = Rc::new(RefCell::new(None));
        let slot = result.clone();
        dom.in_scope(ScopeId::ROOT, || {
            spawn(async move { *slot.borrow_mut() = Some(add(1.0, 2.0).await) })
        });
        _ = tokio::time::timeout(Duration::from_millis(50), dom.wait_for_work()).await;
        assert_eq!(*result.borrow(), Some(Err(JsCallError::Unsupported)));
    }
}
