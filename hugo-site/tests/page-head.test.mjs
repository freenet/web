// Checks the <head> of a built site: no page loads the Ghost Key libraries that
// only the donation success page uses (the Freenet copy of the site deletes
// them, so each was a 404 there), and exactly the pages that call the Ghost Key
// API open a connection to it early.
//
// Usage: node hugo-site/tests/page-head.test.mjs [built-site-dir]
// (default hugo-site/public, so build the site first)

import { readdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const site = process.argv[2] ?? join(here, "..", "public");

const UNUSED = /<script[^>]*\/js\/(?:nacl|nacl-util|cbor)\.min\.js/;
const PRECONNECT = /<link[^>]*rel="?preconnect"?[^>]*gkapi\.freenet\.org/;
// The markup of the shortcodes whose scripts call the API.
const CALLS_API =
  /<button[^>]*id="?get-invite-btn|<div[^>]*id="?stripe-donation-form|<script[^>]*\/js\/donation-success\.js/;

const problems = [];
const callers = [];
for (const file of readdirSync(site, { recursive: true })) {
  if (!file.endsWith("index.html")) continue;
  const html = readFileSync(join(site, file), "utf8");
  // Redirect pages are a <head> with no <body>.
  const body = html.search(/<body[\s>]/);
  const head = body < 0 ? html : html.slice(0, body);
  if (UNUSED.test(head)) problems.push(`${file}: loads an unused library in <head>`);
  const calls = CALLS_API.test(html);
  if (calls) callers.push(file);
  if (calls && !PRECONNECT.test(head)) problems.push(`${file}: calls the API, no preconnect`);
  if (!calls && PRECONNECT.test(head)) problems.push(`${file}: preconnects, never calls the API`);
}
// Guards against the patterns above silently matching nothing.
for (const page of ["try", "quickstart", "ghostkey/create", "ghostkey/success"]) {
  const file = join(page, "index.html");
  if (!callers.includes(file)) problems.push(`${file}: expected to call the API`);
}

for (const problem of problems.slice(0, 20)) console.log(`FAIL ${problem}`);
if (problems.length) {
  console.log(`${problems.length} problems`);
  process.exit(1);
}
console.log(`ok: page heads, ${callers.length} pages call the Ghost Key API`);
