/// Whether `url` is safe to navigate to on the app's behalf: a relative URL, or an absolute one
/// with the `http`, `https`, `mailto` or `tel` scheme.
///
/// Navigating to a `javascript:` URL runs it as script in the page, and schemes like `data:`,
/// `file:` or an app-specific handler can render an attacker's document or launch another
/// program. External navigation targets are often built from user input, so every place that
/// navigates to one should check it with this first.
///
/// The scheme is found the way a browser's URL parser finds it, so obfuscations such as
/// leading control characters, mixed case or a tab inside the scheme do not slip through.
///
/// ```rust
/// use dioxus_history::is_safe_external_url;
///
/// assert!(is_safe_external_url("https://dioxuslabs.com/"));
/// assert!(is_safe_external_url("/relative/path"));
/// assert!(!is_safe_external_url("javascript:alert(1)"));
/// assert!(!is_safe_external_url(" JaVa\tScRiPt:alert(1)"));
/// ```
pub fn is_safe_external_url(url: &str) -> bool {
    match url_scheme(url) {
        None => true,
        Some(scheme) => matches!(scheme.as_str(), "http" | "https" | "mailto" | "tel"),
    }
}

/// The lowercased scheme of `url` as the WHATWG URL parser reads it, or `None` if `url` is
/// relative.
fn url_scheme(url: &str) -> Option<String> {
    // The parser strips leading and trailing C0 controls and spaces, then drops every tab and
    // newline, before it looks for a scheme.
    let url = url.trim_matches(|c: char| c <= ' ');
    let mut scheme = String::new();
    for c in url.chars().filter(|c| !matches!(c, '\t' | '\n' | '\r')) {
        match c {
            ':' if !scheme.is_empty() => return Some(scheme),
            c if c.is_ascii_alphabetic() => scheme.push(c.to_ascii_lowercase()),
            c if !scheme.is_empty() && (c.is_ascii_digit() || matches!(c, '+' | '-' | '.')) => {
                scheme.push(c)
            }
            // Any other character before a `:` (including `/`, `?` and `#`) means there is no
            // scheme, so the URL is resolved relative to the current page.
            _ => return None,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_script_capable_schemes() {
        for url in [
            "javascript:alert(1)",
            "JaVaScRiPt:alert(1)",
            "  javascript:alert(1)",
            "\u{0}\u{1f} javascript:alert(1)",
            "javascript:alert(1)\u{0} ",
            "java\tscript:alert(1)",
            "java\nscript:alert(1)",
            "java\rscript:alert(1)",
            "\tjava\nscr\ripT:alert(1)",
            "data:text/html,<script>alert(1)</script>",
            "vbscript:msgbox(1)",
            "file:///etc/passwd",
            "blob:https://example.com/uuid",
            "custom-app+v1.0:open",
        ] {
            assert!(!is_safe_external_url(url), "{url:?} should be refused");
        }
    }

    #[test]
    fn allows_web_links_and_relative_urls() {
        for url in [
            "https://dioxuslabs.com/",
            "HTTP://example.com",
            "  https://example.com/  ",
            "mailto:someone@example.com",
            "tel:+1-555-0100",
            "/relative",
            "relative?x=1#y",
            "//example.com",
            "?javascript:alert(1)",
            "#javascript:alert(1)",
            "./javascript:alert(1)",
            "path/javascript:alert(1)",
            "1javascript:alert(1)",
            ":javascript",
            "",
        ] {
            assert!(is_safe_external_url(url), "{url:?} should be allowed");
        }
    }
}
