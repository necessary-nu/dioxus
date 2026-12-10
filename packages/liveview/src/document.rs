use dioxus_document::{Document, GlobalHandler, GlobalListener, ListenerTarget};
use dioxus_history::History;
use dioxus_js::bridge::JsBridge;
use dioxus_vdom::ScopeId;
use dioxus_vdom::queue_effect;
use serde::Serialize;
use std::rc::Rc;

use crate::history::{LiveviewHistory, PopState};

/// Provides the LiveviewDocument and LiveviewHistory through [`dioxus_vdom::Runtime::provide_context`].
pub(crate) fn init_document(
    bridge: JsBridge,
    popstate: tokio::sync::mpsc::UnboundedReceiver<PopState>,
) {
    let rt = dioxus_vdom::Runtime::current();
    let provider: Rc<dyn Document> = Rc::new(LiveviewDocument {
        bridge: bridge.clone(),
    });
    rt.provide_context(ScopeId::ROOT, provider);
    let history: Rc<dyn History> = Rc::new(LiveviewHistory::new(bridge, popstate));
    rt.provide_context(ScopeId::ROOT, history);
}

/// LiveView's own operations for the page's dispatcher, alongside the shared ones in
/// [`dioxus_js::bridge`].
#[derive(Serialize)]
#[serde(tag = "op", rename_all = "camelCase")]
enum LiveviewOp<'a> {
    Title { title: &'a str },
}

/// The LiveView renderer's document, which drives the client page through its bridge.
#[derive(Clone)]
pub struct LiveviewDocument {
    bridge: JsBridge,
}

impl Document for LiveviewDocument {
    fn set_title(&self, title: String) {
        let bridge = self.bridge.clone();
        queue_effect(move || bridge.post(&LiveviewOp::Title { title: &title }));
    }

    fn create_head_element(
        &self,
        name: &str,
        attributes: &[(&str, String)],
        contents: Option<String>,
    ) {
        let bridge = self.bridge.clone();
        let name = name.to_string();
        let attributes: Vec<_> = attributes
            .iter()
            .map(|(key, value)| (key.to_string(), value.clone()))
            .collect();
        // Head elements are created after the render that declared them commits, so a suspended
        // component never adds them.
        queue_effect(move || {
            let attributes: Vec<_> = attributes
                .iter()
                .map(|(key, value)| (key.as_str(), value.clone()))
                .collect();
            bridge.create_head_element(&name, &attributes, contents.as_deref());
        });
    }

    fn add_global_listener(
        &self,
        target: ListenerTarget,
        event: &'static str,
        handler: GlobalHandler,
    ) -> Option<GlobalListener> {
        let listener = self.bridge.listen(target.as_str(), event, move |value| {
            handler(dioxus_js::bridge::global_event(event, value))
        });
        Some(GlobalListener::new(listener))
    }
}
