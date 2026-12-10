use std::sync::Arc;

use crate::{LiveViewError, LiveViewSocket, LiveviewRouter, client_js, interpreter_glue};
use axum::{
    Router,
    extract::{
        Path, WebSocketUpgrade,
        ws::{Message, WebSocket},
    },
    http::{StatusCode, header},
    response::{Html, IntoResponse, Response},
    routing::*,
};
use futures_util::{SinkExt, StreamExt};

/// Convert an Axum WebSocket into a `LiveViewSocket`.
///
/// This is required to launch a LiveView app using the Axum web framework.
pub fn axum_socket(ws: WebSocket) -> impl LiveViewSocket {
    ws.map(transform_rx)
        .with(transform_tx)
        .sink_map_err(|_| LiveViewError::SendingFailed)
}

fn transform_rx(message: Result<Message, axum::Error>) -> Result<Vec<u8>, LiveViewError> {
    message
        .map_err(|_| LiveViewError::SendingFailed)?
        .into_text()
        .map(|s| s.as_str().into())
        .map_err(|_| LiveViewError::SendingFailed)
}

async fn transform_tx(message: Vec<u8>) -> Result<Message, axum::Error> {
    Ok(Message::Binary(message.into()))
}

/// Serve the JavaScript module of a `#[js]` binding, for routers that do not use
/// [`LiveviewRouter`]. Mount it at `__dioxus/js/{file}` next to the websocket route: for a
/// websocket at `/app/ws`, at `/app/__dioxus/js/{file}`.
pub async fn serve_js_module(Path(file): Path<String>) -> Response {
    match dioxus_js::bridge::module_source(&file) {
        Some(source) => ([(header::CONTENT_TYPE, "text/javascript")], source).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// Serve the LiveView client, for routers that do not use [`LiveviewRouter`]. Mount it at
/// [`CLIENT_PATH`](crate::CLIENT_PATH) next to the websocket route: for a websocket at `/app/ws`,
/// at `/app/__dioxus/liveview.js`.
pub async fn serve_client_js() -> Response {
    ([(header::CONTENT_TYPE, "text/javascript")], client_js()).into_response()
}

impl LiveviewRouter for Router {
    fn create_default_liveview_router() -> Self {
        Router::new()
    }

    fn with_virtual_dom(
        self,
        route: &str,
        app: impl Fn() -> dioxus_vdom::VirtualDom + Send + Sync + 'static,
    ) -> Self {
        let view = crate::LiveViewPool::new();

        let prefix = match route.trim_matches('/') {
            "" => String::new(),
            route => format!("/{route}"),
        };
        let ws_path = format!("{prefix}/ws");
        let module_path = format!("{prefix}/__dioxus/js/{{file}}");
        let client_path = format!("{prefix}/{}", crate::CLIENT_PATH);
        let title = crate::app_title();

        let index_page_with_glue = move |glue: &str| {
            Html(format!(
                r#"
        <!DOCTYPE html>
        <html>
            <head><title>{title}</title></head>
            <body><div id="main"></div></body>
            {glue}
        </html>
        "#,
            ))
        };

        let app = Arc::new(app);
        // The catch-all serves the app's own routes; it does not match the prefix itself.
        let root = match prefix.as_str() {
            "" => "/".to_string(),
            prefix => prefix.to_string(),
        };
        let route = format!("{prefix}/{{*route}}");
        let index = {
            let ws_path = ws_path.clone();
            move || async move { index_page_with_glue(&interpreter_glue(&ws_path)) }
        };

        self.route(
            &ws_path,
            get(move |ws: WebSocketUpgrade| async move {
                let app = app.clone();
                ws.on_upgrade(move |socket| async move {
                    _ = view
                        .launch_virtualdom(axum_socket(socket), move || app())
                        .await;
                })
            }),
        )
        .route(&module_path, get(serve_js_module))
        .route(&client_path, get(serve_client_js))
        .route(&root, get(index.clone()))
        .route(&route, get(index))
    }

    async fn start(self, address: impl Into<std::net::SocketAddr>) {
        let listener = tokio::net::TcpListener::bind(address.into()).await.unwrap();
        if let Err(err) = axum::serve(listener, self.into_make_service()).await {
            eprintln!("Failed to start axum server: {}", err);
        }
    }
}
