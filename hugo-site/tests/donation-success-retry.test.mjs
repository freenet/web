// Runs the donation success page's own script against a stand-in signing server
// and checks that a donor whose connection drops can reload the page and still
// get the Ghost Key they paid for.
//
// Usage: node hugo-site/tests/donation-success-retry.test.mjs

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import vm from "node:vm";

const here = dirname(fileURLToPath(import.meta.url));
const script = readFileSync(join(here, "../static/js/donation-success.js"), "utf8");

function storage() {
  const items = new Map();
  return {
    getItem: (key) => items.get(key) ?? null,
    setItem: (key, value) => void items.set(key, String(value)),
    removeItem: (key) => void items.delete(key),
  };
}

const blockedStorage = {
  getItem() {
    throw new Error("storage is blocked");
  },
  setItem() {
    throw new Error("storage is blocked");
  },
  removeItem() {
    throw new Error("storage is blocked");
  },
};

// Signs one blinded key per payment, and that same key as often as asked.
class Server {
  signedFor = new Map();
  requests = [];
  quoted = "notary-A";
  quoteFails = false;
  // What happens to the next signing request: "response", "body", "error" and
  // "error body" sign but lose the answer, "wrong notary" signs uselessly, and
  // "refuse" answers 409 without looking.
  next = null;

  async fetch(url, options) {
    const reply = (status, body) => ({
      ok: status === 200,
      status,
      json: async () => body,
      text: async () => JSON.stringify(body),
    });
    if (url.includes("/notary-certificate/")) {
      if (this.quoteFails) throw new TypeError("Failed to fetch");
      return reply(200, { notary_certificate_base64: this.quoted });
    }

    const request = JSON.parse(options.body);
    this.requests.push(request);
    const { payment_intent_id: payment, blinded_ghost_key_base64: key } = request;
    const fault = this.next;
    this.next = null;
    if (fault === "refuse") return reply(409, { error: "already signed" });
    if ((this.signedFor.get(payment) ?? key) !== key) {
      return reply(409, { error: "already signed" });
    }
    if (request.notary_certificate_base64 !== this.quoted) {
      return reply(409, { error: "a different notary certificate than quoted" });
    }
    this.signedFor.set(payment, key);
    if (fault === "response") throw new TypeError("Failed to fetch");
    const lostBody = async () => {
      throw new TypeError("network error");
    };
    if (fault === "error") return reply(500, { error: "unexpected" });
    if (fault === "error body") return { ...reply(502), text: lostBody };
    const by = fault === "wrong notary" ? "badly signed" : "signed";
    const response = reply(200, { blind_signature_base64: `${by} ${key}` });
    return fault === "body" ? { ...response, json: lostBody } : response;
  }
}

let keysMade = 0;
const wasm = {
  wasm_generate_keypair_and_blind(notary) {
    if (!notary) return "Invalid notary certificate";
    const n = ++keysMade;
    return {
      ec_verifying_key: `public-${n}`,
      ec_signing_key: `private-${n}`,
      blinding_secret: `secret-${n} ${notary}`,
      blinded_signing_key: `blinded-${n}`,
    };
  },
  // Only the parts made together, against the same notary, fit together.
  wasm_generate_ghost_key_certificate(notary, signature, secret, publicKey, privateKey) {
    const n = publicKey.split("-")[1];
    const fits =
      signature === `signed blinded-${n}` &&
      secret === `secret-${n} ${notary}` &&
      privateKey === `private-${n}`;
    // The real module throws strings too.
    if (!fits) throw "Error: Unblinding operation failed";
    return { armored_ghost_key_cert: `cert-${n}`, armored_ghost_key_signing_key: privateKey };
  },
};

