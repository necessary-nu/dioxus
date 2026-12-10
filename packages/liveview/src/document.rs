use dioxus_document::{
    Document, Eval, EvalError, Evaluator, GlobalHandler, GlobalListener, ListenerTarget,
};
use dioxus_history::History;
use dioxus_js::bridge::JsBridge;
use dioxus_vdom::ScopeId;
use dioxus_vdom::queue_effect;
use generational_box::{AnyStorage, GenerationalBox, UnsyncStorage};
use serde::Serialize;
use std::rc::Rc;

use crate::history::{LiveviewHistory, PopState};
use crate::query::{Query, QueryEngine};

/// Represents a liveview-target's JavaScript evaluator.
pub(crate) struct LiveviewEvaluator {
    query: Query<serde_json::Value>,
}

impl LiveviewEvaluator {
    /// Creates a new evaluator for liveview-based targets.
    pub fn create(query_engine: QueryEngine, js: String) -> GenerationalBox<Box<dyn Evaluator>> {
        let query = query_engine.new_query(&js);
        // We create a generational box that is owned by the query slot so that when we drop the query slot, the generational box is also dropped.
        let owner = UnsyncStorage::owner();
        let query_id = query.id;
        let query = owner.insert(Box::new(LiveviewEvaluator { query }) as Box<dyn Evaluator>);
        query_engine.active_requests.slab.borrow_mut()[query_id].owner = Some(owner);

        query
    }
}

impl Evaluator for LiveviewEvaluator {
    /// # Panics
    /// This will panic if the query is currently being awaited.
    fn poll_join(
        &mut self,
        context: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Result<serde_json::Value, EvalError>> {
        self.query
            .poll_result(context)
            .map_err(|e| EvalError::Communication(e.to_string()))
    }

    /// Sends a message to the evaluated JavaScript.
    fn send(&self, data: serde_json::Value) -> Result<(), EvalError> {
        if let Err(e) = self.query.send(data) {
            return Err(EvalError::Communication(e.to_string()));
        }
        Ok(())
    }

    /// Gets an UnboundedReceiver to receive messages from the evaluated JavaScript.
    ///
    /// # Panics
    /// This will panic if the query is currently being awaited.
    fn poll_recv(
        &mut self,
        context: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Result<serde_json::Value, EvalError>> {
        self.query
            .poll_recv(context)
            .map_err(|e| EvalError::Communication(e.to_string()))
    }
}

/// Provides the LiveviewDocument and LiveviewHistory through [`dioxus_vdom::Runtime::provide_context`].
pub(crate) fn init_document(
    bridge: JsBridge,
    popstate: tokio::sync::mpsc::UnboundedReceiver<PopState>,
) {
    let rt = dioxus_vdom::Runtime::current();
    let query = rt.consume_context::<QueryEngine>(ScopeId::ROOT).unwrap();
    let provider: Rc<dyn Document> = Rc::new(LiveviewDocument {
        query,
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

/// Reprints the liveview-target's provider of evaluators.
#[derive(Clone)]
pub struct LiveviewDocument {
    query: QueryEngine,
    bridge: JsBridge,
}

impl Document for LiveviewDocument {
    fn eval(&self, js: String) -> Eval {
        Eval::new(LiveviewEvaluator::create(self.query.clone(), js))
    }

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
