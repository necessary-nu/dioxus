// Helpers for bindings on web, where the binding's JavaScript runs in the same page as Rust.

// The object a binding sees for a JsSender. `close` is for Rust only, once its stream is dropped.
export function sender(deliver) {
  let open = true;
  return {
    handle: {
      send(value) {
        if (open) deliver(value);
      },
    },
    close() {
      open = false;
    },
  };
}

// The object a binding sees for a JsReceiver, plus Rust's side of its queue.
export function receiver() {
  const pending = [];
  const waiting = [];
  let closed = false;
  return {
    handle: {
      recv() {
        if (pending.length > 0) return Promise.resolve(pending.shift());
        if (closed) return Promise.resolve(undefined);
        return new Promise((resolve) => waiting.push(resolve));
      },
    },
    push(value) {
      if (waiting.length > 0) waiting.shift()(value);
      else pending.push(value);
    },
    close() {
      closed = true;
      while (waiting.length > 0) waiting.shift()(undefined);
    },
  };
}
