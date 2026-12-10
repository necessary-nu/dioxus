const intercept_link_redirects = false;

// The glue's script tag names the websocket endpoint; relative paths connect to this page's host.
const WS_ADDR = (() => {
  const path = document.currentScript.dataset.ws;
  if (!path.startsWith("/")) {
    return path;
  }
  const protocol = location.protocol === "https:" ? "wss:" : "ws:";
  return `${protocol}//${location.host}${path}`;
})();

function main() {
  let root = window.document.getElementById("main");
  if (root != null) {
    window.ipc = new IPC(root);
  }
}

class IPC {
  constructor(root) {
    window.interpreter = new NativeInterpreter();
    window.interpreter.initialize(root);
    window.interpreter.liveview = true;
    window.interpreter.ipc = this;
    window.interpreter.jsModuleBase = jsModuleBase(WS_ADDR);
    const ws = new WebSocket(WS_ADDR);
    ws.binaryType = "arraybuffer";

    function ping() {
      ws.send("__ping__");
    }

    ws.onopen = () => {
      // we ping every 30 seconds to keep the websocket alive
      setInterval(ping, 30000);
    };

    ws.onerror = (err) => {
      // todo: retry the connection
    };

    ws.onmessage = (message) => {
      const u8view = new Uint8Array(message.data);
      const binaryFrame = u8view[0] == 1;
      const messageData = message.data.slice(1);
      // The first byte tells the shim if this is a binary of text frame
      if (binaryFrame) {
        // binary frame
        window.interpreter.run_from_bytes(messageData);
      } else {
        // text frame
        let decoder = new TextDecoder("utf-8");

        // Using decode method to get string output
        let str = decoder.decode(messageData);
        // Ignore pongs
        if (str != "__pong__") {
          dispatch(JSON.parse(str));
        }
      }
    };

    this.ws = ws;
  }

  postMessage(msg) {
    this.ws.send(msg);
  }
}

// Operations from the server. LiveView's own are handled here; the rest belong to the interpreter.
function dispatch(op) {
  switch (op.op) {
    case "title":
      document.title = op.title;
      break;
    case "historyInit":
      window.interpreter.answer(op.request, () => {
        window.addEventListener("popstate", (event) => {
          window.interpreter.sendIpcMessage("history", {
            route: currentRoute(),
            state: event.state,
          });
        });
        return [
          currentRoute(),
          history.state,
          JSON.parse(sessionStorage.getItem("liveview")),
          history.length,
        ];
      });
      break;
    // pushState and replaceState never fire popstate.
    case "historyPush":
      history.pushState(op.state, "", op.route);
      sessionStorage.setItem("liveview", JSON.stringify(op.session));
      break;
    case "historyReplace":
      history.replaceState(op.state, "", op.route);
      sessionStorage.setItem("liveview", JSON.stringify(op.session));
      break;
    // back and forward fire popstate, which reports the new route.
    case "historyBack":
      history.back();
      break;
    case "historyForward":
      history.forward();
      break;
    case "historyExternal":
      location.href = op.url;
      break;
    default:
      window.interpreter.dispatch(op);
  }
}

// Binding modules are served at `__dioxus/js/` next to the websocket endpoint.
function jsModuleBase(wsAddr) {
  const url = new URL(wsAddr);
  url.protocol = url.protocol === "wss:" ? "https:" : "http:";
  url.pathname = url.pathname.replace(/[^/]*$/, "") + "__dioxus/js/";
  return url.href;
}

function currentRoute() {
  return location.pathname + location.search + location.hash;
}

main();
