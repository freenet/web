// Runs the /open page's own validation code against the share-link vectors
// that freenet-core's freenet:// handler is also tested against
// (crates/core/tests/data/share-link-vectors.json there; a copy here, kept
// identical by the drift check in .github/workflows/open-link.yml). A rule
// changed on one side only fails a test.
//
// Also drives the two features built on that same validation: the
// `?via=browser` auto-redirect and the share-link maker tool. Both reuse the
// exact parseContractId/validateRest/splitFragment the base test exercises,
// so this is regression coverage for them, not a second independent check.
//
// Usage: node hugo-site/tests/open-link-vectors.test.mjs

import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import vm from "node:vm";

const here = dirname(fileURLToPath(import.meta.url));
const shortcode = readFileSync(
  join(here, "../themes/freenet/layouts/shortcodes/open-link.html"),
  "utf8",
);
const match = shortcode.match(/<script>([\s\S]*?)<\/script>/);
if (!match) throw new Error("no <script> block in open-link.html");

// Runs the page script with a stub DOM against one `location.hash` +
// `location.search`, drives it the way a browser would (fire
// DOMContentLoaded), and returns enough to check both the "open a link"
// behavior and the share-link maker tool.
//
// The stub only needs to be complete enough that the REAL page script runs
// to completion without throwing -- it does not need to be a faithful DOM.
// The page has grown UI-layout code (layoutButtons()) that this test doesn't
// care about and never exercises meaningfully, but which the script still
// executes on every load. Each time the page starts calling a DOM method
// this stub doesn't have, add a no-op stand-in for it here rather than
// changing the page to avoid calling it -- the assertions below (display
// state, button hrefs, redirect target, maker output) are unaffected either
// way, since none of them depend on classList/appendChild/querySelector
// output for anything other than the two "who is this for" radios, which
// the stub below backs with real shared, mutable state.
function runPage({ hash = "", search = "", fetchImpl, userAgent = "", maxTouchPoints = 0 } = {}) {
  const elements = {};
  function makeElement(id) {
    const elListeners = {};
    return {
      id,
      style: {},
      textContent: "",
      href: "#",
      value: "",
      checked: false,
      classList: { add() {}, remove() {}, contains: () => false },
      addEventListener(ev, fn) {
        (elListeners[ev] ??= []).push(fn);
      },
      _fire(ev) {
        (elListeners[ev] || []).forEach((fn) => fn({}));
      },
      // Records the last node moved here, so a test can see which option
      // layoutButtons() put in the primary slot.
      appendChild(node) {
        this.lastAppended = node;
        (this.appended ??= []).push(node);
      },
      querySelector: () => makeElement(`${id}::child`),
    };
  }
  const el = (id) => (elements[id] ??= makeElement(id));

  // The two "who is this for" radios need to be real, shared, mutable
  // stand-ins -- not a fresh throwaway per lookup -- so that the maker
  // tool's own ":checked" read sees a write the page's own code just made
  // (e.g. a pasted try.freenet.org link's via hint checking the browser
  // radio). "local" starts checked, matching the real markup's `checked`
  // attribute.
  const viaLocalRadio = makeElement("open-maker-via-local");
  viaLocalRadio.value = "local";
  viaLocalRadio.checked = true;
  const viaBrowserRadio = makeElement("open-maker-via-browser");
  viaBrowserRadio.value = "browser";
  viaBrowserRadio.checked = false;

  const listeners = {};
  const document = {
    getElementById: el,
    addEventListener: (ev, fn) => (listeners[ev] = fn),
    querySelector: (sel) => {
      if (typeof sel === "string" && sel.indexOf("open-maker-via") !== -1) {
        if (sel.indexOf(":checked") !== -1) {
          return viaBrowserRadio.checked ? viaBrowserRadio : viaLocalRadio;
        }
        if (sel.indexOf('"browser"') !== -1) return viaBrowserRadio;
        if (sel.indexOf('"local"') !== -1) return viaLocalRadio;
      }
      return makeElement("document::query");
    },
    querySelectorAll: (sel) =>
      typeof sel === "string" && sel.indexOf("open-maker-via") !== -1
        ? [viaLocalRadio, viaBrowserRadio]
        : [],
  };
  let replacedTo = null;
  const windowListeners = {};
  const window = {
    location: { hash, search, replace: (url) => (replacedTo = url) },
    addEventListener: (ev, fn) => (windowListeners[ev] = fn),
    navigator: { userAgent, maxTouchPoints },
  };
  vm.runInNewContext(match[1], {
    document,
    window,
    URLSearchParams,
    setTimeout,
    clearTimeout,
    AbortController,
    ...(fetchImpl ? { fetch: fetchImpl } : {}),
  });
  listeners.DOMContentLoaded();
  const currentState = () =>
    ["open-link-missing", "open-link-invalid", "open-link-valid"].find(
      (id) => el(id).style.display === "",
    );

  return {
    shown: currentState(),
    el,
    get replacedTo() {
      return replacedTo;
    },
    // Changes the fragment in place and fires hashchange, as editing the
    // address bar would. Returns the state shown afterwards.
    navigate(newHash) {
      window.location.hash = newHash;
      windowListeners.hashchange();
      return currentState();
    },
    // Drives the share-link maker tool exactly as a click would: fill the
    // input, fire the generate button's click listener, read back the
    // result. Only meaningful when `shown === "open-link-missing"`, i.e.
    // this `runPage` was called with an empty hash.
    runMaker(pastedText) {
      el("open-maker-input").value = pastedText;
      el("open-maker-generate")._fire("click");
      return {
        error:
          el("open-maker-error").style.display !== "none"
            ? el("open-maker-error").textContent
            : null,
        output: el("open-maker-output").value,
      };
    },
  };
}

