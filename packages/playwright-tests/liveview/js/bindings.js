export function describe(element, label) {
  element.dataset.described = label;
  return element.tagName.toLowerCase();
}

// Reports clicks on `element` and writes each command it receives into it, until disposed.
export function watch(element, clicks, commands) {
  let count = 0;
  const listener = () => clicks.send(++count);
  element.addEventListener("click", listener);
  (async () => {
    let command;
    while ((command = await commands.recv()) !== undefined) {
      element.dataset.command = command;
    }
    element.dataset.command = "closed";
  })();
  return () => {
    element.removeEventListener("click", listener);
    element.dataset.disposed = "true";
  };
}

export function fail() {
  throw new Error("binding failed on purpose");
}
