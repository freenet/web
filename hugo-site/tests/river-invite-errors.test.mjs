// Runs the invitation button's own script against a stub page and checks that a
// failure never strands the visitor: every error leaves a working "Try again"
// button, a reply without an invite code is an error, and Copy works (or says
// what to do) where the browser has no clipboard API. Also checks the proof of
// work that the script finds.
//
// Usage: node hugo-site/tests/river-invite-errors.test.mjs

import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import vm from "node:vm";

const here = dirname(fileURLToPath(import.meta.url));
const shortcode = readFileSync(
  join(here, "..", "themes/freenet/layouts/shortcodes/river-invite-button.html"),
  "utf8",
);
const script = shortcode.match(/<script>([\s\S]*?)<\/script>/)?.[1];
if (!script) throw new Error("no <script> block in river-invite-button.html");

const ids = new Set([...shortcode.matchAll(/\sid="([^"]+)"/g)].map((m) => m[1]));
const BASE = "https://river.example/";

const reply = (status, body) => async () => ({
  ok: status >= 200 && status < 300,
  status,
  json: async () => {
    if (body === undefined) throw new SyntaxError("not JSON");
    return body;
  },
});
const invited = reply(200, { invite_code: "a+b" });
const offline = async () => {
  throw new TypeError("Failed to fetch");
};

// `mint` answers each POST /create-invite in turn, and `challenge` each GET
// /invite-challenge. Without one that route answers 404, and the script then
// skips proof of work.
function loadPage({ oneClick, mint = [], challenge = [], navigator = {}, execCommand = () => false }) {
  const elements = {};
  const element = (id) => {
    if (!ids.has(id)) return null;
    return (elements[id] ??= {
      style: { display: /^invite-(result|error|loading)$/.test(id) ? "none" : "" },
      textContent: "",
      href: "#",
      listeners: {},
      getAttribute: (name) =>
        ({ "data-river-base": BASE, "data-one-click": oneClick ? "1" : "" })[name] ?? null,
      addEventListener(event, fn) {
        this.listeners[event] = fn;
      },
    });
  };
  const page = { element, selected: null, windowListeners: {} };
  page.location = { href: "https://freenet.org/try/" };
  let ready;
  const window = {
    ghostkeyApiUrl: "https://api.example",
    location: page.location,
    addEventListener: (event, fn) => {
      page.windowListeners[event] = fn;
    },
    getSelection: () => ({
      selectAllChildren: (node) => {
        page.selected = node;
      },
    }),
  };
  vm.runInNewContext(script, {
    window,
    navigator,
    document: {
      getElementById: element,
      addEventListener: (event, fn) => {
        if (event === "DOMContentLoaded") ready = fn;
      },
      execCommand,
    },
    TextEncoder,
    performance,
    MessageChannel,
    setTimeout: () => 0,
    fetch: async (url, options) =>
      (url.endsWith("/invite-challenge") ? (challenge.shift() ?? reply(404, {})) : mint.shift())(
        options,
      ),
  });
  ready();
  page.click = async (id) => {
    const el = element(id);
    if (!el?.listeners.click) throw new Error(`nothing to click: #${id}`);
    await el.listeners.click.call(el);
    // Let promise chains the handler did not return settle.
    await new Promise((resolve) => setImmediate(resolve));
  };
  page.visible = () =>
    ["form", "loading", "error", "result"]
      .filter((name) => element(`invite-${name}`).style.display !== "none")
      .join(",");
  return page;
}

let failed = false;
async function test(name, fn) {
  try {
    await fn();
    console.log(`ok   ${name}`);
  } catch (e) {
    failed = true;
    console.log(`FAIL ${name}: ${e.message}`);
  }
}
function equal(got, want, what) {
  if (got !== want) {
    throw new Error(`${what}: got ${JSON.stringify(got)}, want ${JSON.stringify(want)}`);
  }
}
process.on("unhandledRejection", (e) => {
  failed = true;
  process.exitCode = 1;
  console.log(`FAIL unhandled rejection: ${e.message}`);
});

const failures = {
  "429 with a wait": reply(429, { error: "Too many invites", retry_after_seconds: 90 }),
  "503 that is not JSON": reply(503),
  "network error": offline,
  "reply without an invite code": reply(200, {}),
  "reply that is not JSON": reply(200),
  "reply that is JSON null": reply(200, null),
  "empty invite code": reply(200, { invite_code: "" }),
};
for (const oneClick of [true, false]) {
  for (const [name, failure] of Object.entries(failures)) {
    await test(`${oneClick ? "/try/" : "/quickstart/"}: ${name}, then Try again works`, async () => {
      const page = loadPage({ oneClick, mint: [failure, invited] });
      await page.click("get-invite-btn");
      equal(page.visible(), "error", "shown after the failure");
      equal(page.location.href, "https://freenet.org/try/", "address after the failure");
      if (!page.element("error-message").textContent) throw new Error("no error message");
      await page.click("invite-retry-btn");
      const url = `${BASE}?invitation=a%2Bb`;
      if (oneClick) {
        equal(page.location.href, url, "address after the retry");
      } else {
        equal(page.visible(), "result", "shown after the retry");
        equal(page.element("invite-link").href, url, "River link after the retry");
      }
    });
  }
}

// Difficulty 0: the first nonce already solves it.
const easy = reply(200, { challenge: "00".repeat(16), difficulty: 0 });
for (const [name, challenge, mint] of [
  ["challenge refused with 503", [reply(503), easy], [invited]],
  ["challenge request offline", [offline, easy], [invited]],
  ["challenge that is JSON null", [reply(200, null), easy], [invited]],
  ["mint refused after proof of work", [easy, easy], [failures["429 with a wait"], invited]],
]) {
  await test(`${name}, then Try again works`, async () => {
    const page = loadPage({ challenge, mint });
    await page.click("get-invite-btn");
    equal(page.visible(), "error", "shown after the failure");
    await page.click("invite-retry-btn");
    equal(page.visible(), "result", "shown after the retry");
    equal(challenge.length + mint.length, 0, "unused API answers");
  });
}

await test("the proof of work is the one the server checks", async () => {
  for (let i = 0; i < 8; i++) {
    const id = Buffer.alloc(16, i * 37);
    let sent;
    const page = loadPage({
      challenge: [reply(200, { challenge: id.toString("hex"), difficulty: 10 + i })],
      mint: [async (options) => ((sent = JSON.parse(options.body)), invited())],
    });
    await page.click("get-invite-btn");
    equal(page.visible(), "result", "shown after the proof");
    const nonce = Buffer.alloc(8);
    nonce.writeBigUInt64BE(BigInt(sent.nonce));
    const hash = createHash("sha256")
      .update("freenet-river-invite-pow-v1")
      .update(id)
      .update(nonce)
      .digest();
    if (Math.clz32(hash.readUInt32BE()) < 10 + i) throw new Error(`wrong nonce ${sent.nonce}`);
  }
});

await test("429 says how long to wait", async () => {
  const page = loadPage({ mint: [failures["429 with a wait"]] });
  await page.click("get-invite-btn");
  equal(page.element("error-message").textContent, "Too many invites", "message");
  equal(
    page.element("retry-message").textContent,
    "You can try again in approximately 2 minute(s).",
    "wait",
  );
});

await test("a network error is explained in plain words", async () => {
  const page = loadPage({ mint: [offline] });
  await page.click("get-invite-btn");
  const message = page.element("error-message").textContent;
  if (!/could not reach the invite server/i.test(message)) throw new Error(message);
});

await test("/try/: Back from River shows the button again", async () => {
  const page = loadPage({ oneClick: true, mint: [invited] });
  await page.click("get-invite-btn");
  page.windowListeners.pageshow?.({ persisted: true });
  equal(page.visible(), "form", "shown after Back");
});

async function copy(options) {
  const page = loadPage({ mint: [invited], ...options });
  await page.click("get-invite-btn");
  await page.click("copy-invite-btn");
  return page;
}
await test("Copy uses the clipboard API", async () => {
  let copied;
  const page = await copy({ navigator: { clipboard: { writeText: async (t) => (copied = t) } } });
  equal(copied, "a+b", "clipboard");
  equal(page.element("copy-invite-btn").textContent, "Copied!", "button");
});
const denied = {
  clipboard: {
    writeText: async () => {
      throw new Error("NotAllowedError");
    },
  },
};
for (const [name, navigator] of [
  ["no clipboard API", {}],
  ["clipboard denied", denied],
]) {
  await test(`Copy with ${name} falls back to execCommand`, async () => {
    const page = await copy({ navigator, execCommand: (c) => c === "copy" });
    equal(page.selected?.textContent, "a+b", "selection");
    equal(page.element("copy-invite-btn").textContent, "Copied!", "button");
  });
  await test(`Copy with ${name} and no execCommand selects the code`, async () => {
    const page = await copy({ navigator });
    equal(page.selected?.textContent, "a+b", "selection");
    equal(page.element("copy-invite-btn").textContent, "Press Ctrl/Cmd+C", "button");
  });
}

await test("Copy still says what to do when execCommand throws", async () => {
  const page = await copy({
    execCommand: () => {
      throw new Error("unsupported");
    },
  });
  equal(page.element("copy-invite-btn").textContent, "Press Ctrl/Cmd+C", "button");
});

await test("the River link opens without a referrer or opener", () => {
  const link = shortcode.match(/<a id="invite-link"[^>]*>/)[0];
  if (!link.includes('rel="noopener noreferrer"')) throw new Error(link);
});

if (failed) process.exit(1);
