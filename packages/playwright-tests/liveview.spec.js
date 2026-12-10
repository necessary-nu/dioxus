// @ts-check
const { test, expect } = require("@playwright/test");

test("button click", async ({ page }) => {
  await page.goto("http://127.0.0.1:3030");

  // Expect the page to contain the counter text.
  const main = page.locator("#main");
  await expect(main).toContainText("hello axum! 0");

  // Click the increment button.
  await page.getByRole("button", { name: "Increment" }).click();

  // Expect the page to contain the updated counter text.
  await expect(main).toContainText("hello axum! 1");
});

test("svg", async ({ page }) => {
  await page.goto("http://127.0.0.1:3030");

  // Expect the page to contain the svg.
  const svg = page.locator("svg");

  // Expect the svg to contain the circle.
  const circle = svg.locator("circle");
  await expect(circle).toHaveAttribute("cx", "50");
  await expect(circle).toHaveAttribute("cy", "50");
  await expect(circle).toHaveAttribute("r", "40");
  await expect(circle).toHaveAttribute("stroke", "green");
  await expect(circle).toHaveAttribute("fill", "yellow");
});

test("raw attribute", async ({ page }) => {
  await page.goto("http://127.0.0.1:3030");

  // Expect the page to contain the div with the raw attribute.
  const div = page.locator("div.raw-attribute-div");
  await expect(div).toHaveAttribute("raw-attribute", "raw-attribute-value");
});

test("hidden attribute", async ({ page }) => {
  await page.goto("http://127.0.0.1:3030");

  // Expect the page to contain the div with the hidden attribute.
  const div = page.locator("div.hidden-attribute-div");
  await expect(div).toHaveAttribute("hidden", "true");
});

test("dangerous inner html", async ({ page }) => {
  await page.goto("http://127.0.0.1:3030");

  // Expect the page to contain the div with the dangerous inner html.
  const div = page.locator("div.dangerous-inner-html-div");
  await expect(div).toContainText("hello dangerous inner html");
});

test("input value", async ({ page }) => {
  await page.goto("http://127.0.0.1:3030");

  // Expect the page to contain the input with the value.
  const input = page.locator("input");
  await expect(input).toHaveValue("hello input");
});

test("style", async ({ page }) => {
  await page.goto("http://127.0.0.1:3030");

  // Expect the page to contain the div with the style.
  const div = page.locator("div.style-div");
  await expect(div).toHaveText("colored text");
  await expect(div).toHaveCSS("color", "rgb(255, 0, 0)");
});

test("onmounted", async ({ page }) => {
  await page.goto("http://127.0.0.1:3030");

  // Expect the onmounted event to be called exactly once.
  const mountedDiv = page.locator("div.onmounted-div");
  await expect(mountedDiv).toHaveText("onmounted was called 1 times");
});

test("url is not run as script", async ({ page }) => {
  // Browsers do not percent-encode `'` in a fragment, so this reaches the
  // history script verbatim.
  const fragment = "#');window.__dioxus_marker='injected';//";
  await page.goto(`http://127.0.0.1:3030/${fragment}`);

  // Wait for the history integration to record the initial route.
  await expect
    .poll(() => page.evaluate(() => sessionStorage.getItem("liveview")))
    .not.toBeNull();

  expect(await page.evaluate(() => "__dioxus_marker" in window)).toBe(false);
  const session = await page.evaluate(() =>
    JSON.parse(sessionStorage.getItem("liveview")),
  );
  expect(Object.values(session.routes)).toContain(`/${fragment}`);
});

test("title and head elements", async ({ page }) => {
  await page.goto("http://127.0.0.1:3030");

  await expect(page).toHaveTitle("LiveView title");
  await expect(page.locator('meta[name="dioxus-test"]')).toHaveAttribute(
    "content",
    "meta value",
  );
});

