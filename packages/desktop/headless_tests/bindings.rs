use dioxus::prelude::*;
use dioxus_desktop::window;

#[path = "./utils.rs"]
mod utils;

pub fn main() {
    #[cfg(not(windows))]
    utils::check_app_exits(app);
}

#[dioxus::js(module = "/headless_tests/bindings.js")]
extern "C" {
    async fn double(
        values: JsReceiver<i32>,
        doubled: JsSender<i32>,
        count: u32,
    ) -> Result<(), JsCallError>;
    #[js(name = "tagName")]
    async fn tag_name(element: &MountedData) -> Result<String, JsCallError>;
    #[js(name = "metaContent")]
    async fn meta_content(name: &str) -> Result<Option<String>, JsCallError>;
}

#[dioxus::js("() => [1, 2, 3]")]
async fn list() -> Result<Vec<i32>, JsCallError>;

#[dioxus::js("() => {}")]
async fn nothing() -> Result<(), JsCallError>;

#[dioxus::js("() => { throw new Error('nope'); }")]
async fn throws() -> Result<(), JsCallError>;

#[dioxus::js("(key) => window.dispatchEvent(new KeyboardEvent('keydown', { key }))")]
async fn press(key: &str) -> Result<(), JsCallError>;

static DOUBLED: GlobalSignal<usize> = Signal::global(|| 0);
static CHECKS: GlobalSignal<usize> = Signal::global(|| 0);
const EXPECTED_CHECKS: usize = 6;

fn app() -> Element {
    // Stream 100 values through the page and back.
    use_future(|| async {
        let (values, sink) = JsReceiver::new();
        let (doubled, mut results) = JsSender::new();
        spawn(async move { double(values, doubled, 100).await.unwrap() });
        for i in 0..100 {
            sink.send(i).unwrap();
            assert_eq!(results.next().await, Some(i * 2));
            DOUBLED.with_mut(|x| *x += 1);
        }
    });

    use_future(|| async {
        assert_eq!(list().await.unwrap(), vec![1, 2, 3]);
        CHECKS.with_mut(|x| *x += 1);
    });

    use_future(|| async {
        nothing().await.unwrap();
        CHECKS.with_mut(|x| *x += 1);
        // Give the window listener time to attach before dispatching to it.
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        press("q").await.unwrap();
    });

    use_future(|| async {
        assert_eq!(
            throws().await,
            Err(JsCallError::Exception("nope".to_string()))
        );
        CHECKS.with_mut(|x| *x += 1);
    });

    use_memo(|| {
        println!("expected 100 doubled, found {}", DOUBLED());
        println!("expected {EXPECTED_CHECKS} checks, found {}", CHECKS());
        if DOUBLED() == 100 && CHECKS() == EXPECTED_CHECKS {
            window().close();
        }
    });

    rsx! {
        document::Window {
            onkeydown: move |event: KeyboardEvent| {
                assert_eq!(event.key(), Key::Character("q".to_string()));
                CHECKS.with_mut(|x| *x += 1);
            }
        }
        document::Meta { name: "dioxus-test", content: "meta value" }
        section {
            onmounted: move |event| async move {
                assert_eq!(tag_name(&event).await.unwrap(), "section");
                CHECKS.with_mut(|x| *x += 1);
                // The meta tag is created after the first render commits.
                for _ in 0..50 {
                    if let Some(content) = meta_content("dioxus-test").await.unwrap() {
                        assert_eq!(content, "meta value");
                        CHECKS.with_mut(|x| *x += 1);
                        return;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                }
                panic!("the meta tag never reached the head");
            }
        }
    }
}
