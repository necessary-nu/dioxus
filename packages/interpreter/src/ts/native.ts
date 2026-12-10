// This file provides an extended variant of the interpreter used for desktop and liveview interaction
//
// This file lives on the renderer, not the host. It's basically a polyfill over functionality that the host can't
// provide since it doesn't have access to the dom.

import { BaseInterpreter, NodeId } from "./core";
import { SerializedEvent, serializeEvent, SerializedFileData, extractSerializedFormValues, SerializedFormObject } from "./serialize";

// okay so, we've got this JSChannel thing from sledgehammer, implicitly imported into our scope
// we want to extend it, and it technically extends base interpreter. To make typescript happy,
// we're going to bind the JSChannel_ object to the JSChannel object, and then extend it
var JSChannel_: typeof BaseInterpreter;

// @ts-ignore - this is coming from the host
if (RawInterpreter !== undefined && RawInterpreter !== null) {
  // @ts-ignore - this is coming from the host
  JSChannel_ = RawInterpreter;
}

export class NativeInterpreter extends JSChannel_ {
  intercept_link_redirects: boolean;
  ipc: any;
  edits: WebSocket;
  baseUri: string;
  eventsPath: string;
  headless: boolean;
  kickStylesheets: boolean;
  queuedBytes: ArrayBuffer[] = [];

  // Where the host serves binding modules, by id.
  jsModuleBase: string;
  jsHandles = new Map<number, () => void>();
  jsReceivers = new Map<number, BindingReceiver>();
  jsSenders = new Set<number>();
  jsListeners = new Map<number, () => void>();
  nextJsHandle = 0;

  // eventually we want to remove liveview and build it into the server-side-events of fullstack
  // however, for now we need to support it since WebSockets in fullstack doesn't exist yet
  liveview: boolean;

  constructor(baseUri: string, headless: boolean) {
    super();
    this.baseUri = baseUri;
    this.eventsPath = `${baseUri}/__events`;
    this.jsModuleBase = `${baseUri}/__dioxus/js/`;
    this.kickStylesheets = false;
    this.headless = headless;
  }

  initialize(root: HTMLElement): void {
    this.intercept_link_redirects = true;
    this.liveview = false;

    // attach an event listener on the body that prevents file drops from navigating
    // this is because the browser will try to navigate to the file if it's dropped on the window
    window.addEventListener(
      "dragover",
      function (e) {
        // // check which element is our target
        if (e.target instanceof Element && e.target.tagName != "INPUT") {
          e.preventDefault();
        }
      },
      false
    );

    window.addEventListener(
      "drop",
      function (e) {
        let target = e.target;

        if (!(target instanceof Element)) {
          return;
        }

        // Dropping a file on the window will navigate to the file, which we don't want
        e.preventDefault();
      },
      false
    );

    // attach a listener to the route that listens for clicks and prevents the default file dialog
    window.addEventListener("click", (event) => {
      const target = event.target;
      if (
        target instanceof HTMLInputElement &&
        target.getAttribute("type") === "file"
      ) {
        // Send a message to the host to open the file dialog if the target is a file input and has a dioxus id attached to it
        let target_id = getTargetId(target);
        if (target_id !== null) {
          // Handle file inputs specifically, since we want to get the real file inputs from the native
          // dialog and then set the form inputs accordingly.
          if (
            target instanceof HTMLInputElement &&
            target.getAttribute("type") === "file"
          ) {
            // Send a message to the host to open the file dialog if the target is a file input and has a dioxus id attached to it
            event.preventDefault();

            const contents = serializeEvent(event, target);

            const target_name = target.getAttribute("name") || "";

            let requestData = {
              event: "change&input",
              accept: target.getAttribute("accept"),
              directory: target.getAttribute("webkitdirectory") === "true",
              multiple: target.hasAttribute("multiple"),
              target: target_id,
              bubbles: event.bubbles,
              target_name,
              values: contents.values,
            };

            this.fetchAgainstHost("__file_dialog", requestData).then(response => response.json()).then(resp => {
              const formObjects: SerializedFormObject[] = resp.values;

              // Create a new DataTransfer to hold the files
              const dataTransfer = new DataTransfer();

              // We name the file the path, so we can just use the path as the name later on.
              for (let formObject of formObjects) {
                if (formObject.key == target_name && formObject.file != null) {
                  const file = new File([], formObject.file.path, {
                    type: formObject.file.content_type,
                    lastModified: formObject.file.last_modified,
                  });
                  dataTransfer.items.add(file);
                }
              }

              // Set the files on the input
              target.files = dataTransfer.files;

              let body = {
                data: contents,
                element: target_id,
                bubbles: event.bubbles,
              };

              // And then dispatch the actual event against the dom
              contents.values = formObjects;
              this.sendSerializedEvent({
                ...body,
                name: "input",
              });
              this.sendSerializedEvent({
                ...body,
                name: "change",
              });
            });

            return;
          }

        }
      }
    });


    // @ts-ignore - wry gives us this
    this.ipc = window.ipc;

    // make sure we pass the handler to the base interpreter
    const handler: EventListener = (event) =>
      this.handleEvent(event, event.type, event.bubbles);

    super.initialize(root, handler);
  }

