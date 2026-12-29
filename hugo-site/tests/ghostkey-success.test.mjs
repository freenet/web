// Runs the Ghost Key success page's script against a stub page, API and wasm
// module. The page holds the only copy of a paid-for key, so what matters is
// that it says "saved" only when the key was saved, and explains any failure.
//
// Usage: node hugo-site/tests/ghostkey-success.test.mjs

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import vm from "node:vm";

const here = dirname(fileURLToPath(import.meta.url));
const source = readFileSync(join(here, "../static/js/donation-success.js"), "utf8");
const IMPORT = "await import('/wasm/gkwasm.js')";
assert(source.includes(IMPORT), "the wasm import moved; update this test");
const script = source.replace(IMPORT, "testWasm");

const CERT = "-----BEGIN GHOSTKEY_CERTIFICATE_V1-----\nAA==\n-----END GHOSTKEY_CERTIFICATE_V1-----\n";
const KEY = "-----BEGIN SIGNING_KEY_V1-----\nBB==\n-----END SIGNING_KEY_V1-----\n";

async function loadPage({
  search = "?payment_intent=pi_1&redirect_status=succeeded",
  notary = "cert",
  storage = {},
  sign = { status: 200, body: JSON.stringify({ blind_signature_base64: "sig" }) },
  unblind = () => ({ armored_ghost_key_cert: CERT, armored_ghost_key_signing_key: KEY }),
  clipboard,
  execCopy = () => false,
  open = () => ({}),
} = {}) {
  const requests = [];
  const elements = {};
  const hiddenAtStart = ["certificateSection", "savedConfirmation", "importNotice", "errorMessage"];
  const element = (id) =>
    (elements[id] ??= {
      style: { display: hiddenAtStart.includes(id) ? "none" : "" },
      textContent: "",
      innerHTML: "",
      value: "",
      listeners: {},
      select() {},
      scrollIntoView() {},
      click() {},
      addEventListener(event, fn) {
        this.listeners[event] = fn;
      },
    });
  const listeners = {};
  const window = {
    ghostkeyApiUrl: "https://api.example",
    location: { search },
    addEventListener: (event, fn) => (listeners[event] = fn),
    open,
  };
  const context = {
    window,
    navigator: { clipboard },
    document: {
      getElementById: element,
      querySelector: (selector) => element(selector.split("#")[1]),
      addEventListener: (event, fn) => (listeners[event] = fn),
      createElement: () => ({ click() {} }),
      body: { appendChild() {}, removeChild() {} },
      execCommand: execCopy,
    },
    // `storage: null` is a browser that blocks storage: any access throws.
    get localStorage() {
      if (!storage) throw new Error("SecurityError");
      return { getItem: (key) => storage[key] ?? null };
    },
    console: { log() {}, error() {}, warn() {} },
    nacl: { randomBytes: (n) => new Uint8Array(n) },
    testWasm: {
      default: async () => {},
      wasm_generate_keypair_and_blind: (cert) => {
        if (cert === null) throw new TypeError("Cannot read properties of null");
        return {
          ec_verifying_key: "v",
          ec_signing_key: "s",
          blinding_secret: "b",
          blinded_signing_key: "k",
        };
      },
      wasm_generate_ghost_key_certificate: unblind,
    },
    fetch: async (url) => {
      requests.push(url);
      if (url.includes("/notary-certificate/")) {
        return { ok: !!notary, status: 404, json: async () => ({ notary_certificate_base64: notary }) };
      }
      return {
        ok: sign.status === 200,
        status: sign.status,
        text: async () => sign.body,
        json: async () => JSON.parse(sign.body),
      };
    },
    crypto: { getRandomValues: (a) => a },
    Blob: class {},
    URL: { createObjectURL: () => "blob:x", revokeObjectURL() {} },
    URLSearchParams,
    AbortController,
    TextEncoder,
    btoa,
    setTimeout: () => 0,
    clearTimeout() {},
  };
  vm.runInNewContext(script, context);
  await listeners.DOMContentLoaded();
  return {
    element,
    requests,
    click: (id) => element(id).listeners.click.call(element(id)),
    saved: () => element("savedConfirmation").style.display === "block",
    // Does closing the tab ask the donor to confirm?
    guarded() {
      let prevented = false;
      listeners.beforeunload({ preventDefault: () => (prevented = true) });
      return prevented;
    },
    error: () => (element("errorMessage").style.display === "block" ? element("errorMessage").textContent : ""),
    loadingShown: () => element("certificate-info").style.display !== "none",
  };
}

const refuse = {
  writeText: async () => {
    throw new Error("denied");
  },
};

test("a new key is shown and guarded", async () => {
  const page = await loadPage();
  assert.equal(page.element("combinedKey").value, `${CERT}\n\n${KEY}`);
  assert(page.guarded());
  assert(!page.saved());
  assert.equal(page.error(), "");
});

