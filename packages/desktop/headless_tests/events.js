// The events the headless tests dispatch, keyed by the id of the element that receives them.
// Each case builds the event, may prepare the element, and returns the event to dispatch.
const cases = {
  button: (element) => {
    const event = new MouseEvent("click", {
      view: window,
      bubbles: true,
      cancelable: true,
      button: 0,
    });
    return event;
  },
  mouse_move_div: (element) => {
    const event = new MouseEvent("mousemove", {
      view: window,
      bubbles: true,
      cancelable: true,
      buttons: 2,
    });
    return event;
  },
  mouse_click_div: (element) => {
    const event = new MouseEvent("click", {
      view: window,
      bubbles: true,
      cancelable: true,
      buttons: 2,
      button: 2,
    });
    return event;
  },
  mouse_dblclick_div: (element) => {
    const event = new MouseEvent("dblclick", {
      view: window,
      bubbles: true,
      cancelable: true,
      buttons: 1 | 2,
      button: 2,
    });
    return event;
  },
  mouse_down_div: (element) => {
    const event = new MouseEvent("mousedown", {
      view: window,
      bubbles: true,
      cancelable: true,
      buttons: 2,
      button: 2,
    });
    return event;
  },
  mouse_up_div: (element) => {
    const event = new MouseEvent("mouseup", {
      view: window,
      bubbles: true,
      cancelable: true,
      buttons: 0,
      button: 0,
    });
    return event;
  },
  wheel_div: (element) => {
    const event = new WheelEvent("wheel", {
      view: window,
      deltaX: 1.0,
      deltaY: 2.0,
      deltaZ: 3.0,
      deltaMode: 0x00,
      bubbles: true,
    });
    return event;
  },
  scroll_child: (element) => {
    const event = new Event("scroll", { bubbles: false });
    return event;
  },
  key_down_div: (element) => {
    const event = new KeyboardEvent("keydown", {
      key: "a",
      code: "KeyA",
      location: 0,
      repeat: true,
      keyCode: 65,
      charCode: 97,
      char: "a",
      charCode: 0,
      altKey: false,
      ctrlKey: false,
      metaKey: false,
      shiftKey: false,
      isComposing: true,
      which: 65,
      bubbles: true,
    });
    return event;
  },
  key_up_div: (element) => {
    const event = new KeyboardEvent("keyup", {
      key: "a",
      code: "KeyA",
      location: 0,
      repeat: false,
      keyCode: 65,
      charCode: 97,
      char: "a",
      charCode: 0,
      altKey: false,
      ctrlKey: false,
      metaKey: false,
      shiftKey: false,
      isComposing: false,
      which: 65,
      bubbles: true,
    });
    return event;
  },
  key_press_div: (element) => {
    const event = new KeyboardEvent("keypress", {
      key: "a",
      code: "KeyA",
      location: 0,
      repeat: false,
      keyCode: 65,
      charCode: 97,
      char: "a",
      charCode: 0,
      altKey: false,
      ctrlKey: false,
      metaKey: false,
      shiftKey: false,
      isComposing: false,
      which: 65,
      bubbles: true,
    });
    return event;
  },
  focus_in_div: (element) => {
    const event = new FocusEvent("focusin", { bubbles: true });
    return event;
  },
  focus_out_div: (element) => {
    const event = new FocusEvent("focusout", { bubbles: true });
    return event;
  },
  "form-username": (element) => {
    const event = new Event("input", {
      bubbles: true,
      cancelable: true,
      composed: true,
    });
    element.value = "hello";
    return event;
  },
  "form-submitter": (element) => {
    const event = new Event("submit", {
      bubbles: true,
      cancelable: true,
      composed: true,
    });
    element.submit();
    return event;
  },
  "select-many": (element) => {
    const event = new Event("input", {
      bubbles: true,
      cancelable: true,
      composed: true,
    });
    document.getElementById("usa").selected = true;
    document.getElementById("canada").selected = true;
    document.getElementById("mexico").selected = false;

    return event;
  },
  unicode: (element) => {
    const event = new InputEvent("input", {
      inputType: "insertText",
      bubbles: true,
      cancelable: true,
    });
    element.value = "🦀";
    return event;
  },
  before_input: (element) => {
    const event = new InputEvent("beforeinput", {
      inputType: "insertText",
      data: "x",
      bubbles: true,
      cancelable: true,
      isComposing: false,
    });
    element.value = "hello";
    return event;
  },
  before_input_composing: (element) => {
    const event = new InputEvent("beforeinput", {
      inputType: "insertCompositionText",
      data: "あ",
      bubbles: true,
      cancelable: true,
      isComposing: true,
    });
    return event;
  },
  before_input_contenteditable: (element) => {
    const event = new InputEvent("beforeinput", {
      inputType: "insertText",
      data: "z",
      bubbles: true,
      cancelable: true,
      isComposing: false,
    });
    element.textContent = "draft";
    return event;
  },
  paste: (element) => {
    const event = (() => {
      let data = new DataTransfer();
      data.setData("text/plain", "pasted text");
      return new ClipboardEvent("paste", {
        clipboardData: data,
        bubbles: true,
        cancelable: true,
      });
    })();
    return event;
  },
  // forms.rs
  increment: () =>
    new MouseEvent("click", {
      view: window,
      bubbles: true,
      cancelable: true,
      buttons: 2,
      button: 2,
    }),
  "form-submit": () =>
    new Event("click", {
      view: window,
      bubbles: true,
      cancelable: true,
      buttons: 2,
      button: 2,
    }),
};

export function dispatch(id) {
  const element = document.getElementById(id);
  element.dispatchEvent(cases[id](element));
}

// Resolves with the element's innerHTML once it exists.
export function innerHtml(id) {
  return new Promise((resolve) => {
    const interval = setInterval(() => {
      const element = document.getElementById(id);
      if (element) {
        clearInterval(interval);
        resolve(element.innerHTML);
      }
    }, 100);
  });
}
