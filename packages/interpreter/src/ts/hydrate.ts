import { HydrationCallback } from "./hydrate_types";

// The server streams each resolved suspense boundary as hidden HTML followed by an inert
// <template data-dx-hydrate> that carries the boundary's id and its serialized data. Templates
// already in the page are hydrated now, in document order, and the rest as the parser adds them.
export function register_rehydrate_chunk_for_streaming(
  callback: HydrationCallback
): void {
  const hydrate = (template: Element) => {
    const id = template.getAttribute("data-dx-hydrate") ?? "";
    callback(
      id === "" ? [] : id.split(",").map(Number),
      decodeBase64(template.getAttribute("data-dx-data") ?? ""),
      parseList(template.getAttribute("data-dx-types")),
      parseList(template.getAttribute("data-dx-locations"))
    );
    template.remove();
  };
  const hydratePending = () =>
    document.querySelectorAll("template[data-dx-hydrate]").forEach(hydrate);

  hydratePending();
  if (document.readyState !== "loading") {
    return;
  }
  const observer = new MutationObserver((records) => {
    for (const record of records) {
      for (const node of record.addedNodes) {
        if (node instanceof HTMLTemplateElement && node.hasAttribute("data-dx-hydrate")) {
          hydrate(node);
        }
      }
    }
  });
  observer.observe(document, { childList: true, subtree: true });
  document.addEventListener(
    "DOMContentLoaded",
    () => {
      observer.disconnect();
      hydratePending();
    },
    { once: true }
  );
}

// The data the server rendered the page with, from <template id="dioxus-hydration-data">.
export function initial_hydration_data(): Uint8Array {
  return decodeBase64(initialData()?.getAttribute("data-dx-data") ?? "");
}

export function initial_hydration_debug_types(): string[] | null {
  return parseList(initialData()?.getAttribute("data-dx-types") ?? null);
}

export function initial_hydration_debug_locations(): string[] | null {
  return parseList(initialData()?.getAttribute("data-dx-locations") ?? null);
}

function initialData(): Element | null {
  return document.getElementById("dioxus-hydration-data");
}

function decodeBase64(data: string): Uint8Array {
  return Uint8Array.from(atob(data), (c) => c.charCodeAt(0));
}

function parseList(list: string | null): string[] | null {
  return list === null ? null : JSON.parse(list);
}
