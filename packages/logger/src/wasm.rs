// Adapted from tracing-wasm 0.2.1 (https://github.com/storyai/tracing-wasm).
// Copyright (c) 2020 Story.ai. Used under the MIT license in ../LICENSE-tracing-wasm.

use std::cell::{Cell, RefCell};
use std::fmt::{self, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use tracing::{
    Event, Id, Level, Metadata, Subscriber,
    field::{Field, Visit},
    level_filters::LevelFilter,
    span::{Attributes, Record},
};
use wasm_bindgen::prelude::*;

#[cfg(test)]
mod tests;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = performance)]
    fn mark(name: &str);
    #[wasm_bindgen(catch, js_namespace = performance)]
    fn measure(name: &str, start: &str) -> Result<(), JsValue>;
    #[wasm_bindgen(js_namespace = performance, js_name = clearMarks)]
    fn clear_marks(name: &str);
    #[wasm_bindgen(js_namespace = performance, js_name = clearMeasures)]
    fn clear_measures(name: &str);
    #[wasm_bindgen(js_namespace = console, js_name = debug)]
    fn console_debug(msg: &str);
    #[wasm_bindgen(js_namespace = console, js_name = info)]
    fn console_info(msg: &str);
    #[wasm_bindgen(js_namespace = console, js_name = warn)]
    fn console_warn(msg: &str);
    #[wasm_bindgen(js_namespace = console, js_name = error)]
    fn console_error(msg: &str);

    // Field values are formatted by JavaScript where it can: Rust's float, 128-bit integer and
    // string-escaping formatters add about 15 KB to a binary that otherwise never uses them.
    #[wasm_bindgen(js_name = String)]
    fn f64_to_string(value: f64) -> String;
    #[wasm_bindgen(js_name = String)]
    fn i128_to_string(value: i128) -> String;
    #[wasm_bindgen(js_name = String)]
    fn u128_to_string(value: u128) -> String;
    #[wasm_bindgen(js_namespace = JSON, js_name = stringify)]
    fn quote(value: &str) -> String;
}

thread_local! {
    /// Ids of the spans entered on this thread, with one entry per enter so that
    /// each level of a recursively entered span gets its own mark.
    static ENTERED: RefCell<Vec<u64>> = const { RefCell::new(Vec::new()) };
    // Taken out while calling JS so synchronous re-entry uses a separate buffer.
    static SPAN_BUFFER: Cell<String> = const { Cell::new(String::new()) };
    static SPANS: RefCell<Spans> = const {
        RefCell::new(Spans {
            live: Vec::new(),
            free: Vec::new(),
        })
    };
}

/// The open spans. A span's id is its index plus one, and ids are reused once their span closes.
struct Spans {
    live: Vec<Option<SpanEntry>>,
    free: Vec<usize>,
}

struct SpanEntry {
    metadata: &'static Metadata<'static>,
    recorder: Recorder,
    references: usize,
}

fn with_span<R>(id: &Id, f: impl FnOnce(&mut SpanEntry) -> R) -> Option<R> {
    let index = id.into_u64() as usize - 1;
    SPANS.with_borrow_mut(|spans| spans.live.get_mut(index)?.as_mut().map(f))
}

/// Writes events to level-matched console methods and records spans and events in Performance timings.
/// Event fields are formatted once and shared between both outputs.
/// Timing entries are cleared once recorded: profiler recordings and `PerformanceObserver`s see them,
/// but they are not retained for `performance.getEntries()`.
///
/// This implements [`Subscriber`] directly rather than as a `tracing-subscriber` layer: a registry,
/// its span storage and its filtering would more than double the logger's size in the wasm binary.
pub(crate) struct WasmSubscriber {
    max_level: Level,
    last_event_id: AtomicUsize,
}

impl WasmSubscriber {
    pub(crate) fn new(max_level: Level) -> Self {
        Self {
            max_level,
            last_event_id: AtomicUsize::new(0),
        }
    }
}