const { vectors } = JSON.parse(readFileSync(join(here, "share-link-vectors.json"), "utf8"));
let failures = 0;

// --- The base page: open a link -------------------------------------------
for (const v of vectors) {
  const { shown, el } = runPage({ hash: "#" + v.raw });
  const valid = shown === "open-link-valid";
  let problem = null;
  if (valid !== v.valid) {
    problem = `expected valid=${v.valid}, page showed ${shown}`;
  } else if (valid) {
    const local = el("open-link-local").href;
    const tryIt = el("open-link-try").href;
    const scheme = el("open-link-scheme").href;
    const want = "http://127.0.0.1:7509" + v.local_path;
    const wantTry = "https://web.freenet.org" + v.local_path;
    const rest = v.local_path.slice("/v1/contract/web/".length);
    if (local !== want) problem = `local button ${local} != ${want}`;
    else if (tryIt !== wantTry) problem = `try button ${tryIt} != ${wantTry}`;
    else if (scheme !== "freenet:" + rest) problem = `scheme button ${scheme} != freenet:${rest}`;
  }
  if (problem) {
    failures++;
    console.error(`FAIL ${JSON.stringify(v.raw.slice(0, 80))} (${v.note}): ${problem}`);
  }
}
console.log(`${vectors.length} vectors, ${failures} failures`);

// --- ?via=browser: must redirect valid non-local-only vectors, and never
// redirect invalid vectors or ?invitation= links (which carry bearer keys and
// stay local-only). Using real URLSearchParams here (passed into the vm
// context above) matters: without it, `getViaParam()`'s try/catch silently
// swallows the missing global and always returns null, which would make every
// assertion in this block pass vacuously without ever exercising the redirect
// decision at all. ---
const hasInvitationQuery = (localPath) => {
  const q = localPath.indexOf("?");
  if (q === -1) return false;
  const h = localPath.indexOf("#");
  if (h !== -1 && h < q) return false;
  const query = h === -1 ? localPath.slice(q + 1) : localPath.slice(q + 1, h);
  return query.split("&").some((pair) => {
    const rawKey = pair.split("=")[0];
    let key = rawKey;
    try {
      key = decodeURIComponent(rawKey);
    } catch {}
    return key.toLowerCase() === "invitation";
  });
};
let viaFailures = 0;
for (const v of vectors) {
  const { shown, replacedTo } = runPage({ hash: "#" + v.raw, search: "?via=browser" });
  if (v.valid && !hasInvitationQuery(v.local_path)) {
    const want = "https://web.freenet.org" + v.local_path;
    if (replacedTo !== want) {
      viaFailures++;
      console.error(
        `FAIL via=browser ${JSON.stringify(v.raw.slice(0, 80))} (${v.note}): redirected to ${replacedTo}, want ${want}`,
      );
    }
  } else if (replacedTo !== null) {
    // Not "must show open-link-invalid": an empty vector legitimately shows
    // open-link-missing instead, and a valid ?invitation= link shows
    // open-link-valid in local-only mode. The invariant for `via=browser`
    // here is that invalid vectors and local-only ?invitation= links never
    // redirect to web.freenet.org.
    viaFailures++;
    console.error(
      `FAIL via=browser ${JSON.stringify(v.raw.slice(0, 80))} (${v.note}): must never redirect ` +
        `(shown=${shown}, replacedTo=${replacedTo})`,
    );
  }
}
console.log(`${vectors.length} via=browser vectors, ${viaFailures} failures`);

