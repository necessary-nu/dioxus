use crate::{DesktopContext, WeakDesktopContext};
use dioxus_document::{Document, GlobalHandler, GlobalListener, ListenerTarget};
use dioxus_vdom::queue_effect;

/// The desktop renderer's document: the native window's title, and the webview's head and global
/// listeners.
#[derive(Clone)]
pub struct DesktopDocument {
    pub(crate) desktop_ctx: WeakDesktopContext,
}

impl DesktopDocument {
    pub fn new(desktop_ctx: DesktopContext) -> Self {
        let desktop_ctx = std::rc::Rc::downgrade(&desktop_ctx);
        Self { desktop_ctx }
    }
}

impl Document for DesktopDocument {
    fn set_title(&self, title: String) {
        if let Some(ctx) = self.desktop_ctx.upgrade() {
            ctx.set_title(&title);
        }
    }

    fn create_head_element(
        &self,
        name: &str,
        attributes: &[(&str, String)],
        contents: Option<String>,
    ) {
        let Some(context) = self.desktop_ctx.upgrade() else {
            return;
        };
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
            context
                .js
                .create_head_element(&name, &attributes, contents.as_deref());
        });
    }

    fn add_global_listener(
        &self,
        target: ListenerTarget,
        event: &'static str,
        handler: GlobalHandler,
    ) -> Option<GlobalListener> {
        let context = self.desktop_ctx.upgrade()?;
        let listener = context.js.listen(target.as_str(), event, move |value| {
            handler(dioxus_js::bridge::global_event(event, value))
        });
        Some(GlobalListener::new(listener))
    }
}