impl Subscriber for WasmSubscriber {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        metadata.level() <= &self.max_level
    }

    fn max_level_hint(&self) -> Option<LevelFilter> {
        Some(LevelFilter::from_level(self.max_level))
    }

    fn new_span(&self, attrs: &Attributes<'_>) -> Id {
        // Fields are formatted before the span store is borrowed: a field's Debug impl may log.
        let mut recorder = Recorder::default();
        attrs.record(&mut recorder);
        let entry = SpanEntry {
            metadata: attrs.metadata(),
            recorder,
            references: 1,
        };
        let index = SPANS.with_borrow_mut(|spans| match spans.free.pop() {
            Some(index) => {
                spans.live[index] = Some(entry);
                index
            }
            None => {
                spans.live.push(Some(entry));
                spans.live.len() - 1
            }
        });
        Id::from_u64(index as u64 + 1)
    }

    fn record(&self, span: &Id, values: &Record<'_>) {
        let Some(mut recorder) = with_span(span, |entry| std::mem::take(&mut entry.recorder))
        else {
            return;
        };
        values.record(&mut recorder);
        with_span(span, |entry| entry.recorder = recorder);
    }

    fn record_follows_from(&self, _span: &Id, _follows: &Id) {}

    fn event(&self, event: &Event<'_>) {
        let meta = event.metadata();
        let mut recorder = Recorder::default();
        event.record(&mut recorder);

        let mut line = meta.level().to_string();
        if let (Some(file), Some(ln)) = (meta.file(), meta.line()) {
            _ = write!(line, " {file}:{ln}");
        }
        _ = write!(line, "{recorder}");

        // `console.trace` prints a stack trace, so TRACE events also go to `console.debug`.
        match *meta.level() {
            Level::ERROR => console_error(&line),
            Level::WARN => console_warn(&line),
            Level::INFO => console_info(&line),
            Level::DEBUG | Level::TRACE => console_debug(&line),
        }

        let mark_name = format!("c{:x}", self.last_event_id.fetch_add(1, Ordering::Relaxed));
        mark(&mark_name);
        line.clear();
        _ = write!(
            line,
            "{} {}{recorder}",
            meta.level(),
            meta.module_path().unwrap_or("...")
        );
        _ = measure(&line, &mark_name);
        clear_marks(&mark_name);
        clear_measures(&line);
    }

    fn enter(&self, span: &Id) {
        let id = span.into_u64();
        let depth = ENTERED.with_borrow_mut(|entered| {
            let depth = entered.iter().filter(|span| **span == id).count();
            entered.push(id);
            depth
        });
        let mut buffer = SPAN_BUFFER.take();
        buffer.clear();
        _ = write!(buffer, "t{id:x}.{depth}");
        mark(&buffer);
        SPAN_BUFFER.set(buffer);
    }

    fn exit(&self, span: &Id) {
        let span_id = span.into_u64();
        let depth = ENTERED.with_borrow_mut(|entered| {
            if let Some(index) = entered.iter().rposition(|span| *span == span_id) {
                entered.remove(index);
            }
            entered.iter().filter(|span| **span == span_id).count()
        });
        let mut buffer = SPAN_BUFFER.take();
        buffer.clear();
        _ = write!(buffer, "t{span_id:x}.{depth}");
        let mark_name_len = buffer.len();
        let found = with_span(span, |entry| {
            _ = write!(
                buffer,
                "\"{}\" {}{}",
                entry.metadata.name(),
                entry.metadata.module_path().unwrap_or("..."),
                entry.recorder
            );
        });
        if found.is_some() {
            let (mark_name, name) = buffer.split_at(mark_name_len);
            _ = measure(name, mark_name);
            clear_marks(mark_name);
            clear_measures(name);
        }
        SPAN_BUFFER.set(buffer);
    }

    fn clone_span(&self, span: &Id) -> Id {
        with_span(span, |entry| entry.references += 1);
        span.clone()
    }

    fn try_close(&self, span: Id) -> bool {
        let index = span.into_u64() as usize - 1;
        let closed = SPANS.with_borrow_mut(|spans| {
            let entry = spans.live.get_mut(index)?;
            let open = entry.as_mut()?;
            open.references -= 1;
            if open.references > 0 {
                return Some(None);
            }
            spans.free.push(index);
            Some(entry.take())
        });
        // The entry drops outside the borrow.
        matches!(closed, Some(Some(_)))
    }
}

#[derive(Default)]
struct Recorder {
    message: String,
    fields: String,
}

impl Recorder {
    fn record_formatted(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            self.message.push_str(value);
        } else {
            _ = write!(self.fields, " {}={value}", field.name());
        }
    }
}

impl Visit for Recorder {
    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            self.message.push_str(value);
        } else {
            self.record_formatted(field, &quote(value));
        }
    }

    fn record_f64(&mut self, field: &Field, value: f64) {
        self.record_formatted(field, &f64_to_string(value));
    }

    fn record_i64(&mut self, field: &Field, value: i64) {
        self.record_formatted(field, &value.to_string());
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        self.record_formatted(field, &value.to_string());
    }

    fn record_i128(&mut self, field: &Field, value: i128) {
        self.record_formatted(field, &i128_to_string(value));
    }

    fn record_u128(&mut self, field: &Field, value: u128) {
        self.record_formatted(field, &u128_to_string(value));
    }

    fn record_bool(&mut self, field: &Field, value: bool) {
        self.record_formatted(field, if value { "true" } else { "false" });
    }

    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        if field.name() == "message" {
            _ = write!(self.message, "{value:?}");
        } else {
            _ = write!(self.fields, " {}={value:?}", field.name());
        }
    }
}

impl fmt::Display for Recorder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if !self.message.is_empty() {
            write!(f, " {}", self.message)?;
        }
        f.write_str(&self.fields)
    }
}
