// This test is used by playwright configured in the root of the repo

use dioxus::prelude::*;
use wasm_bindgen::prelude::*;

#[dioxus::js("() => 'hello world'")]
async fn hello() -> Result<String, JsCallError>;

#[dioxus::js("() => { throw new Error('nope'); }")]
async fn throws() -> Result<(), JsCallError>;

#[dioxus::js(
    r#"async (values, doubled) => {
    document.title = "Hello from a Dioxus binding!";
    for (let i = 0; i < 10; i++) {
        doubled.send((await values.recv()) * 2);
    }
    return "returned binding value";
}"#
)]
async fn double_ten(values: JsReceiver<i32>, doubled: JsSender<i32>)
-> Result<String, JsCallError>;

fn app() -> Element {
    let mut num = use_signal(|| 0);
    let mut binding_result = use_signal(String::new);

    rsx! {
        div {
            "hello axum! {num}"
            document::Title { "hello axum! {num}" }
            button { class: "increment-button", onclick: move |_| num += 1, "Increment" }
        }
        svg { circle { cx: 50, cy: 50, r: 40, stroke: "green", fill: "yellow" } }
        div { class: "raw-attribute-div", "raw-attribute": "raw-attribute-value" }
        div { class: "float-attribute-div", "data-ratio": 2.5, "data-whole": 3.0, "data-tiny": 0.000001 }
        div { class: "hidden-attribute-div", hidden: true }
        div {
            class: "dangerous-inner-html-div",
            dangerous_inner_html: "<p>hello dangerous inner html</p>"
        }
        input { value: "hello input" }
        div { class: "style-div", color: "red", "colored text" }
        button {
            class: "binding-button",
            onclick: move |_| async move {
                // Plain return values. Regression test for https://github.com/DioxusLabs/dioxus/issues/3655
                assert_eq!(hello().await.unwrap(), "hello world");

                // A throwing binding is an error value, not a JS exception thrown through wasm
                // (which would stop this handler before the result below is set).
                assert_eq!(throws().await, Err(JsCallError::Exception("nope".to_string())));

                // Stream values both ways while the binding runs.
                let (values, sink) = JsReceiver::new();
                let (doubled, mut results) = JsSender::new();
                let call = double_ten(values, doubled);
                let check = async move {
                    for i in 0..10 {
                        sink.send(i).unwrap();
                        assert_eq!(results.next().await, Some(i * 2));
                    }
                };
                let (result, ()) = futures::join!(call, check);
                binding_result.set(result.unwrap());
            },
            "Bindings"
        }
        div { class: "binding-result", "{binding_result}" }
        PreventDefault {}
        OnMounted {}
        PointerCapture {}
        WebSysClosure {}
        DocumentElements {}
        MergeStyles {}
        SelectMultiple {}
    }
}

#[component]
fn PreventDefault() -> Element {
    let mut text = use_signal(|| "View source".to_string());
    rsx! {
        a {
            class: "prevent-default",
            href: "https://github.com/DioxusLabs/dioxus/tree/main/packages/playwright-tests/web",
            onclick: move |evt| {
                evt.prevent_default();
                text.set("Psych!".to_string());
            },
            "{text}"
        }
    }
}

#[component]
fn OnMounted() -> Element {
    let mut mounted_triggered_count = use_signal(|| 0);
    rsx! {
        div {
            class: "onmounted-div",
            onmounted: move |_| {
                mounted_triggered_count += 1;
            },
            "onmounted was called {mounted_triggered_count} times"
        }
    }
}

#[component]
fn PointerCapture() -> Element {
    let mut mounted = use_signal(|| None::<std::rc::Rc<MountedData>>);
    let mut status = use_signal(|| "ready");
    rsx! {
        div {
            id: "pointer-capture",
            onmounted: move |event| mounted.set(Some(event.data())),
            onpointerdown: move |event| async move {
                let element = mounted().unwrap();
                element.set_pointer_capture(event.pointer_id()).await.unwrap();
                status.set("captured");
            },
            onpointermove: move |event| async move {
                if status() == "captured" {
                    let element = mounted().unwrap();
                    element.release_pointer_capture(event.pointer_id()).await.unwrap();
                    status.set("released");
                }
            },
            "{status}"
        }
        div {
            id: "pointer-capture-outside",
            onpointermove: move |_| {
                if status() == "released" {
                    status.set("outside");
                }
            },
            "Outside the capture target"
        }
    }
}