// --- Share-link maker tool: every accepted input shape must accept exactly
// the vectors the main page accepts, and reject exactly the ones it
// rejects. ---
let makerFailures = 0;
const makerShapes = [
  (v) => v.raw,
  (v) => "freenet:" + v.raw,
  (v) => "freenet://" + v.raw,
  (v) => "http://127.0.0.1:7509/v1/contract/web/" + v.raw,
  (v) => "https://freenet.org/open#" + v.raw,
];
let makerCases = 0;
for (const v of vectors) {
  for (const shape of makerShapes) {
    makerCases++;
    const pasted = shape(v);
    const { error, output } = runPage({}).runMaker(pasted);
    if (v.valid) {
      const want = "https://freenet.org/open#" + v.local_path.slice("/v1/contract/web/".length);
      if (output !== want) {
        makerFailures++;
        console.error(
          `FAIL maker ${JSON.stringify(pasted.slice(0, 90))} (${v.note}): output ${JSON.stringify(output)} != ${JSON.stringify(want)}`,
        );
      }
    } else if (!error) {
      makerFailures++;
      console.error(
        `FAIL maker ${JSON.stringify(pasted.slice(0, 90))} (${v.note}): expected an error, got output ${JSON.stringify(output)}`,
      );
    }
  }
}
console.log(`${makerCases} maker vectors, ${makerFailures} failures`);

