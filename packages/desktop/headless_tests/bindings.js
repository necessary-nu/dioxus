export async function double(values, doubled, count) {
  for (let i = 0; i < count; i++) {
    doubled.send((await values.recv()) * 2);
  }
}

export function tagName(element) {
  return element.tagName.toLowerCase();
}

export function metaContent(name) {
  return document.head.querySelector(`meta[name="${name}"]`)?.content ?? null;
}