// This component tests attaching an event listener to the document with a web-sys closure
// and effect
#[component]
fn WebSysClosure() -> Element {
    static TRIGGERED: GlobalSignal<bool> = GlobalSignal::new(|| false);
    use_effect(|| {
        let window = web_sys::window().expect("window not available");

        // Assert the component contents have been mounted
        window
            .document()
            .unwrap()
            .get_element_by_id("web-sys-closure-div")
            .expect("Effects should only be run after all contents have bene mounted to the dom");

        // Make sure passing the runtime into the closure works
        let callback = Callback::new(|_| {
            assert!(!dioxus::dioxus_vdom::Runtime::current().vdom_is_rendering());
            *TRIGGERED.write() = true;
        });
        let closure: Closure<dyn Fn()> = Closure::new({
            move || {
                callback(());
            }
        });

        window
            .add_event_listener_with_callback("keydown", closure.as_ref().unchecked_ref())
            .expect("Failed to add keydown event listener");

        closure.forget();
    });

    rsx! {
        div {
            id: "web-sys-closure-div",
            if TRIGGERED() {
                "the keydown event was triggered"
            }
        }
    }
}

/// This component tests the document::* elements
#[component]
fn DocumentElements() -> Element {
    rsx! {
        document::Meta { id: "meta-head", name: "testing", data: "dioxus-meta-element" }
        document::Link {
            id: "link-head",
            rel: "stylesheet",
            href: "https://fonts.googleapis.com/css?family=Roboto+Mono"
        }
        document::Stylesheet { id: "stylesheet-head", href: "https://fonts.googleapis.com/css?family=Roboto:300,300italic,700,700italic" }
        document::Script {
            id: "script-head",
            async: true,
            r#type: "application/ld+json",
            r#"{{"@context": "https://schema.org"}}"#
        }
        // Inline JavaScript is refused, so this never reaches the page.
        document::Script { id: "inline-js", "window.inlineScriptRan = true;" }
        document::Style { id: "style-head", "body {{ font-family: 'Roboto'; }}" }

        // Test that links with same href but different rel are NOT deduplicated
        // See https://github.com/DioxusLabs/dioxus/issues/5070
        document::Link {
            id: "dedup-preload",
            rel: "preload",
            href: "dedup-test.css",
            r#as: "style",
        }
        document::Link {
            id: "dedup-stylesheet",
            rel: "stylesheet",
            href: "dedup-test.css",
        }

        // Test that links with same href AND same rel ARE deduplicated
        document::Link {
            id: "dedup-first",
            rel: "stylesheet",
            href: "dedup-same.css",
        }
        document::Link {
            id: "dedup-second",
            rel: "stylesheet",
            href: "dedup-same.css",
        }
    }
}

// Regression test for https://github.com/DioxusLabs/dioxus/issues/3887
#[component]
fn MergeStyles() -> Element {
    let px = 100;

    rsx! {
        div {
            id: "merge-styles-div",
            style: "width: {px}px; height: {px}px",
            background_color: "red",
        }
    }
}

// Select elements have odd default behavior when you set the multiple attribute after mounting the element
// Regression test for https://github.com/DioxusLabs/dioxus/issues/3185
#[component]
fn SelectMultiple() -> Element {
    rsx! {
        select {
            id: "static-multiple-select",
            // This is static and will be set in the template
            multiple: "true",
            option { label: "Value1", value: "1" }
            option { label: "Value2", value: "2" }
        }

        select {
            id: "dynamic-multiple-select",
            // This is dynamic and will be set after it is mounted
            multiple: true,
            option { label: "Value1", value: "1" }
            option { label: "Value2", value: "2" }
        }
    }
}

fn main() {
    dioxus::logger::init(tracing::Level::TRACE).expect("failed to initialize logger");
    dioxus::launch(app);
}