// --- Local-only apps (the Ghost Key vault): no web.freenet.org option, a
// note saying why instead, no ?via=browser redirect, and no browser link from
// the maker. Driven through a hashchange to an ordinary id too, since every
// one of these must be reset when the page moves off the vault. ---
const VAULT = "DLog47hEsrtuGT4N5XCeMBG45m4n1aWM89tBZXue2E1N";
const OTHER = "6FzSeAUKcqJrveKyU8RJgGKc5jRB1Z2juvxXtwTA4Em9";
let localOnlyFailures = 0;
{
  const check = (cond, what) => {
    if (!cond) {
      localOnlyFailures++;
      console.error(`FAIL local-only: ${what}`);
    }
  };
  const tryHidden = (el) => el("open-link-opt-try").style.display === "none";
  const noteShown = (el) =>
    el("open-link-local-only").style.display === "" &&
    el("open-link-local-only").textContent.length > 0;

  const page = runPage({ hash: "#" + VAULT + "/" });
  check(page.shown === "open-link-valid", `vault link showed ${page.shown}`);
  check(tryHidden(page.el), "try option visible for the vault");
  check(noteShown(page.el), "no local-only note for the vault");
  check(
    page.el("open-link-local").href === `http://127.0.0.1:7509/v1/contract/web/${VAULT}/`,
    `vault local button ${page.el("open-link-local").href}`,
  );
  check(page.navigate("#" + OTHER + "/") === "open-link-valid", "other id not valid");
  check(!tryHidden(page.el), "try option still hidden after leaving the vault");
  check(
    page.el("open-link-local-only").style.display === "none",
    "note still shown after leaving the vault",
  );
  check(!tryHidden(runPage({ hash: "#" + OTHER + "/" }).el), "try option hidden for an ordinary id");

  // ?via=browser must not send the vault to web.freenet.org, but must still
  // redirect an ordinary id reached by hashchange from it.
  const via = runPage({ hash: "#" + VAULT + "/", search: "?via=browser" });
  check(via.replacedTo === null, `via=browser redirected the vault to ${via.replacedTo}`);
  check(noteShown(via.el), "no local-only note for the vault under via=browser");
  // The hidden try option must not become the primary: that leaves an empty
  // primary slot.
  const primaryOf = (el) => el("open-link-primary-slot").lastAppended?.id;
  check(
    primaryOf(via.el) === "open-link-opt-local",
    `via=browser primary for the vault is ${primaryOf(via.el)}`,
  );
  via.navigate("#" + OTHER + "/");
  check(
    primaryOf(via.el) === "open-link-opt-try",
    `via=browser primary after leaving the vault is ${primaryOf(via.el)}`,
  );
  check(
    via.replacedTo === `https://web.freenet.org/v1/contract/web/${OTHER}/`,
    `via=browser after leaving the vault redirected to ${via.replacedTo}`,
  );

  // Maker: a try.freenet.org link preselects "for anyone". For the vault the
  // result must be the default link with the reason shown; for an ordinary id
  // it must stay a browser link with no note.
  const maker = runPage({});
  const vaultOut = maker.runMaker(`https://try.freenet.org/v1/contract/web/${VAULT}/`);
  check(
    vaultOut.output === `https://freenet.org/open#${VAULT}/`,
    `maker made ${vaultOut.output} for the vault`,
  );
  check(
    maker.el("open-maker-local-only").style.display === "" &&
      maker.el("open-maker-local-only").textContent.length > 0,
    "maker shows no reason for refusing a vault browser link",
  );
  const otherOut = maker.runMaker(`https://try.freenet.org/v1/contract/web/${OTHER}/`);
  check(
    otherOut.output === `https://freenet.org/open?via=browser#${OTHER}/`,
    `maker made ${otherOut.output} for an ordinary id`,
  );
  check(
    maker.el("open-maker-local-only").style.display === "none",
    "maker reason still shown for an ordinary id",
  );
  // The hosted peer's current name is parsed the same way as its older one.
  // A fresh page each, so no choice is left over from an earlier link.
  const webOut = runPage({}).runMaker(`https://web.freenet.org/v1/contract/web/${OTHER}/`);
  check(
    webOut.output === `https://freenet.org/open?via=browser#${OTHER}/`,
    `maker made ${webOut.output} for a web.freenet.org link`,
  );
  const webVault = runPage({}).runMaker(`https://web.freenet.org/v2/contract/web/${VAULT}/`);
  check(
    webVault.output === `https://freenet.org/open#${VAULT}/`,
    `maker made ${webVault.output} for a web.freenet.org vault link`,
  );

  // "Already run Freenet" (the default) gives the vault the default link and
  // no note: there is nothing to explain.
  const localMaker = runPage({});
  const localOut = localMaker.runMaker(VAULT + "/");
  check(
    localOut.output === `https://freenet.org/open#${VAULT}/`,
    `maker made ${localOut.output} for the vault with the default choice`,
  );
  check(
    localMaker.el("open-maker-local-only").style.display === "none",
    "maker reason shown for the vault with the default choice",
  );

  // Invitation links (?invitation=, &invitation=, mixed-case, percent-encoded,
  // bare/empty values, malformed UTF-8 before &invitation=, or followed by #)
  // carry bearer private keys and must be treated as local-only on any
  // contract id: web.freenet.org hidden, note shown, local primary, quickstart
  // secondary, ?via=browser blocked, and maker refuses a browser link.
  const MOBILE_UA =
    "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 Chrome/131.0 Mobile Safari/537.36";
  for (const invRest of [
    "/?invitation=abc123",
    "?invitation=abc123",
    "/?invitation=",
    "/?invitation",
    "/?invitation#sec",
    "/?foo=1&invitation=abc123#sec",
    "/?INVITATION=abc123",
    "/?%69nvitation=abc123",
    "/?%FF=1&invitation=abc123",
  ]) {
    const invPage = runPage({ hash: "#" + OTHER + invRest });
    check(invPage.shown === "open-link-valid", `invitation ${invRest} showed ${invPage.shown}`);
    check(tryHidden(invPage.el), `try option visible for invitation ${invRest}`);
    check(
      noteShown(invPage.el) && invPage.el("open-link-local-only").textContent.includes("invitation"),
      `no invitation local-only note for ${invRest}`,
    );
    check(
      primaryOf(invPage.el) === "open-link-opt-local",
      `invitation ${invRest} primary is ${primaryOf(invPage.el)}`,
    );
    check(
      invPage.el("open-link-secondary-slot").lastAppended?.id === "open-link-opt-quickstart",
      `invitation ${invRest} secondary is ${invPage.el("open-link-secondary-slot").lastAppended?.id}`,
    );

    const invVia = runPage({ hash: "#" + OTHER + invRest, search: "?via=browser" });
    check(invVia.shown === "open-link-valid", `via=browser invitation ${invRest} showed ${invVia.shown}`);
    check(
      invVia.replacedTo === null,
      `via=browser redirected invitation ${invRest} to ${invVia.replacedTo}`,
    );
    check(tryHidden(invVia.el), `via=browser try option visible for invitation ${invRest}`);
    check(noteShown(invVia.el), `via=browser missing note for invitation ${invRest}`);
    check(
      primaryOf(invVia.el) === "open-link-opt-local",
      `via=browser invitation ${invRest} primary is ${primaryOf(invVia.el)}`,
    );
    check(
      invVia.el("open-link-secondary-slot").lastAppended?.id === "open-link-opt-quickstart",
      `via=browser invitation ${invRest} secondary is ${invVia.el("open-link-secondary-slot").lastAppended?.id}`,
    );
  }

  // Mobile + ?invitation=: local primary, quickstart secondary, try hidden.
  const mobInv = runPage({ hash: "#" + OTHER + "/?invitation=abc123", userAgent: MOBILE_UA, maxTouchPoints: 5 });
  check(mobInv.shown === "open-link-valid", `mobile invitation showed ${mobInv.shown}`);
  check(tryHidden(mobInv.el), "mobile invitation try option visible");
  check(primaryOf(mobInv.el) === "open-link-opt-local", `mobile invitation primary ${primaryOf(mobInv.el)}`);
  check(
    mobInv.el("open-link-secondary-slot").lastAppended?.id === "open-link-opt-quickstart",
    `mobile invitation secondary ${mobInv.el("open-link-secondary-slot").lastAppended?.id}`,
  );

  // Explicit ?via=app and ?via=local keep their requested primary while still
  // hiding web.freenet.org and displaying the local-only note.
  const appInv = runPage({ hash: "#" + OTHER + "/?invitation=abc123", search: "?via=app" });
  check(primaryOf(appInv.el) === "open-link-opt-scheme", `via=app invitation primary ${primaryOf(appInv.el)}`);
  check(tryHidden(appInv.el) && noteShown(appInv.el), "via=app invitation must hide try and show note");
  const localInv = runPage({ hash: "#" + OTHER + "/?invitation=abc123", search: "?via=local" });
  check(primaryOf(localInv.el) === "open-link-opt-local", `via=local invitation primary ${primaryOf(localInv.el)}`);
  check(tryHidden(localInv.el) && noteShown(localInv.el), "via=local invitation must hide try and show note");

  // Hashchange from ?invitation= -> ?room= (and reverse ?room= -> ?invitation=)
  // must reset try visibility, note, and primary/secondary layout cleanly; under
  // ?via=browser, moving from ?invitation= to ?room= must trigger the redirect.
  const invNav = runPage({ hash: "#" + OTHER + "/?invitation=abc123" });
  check(tryHidden(invNav.el), "invitation initial state should hide try");
  invNav.navigate("#" + OTHER + "/?room=publicroom");
  check(!tryHidden(invNav.el), "try option still hidden after moving from invitation to room");
  check(
    invNav.el("open-link-local-only").style.display === "none",
    "note still shown after moving from invitation to room",
  );
  check(
    primaryOf(invNav.el) === "open-link-opt-try",
    `room primary after leaving invitation is ${primaryOf(invNav.el)}`,
  );
  check(
    invNav.el("open-link-secondary-slot").lastAppended?.id === "open-link-opt-local",
    `room secondary after leaving invitation is ${invNav.el("open-link-secondary-slot").lastAppended?.id}`,
  );
  invNav.navigate("#" + OTHER + "/?invitation=xyz");
  check(tryHidden(invNav.el) && noteShown(invNav.el), "reverse hashchange to invitation did not hide try");
  check(primaryOf(invNav.el) === "open-link-opt-local", "reverse hashchange to invitation primary wrong");

  const invViaNav = runPage({ hash: "#" + OTHER + "/?invitation=abc123", search: "?via=browser" });
  check(invViaNav.replacedTo === null, "via=browser invitation initially redirected");
  invViaNav.navigate("#" + OTHER + "/?room=publicroom");
  check(
    invViaNav.replacedTo === `https://web.freenet.org/v1/contract/web/${OTHER}/?room=publicroom`,
    `via=browser after leaving invitation redirected to ${invViaNav.replacedTo}`,
  );

  // Non-invitation queries, fragment-only #...&invitation=, empty query, and
  // invalid UTF-8 keys must remain valid non-local-only links (not vacuous).
  for (const nonInvRest of [
    "/#frag?invitation=abc",
    "/?room=1#&invitation=abc",
    "/?room=abc",
    "/?not_invitation=abc",
    "/?",
    "/?%FF=1",
    "/?%FFnvitation=abc",
  ]) {
    const pNon = runPage({ hash: "#" + OTHER + nonInvRest });
    check(pNon.shown === "open-link-valid", `non-invitation ${nonInvRest} showed ${pNon.shown}`);
    check(
      pNon.el("open-link-opt-try").style.display === "",
      `try option not visible for ${nonInvRest}`,
    );
    check(
      pNon.el("open-link-local-only").style.display === "none",
      `local-only note unexpectedly shown for ${nonInvRest}`,
    );
    const pNonVia = runPage({ hash: "#" + OTHER + nonInvRest, search: "?via=browser" });
    check(
      pNonVia.replacedTo === `https://web.freenet.org/v1/contract/web/${OTHER}${nonInvRest}`,
      `via=browser did not redirect non-invitation ${nonInvRest}: ${pNonVia.replacedTo}`,
    );
  }

  // Maker must refuse ?via=browser for an ?invitation= link and show a note,
  // clear the note on a subsequent ordinary try.freenet.org link, and show no
  // note under the default local choice.
  const invMaker = runPage({});
  const invMakerOut = invMaker.runMaker(
    `https://try.freenet.org/v1/contract/web/${OTHER}/?invitation=secret`,
  );
  check(
    invMakerOut.output === `https://freenet.org/open#${OTHER}/?invitation=secret`,
    `maker made ${invMakerOut.output} for an invitation link`,
  );
  check(
    invMaker.el("open-maker-local-only").style.display === "" &&
      invMaker.el("open-maker-local-only").textContent.includes("invitation"),
    "maker shows no invitation reason for refusing an invitation browser link",
  );
  const invMakerRoomOut = invMaker.runMaker(
    `https://try.freenet.org/v1/contract/web/${OTHER}/?room=public`,
  );
  check(
    invMakerRoomOut.output === `https://freenet.org/open?via=browser#${OTHER}/?room=public`,
    `maker made ${invMakerRoomOut.output} after leaving invitation link`,
  );
  check(
    invMaker.el("open-maker-local-only").style.display === "none",
    "maker reason still shown after moving from invitation to room",
  );
  const invLocalMaker = runPage({});
  const invLocalOut = invLocalMaker.runMaker(`${OTHER}/?invitation=secret`);
  check(
    invLocalOut.output === `https://freenet.org/open#${OTHER}/?invitation=secret`,
    `maker made ${invLocalOut.output} for invitation with default local choice`,
  );
  check(
    invLocalMaker.el("open-maker-local-only").style.display === "none",
    "maker reason shown for invitation with default local choice",
  );
}
console.log(`local-only checks, ${localOnlyFailures} failures`);