test("a failed copy keeps the unsaved-key guard and says so", async () => {
  for (const clipboard of [undefined, refuse]) {
    const page = await loadPage({ clipboard });
    await page.click("copyCombinedKey");
    assert(page.guarded());
    assert(!page.saved());
    assert.match(page.error(), /could not copy/i);
    assert.doesNotMatch(page.element("copyCombinedKey").textContent, /Copied/);
    assert.equal(page.element("certificateSection").style.display, "block");
  }
});

test("a copy that throws counts as failed", async () => {
  const page = await loadPage({
    execCopy: () => {
      throw new Error("no");
    },
  });
  await page.click("copyCombinedKey");
  assert(page.guarded());
  assert.match(page.error(), /could not copy/i);
});

test("a successful copy, by either method, marks the key saved", async () => {
  let written;
  const modern = await loadPage({ clipboard: { writeText: async (text) => (written = text) } });
  await modern.click("copyCombinedKey");
  assert.equal(written, `${CERT}\n\n${KEY}`);
  assert(modern.saved() && !modern.guarded());

  const legacy = await loadPage({ clipboard: refuse, execCopy: () => true });
  await legacy.click("copyCombinedKey");
  assert(legacy.saved() && !legacy.guarded());
});

test("importing never counts as saved, because the vault cannot confirm it", async () => {
  let blocked = true;
  const page = await loadPage({ open: () => (blocked ? null : {}) });
  await page.click("importToFreenet");
  assert(page.guarded());
  assert(!page.saved());
  assert.match(page.error(), /blocked/);
  blocked = false;
  await page.click("importToFreenet");
  assert.equal(page.error(), "");
  assert(!page.saved() && page.guarded());
  assert.equal(page.element("importNotice").style.display, "block");
  assert.equal(page.element("unsavedWarning").style.display, "none");

  await page.click("downloadCertificate");
  assert(page.saved() && !page.guarded());
  assert.equal(page.element("importNotice").style.display, "none");
  await page.click("importToFreenet");
  assert(page.saved());
  assert.equal(page.element("importNotice").style.display, "none");
});

test("downloading after a failed copy marks the key saved and clears the error", async () => {
  const page = await loadPage();
  await page.click("copyCombinedKey");
  assert.notEqual(page.error(), "");
  await page.click("downloadCertificate");
  assert(page.saved() && !page.guarded());
  assert.equal(page.error(), "");
});

test("an error string thrown by the wasm module is shown, without the loading text", async () => {
  const page = await loadPage({
    unblind: () => {
      throw "Error: Unblinding operation failed";
    },
  });
  assert.match(page.error(), /Unblinding operation failed/);
  assert.doesNotMatch(page.error(), /undefined/);
  assert(!page.loadingShown());
});

test("a failed payment is reported without asking for a signature", async () => {
  const page = await loadPage({ search: "?payment_intent=pi_1&redirect_status=failed" });
  assert.match(page.error(), /payment did not go through/i);
  assert.deepEqual(page.requests, []);
  assert(!page.loadingShown());
});

test("a missing notary certificate is explained before the donation is spent", async () => {
  for (const storage of [{}, null]) {
    const page = await loadPage({ notary: null, storage });
    assert.match(page.error(), /reload the page/);
    assert(!page.requests.some((url) => url.endsWith("/sign-certificate")));
  }
});

test("a stored notary certificate is used when the API has none", async () => {
  for (const key of ["notary_certificate_base64", "delegate_certificate_base64"]) {
    const page = await loadPage({ notary: null, storage: { [key]: "cert" } });
    assert.equal(page.element("combinedKey").value, `${CERT}\n\n${KEY}`);
  }
});

test("a browser that blocks storage still gets its key", async () => {
  const page = await loadPage({ storage: null });
  assert.equal(page.element("combinedKey").value, `${CERT}\n\n${KEY}`);
});

test("the server's error is shown as text, not raw JSON", async () => {
  const json = await loadPage({
    sign: { status: 409, body: '{"error":"Already signed.","status":409}' },
  });
  assert.match(json.error(), /Already signed\./);
  assert.doesNotMatch(json.error(), /[{}]/);
  const html = await loadPage({ sign: { status: 502, body: "<html>Bad gateway</html>" } });
  assert.match(html.error(), /502/);
  assert.doesNotMatch(html.error(), /</);
});

test("?test shows two PEM blocks and says they are not real", async () => {
  const page = await loadPage({ search: "?test" });
  assert.match(
    page.element("combinedKey").value,
    /^-----BEGIN GHOSTKEY_CERTIFICATE_V1-----\n[A-Za-z0-9+/=]+\n-----END GHOSTKEY_CERTIFICATE_V1-----\n\n-----BEGIN SIGNING_KEY_V1-----\n[A-Za-z0-9+/=]+\n-----END SIGNING_KEY_V1-----$/,
  );
  assert.match(page.element("certificate-info").textContent, /not a real Ghost Key/);
});
