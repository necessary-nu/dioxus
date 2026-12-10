/// Cleanup that a binding handed back to Rust.
///
/// A binding whose Rust return type is `JsHandle` must return a function from its JavaScript.
/// Dropping the handle calls that function, so listeners and timers a binding installs live exactly
/// as long as the handle. Keep it in a hook to tie it to a component:
///
/// ```rust, ignore
/// #[dioxus::js("(el) => { const o = new ResizeObserver(..); o.observe(el); return () => o.disconnect(); }")]
/// async fn observe(el: &MountedData) -> Result<JsHandle, JsCallError>;
///
/// let mut observer = use_signal(|| None);
/// // in onmounted: observer.set(Some(observe(&event).await?));
/// ```
pub struct JsHandle {
    dispose: Option<Box<dyn FnOnce()>>,
}

impl JsHandle {
    pub(crate) fn new(dispose: impl FnOnce() + 'static) -> Self {
        Self {
            dispose: Some(Box::new(dispose)),
        }
    }

    /// Let the JavaScript side live for the rest of the page's life instead of cleaning up.
    pub fn forget(mut self) {
        self.dispose = None;
    }
}

impl Drop for JsHandle {
    fn drop(&mut self) {
        if let Some(dispose) = self.dispose.take() {
            dispose();
        }
    }
}

impl std::fmt::Debug for JsHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JsHandle").finish_non_exhaustive()
    }
}
