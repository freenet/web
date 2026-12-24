// Runs the invitation button's own script and checks which River address it
// opens. River on web.freenet.org links to /try/?host=web.freenet.org, and the
// visitor must go back to that hostname: the browser keeps a separate access
// key per hostname, so opening River on the other one joins the room under a
// second identity.
//
// Usage: node hugo-site/tests/try-invite-host.test.mjs

import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import vm from "node:vm";

const here = dirname(fileURLToPath(import.meta.url));
const read = (path) => readFileSync(join(here, "..", path), "utf8");
const shortcode = read("themes/freenet/layouts/shortcodes/river-invite-button.html");
const script = shortcode.match(/<script>([\s\S]*?)<\/script>/)?.[1];
if (!script) throw new Error("no <script> block in river-invite-button.html");
if (script.includes("{{")) throw new Error("the script now needs Hugo to render it");

const RIVER_PATH = "/v1/contract/web/raAqMhMG7KUpXBU2SxgCQ3Vh4PYjttxdSWd9ftV7RLv/";
const LOCAL_BASE = shortcode.match(/default "(http:\/\/localhost[^"]*)"/)?.[1];

// The button's data attributes as the shortcode renders them for one page.
function buttonAttributes(page) {
  const call = read(page).match(/{{< river-invite-button (.*?) >}}/)?.[1];
  if (!call) throw new Error(`no river-invite-button in ${page}`);
  const params = Object.fromEntries(
    [...call.matchAll(/(\w+)="([^"]*)"/g)].map((m) => [m[1], m[2]]),
  );
  return {
    "data-river-base": params.base ?? LOCAL_BASE,
    "data-one-click": params.hosted === "true" ? "1" : "",
  };
}

// Loads the script with a stub DOM, clicks the button, and returns the River
// address the visitor is sent to (or offered, on the two-step quickstart page).
async function clickInvite(page, search) {
  const elements = {};
  const element = (id) =>
    (elements[id] ??= {
      style: {},
      textContent: "",
      href: "#",
      listeners: {},
      attributes: id === "get-invite-btn" ? buttonAttributes(page) : {},
      getAttribute(name) {
        return this.attributes[name] ?? null;
      },
      addEventListener(event, fn) {
        this.listeners[event] = fn;
      },
    });
  const location = { search, href: `https://freenet.org/${search}` };
  const startHref = location.href;
  let ready;
  const context = {
    window: { ghostkeyApiUrl: "https://api.example", location },
    location,
    document: {
      getElementById: element,
      addEventListener: (event, fn) => {
        if (event === "DOMContentLoaded") ready = fn;
      },
    },
    TextEncoder,
    URL,
    URLSearchParams,
    // No challenge route: the script falls back to a plain create-invite call,
    // which keeps proof of work out of this test.
    fetch: async (url) =>
      url.endsWith("/invite-challenge")
        ? { ok: false, status: 404, json: async () => ({}) }
        : { ok: true, status: 200, json: async () => ({ invite_code: "a+b/c" }) },
  };
  vm.runInNewContext(script, context);
  ready();
  await element("get-invite-btn").listeners.click.call(element("get-invite-btn"));
  if (element("error-message").textContent) throw new Error(element("error-message").textContent);
  return location.href === startHref ? element("invite-link").href : location.href;
}

const TRY = "content/try/_index.md";
const QUICKSTART = "content/quickstart/_index.md";
const onTry = "https://try.freenet.org";
const onWeb = "https://web.freenet.org";
const onLocal = "http://localhost:7509";

const cases = [
  [TRY, "", onTry],
  [TRY, "?host=web.freenet.org", onWeb],
  [TRY, "?utm_source=x&host=web.freenet.org", onWeb],
  [TRY, "?host=try.freenet.org", onTry],
  // The address carries an invitation key, so any other host is ignored.
  ...[
    "",
    "evil.example",
    "web.freenet.org.evil.example",
    "xweb.freenet.org",
    "web.freenet.org:8443",
    "web.freenet.org@evil.example",
    "evil.example/web.freenet.org",
    "https://web.freenet.org",
    "WEB.FREENET.ORG",
    " web.freenet.org",
    "localhost:7509",
    "constructor",
  ].map((host) => [TRY, `?host=${encodeURIComponent(host)}`, onTry]),
  // Quickstart opens the visitor's own peer whatever the link says.
  [QUICKSTART, "", onLocal],
  [QUICKSTART, "?host=web.freenet.org", onLocal],
];

let failures = 0;
for (const [page, search, origin] of cases) {
  const want = `${origin}${RIVER_PATH}?invitation=a%2Bb%2Fc`;
  const got = await clickInvite(page, search);
  if (got !== want) {
    failures++;
    console.error(`FAIL ${page} ${search || "(no query)"}: opens ${got}, want ${want}`);
  }
}
if (failures) process.exit(1);
console.log(`ok: ${cases.length} invitation button cases`);
