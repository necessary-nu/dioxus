# Communicating with JavaScript

You can use the `eval` function to execute JavaScript code in your application with the desktop, mobile, web or liveview renderers. Eval takes a block of JavaScript code (that may be asynchronous) and returns a `Eval` object that you can use to send data to the JavaScript code and receive data from it.

<div class="warning">

## Safety

Please be careful when executing JavaScript code with `eval`. You should only execute code that you trust. **This applies especially to web targets, where the JavaScript context has access to most, if not all of your application data.** Running untrusted code can lead to a [cross-site scripting](https://developer.mozilla.org/en-US/docs/Glossary/Cross-site_scripting) (XSS) vulnerability.

</div>

```rust
use dioxus::prelude::*;

fn App() -> Element {
    rsx! {
        button {
            onclick: move |_| async move {
                // Eval is a global function you can use anywhere inside Dioxus. It will execute the given JavaScript code.
                let result = document::eval(r#"console.log("Hello World");
                return "Hello World";"#);

                // You can use the `await` keyword to wait for the result of the JavaScript code.
                println!("{:?}", result.await);
            },
            "Log Hello World"
        }
    }
}
```

## Sending data to JavaScript

The string you pass to `eval` is run as code, so don't build it by formatting data into it. Any value spliced into the source can change what the script does: a string containing a `"` closes the literal it was meant to sit in, and whatever follows runs as JavaScript. This is a [code injection](https://owasp.org/www-community/attacks/Code_Injection) vulnerability whenever the value can come from a user, a URL, a route, storage or a server.

Instead, keep the script constant and send the data over the `Eval` channel. `Eval::send` serializes the value to JSON, and `await dioxus.recv()` hands it to the script as plain data that is never parsed as code.

```rust
use dioxus::prelude::*;

fn app() -> Element {
    let mut name = use_signal(String::new);

    rsx! {
        input { oninput: move |event| name.set(event.value()) }
        button {
            onclick: move |_| {
                // The script never changes: the values below arrive as data, not as code.
                let eval = document::eval(r#"
                    // You can receive values asynchronously with the `await dioxus.recv()` method.
                    let name = await dioxus.recv();
                    let count = await dioxus.recv();
                    for (let i = 0; i < count; i++) {
                        console.log("Hello", name);
                    }
                "#);

                // You can send values from rust to the JavaScript code with the `send` method on the object returned by `eval`.
                eval.send(name()).unwrap();
                eval.send(3).unwrap();
            },
            "Greet"
        }
    }
}
```

If a value has to be part of the source itself, serialize it with [`serde_json::to_string`](https://docs.rs/serde_json/latest/serde_json/fn.to_string.html) and insert the result where an expression goes, never between quotes you wrote yourself. JSON is valid JavaScript expression syntax, so the value becomes a literal with every quote and backslash escaped. Rust's `{:?}` formatting is not a substitute: its escapes are Rust's, not JavaScript's.

```rust
use dioxus::prelude::*;

fn show_greeting(name: &str) {
    // Don't: a `"` in the name ends this string literal, and the rest of the name runs as code
    // document::eval(&format!(r#"document.getElementById('greeting').textContent = "{name}";"#));

    // Do: `serde_json::to_string` produces a complete string literal with everything escaped
    let name = serde_json::to_string(name).unwrap();
    document::eval(&format!("document.getElementById('greeting').textContent = {name};"));
}
```

## Sending data from JavaScript

The `Eval` struct also contains methods for receiving values you send from JavaScript. You can use the `dioxus.send()` method to send values to the JavaScript code and the `Eval::recv()` method to receive values from the JavaScript code.

```rust
use dioxus::prelude::*;

fn app() -> Element {
    rsx! {
        button {
            onclick: move |_| async move {
                // You can send values from rust to the JavaScript code by using the `send` method on the object returned by `eval`.
                let mut eval = document::eval(r#"for(let i = 0; i < 10; i++) {
                    // You can send values asynchronously with the `dioxus.send()` method.
                    dioxus.send(i);
                }"#);

                // You can receive values from the JavaScript code with the `recv` method on the object returned by `eval`.
                for _ in 0..10 {
                    let value: i32 = eval.recv().await.unwrap();
                    println!("Received {}", value);
                }
            },
            "Log Count"
        }
    }
}
```

## Interacting with the DOM with Eval

You can also use the `eval` function to execute JavaScript code that reads or modifies the DOM. If you want to interact with the mounted DOM, you need to use `eval` inside the [`use_effect`](https://docs.rs/dioxus-hooks/latest/dioxus_hooks/fn.use_effect.html) hook which runs after the component has been mounted.

```rust
use dioxus::prelude::*;

const SCRIPT: &str = r#"
    let element = document.getElementById("my-element");
    element.innerHTML = "Hello World";
    return element.getAttribute("data-count");
"#;

fn app() -> Element {
    // ❌ You shouldn't run eval in the body of a component. This will run before the component has been mounted
    // document::eval(SCRIPT);

    // ✅ You should run eval inside an effect or event. This will run after the component has been mounted
    use_effect(move || {
        spawn(async {
            let count = document::eval(SCRIPT).await;
            println!("Count is {:?}", count);
        });
    });


    rsx! {
        div {
            id: "my-element",
            "data-count": "123",
        }
    }
}
```
