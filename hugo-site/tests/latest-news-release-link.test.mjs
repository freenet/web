// Runs the front page's News script from a built site with a stubbed GitHub
// API and checks where the newest-release entry links. A release that a news
// post announces (front matter `release = "<tag>"`) must link to that post on
// freenet.org; any other release still links to its GitHub release page.
//
// Usage: node hugo-site/tests/latest-news-release-link.test.mjs [built-site-dir]
// (default hugo-site/public, so build the site first)

import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import vm from "node:vm";

const here = dirname(fileURLToPath(import.meta.url));
const site = process.argv[2] ?? join(here, "..", "public");
const html = readFileSync(join(site, "index.html"), "utf8");

const start = html.search(/<div id="?latest-news-container"?[\s>]/);
if (start < 0) throw new Error("no latest-news-container on the built front page");
const tag = html.slice(start, html.indexOf(">", start) + 1);
const script = html.slice(start).match(/<script>([\s\S]*?)<\/script>/)?.[1];
if (!script) throw new Error("no <script> after latest-news-container");

const decode = (s) =>
  s.replace(/&(quot|#34|#39|apos|lt|gt|amp);/g, (_, e) =>
    ({ quot: '"', "#34": '"', "#39": "'", apos: "'", lt: "<", gt: ">", amp: "&" })[e],
  );
const dataset = {};
for (const m of tag.matchAll(/\sdata-([\w-]+)=(?:"([^"]*)"|'([^']*)'|([^\s>]+))/g)) {
  const key = m[1].replace(/-(\w)/g, (_, c) => c.toUpperCase());
  dataset[key] = decode(m[2] ?? m[3] ?? m[4]);
}

async function render(release) {
  const container = { dataset, innerHTML: "" };
  const context = {
    document: { getElementById: () => container },
    fetch: async () => ({ json: async () => [release] }),
    console,
    Date,
  };
  vm.runInNewContext(script, context);
  for (let i = 0; i < 10; i++) await new Promise((r) => setTimeout(r, 0));
  return container.innerHTML;
}

function hrefFor(rendered, title) {
  const m = [...rendered.matchAll(/<a href="([^"]*)">([^<]*)<\/a>/g)].find((m) => m[2] === title);
  if (!m) throw new Error(`no "${title}" entry in rendered News list:\n${rendered}`);
  return m[1];
}

const release = (tag_name) => ({
  tag_name,
  html_url: `https://github.com/freenet/freenet-core/releases/tag/${tag_name}`,
  published_at: "2099-01-01T00:00:00Z",
  draft: false,
  prerelease: false,
});

let failed = false;
function check(name, ok, detail) {
  console.log(`${ok ? "ok  " : "FAIL"} ${name}${ok ? "" : `: ${detail}`}`);
  if (!ok) failed = true;
}

const announced = hrefFor(await render(release("v1.0.0")), "Freenet v1.0.0 Released");
check(
  "v1.0.0 links to its announcement post",
  /\/about\/news\/freenet-1-0\/$/.test(announced),
  announced,
);

const unannounced = hrefFor(await render(release("v99.0.0")), "Freenet v99.0.0 Released");
check(
  "a release with no announcement post links to GitHub",
  unannounced === "https://github.com/freenet/freenet-core/releases/tag/v99.0.0",
  unannounced,
);

if (failed) process.exit(1);