// --- Default layout: hosted demo primary, no probe ever -------------------
let layoutFailures = 0;
{
  const check = (cond, what) => {
    if (!cond) {
      layoutFailures++;
      console.error(`FAIL layout: ${what}`);
    }
  };
  const primaryOf = (el) => el("open-link-primary-slot").lastAppended?.id;
  const secondaryOf = (el) => el("open-link-secondary-slot").lastAppended?.id;
  const H = "#" + OTHER + "/?room=abc";
  const TRY = `https://web.freenet.org/v1/contract/web/${OTHER}/?room=abc`;
  const DESKTOP = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 Chrome/131.0 Safari/537.36";
  const ANDROID = "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 Chrome/131.0 Mobile Safari/537.36";
  const IPHONE = "Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15 Mobile/15E148";
  const IPADOS = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 Version/17.0 Safari/605.1.15";

  // No request of any kind on load, whatever the platform or ?via= hint.
  for (const [name, ua, touch] of [
    ["desktop", DESKTOP, 0],
    ["android", ANDROID, 5],
    ["iphone", IPHONE, 5],
    ["ipados", IPADOS, 5],
  ]) {
    for (const search of ["", "?via=app", "?via=local", "?via=browser"]) {
      const calls = [];
      const p = runPage({
        hash: H,
        search,
        userAgent: ua,
        maxTouchPoints: touch,
        fetchImpl: (url) => (calls.push(url), Promise.resolve({})),
      });
      check(calls.length === 0, `${name} ${search}: fetch on load ${JSON.stringify(calls)}`);
      void p;
    }
  }

  // Desktop: hosted demo primary, "my Freenet" visible beneath it.
  let p = runPage({ hash: H, userAgent: DESKTOP });
  check(primaryOf(p.el) === "open-link-opt-try", `desktop: primary ${primaryOf(p.el)}`);
  check(secondaryOf(p.el) === "open-link-opt-local", `desktop: secondary ${secondaryOf(p.el)}`);
  check(p.el("open-link-try").href === TRY, `try href ${p.el("open-link-try").href}`);
  check(
    p.el("open-link-try").textContent === "Open on web.freenet.org (no install needed)",
    `try label ${p.el("open-link-try").textContent}`,
  );
  // Not the main action: the shorter label, still naming the same host.
  const secondaryTry = runPage({ hash: H, search: "?via=local" }).el("open-link-try");
  check(
    secondaryTry.textContent === "Use in your browser (web.freenet.org)",
    `secondary try label ${secondaryTry.textContent}`,
  );
  // The two local-only explanations name the host the visitor is kept off.
  for (const rest of [VAULT + "/", OTHER + "/?invitation=abc"]) {
    const note = runPage({ hash: "#" + rest }).el("open-link-local-only").textContent;
    check(
      note.includes("web.freenet.org") && !note.includes("try.freenet.org"),
      `local-only note for ${rest}: ${note}`,
    );
  }

  // Mobile and tablets: hosted demo primary, local option not promoted.
  for (const [name, ua, touch] of [
    ["android", ANDROID, 5],
    ["iphone", IPHONE, 5],
    ["ipados", IPADOS, 5],
  ]) {
    p = runPage({ hash: H, userAgent: ua, maxTouchPoints: touch });
    check(primaryOf(p.el) === "open-link-opt-try", `${name}: primary ${primaryOf(p.el)}`);
    check(
      secondaryOf(p.el) === "open-link-opt-quickstart",
      `${name}: secondary ${secondaryOf(p.el)}`,
    );
  }
  // A touchless Mac is a desktop.
  p = runPage({ hash: H, userAgent: IPADOS, maxTouchPoints: 0 });
  check(secondaryOf(p.el) === "open-link-opt-local", `mac: secondary ${secondaryOf(p.el)}`);

  // Explicit author hints still choose the primary.
  p = runPage({ hash: H, search: "?via=app" });
  check(primaryOf(p.el) === "open-link-opt-scheme", `via=app: primary ${primaryOf(p.el)}`);

  // Local-only app: local primary, hosted never shown.
  p = runPage({ hash: "#" + VAULT + "/" });
  check(primaryOf(p.el) === "open-link-opt-local", `vault: primary ${primaryOf(p.el)}`);
}
console.log(`layout checks, ${layoutFailures} failures`);

failures += layoutFailures;
failures += viaFailures + makerFailures + localOnlyFailures;
if (vectors.length < 40) {
  console.error("vector file looks truncated");
  process.exit(1);
}
process.exit(failures ? 1 : 0);