  fetchAgainstHost(path: string, data: { [key: string]: any }): Promise<Response> {
    let encoded_data = new TextEncoder().encode(JSON.stringify(data));
    const base64data = btoa(
      String.fromCharCode.apply(null, Array.from(encoded_data))
    );

    return fetch(`${this.baseUri}/${path}`, {
      method: "GET",
      headers: {
        "x-dioxus-data": base64data
      }
    });
  }

  sendIpcMessage(method: string, params = {}) {
    const body = JSON.stringify({ method, params });
    this.ipc.postMessage(body);
  }

  // Run an operation from the host. The host never sends code: every operation names something
  // implemented here and carries its arguments as data.
  dispatch(op: HostOp) {
    switch (op.op) {
      case "head":
        createHeadElement(op.tag, op.attributes, op.contents);
        break;
      case "element":
        this.answer(op.request, () => this.queryElement(op.id, op.query));
        break;
      case "call":
        this.answer(op.request, () => this.callBinding(op));
        break;
      case "push":
        this.bindingReceiver(op.channel).push(op.value);
        break;
      case "listen": {
        const target = op.target === "document" ? document : window;
        const channel = op.channel;
        const listener = (event: Event) =>
          this.sendIpcMessage("js", {
            channel,
            value: serializeEvent(event, event.target as HTMLElement),
          });
        target.addEventListener(op.event, listener);
        this.jsListeners.set(channel, () => target.removeEventListener(op.event, listener));
        break;
      }
      case "close":
        this.jsListeners.get(op.channel)?.();
        this.jsListeners.delete(op.channel);
        this.jsSenders.delete(op.channel);
        this.jsReceivers.get(op.channel)?.close();
        this.jsReceivers.delete(op.channel);
        break;
      case "dispose": {
        const dispose = this.jsHandles.get(op.handle);
        this.jsHandles.delete(op.handle);
        dispose?.();
        break;
      }
      case "waitForEdits":
        this.waitForRequest(op.path, op.key);
        break;
      case "kickStylesheets":
        this.kickAllStylesheetsOnPage();
        break;
      case "toast": {
        // The dev index defines these; a custom index may not.
        // @ts-ignore
        const show = op.reload ? window.scheduleDXToast : window.showDXToast;
        if (typeof show === "function") {
          show(op.header, op.message, op.level, op.duration);
        }
        break;
      }
      case "windowsDragDrop":
        this.handleWindowsDragDrop();
        break;
      case "windowsDragOver":
        this.handleWindowsDragOver(op.x, op.y);
        break;
      case "windowsDragLeave":
        this.handleWindowsDragLeave();
        break;
    }
  }

  // Reply to a host request with what `run` returns, or with the message of what it throws.
  answer(request: number, run: () => any) {
    Promise.resolve()
      .then(run)
      .then(
        (ok) => this.sendIpcMessage("js", { request, ok: ok ?? null }),
        (err) => this.sendIpcMessage("js", { request, err: errorMessage(err) })
      );
  }

