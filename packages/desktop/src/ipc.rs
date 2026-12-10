use serde::{Deserialize, Serialize};
use tao::window::WindowId;

#[non_exhaustive]
#[derive(Debug, Clone)]
pub enum UserWindowEvent {
    /// A global hotkey event
    #[cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]
    GlobalHotKeyEvent(global_hotkey::GlobalHotKeyEvent),

    #[cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]
    MudaMenuEvent(muda::MenuEvent),

    #[cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]
    TrayIconEvent(tray_icon::TrayIconEvent),

    #[cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]
    TrayMenuEvent(tray_icon::menu::MenuEvent),

    /// Poll the shared VirtualDom.
    Poll,

    /// Handle an ipc message eminating from the window.postMessage of a given webview
    Ipc {
        id: WindowId,
        msg: IpcMessage,
    },

    /// Handle a hotreload event, basically telling us to update our templates
    #[cfg(all(feature = "devtools", debug_assertions))]
    HotReloadEvent(dioxus_devtools::DevserverMsg),

    // Windows-only drag-n-drop fix events.
    WindowsDragDrop(WindowId),
    WindowsDragOver(WindowId, i32, i32),
    WindowsDragLeave(WindowId),

    /// Create a new window
    NewWindow,

    /// Request that a given window close, honoring its close behavior and component lifecycle.
    RequestWindowClose(WindowId),

    /// Destroy a native window after its Dioxus owner has released the portal.
    DestroyWindow(WindowId),

    /// Gracefully shutdown the entire app
    Shutdown,
}

/// A message struct that manages the communication between the webview and the eventloop code
///
/// This needs to be serializable across the JS boundary, so the method names and structs are sensitive.
#[derive(Deserialize, Serialize, Debug, Clone)]
pub struct IpcMessage {
    method: String,
    params: serde_json::Value,
}

/// A set of known messages that we need to respond to
#[derive(Deserialize, Serialize, Debug, Clone)]
pub enum IpcMethod<'a> {
    UserEvent,
    Query,
    Js,
    BrowserOpen,
    Initialize,
    Other(&'a str),
}

impl IpcMessage {
    pub(crate) fn method(&self) -> IpcMethod<'_> {
        match self.method.as_str() {
            "user_event" => IpcMethod::UserEvent,
            "query" => IpcMethod::Query,
            "js" => IpcMethod::Js,
            "browser_open" => IpcMethod::BrowserOpen,
            "initialize" => IpcMethod::Initialize,
            _ => IpcMethod::Other(&self.method),
        }
    }

    pub(crate) fn params(self) -> serde_json::Value {
        self.params
    }
}

/// Desktop's own operations for the page's dispatcher, alongside the shared ones in
/// [`dioxus_js::bridge`].
#[derive(Serialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub(crate) enum DesktopOp<'a> {
    /// Connect to the edits websocket at `path`, trusting the server that first sends `key`.
    WaitForEdits {
        path: &'a str,
        key: &'a str,
    },
    #[cfg_attr(not(all(feature = "devtools", debug_assertions)), allow(dead_code))]
    KickStylesheets,
    #[cfg_attr(not(all(feature = "devtools", debug_assertions)), allow(dead_code))]
    Toast {
        header: &'a str,
        message: &'a str,
        level: &'a str,
        duration: u64,
        /// Show the toast after the next page load instead of now.
        reload: bool,
    },
    // Windows reports file drags to the host, not the page, so the host replays them.
    WindowsDragDrop,
    WindowsDragOver {
        x: i32,
        y: i32,
    },
    WindowsDragLeave,
}
