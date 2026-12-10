# dioxus-js

JavaScript interop for Dioxus without building JavaScript source at runtime.

Renderers whose Rust code runs outside the page (desktop, mobile and LiveView) talk to the page through
[`bridge::JsBridge`]: the host sends operation messages as data, and the page runs them with a dispatcher
that ships with the interpreter. Nothing the host sends is evaluated as code.
