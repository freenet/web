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

const UNPAID = { id: "pi_1", status: "requires_payment_method" };
const PAID = { id: "pi_1", status: "succeeded" };
const LOST = { error: { type: "api_connection_error", message: "offline" } };

const settle = () => new Promise((resolve) => setTimeout(resolve, 5));

// `api(path, body)` answers one request; `stripe` overrides Stripe's methods.
async function loadForm({ api = okApi, stripe = {}, storage = {}, storageBlocked, search = "" } = {}) {
  const calls = { api: [], fetchUpdates: 0, confirm: [], elementsOptions: null, logged: [], reloads: 0, retrieved: [], returnUrls: [], visited: [] };
  const elements = {};
  const element = (id) =>
    (elements[id] ??= {
      style: {},
      textContent: "",
      disabled: false,
      listeners: {},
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
  const windowListeners = {};
  const timers = new Map();
  let ready;
  const context = {
    window: {
      addEventListener: (event, fn) => (windowListeners[event] = fn),
      ghostkeyApiUrl: "https://api.example",
      stripePublishableKey: "pk",
      location: {
        search,
        origin: "https://freenet.org",
        reload: () => calls.reloads++,
        assign: (url) => calls.visited.push(String(url)),
      },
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
      setItem(key, value) {
        if (storageBlocked) throw new Error("SecurityError");
        storage[key] = String(value);
      },
    },
    console: Object.fromEntries(
      ["log", "warn", "error"].map((level) => [
        level,
        (...args) => calls.logged.push(JSON.stringify(args)),
      ]),
    ),
    fetch: async (url, { body }) => {
      const path = url.split("/").at(-1);
      const request = JSON.parse(body);
      calls.api.push({ path, amount: request.amount, id: request.payment_intent_id });
      const response = await api(path, request);
      if (response.status) return { ok: false, status: response.status };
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
      confirmPayment: async ({ confirmParams }) => {
        calls.confirm.push(intent.amount);
        calls.returnUrls.push(confirmParams.return_url);
        return (await stripe.confirmPayment?.()) ?? {};
      },
      retrievePaymentIntent: async (clientSecret) => {
        calls.retrieved.push(clientSecret);
        return (await stripe.retrievePaymentIntent?.()) ?? { paymentIntent: UNPAID };
      },
    }),
    URL,
    URLSearchParams,
    AbortController,
    setTimeout: (fn) => (timers.set(fn, fn), fn),
    clearTimeout: (id) => timers.delete(id),
  };
  vm.runInNewContext(script, context);
  const initialised = ready();
  const form = {
    calls,
    element,
    radios,
    storage,
    initialised,
    runTimers: () => timers.forEach((fn) => fn()),
    pageshow: (persisted) => windowListeners.pageshow({ persisted }),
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
    { path: "create-donation", amount: 500, id: undefined },
    { path: "update-donation", amount: 2000, id: "pi_1" },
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
  // Nothing was sent to Stripe, so the payment is not in doubt.
  assert.deepEqual(form.calls.retrieved, []);
  assert.match(form.element("payment-message").textContent, /unexpected error/);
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
  assert.match(form.element("payment-message").textContent, /not be charged twice/);
});

test("a declined card's message stays until the next attempt or amount change", async () => {
  const declined = { error: { type: "card_error", message: "Declined." } };
  const replies = [declined, declined, {}];
  const form = await readyForm({ stripe: { confirmPayment: async () => replies.shift() } });
  const message = () => form.element("payment-message").textContent;
  await form.submit();
  form.runTimers();
  assert.equal(message(), "Declined.");
  form.pick("20");
  await settle();
  assert.equal(message(), "");
  await form.submit();
  assert.equal(message(), "Declined.");
  await form.submit();
  assert.equal(message(), "");
});

test("a donor whose payment went through is sent on to their key when Stripe's reply is lost", async () => {
  const returnTo = "A".repeat(44);
  for (const confirmPayment of [async () => LOST, () => Promise.reject(new Error("offline"))]) {
    const form = await readyForm({
      search: `?return_to=${returnTo}&return_path=%2Fa%3Fb%26c`,
      stripe: { confirmPayment, retrievePaymentIntent: async () => ({ paymentIntent: PAID }) },
    });
    await form.submit();
    const returnUrl = `https://freenet.org/ghostkey/success?return_to=${returnTo}&return_path=%2Fa%3Fb%26c`;
    assert.deepEqual(form.calls.returnUrls, [returnUrl]);
    assert.deepEqual(form.calls.retrieved, ["secret"]);
    assert.deepEqual(form.calls.visited, [`${returnUrl}&payment_intent=pi_1`]);
    assert.equal(form.element("submit").disabled, true);
  }
});

test("a paid donor still gets their key if they change the tier before the check works", async () => {
  let offline = true;
  const form = await readyForm({
    // Stripe refuses to change the amount of a payment that succeeded.
    api: async (path) => (path === "update-donation" ? { status: 500 } : reply),
    stripe: {
      confirmPayment: async () => LOST,
      retrievePaymentIntent: async () => (offline ? LOST : { paymentIntent: PAID }),
    },
  });
  const message = () => form.element("payment-message").textContent;
  await form.submit();
  assert.match(message(), /Keep this page open/);
  assert.equal(form.element("submit").disabled, false);
  form.pick("20");
  await settle();
  assert.match(message(), /Keep this page open/);
  offline = false;
  await form.submit();
  assert.deepEqual(form.calls.visited, ["https://freenet.org/ghostkey/success?payment_intent=pi_1"]);
  assert.deepEqual(form.calls.confirm, [500]);
});

test("if the lost payment did not go through, Donate sends it again", async () => {
  // requires_action: the reply was lost during a 3-D Secure prompt.
  for (const status of ["requires_payment_method", "requires_action"]) {
    const replies = [LOST, {}];
    const form = await readyForm({
      stripe: {
        confirmPayment: async () => replies.shift(),
        retrievePaymentIntent: async () => ({ paymentIntent: { id: "pi_1", status } }),
      },
    });
    await form.submit();
    assert.match(form.element("payment-message").textContent, /not be charged twice/);
    await form.submit();
    assert.deepEqual(form.calls.confirm, [500, 500]);
    assert.deepEqual(form.calls.visited, []);
    assert.equal(form.element("payment-message").textContent, "");
  }
});

test("if the lost payment did not go through, a new tier is the one charged", async () => {
  const replies = [LOST, {}];
  const form = await readyForm({ stripe: { confirmPayment: async () => replies.shift() } });
  await form.submit();
  form.pick("20");
  await settle();
  await form.submit();
  assert.deepEqual(form.calls.confirm, [500, 2000]);
});

test("while a payment is in doubt, Donate only checks it", async () => {
  for (const inDoubt of [LOST, { paymentIntent: { id: "pi_1", status: "processing" } }]) {
    const checks = [inDoubt, inDoubt, { paymentIntent: PAID }];
    const form = await readyForm({
      stripe: { confirmPayment: async () => LOST, retrievePaymentIntent: async () => checks.shift() },
    });
    await form.submit();
    await form.submit();
    assert.match(form.element("payment-message").textContent, /Keep this page open and press Donate/);
    assert.equal(form.element("submit").disabled, false);
    assert.deepEqual(form.calls.visited, []);
    await form.submit();
    assert.deepEqual(form.calls.confirm, [500]);
    assert.equal(form.calls.visited.length, 1);
  }
});

test("an incomplete card form does not settle a payment that was in doubt", async () => {
  const replies = [LOST, { error: { type: "validation_error", message: "Incomplete." } }];
  const checks = [LOST, { paymentIntent: UNPAID }, { paymentIntent: PAID }];
  const form = await readyForm({
    stripe: {
      confirmPayment: async () => replies.shift(),
      retrievePaymentIntent: async () => checks.shift(),
    },
  });
  await form.submit();
  await form.submit();
  assert.equal(form.element("payment-message").textContent, "Incomplete.");
  await form.submit();
  assert.equal(form.calls.visited.length, 1);
});

test("the advice to keep the page open stays while a tier change is in flight", async () => {
  let release;
  const form = await readyForm({
    api: (path) =>
      path === "update-donation" ? new Promise((r) => (release = () => r(reply))) : reply,
    stripe: { confirmPayment: async () => LOST },
  });
  await form.submit();
  form.pick("20");
  await settle();
  assert.match(form.element("payment-message").textContent, /Keep this page open/);
  release();
  await settle();
  assert.equal(form.element("payment-message").textContent, "");
});

test("a canceled payment tells the donor to start again", async () => {
  const form = await readyForm({
    stripe: {
      confirmPayment: async () => ({ error: { type: "invalid_request_error", message: "canceled" } }),
      retrievePaymentIntent: async () => ({ paymentIntent: { id: "pi_1", status: "canceled" } }),
    },
  });
  await form.submit();
  await form.submit();
  assert.match(form.element("payment-message").textContent, /Reload the page/);
  assert.deepEqual(form.calls.confirm, [500]);
});

test("a bank's refusal settles a payment that was in doubt", async () => {
  const replies = [LOST, { error: { type: "card_error", message: "Declined." } }];
  const form = await readyForm({
    api: async (path) => (path === "update-donation" ? { status: 500 } : reply),
    stripe: { confirmPayment: async () => replies.shift() },
  });
  await form.submit();
  await form.submit();
  assert.equal(form.element("payment-message").textContent, "Declined.");
  form.pick("20");
  await settle();
  assert.match(form.element("payment-message").textContent, /could not change the donation amount/);
});

test("a check that hangs does not leave Donate disabled", async () => {
  const form = await readyForm({
    stripe: { confirmPayment: async () => LOST, retrievePaymentIntent: () => new Promise(() => {}) },
  });
  const submitted = form.submit();
  await settle();
  assert.equal(form.element("submit").disabled, true);
  assert.match(form.element("payment-message").textContent, /Checking .* Keep this page open/);
  form.runTimers();
  await submitted;
  assert.equal(form.element("submit").disabled, false);
  assert.match(form.element("payment-message").textContent, /not be charged twice/);
});

test("a refused card or an incomplete form is not checked as a lost payment", async () => {
  for (const error of [
    { type: "card_error" },
    { type: "validation_error" },
    { type: "invalid_request_error", code: "payment_intent_authentication_failure" },
  ]) {
    const form = await readyForm({
      stripe: { confirmPayment: async () => ({ error: { ...error, message: "No." } }) },
    });
    await form.submit();
    await form.submit();
    assert.deepEqual(form.calls.retrieved, []);
    assert.equal(form.element("payment-message").textContent, "No.");
  }
});

test("an HTTP error or a missing client secret on the first request shows the error", async () => {
  for (const response of [{ status: 500 }, { ...reply, client_secret: "" }]) {
    const form = await readyForm({ api: async () => response });
    assert.equal(form.element("error-message").textContent, DOWN);
    assert.equal(form.calls.elementsOptions, null);
  }
});

test("Donate starts disabled and does nothing before the form has loaded", async () => {
  assert.match(shortcode, /<button id="submit" disabled /);
  const form = await loadForm({ api: () => new Promise(() => {}) });
  await form.submit();
  assert.deepEqual(form.calls.confirm, []);
});

test("a browser that blocks storage can still donate", async () => {
  const form = await readyForm({ storageBlocked: true });
  await form.submit();
  assert.deepEqual(form.calls.confirm, [500]);
});

test("a page restored by the Back button is reloaded", async () => {
  const form = await readyForm();
  form.pageshow(false);
  assert.equal(form.calls.reloads, 0);
  form.pageshow(true);
  assert.equal(form.calls.reloads, 1);
});

test("the client secret is not logged or stored", async () => {
  const error = { ...LOST.error, payment_intent: { ...PAID, client_secret: "secret" } };
  const form = await readyForm({
    stripe: { confirmPayment: async () => ({ error }), retrievePaymentIntent: async () => ({ error }) },
  });
  await form.submit();
  assert(form.calls.logged.length > 0);
  assert.equal(form.storage.clientSecret, undefined);
  assert(!form.calls.logged.some((line) => line.includes("secret")));
});
