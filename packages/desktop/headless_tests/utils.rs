#![allow(unused)] // for whatever reason, the compiler is not recognizing the use of these functions

use dioxus::prelude::*;
use dioxus_vdom::Element;

pub fn check_app_exits(app: fn() -> Element) {
    use dioxus_desktop::Config;
    use dioxus_desktop::tao::window::WindowBuilder;
    // This is a deadman's switch to ensure that the app exits
    let should_panic = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let should_panic_clone = should_panic.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(60));
        if should_panic_clone.load(std::sync::atomic::Ordering::SeqCst) {
            eprintln!("App did not exit in time");
            std::process::exit(exitcode::SOFTWARE);
        }
    });

    dioxus::LaunchBuilder::desktop()
        .with_cfg(Config::new().with_window(WindowBuilder::new().with_visible(false)))
        .launch(app);

    // Stop deadman's switch
    should_panic.store(false, std::sync::atomic::Ordering::SeqCst);
}

pub static EXPECTED_EVENTS: GlobalSignal<usize> = Signal::global(|| 0);

#[dioxus::js(module = "/headless_tests/events.js")]
extern "C" {
    /// Dispatch the event `events.js` defines for the element with this id.
    pub async fn dispatch(id: &str) -> Result<(), JsCallError>;
    /// The innerHTML of the element with this id, once it exists.
    #[js(name = "innerHtml")]
    pub async fn inner_html(id: &str) -> Result<String, JsCallError>;
}

pub fn mock_event(id: &'static str) {
    use_hook(move || {
        EXPECTED_EVENTS.with_mut(|x| *x += 1);

        spawn(async move {
            // We need to wait for edits to be applied before we can send the event
            // Sometimes (windows...) this takes a while
            // we should really be running this check when mounted
            tokio::time::sleep(std::time::Duration::from_millis(10000)).await;

            dispatch(id).await.unwrap();
        });
    })
}