  async callBinding(op: Extract<HostOp, { op: "call" }>) {
    const module = await import(`${this.jsModuleBase}${op.module}.js`);
    const args = op.args.map((arg) => this.bindingArg(arg));
    const result = await module[op.export](...args);
    // A returned function is the binding's cleanup, run when Rust drops its handle.
    if (typeof result === "function") {
      const handle = this.nextJsHandle++;
      this.jsHandles.set(handle, result);
      return { handle };
    }
    return { value: result ?? null };
  }

  bindingArg(arg: BindingArg): any {
    if ("value" in arg) {
      return arg.value;
    }
    if ("element" in arg) {
      return this.nodes[arg.element];
    }
    if ("sender" in arg) {
      const channel = arg.sender;
      this.jsSenders.add(channel);
      return {
        send: (value: any) => {
          if (this.jsSenders.has(channel)) {
            this.sendIpcMessage("js", { channel, value: value ?? null });
          }
        },
      };
    }
    return this.bindingReceiver(arg.receiver).handle;
  }

  // Values can arrive before the call that hands the receiver to the binding.
  bindingReceiver(channel: number): BindingReceiver {
    let receiver = this.jsReceivers.get(channel);
    if (receiver === undefined) {
      receiver = new BindingReceiver();
      this.jsReceivers.set(channel, receiver);
    }
    return receiver;
  }

  // Null tells the host the id no longer names an element; false that the element refused.
  queryElement(id: NodeId, query: ElementQuery): any {
    const node = this.nodes[id];
    if (!(node instanceof Element)) {
      return null;
    }
    switch (query.method) {
      case "scrollOffset":
        return [node.scrollLeft, node.scrollTop];
      case "scrollSize":
        return [node.scrollWidth, node.scrollHeight];
      case "clientRect": {
        const rect = node.getBoundingClientRect();
        return { origin: [rect.x, rect.y], size: [rect.width, rect.height] };
      }
      case "scrollTo":
        node.scrollIntoView({
          behavior: query.options.behavior,
          block: query.options.vertical,
          inline: query.options.horizontal,
        });
        return true;
      case "scroll":
        node.scroll({ top: query.y, left: query.x, behavior: query.behavior });
        return true;
      case "focus":
        if (!(node instanceof HTMLElement || node instanceof SVGElement)) {
          return false;
        }
        if (query.focus) {
          node.focus();
        } else {
          node.blur();
        }
        return true;
      case "setPointerCapture":
        try {
          node.setPointerCapture(query.pointer);
          return true;
        } catch {
          return false;
        }
      case "releasePointerCapture":
        try {
          node.releasePointerCapture(query.pointer);
          return true;
        } catch {
          return false;
        }
      case "showModal":
        if (!(node instanceof HTMLDialogElement)) {
          return false;
        }
        node.showModal();
        return true;
      case "close":
        if (!(node instanceof HTMLDialogElement)) {
          return false;
        }
        node.close();
        return true;
      case "click":
        if (!(node instanceof HTMLElement)) {
          return false;
        }
        node.click();
        return true;
      case "imageComplete":
        return node instanceof HTMLImageElement ? node.complete : null;
      case "windowMetrics": {
        const viewport = window.visualViewport;
        return {
          inner_size: [window.innerWidth, window.innerHeight],
          visual_viewport_offset: [viewport?.offsetLeft ?? 0, viewport?.offsetTop ?? 0],
          visual_viewport_size: [
            viewport?.width ?? window.innerWidth,
            viewport?.height ?? window.innerHeight,
          ],
          device_pixel_ratio: window.devicePixelRatio,
          scroll: [window.scrollX, window.scrollY],
        };
      }
    }
  }

  // Windows drag-n-drop fix code. Called by wry drag-n-drop handler over the event loop.
  handleWindowsDragDrop() {
    // @ts-ignore
    if (window.dxDragLastElement) {
      const dragLeaveEvent = new DragEvent("dragleave", {
        bubbles: true,
        cancelable: true,
      });

      // @ts-ignore
      window.dxDragLastElement.dispatchEvent(dragLeaveEvent);

      let data = new DataTransfer();

      // We need to mimic that there are actually files in this event for our native file engine to pick it up.
      const file = new File(["content"], "file.txt", { type: "text/plain" });
      data.items.add(file);

      const dragDropEvent = new DragEvent("drop", {
        bubbles: true,
        cancelable: true,
        dataTransfer: data,
      });

      // @ts-ignore
      window.dxDragLastElement.dispatchEvent(dragDropEvent);
      // @ts-ignore
      window.dxDragLastElement = null;
    }
  }

