use std::rc::Rc;

use dioxus_vdom::LaunchConfig;
use wasm_bindgen::JsCast as _;

///  Configuration for the WebSys renderer for the Dioxus VirtualDOM.
///
/// This struct helps configure the specifics of hydration and render destination for WebSys.
///
/// # Example
///
/// ```rust, ignore
/// dioxus_web::launch(App, Config::new().hydrate(true).root_name("myroot"))
/// ```
pub struct Config {
    pub(crate) hydrate: Option<bool>,
    #[allow(dead_code)]
    pub(crate) panic_hook: bool,
    pub(crate) root: ConfigRoot,
    #[cfg(feature = "document")]
    pub(crate) history: Option<Rc<dyn dioxus_history::History>>,
}

impl LaunchConfig for Config {}

pub(crate) enum ConfigRoot {
    RootName(String),
    RootNode(web_sys::Node),
}

impl Config {
    /// Create a new Default instance of the Config.
    ///
    /// This is no different than calling `Config::default()`
    pub fn new() -> Self {
        Self::default()
    }

    /// Adopt the DOM a server rendered under the root element instead of recreating it.
    ///
    /// When the `hydrate` feature is enabled, hydration defaults to on; call `.hydrate(false)`
    /// to render fresh on the client instead (for example when another crate in the workspace
    /// enables `dioxus-web/hydrate`).
    ///
    /// The `hydrate` feature only binds that DOM; restoring the server's data and hydrating the
    /// suspense boundaries it streams in later also needs the `fullstack` feature.
    pub fn hydrate(mut self, f: bool) -> Self {
        self.hydrate = Some(f);
        self
    }

    pub(crate) fn should_hydrate(&self) -> bool {
        self.hydrate.unwrap_or(cfg!(feature = "hydrate"))
    }

    /// Set the name of the element that Dioxus will use as the root.
    ///
    /// This is akin to calling React.render() on the element with the specified name.
    /// Note that this only works on the current document, i.e. `window.document`.
    /// To use a different document (popup, iframe, ...) use [Self::rootelement] instead.
    pub fn rootname(mut self, name: impl Into<String>) -> Self {
        self.root = ConfigRoot::RootName(name.into());
        self
    }

    /// Set the element that Dioxus will use as root.
    ///
    /// This is akin to calling React.render() on the given element.
    pub fn rootelement(mut self, elem: web_sys::Element) -> Self {
        self.root = ConfigRoot::RootNode(elem.unchecked_into());
        self
    }

    /// Set the node that Dioxus will use as root.
    ///
    /// This is akin to calling React.render() on the given element.
    pub fn rootnode(mut self, node: web_sys::Node) -> Self {
        self.root = ConfigRoot::RootNode(node);
        self
    }

    /// Set the history provider for the application.
    ///
    /// `dioxus-web` provides two history providers:
    /// - `dioxus_history::WebHistory`: A history provider that uses the browser history API.
    /// - `dioxus_history::HashHistory`: A history provider that uses the `#` url fragment.
    ///
    /// By default, `dioxus-web` uses the `WebHistory` provider, but this method can be used to configure
    /// a different history provider.
    pub fn history(mut self, history: Rc<dyn dioxus_history::History>) -> Self {
        #[cfg(feature = "document")]
        {
            self.history = Some(history);
        }
        self
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            hydrate: None,
            root: ConfigRoot::RootName("main".to_string()),
            #[cfg(feature = "document")]
            history: None,
            panic_hook: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Config;

    #[test]
    fn hydrate_config_overrides_feature_default() {
        assert_eq!(
            Config::default().should_hydrate(),
            cfg!(feature = "hydrate")
        );
        assert!(!Config::new().hydrate(false).should_hydrate());
        assert!(Config::new().hydrate(true).should_hydrate());
    }
}