// Loads the page afresh, as a reload does, and returns what the donor sees.
async function loadPage(server, { sessionStorage, localStorage = storage(), payment = "pi_1" }) {
  const elements = {};
  const element = (id) =>
    (elements[id] ??= { style: {}, value: "", textContent: "", addEventListener() {}, scrollIntoView() {} });
  const context = vm.createContext({
    window: { ghostkeyApiUrl: "https://api.example", addEventListener() {} },
    document: { getElementById: element, addEventListener() {} },
    console: { log() {}, warn() {}, error() {} },
    fetch: (url, options) => server.fetch(url, options),
    sessionStorage,
    localStorage,
    crypto,
    AbortController,
    setTimeout,
    clearTimeout,
    wasm,
    payment,
  });
  vm.runInContext(script, context);
  await vm.runInContext("wasmModule = wasm; generateAndSignCertificate(payment)", context);
  return { key: element("combinedKey").value, error: element("errorMessage").textContent };
}

const tests = {
  async "a reload after a lost response gets the key that was signed"() {
    for (const lost of ["response", "body", "error", "error body"]) {
      const server = new Server();
      const sessionStorage = storage();
      server.next = lost;
      const first = await loadPage(server, { sessionStorage });
      assert.equal(first.key, "");
      assert.match(first.error, /reload this page/i);

      const second = await loadPage(server, { sessionStorage });
      assert.equal(second.error, "");
      assert.match(second.key, /^cert-/);
      assert.deepEqual(server.requests[1], server.requests[0]);
    }
  },

  async "a reload after success shows the same key without the server"() {
    const server = new Server();
    const sessionStorage = storage();
    const first = await loadPage(server, { sessionStorage });
    assert.match(first.key, /^cert-/);
    assert.deepEqual(await loadPage(server, { sessionStorage }), first);
    assert.equal(server.requests.length, 1);
  },

  async "a signature that does not fit is not kept"() {
    const server = new Server();
    const sessionStorage = storage();
    server.next = "wrong notary";
    const first = await loadPage(server, { sessionStorage });
    assert.equal(first.key, "");
    assert.match(first.error, /Unblinding operation failed/);
    const second = await loadPage(server, { sessionStorage });
    assert.match(second.key, /^cert-/);
  },

  async "each payment gets its own key"() {
    const server = new Server();
    const sessionStorage = storage();
    const first = await loadPage(server, { sessionStorage });
    const second = await loadPage(server, { sessionStorage, payment: "pi_2" });
    assert.match(second.key, /^cert-/);
    assert.notEqual(second.key, first.key);
  },

  async "a key made for the wrong notary is replaced on reload"() {
    const server = new Server();
    const sessionStorage = storage();
    const localStorage = storage();
    localStorage.setItem("notary_certificate_base64", "notary-B");
    server.quoteFails = true;
    const first = await loadPage(server, { sessionStorage, localStorage });
    assert.match(first.error, /different notary certificate/);
    assert.doesNotMatch(first.error, /still in this tab/);

    server.quoteFails = false;
    const second = await loadPage(server, { sessionStorage, localStorage });
    assert.match(second.key, /^cert-/);
  },

  async "a refusal does not discard the key"() {
    const server = new Server();
    const sessionStorage = storage();
    server.next = "refuse";
    const first = await loadPage(server, { sessionStorage });
    assert.match(first.error, /already signed/);
    assert.doesNotMatch(first.error, /still in this tab/);
    const second = await loadPage(server, { sessionStorage });
    assert.match(second.key, /^cert-/);
    assert.deepEqual(server.requests[1], server.requests[0]);
  },

  async "blocked storage still gives a key, and no advice to reload"() {
    const server = new Server();
    const page = await loadPage(server, { sessionStorage: blockedStorage });
    assert.match(page.key, /^cert-/);

    server.next = "response";
    const lost = await loadPage(server, { sessionStorage: blockedStorage, payment: "pi_2" });
    assert.match(lost.error, /Network error/);
    assert.doesNotMatch(lost.error, /reload/i);
  },
};

let failed = 0;
for (const [name, run] of Object.entries(tests)) {
  try {
    await run();
    console.log(`ok   ${name}`);
  } catch (error) {
    failed += 1;
    console.error(`FAIL ${name}\n${error.stack}`);
  }
}
if (failed) process.exit(1);