  handleWindowsDragOver(xPos: number, yPos: number) {
    const displayScaleFactor = window.devicePixelRatio || 1;
    xPos /= displayScaleFactor;
    yPos /= displayScaleFactor;
    const element = document.elementFromPoint(xPos, yPos);

    // @ts-ignore
    if (element != window.dxDragLastElement) {
      // @ts-ignore
      if (window.dxDragLastElement) {
        const dragLeaveEvent = new DragEvent("dragleave", {
          bubbles: true,
          cancelable: true,
        });
        // @ts-ignore
        window.dxDragLastElement.dispatchEvent(dragLeaveEvent);
      }

      const dragOverEvent = new DragEvent("dragover", {
        bubbles: true,
        cancelable: true,
      });
      element.dispatchEvent(dragOverEvent);
      // @ts-ignore
      window.dxDragLastElement = element;
    }
  }

  handleWindowsDragLeave() {
    // @ts-ignore
    if (window.dxDragLastElement) {
      const dragLeaveEvent = new DragEvent("dragleave", {
        bubbles: true,
        cancelable: true,
      });
      // @ts-ignore
      window.dxDragLastElement.dispatchEvent(dragLeaveEvent);
      // @ts-ignore
      window.dxDragLastElement = null;
    }
  }

  handleEvent(event: Event, name: string, bubbles: boolean) {
    const target = event.target!;
    const element = getTargetId(target)!;
    const contents = serializeEvent(event, target);

    // Handle the event on the virtualdom and then preventDefault if it also preventsDefault
    // Some listeners
    let body = {
      name,
      data: contents,
      element,
      bubbles,
    };

    // liveview does not have synchronous event handling, so we need to send the event to the host
    if (
      this.liveview &&
      target instanceof HTMLInputElement &&
      (event.type === "change" || event.type === "input")
    ) {
      if (target.getAttribute("type") === "file") {
        this.readFiles(target, contents, bubbles, element, name);
        return;
      }
    }

    const response = this.sendSerializedEvent(body);
    // capture/prevent default of the event if the virtualdom wants to
    if (response) {
      if (response.preventDefault) {
        event.preventDefault();
      } else {
        // Attempt to intercept if the event is a click and the default action was not prevented
        if (target instanceof Element && event.type === "click") {
          this.handleClickNavigate(event, target);
        }
      }

      if (response.stopPropagation) {
        event.stopPropagation();
      }
    }
  }

  sendSerializedEvent(body: {
    name: string;
    element: number;
    data: any;
    bubbles: boolean;
  }): EventSyncResult | void {
    if (this.liveview) {
      this.sendIpcMessage("user_event", body);
    } else {
      // Run the event handler on the virtualdom
      return handleVirtualdomEventSync(this.eventsPath, JSON.stringify(body));
    }
  }

  handleClickNavigate(event: Event, target: Element) {
    // todo call prevent default if it's the right type of event
    if (!this.intercept_link_redirects) {
      return;
    }

    // If the target is an anchor tag, we want to intercept the click too, to prevent the browser from navigating
    let a_element = target.closest("a");
    if (a_element) {
      event.preventDefault();

      const href = a_element.getAttribute("href");
      if (href !== "" && href !== null && href !== undefined) {
        this.sendIpcMessage("browser_open", { href })
      }
    }
  }

  enqueueBytes(bytes: ArrayBuffer) {
    this.queuedBytes.push(bytes);
  }

  flushQueuedBytes() {
    // drain the queuedBytes
    const byteArray = this.queuedBytes;
    this.queuedBytes = [];

    for (let bytes of byteArray) {
      // @ts-ignore
      this.run_from_bytes(bytes);
    }
  }

