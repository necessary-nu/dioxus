export function greet(name) {
  return `hello ${name}`;
}

export function watch(target, events, commands) {
  const listener = () => events.send(1);
  target.addEventListener("click", listener);
  (async () => {
    let command;
    while ((command = await commands.recv()) !== undefined) {
      target.textContent = command;
    }
  })();
  return () => target.removeEventListener("click", listener);
}

export function configure(options) {
  globalThis.configured = options;
}
