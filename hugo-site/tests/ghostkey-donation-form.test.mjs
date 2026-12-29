// Runs the Ghost Key donation form's own script against a stub page, Stripe and
// API, and checks what the donor sees and which amount they are charged.
//
// Usage: node hugo-site/tests/ghostkey-donation-form.test.mjs

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import vm from "node:vm";

const here = dirname(fileURLToPath(import.meta.url));
const shortcode = readFileSync(
  join(here, "../themes/freenet/layouts/shortcodes/stripe-donation-form.html"),
  "utf8",
);
const DOWN = "service is down";
const script = [...shortcode.matchAll(/<script>([\s\S]*?)<\/script>/g)]
  .at(-1)[1]
  .replaceAll('{{ .Get "error-message" }}', DOWN);
assert(!script.includes("{{"), "the script needs more of Hugo than this test renders");

const settle = () => new Promise((resolve) => setTimeout(resolve, 5));

// `api(path, body)` answers one request; `stripe` overrides Stripe's methods.
async function loadForm({ api = okApi, stripe = {}, storage = {} } = {}) {
  const calls = { api: [], fetchUpdates: 0, confirm: [], elementsOptions: null, logged: [] };
  const elements = {};
  const element = (id) =>
    (elements[id] ??= {
      style: {},
      textContent: "",
      disabled: false,
      listeners: {},
      classList: { add() {}, remove() {}, toggle() {} },
      addEventListener(event, fn) {
        this.listeners[event] = fn;
      },
    });
  const radios = ["1", "5", "20", "50"].map((value) => ({
    value,
    checked: value === "5",
    disabled: false,
    listeners: [],
    addEventListener(_event, fn) {
      this.listeners.push(fn);
    },
  }));
  const intent = { amount: null };
  let ready;
  const context = {
    window: {
      ghostkeyApiUrl: "https://api.example",
      stripePublishableKey: "pk",
      location: { search: "", origin: "https://freenet.org" },
    },
    document: {
      getElementById: element,
      querySelector: (selector) =>
        selector.startsWith("input") ? radios.find((r) => r.checked) : element(selector.slice(1)),
      querySelectorAll: () => radios,
      addEventListener: (_event, fn) => (ready = fn),
    },
    localStorage: {
      getItem: (key) => storage[key] ?? null,
      setItem: (key, value) => (storage[key] = String(value)),
    },
    console: { log: (...args) => calls.logged.push(JSON.stringify(args)), error() {}, warn() {} },
    fetch: async (url, { body }) => {
      const path = url.split("/").at(-1);
      const request = JSON.parse(body);
      calls.api.push({ path, amount: request.amount });
      const response = await api(path, request);
      intent.amount = request.amount;
      return { ok: true, status: 200, json: async () => response };
    },
    Stripe: () => ({
      elements(options) {
        if (typeof options.clientSecret !== "string") throw new Error("bad clientSecret");
        calls.elementsOptions = options;
        return {
          create: () => ({ mount() {} }),
          // The real one ignores clientSecret: only fetchUpdates() refreshes.
          update() {},
          fetchUpdates: async () => {
            calls.fetchUpdates++;
            return (await stripe.fetchUpdates?.()) ?? {};
          },
        };
      },
      confirmPayment: async () => {
        calls.confirm.push(intent.amount);
        return (await stripe.confirmPayment?.()) ?? {};
      },
    }),
    URLSearchParams,
    AbortController,
    setTimeout: () => 0,
    clearTimeout() {},
  };
  vm.runInNewContext(script, context);
  const initialised = ready();
  const form = {
    calls,
    element,
    radios,
    storage,
    initialised,
    pick(value) {
      for (const radio of radios) radio.checked = radio.value === value;
      for (const fn of radios.find((r) => r.checked).listeners) fn();
    },
    submit: () => element("payment-form").listeners.submit({ preventDefault() {} }),
  };
  return form;
}

const reply = { client_secret: "secret", payment_intent_id: "pi_1", notary_certificate_base64: "cert" };
async function okApi() {
  return reply;
}

async function readyForm(options) {
  const form = await loadForm(options);
  await form.initialised;
  await settle();
  return form;
}

test("the error text is outside the form that a failure hides", () => {
  assert(shortcode.indexOf('id="error-message"') > shortcode.indexOf("</form>"));
});