  // Run the edits the next animation frame
  rafEdits(bytes: ArrayBuffer) {
    // In headless mode, the requestAnimationFrame callback is never called, so we need to run the bytes directly
    if (this.headless) {
      // @ts-ignore
      this.run_from_bytes(bytes);
      this.markEditsFinished();
    } else {
      this.enqueueBytes(bytes);
      requestAnimationFrame(() => {
        this.flushQueuedBytes();
        this.markEditsFinished();
      });
    }
  }

  waitForRequest(editsPath: string, required_server_key: string) {
    this.edits = new WebSocket(editsPath);
    // Only trust the websocket once it sends us the required server key
    let authenticated = false;
    // Reconnect if the websocket closes. This may happen on ios when the app is suspended
    // in the background: https://github.com/DioxusLabs/dioxus/issues/4374
    this.edits.onclose = () => {
      setTimeout(() => {
        // If the edits path has changed, we don't want to reconnect to the old one
        if (this.edits.url != editsPath) {
          return;
        }
        this.waitForRequest(editsPath, required_server_key);
      }, 100);
    };
    this.edits.onmessage = (event) => {
      const data = event.data;
      if (data instanceof Blob) {
        if (!authenticated) {
          return;
        }
        // If the data is a blob, we need to convert it to an ArrayBuffer
        data.arrayBuffer().then((buffer) => {
          this.rafEdits(buffer);
        });
      } else if (typeof data === "string") {
        if (data === required_server_key) {
          // If the data is the required server key, we can trust the websocket
          authenticated = true;
          return;
        }
      }
    };
  }

  markEditsFinished() {
    // Send an empty ArrayBuffer to the edits websocket to signal that the edits are finished
    // This is used to signal that the edits are done and the next request can be processed
    this.edits.send(new ArrayBuffer(0));
  }

  kickAllStylesheetsOnPage() {
    // If this function is being called and we have not explicitly set kickStylesheets to true, then we should
    // force kick the stylesheets, regardless if they have a dioxus attribute or not
    // This happens when any hotreload happens.
    let stylesheets = document.querySelectorAll("link[rel=stylesheet]");
    for (let i = 0; i < stylesheets.length; i++) {
      let sheet = stylesheets[i] as HTMLLinkElement;
      // Split up the url and add a extra random query param to force the browser to reload he asset
      const splitByQuery = sheet.href.split("?");
      let url = splitByQuery[0];
      let query = splitByQuery[1];
      if (!query) {
        query = "";
      }
      let queryParams = new URLSearchParams(query);
      // Delete the existing dx_force_reload entry if it exists
      queryParams.delete("dx_force_reload");
      // And add a new random dx_force_reload query param to force the browser to reload the asset
      queryParams.append("dx_force_reload", Math.random().toString());
      sheet.href = `${url}?${queryParams}`;
    }
  }

  //  A liveview only function
  // Desktop will intercept the event before it hits this
  async readFiles(
    target: HTMLInputElement,
    contents: SerializedEvent,
    bubbles: boolean,
    realId: NodeId,
    name: string
  ) {
    let files = target.files!;
    let file_contents: { [name: string]: number[] } = {};

    for (let i = 0; i < files.length; i++) {
      const file = files[i];
      file_contents[file.name] = Array.from(
        new Uint8Array(await file.arrayBuffer())
      );
    }

    contents.files = { files: file_contents };

    const message = this.sendSerializedEvent({
      name: name,
      element: realId,
      data: contents,
      bubbles,
    });

    this.ipc.postMessage(message);
  }
}

type ElementQuery =
  | { method: "scrollOffset" | "scrollSize" | "clientRect" }
  | {
      method: "scrollTo";
      options: {
        behavior: ScrollBehavior;
        vertical: ScrollLogicalPosition;
        horizontal: ScrollLogicalPosition;
      };
    }
  | { method: "scroll"; x: number; y: number; behavior: ScrollBehavior }
  | { method: "focus"; focus: boolean }
  | { method: "setPointerCapture" | "releasePointerCapture"; pointer: number }
  | {
      method:
        | "showModal"
        | "close"
        | "click"
        | "imageComplete"
        | "windowMetrics";
    };

type BindingArg =
  | { value: any }
  | { element: NodeId }
  | { sender: number }
  | { receiver: number };

