use super::*;
use crate::document;
use dioxus_vdom::{VNode, use_hook};

#[non_exhaustive]
#[derive(Clone, Props, PartialEq)]
pub struct ScriptProps {
    /// The contents of a data block, such as JSON-LD. If present, the children must be a single
    /// text node, and `type` must name a data format: inline JavaScript is refused.
    pub children: Element,
    /// Scripts are deduplicated by their src attribute
    pub src: Option<String>,
    pub defer: Option<bool>,
    pub crossorigin: Option<String>,
    pub fetchpriority: Option<String>,
    pub integrity: Option<String>,
    pub nomodule: Option<bool>,
    pub nonce: Option<String>,
    pub referrerpolicy: Option<String>,
    pub r#type: Option<String>,
    #[props(extends = script, extends = GlobalAttributes)]
    pub additional_attributes: Vec<Attribute>,
}

impl ScriptProps {
    /// Get all the attributes for the script tag
    pub fn attributes(&self) -> Vec<(&'static str, String)> {
        let mut attributes = Vec::new();
        extend_attributes(&mut attributes, &self.additional_attributes);
        if let Some(defer) = &self.defer {
            attributes.push(("defer", defer.to_string()));
        }
        if let Some(crossorigin) = &self.crossorigin {
            attributes.push(("crossorigin", crossorigin.clone()));
        }
        if let Some(fetchpriority) = &self.fetchpriority {
            attributes.push(("fetchpriority", fetchpriority.clone()));
        }
        if let Some(integrity) = &self.integrity {
            attributes.push(("integrity", integrity.clone()));
        }
        if let Some(nomodule) = &self.nomodule {
            attributes.push(("nomodule", nomodule.to_string()));
        }
        if let Some(nonce) = &self.nonce {
            attributes.push(("nonce", nonce.clone()));
        }
        if let Some(referrerpolicy) = &self.referrerpolicy {
            attributes.push(("referrerpolicy", referrerpolicy.clone()));
        }
        if let Some(r#type) = &self.r#type {
            attributes.push(("type", r#type.clone()));
        }
        if let Some(src) = &self.src {
            attributes.push(("src", src.clone()));
        }
        attributes
    }

    pub fn script_contents(&self) -> Result<String, ExtractSingleTextNodeError<'_>> {
        extract_single_text_node(&self.children)
    }

    /// Whether the browser would run this script's contents rather than treat them as data.
    pub fn is_executable(&self) -> bool {
        self.r#type.as_deref().is_none_or(is_executable_type)
    }
}

/// Script types the browser runs, from the HTML standard's "prepare the script element": classic
/// JavaScript (no type, or a JavaScript MIME type), modules, import maps and speculation rules.
/// Every other type is an inert data block.
fn is_executable_type(r#type: &str) -> bool {
    const JAVASCRIPT_MIME_TYPES: &[&str] = &[
        "application/ecmascript",
        "application/javascript",
        "application/x-ecmascript",
        "application/x-javascript",
        "text/ecmascript",
        "text/javascript",
        "text/javascript1.0",
        "text/javascript1.1",
        "text/javascript1.2",
        "text/javascript1.3",
        "text/javascript1.4",
        "text/javascript1.5",
        "text/jscript",
        "text/livescript",
        "text/x-ecmascript",
        "text/x-javascript",
    ];
    let r#type = r#type.trim().to_ascii_lowercase();
    let essence = r#type.split(';').next().unwrap_or_default().trim();
    r#type.is_empty()
        || JAVASCRIPT_MIME_TYPES.contains(&essence)
        || matches!(r#type.as_str(), "module" | "importmap" | "speculationrules")
}

/// Render a [`<script>`](https://developer.mozilla.org/en-US/docs/Web/HTML/Reference/Elements/script) tag into the head of the page.
///
///
/// Scripts load from a `src`. Inline contents are only for data blocks, whose `type` names a data
/// format such as `application/ld+json`; the children must then be a single static or formatted
/// string. Inline JavaScript is refused: it needs `'unsafe-inline'` in the page's Content Security
/// Policy. Put the code in a file and load it with `src`, or call it through a
/// [`#[dioxus::js]`](https://docs.rs/dioxus/latest/dioxus/attr.js.html) binding.
///
/// Any scripts you add will be deduplicated by their `src` attribute (if present).
///
/// # Example
/// ```rust, no_run
/// # use dioxus::prelude::*;
/// fn LoadScript() -> Element {
///     rsx! {
///         // You can use the Script component to render a script tag into the head of the page
///         document::Script {
///             src: asset!("/assets/script.js"),
///         }
///         // Data blocks can be inline
///         document::Script {
///             r#type: "application/ld+json",
///             r#"{{"@context": "https://schema.org", "@type": "WebSite", "name": "Dioxus"}}"#
///         }
///     }
/// }
/// ```
///
/// <div class="warning">
///
/// Any updates to the props after the first render will not be reflected in the head.
///
/// </div>
#[component]
pub fn Script(props: ScriptProps) -> Element {
    use_update_warning(&props, "Script {}");

    use_hook(|| {
        let document = document();
        let mut insert_script = document.create_head_component();
        if let Some(src) = &props.src
            && !should_insert_script(src)
        {
            insert_script = false;
        }

        if !insert_script {
            return;
        }

        // Make sure the props are in a valid form - they must either have a source or children
        match (&props.src, props.script_contents()) {
            (None, Err(err)) => err.log("Script"),
            (None, Ok(_)) if props.is_executable() => {
                tracing::error!(
                    "Script {{}} does not run inline JavaScript. Load it from a file with `src`, \
                     or call it through a #[dioxus::js] binding. Inline contents are only for data \
                     blocks with a data `type`, such as application/ld+json."
                );
                return;
            }
            _ => {}
        }

        document.create_script(props);
    });

    VNode::empty()
}

#[derive(Default, Clone)]
struct ScriptContext(DeduplicationContext);

fn should_insert_script(src: &str) -> bool {
    get_or_insert_root_context::<ScriptContext>()
        .0
        .should_insert(src)
}

#[cfg(test)]
mod tests {
    use super::is_executable_type;

    #[test]
    fn executable_types() {
        for executable in [
            "",
            " ",
            "text/javascript",
            "Text/JavaScript",
            "text/javascript; charset=utf-8",
            "application/javascript",
            "module",
            "importmap",
            "speculationrules",
        ] {
            assert!(is_executable_type(executable), "{executable:?}");
        }
        for data in [
            "application/ld+json",
            "application/json",
            "text/plain",
            "text/x-template",
        ] {
            assert!(!is_executable_type(data), "{data:?}");
        }
    }
}
