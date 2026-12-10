export function watchWidth(element, widths) {
  const observer = new ResizeObserver(([entry]) => widths.send(entry.contentRect.width));
  observer.observe(element);
  return () => observer.disconnect();
}

export async function logMessages(messages) {
  let message;
  while ((message = await messages.recv()) !== undefined) {
    console.log(message);
  }
}
