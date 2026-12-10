// This test is used by playwright configured in the root of the repo

use axum::{Router, extract::ws::WebSocketUpgrade, response::Html, routing::get};
use dioxus::{logger::tracing::Level, prelude::*};

fn app() -> Element {
    let mut num = use_signal(|| 0);

    rsx! {
        div {
            "hello axum! {num}"
            button { onclick: move |_| num += 1, "Increment" }
        }
        svg { circle { cx: 50, cy: 50, r: 40, stroke: "green", fill: "yellow" } }
        div { class: "raw-attribute-div", "raw-attribute": "raw-attribute-value" }
        div { class: "hidden-attribute-div", hidden: true }
        div {
            class: "dangerous-inner-html-div",
            dangerous_inner_html: "<p>hello dangerous inner html</p>"
        }
        input { value: "hello input" }
        div { class: "style-div", color: "red", "colored text" }
        OnMounted {}
        EvalRecv {}
        Head {}
        MountedQueries {}
        HistoryButtons {}
        Bindings {}
    }
}

#[dioxus::js("(a, b) => ({ sum: a + b, product: a * b })")]
async fn arithmetic(a: f64, b: f64) -> Result<Arithmetic, JsError>;

#[derive(serde::Deserialize)]
struct Arithmetic {
    sum: f64,
    product: f64,
}

#[dioxus::js(module = "/js/bindings.js")]
extern "C" {
    async fn describe(element: &MountedData, label: &str) -> Result<String, JsError>;
    async fn watch(
        element: &MountedData,
        clicks: JsSender<u32>,
        commands: JsReceiver<String>,
    ) -> Result<JsHandle, JsError>;
    async fn fail() -> Result<(), JsError>;
}

#[component]
fn Bindings() -> Element {
    let mut results = use_signal(Vec::<String>::new);
    let mut watcher = use_signal(|| None::<(JsHandle, JsSink<String>)>);
    rsx! {
        div {
            class: "binding-target",
            onmounted: move |event| async move {
                let tag = describe(&event, "mounted").await.unwrap();
                let Arithmetic { sum, product } = arithmetic(3.0, 4.0).await.unwrap();
                let failed = fail().await.unwrap_err();
                results.write().push(format!("{tag} {sum} {product} {failed}"));

                let (clicks, mut click_stream) = JsSender::new();
                let (commands, sink) = JsReceiver::new();
                sink.send("ready".to_string()).unwrap();
                let handle = watch(&event, clicks, commands).await.unwrap();
                watcher.set(Some((handle, sink)));
                while let Some(count) = click_stream.next().await {
                    results.write().push(format!("click {count}"));
                    if let Some((_, sink)) = &*watcher.read() {
                        sink.send(format!("clicked {count}")).unwrap();
                    }
                }
            },
            "binding target"
        }
        button { class: "binding-dispose", onclick: move |_| watcher.set(None), "dispose" }
        for result in results() {
            div { class: "binding-result", "{result}" }
        }
    }
}

#[component]
fn Head() -> Element {
    rsx! {
        document::Title { "LiveView title" }
        document::Meta { name: "dioxus-test", content: "meta value" }
    }
}

#[component]
fn MountedQueries() -> Element {
    let mut size = use_signal(String::new);
    rsx! {
        div {
            class: "mounted-query-div",
            style: "width: 120px; height: 30px;",
            onmounted: move |event| async move {
                let rect = event.get_client_rect().await.unwrap();
                event.set_focus(true).await.unwrap();
                size.set(format!("{}x{}", rect.width(), rect.height()));
            },
            "{size}"
        }
    }
}

#[component]
fn HistoryButtons() -> Element {
    rsx! {
        button {
            class: "history-push-button",
            onclick: move |_| dioxus::history::history().push("/pushed?x=1#y".to_string()),
            "push"
        }
    }
}

#[component]
fn EvalRecv() -> Element {
    let mut received = use_signal(String::new);
    rsx! {
        button {
            class: "eval-recv-button",
            onclick: move |_| async move {
                let eval = document::eval("return (await dioxus.recv()) * 2;");
                // Send only once `recv` is already waiting in the page.
                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                eval.send(21).unwrap();
                let doubled: i32 = eval.join().await.unwrap();
                received.set(doubled.to_string());
            },
            "eval recv"
        }
        div { class: "eval-recv-result", "{received}" }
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

#[tokio::main]
async fn main() {
    _ = dioxus::logger::init(Level::DEBUG);

    let addr: std::net::SocketAddr = ([127, 0, 0, 1], 3030).into();

    let view = dioxus_liveview::LiveViewPool::new();

    let app = Router::new()
        .route(
            "/",
            get(move || async move {
                Html(format!(
                    r#"
            <!DOCTYPE html>
            <html>
                <head> <title>Dioxus LiveView with axum</title>  </head>
                <body> <div id="main"></div> </body>
                {glue}
            </html>
            "#,
                    glue = dioxus_liveview::interpreter_glue(&format!("ws://{addr}/ws"))
                ))
            }),
        )
        .route(
            "/__dioxus/js/{file}",
            get(dioxus_liveview::serve_js_module),
        )
        .route(
            "/ws",
            get(move |ws: WebSocketUpgrade| async move {
                ws.on_upgrade(move |socket| async move {
                    _ = view.launch(dioxus_liveview::axum_socket(socket), app).await;
                })
            }),
        );

    println!("Listening on http://{addr}");

    let listener = tokio::net::TcpListener::bind(&addr).await.unwrap();
    axum::serve(listener, app.into_make_service())
        .await
        .unwrap();
}