test("a failed first request shows the error and never uses a stored client secret", async () => {
  const form = await readyForm({
    storage: { clientSecret: "stale" },
    api: async () => {
      throw new Error("offline");
    },
  });
  assert.equal(form.calls.elementsOptions, null);
  assert.equal(form.element("error-message").textContent, DOWN);
  assert.equal(form.element("error-message").style.display, "block");
  assert.equal(form.element("payment-form").style.display, "none");
});

test("a reply without a notary certificate is a failure, not the string 'undefined'", async () => {
  const form = await readyForm({
    api: async () => ({ client_secret: "secret", payment_intent_id: "pi_1" }),
  });
  assert.equal(form.storage.notary_certificate_base64, undefined);
  assert.equal(form.element("payment-form").style.display, "none");
});

test("changing the tier updates the payment and refreshes Stripe's form", async () => {
  const form = await readyForm();
  form.pick("20");
  await settle();
  assert.deepEqual(form.calls.api, [
    { path: "create-donation", amount: 500 },
    { path: "update-donation", amount: 2000 },
  ]);
  assert.equal(form.calls.fetchUpdates, 1);
  assert.notEqual(form.element("payment-form").style.display, "none");
  assert.equal(form.element("submit").disabled, false);
});

test("Donate is disabled while an amount change is in flight", async () => {
  let release;
  const form = await readyForm({
    api: (path) =>
      path === "update-donation" ? new Promise((r) => (release = () => r(reply))) : reply,
  });
  assert.equal(form.element("submit").disabled, false);
  form.pick("20");
  await settle();
  assert.equal(form.element("submit").disabled, true);
  release();
  await settle();
  assert.equal(form.element("submit").disabled, false);
});

test("quick tier clicks leave the last one in force, whatever order replies come in", async () => {
  const pending = [];
  const form = await readyForm({
    api: (path, { amount }) =>
      path === "create-donation"
        ? reply
        : new Promise((resolve) =>
            pending.push(() => resolve({ ...reply, notary_certificate_base64: `cert-${amount}` })),
          ),
  });
  form.pick("20");
  await settle();
  form.pick("1");
  form.pick("50");
  await settle();
  // Answer the newest outstanding request first.
  while (pending.length) {
    pending.pop()();
    await settle();
  }
  await form.submit();
  assert.deepEqual(form.calls.confirm, [5000]);
  assert.equal(form.storage.notary_certificate_base64, "cert-5000");
});

test("a tier picked while the form is still loading is the one charged", async () => {
  let release;
  const form = await loadForm({
    api: (path) =>
      path === "create-donation" ? new Promise((r) => (release = () => r(reply))) : reply,
  });
  await settle();
  form.pick("20");
  release();
  await form.initialised;
  await settle();
  await form.submit();
  assert.deepEqual(form.calls.confirm, [2000]);
});

test("after a failed amount change, Donate retries it and never charges the old amount", async () => {
  let down = true;
  const form = await readyForm({
    api: async (path) => {
      if (path === "update-donation" && down) throw new Error("offline");
      return reply;
    },
  });
  form.pick("20");
  await settle();
  assert.notEqual(form.element("payment-form").style.display, "none");
  assert.match(form.element("payment-message").textContent, /amount/);
  assert.equal(form.element("submit").disabled, false);
  await form.submit();
  assert.deepEqual(form.calls.confirm, []);
  down = false;
  await form.submit();
  assert.deepEqual(form.calls.confirm, [2000]);
});

test("an error from fetchUpdates counts as a failed amount change", async () => {
  const form = await readyForm({
    stripe: { fetchUpdates: async () => ({ error: { message: "no" } }) },
  });
  form.pick("20");
  await settle();
  assert.match(form.element("payment-message").textContent, /amount/);
  await form.submit();
  assert.deepEqual(form.calls.confirm, []);
});

test("the tier cannot change while a payment is being confirmed", async () => {
  let release;
  const form = await readyForm({
    stripe: { confirmPayment: () => new Promise((r) => (release = () => r({}))) },
  });
  const submitted = form.submit();
  await settle();
  assert(form.radios.every((r) => r.disabled));
  release();
  await submitted;
  assert(form.radios.every((r) => !r.disabled));
});

test("Donate works again after confirmPayment rejects", async () => {
  const form = await readyForm({
    stripe: {
      confirmPayment: async () => {
        throw new Error("boom");
      },
    },
  });
  await form.submit();
  assert.equal(form.element("submit").disabled, false);
  assert.match(form.element("payment-message").textContent, /unexpected error/);
});

test("the client secret is not logged", async () => {
  const form = await readyForm();
  assert(!form.calls.logged.some((line) => line.includes("secret")));
});