test("mounted queries", async ({ page }) => {
  await page.goto("http://127.0.0.1:3030");

  await expect(page.locator("div.mounted-query-div")).toHaveText("120x30");
  const viewport = page.viewportSize();
  await expect(page.locator("div.window-metrics")).toHaveText(
    `${viewport.width}x${viewport.height} 1`,
  );
  await expect(page.locator("button.mounted-click")).toHaveText("clicked 1");
  await expect(page.locator("div.image-state")).toHaveText("complete true");

  const dialog = page.locator("dialog.mounted-dialog");
  await page.locator("button.mounted-dialog-toggle").click();
  await expect(dialog).toHaveAttribute("open", "");
  await expect(dialog).not.toHaveAttribute("open");
});

test("history push and back", async ({ page }) => {
  await page.goto("http://127.0.0.1:3030");
  await expect
    .poll(() => page.evaluate(() => sessionStorage.getItem("liveview")))
    .not.toBeNull();

  await page.locator("button.history-push-button").click();
  await expect(page).toHaveURL("http://127.0.0.1:3030/pushed?x=1#y");

  await page.goBack();
  await expect(page).toHaveURL("http://127.0.0.1:3030/");
  // The server records the popstate the page reported.
  await expect
    .poll(async () => {
      const session = await page.evaluate(() =>
        JSON.parse(sessionStorage.getItem("liveview")),
      );
      return session.routes[session.last_visited];
    })
    .toBe("/");
});

test("js bindings", async ({ page }) => {
  await page.goto("http://127.0.0.1:3030");

  const target = page.locator("div.binding-target");
  const results = page.locator("div.binding-result");
  await expect(results.first()).toHaveText(
    "div 7 12 JavaScript threw: binding failed on purpose",
  );
  await expect(target).toHaveAttribute("data-described", "mounted");
  // Sent before the binding was called.
  await expect(target).toHaveAttribute("data-command", "ready");

  await target.click();
  await expect(results.nth(1)).toHaveText("click 1");
  await expect(target).toHaveAttribute("data-command", "clicked 1");

  // Dropping the handle and the sink cleans up the page side.
  await page.locator("button.binding-dispose").click();
  await expect(target).toHaveAttribute("data-disposed", "true");
  await expect(target).toHaveAttribute("data-command", "closed");
  await target.click();
  await expect(results).toHaveCount(2);
});

test("global listeners", async ({ page }) => {
  await page.goto("http://127.0.0.1:3030");
  const clicks = page.locator("div.global-clicks");
  // Other components click elements as they mount; count from here.
  await page.waitForTimeout(500);
  const before = Number(await clicks.textContent());

  await page.keyboard.press("a");
  await page.keyboard.press("Escape");
  await expect(page.locator("div.global-keys")).toHaveText("a,Escape");
  await page.locator("div.global-keys").click();
  await expect(clicks).toHaveText(String(before + 1));

  // Unmounting the components removes their listeners.
  await page.locator("button.global-stop").click();
  await page.waitForTimeout(300);
  const stopped = await clicks.textContent();
  await page.keyboard.press("b");
  await page.locator("div.global-keys").click();
  await page.waitForTimeout(300);
  await expect(page.locator("div.global-keys")).toHaveText("a,Escape");
  await expect(clicks).toHaveText(stopped);
});

test("strict content security policy", async ({ page }) => {
  const violations = [];
  page.on("console", (message) => {
    if (message.text().includes("Content Security Policy")) violations.push(message.text());
  });
  // The page reports violations as events too, including ones the console would miss.
  await page.addInitScript(() => {
    window.__violations = [];
    document.addEventListener("securitypolicyviolation", (e) =>
      window.__violations.push(`${e.violatedDirective} ${e.blockedURI}`),
    );
  });
  const response = await page.goto("http://127.0.0.1:3030");
  expect(response.headers()["content-security-policy"]).toBe("script-src 'self'");

  // Everything that used to need inline scripts or eval: edits, bindings, history.
  await page.getByRole("button", { name: "Increment" }).click();
  await expect(page.locator("#main")).toContainText("hello axum! 1");
  await expect(page.locator("div.binding-result").first()).toHaveText(
    "div 7 12 JavaScript threw: binding failed on purpose",
  );
  await page.locator("button.history-push-button").click();
  await expect(page).toHaveURL("http://127.0.0.1:3030/pushed?x=1#y");

  expect(await page.evaluate(() => window.__violations)).toEqual([]);
  expect(violations).toEqual([]);
});