// What a binding sees for a JsReceiver: `recv()` resolves with the next value, or undefined once
// Rust drops the sink.
class BindingReceiver {
  pending: any[] = [];
  waiting: ((value: any) => void)[] = [];
  closed = false;
  handle = { recv: () => this.recv() };

  recv(): Promise<any> {
    if (this.pending.length > 0) {
      return Promise.resolve(this.pending.shift());
    }
    if (this.closed) {
      return Promise.resolve(undefined);
    }
    return new Promise((resolve) => this.waiting.push(resolve));
  }

  push(value: any) {
    const waiter = this.waiting.shift();
    if (waiter) {
      waiter(value);
    } else {
      this.pending.push(value);
    }
  }

  close() {
    this.closed = true;
    for (const waiter of this.waiting.splice(0)) {
      waiter(undefined);
    }
  }
}

type HostOp =
  | {
      op: "head";
      tag: string;
      attributes: [string, string][];
      contents: string | null;
    }
  | { op: "element"; request: number; id: NodeId; query: ElementQuery }
  | {
      op: "call";
      request: number;
      module: string;
      export: string;
      args: BindingArg[];
    }
  | { op: "push"; channel: number; value: any }
  | { op: "close"; channel: number }
  | { op: "dispose"; handle: number }
  | { op: "listen"; target: "window" | "document"; event: string; channel: number }
  | { op: "waitForEdits"; path: string; key: string }
  | { op: "kickStylesheets" }
  | {
      op: "toast";
      header: string;
      message: string;
      level: string;
      duration: number;
      reload: boolean;
    }
  | { op: "windowsDragDrop" | "windowsDragLeave" }
  | { op: "windowsDragOver"; x: number; y: number };

function createHeadElement(
  tag: string,
  attributes: [string, string][],
  contents: string | null
) {
  const element = document.createElement(tag);
  for (const [key, value] of attributes) {
    element.setAttribute(key, value);
  }
  if (contents) {
    element.appendChild(document.createTextNode(contents));
  }
  document.head.appendChild(element);
}

function errorMessage(err: any): string {
  return err instanceof Error ? err.message : String(err);
}

type EventSyncResult = {
  preventDefault: boolean;
  stopPropagation: boolean;
};

// This function sends the event to the virtualdom and then waits for the virtualdom to process it
//
// However, it's not really suitable for liveview, because it's synchronous and will block the main thread
// We should definitely consider using a websocket if we want to block... or just not block on liveview
// Liveview is a little bit of a tricky beast
function handleVirtualdomEventSync(
  endpoint: string,
  contents: string
): EventSyncResult {
  // Handle the event on the virtualdom and then process whatever its output was
  const xhr = new XMLHttpRequest();

  // Serialize the event and send it to the custom protocol in the Rust side of things
  xhr.open("POST", endpoint, false);
  xhr.setRequestHeader("Content-Type", "application/json");

  // hack for android since we CANT SEND BODIES (because wry is using shouldInterceptRequest)
  //
  // https://issuetracker.google.com/issues/119844519
  // https://stackoverflow.com/questions/43273640/android-webviewclient-how-to-get-post-request-body
  // https://developer.android.com/reference/android/webkit/WebViewClient#shouldInterceptRequest(android.webkit.WebView,%20android.webkit.WebResourceRequest)
  //
  // the issue here isn't that big, tbh, but there's a small chance we lose the event due to header max size (16k per header, 32k max)
  const contents_bytes = new TextEncoder().encode(contents);
  const contents_base64 = btoa(String.fromCharCode.apply(null, contents_bytes));
  xhr.setRequestHeader("dioxus-data", contents_base64);
  xhr.send();

  // Deserialize the response, and then prevent the default/capture the event if the virtualdom wants to
  return JSON.parse(xhr.responseText);
}

function getTargetId(target: EventTarget): NodeId | null {
  // Ensure that the target is a node, sometimes it's nota
  if (!(target instanceof Node)) {
    return null;
  }

  let ourTarget = target;
  let realId = null;

  while (realId == null) {
    if (ourTarget === null) {
      return null;
    }

    if (ourTarget instanceof Element) {
      realId = ourTarget.getAttribute(`data-dioxus-id`);
    }

    ourTarget = ourTarget.parentNode;
  }

  return parseInt(realId);
}
