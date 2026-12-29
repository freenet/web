// Runs the front page's News script from a built site with a stubbed GitHub
// API and checks where the newest-release entry links. A release that a news
// post announces (front matter `release = "<tag>"`) must link to that post on
// the same site; any other release still links to its GitHub release page. A
// newer prerelease or draft must not hide the newest full release, and the
// static news still shows when GitHub answers with an error.
//
// Usage: node hugo-site/tests/latest-news-release-link.test.mjs [built-site-dir]
// (default hugo-site/public, so build the site first)

import { existsSync, readFileSync } from "node:fs";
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

// Unminified Hugo output escapes more than the minifier leaves behind (a
// video timestamp's "+" becomes &#43;), so decode numeric references too.
const named = { quot: '"', apos: "'", lt: "<", gt: ">", amp: "&" };
const decode = (s) =>
  s.replace(/&(?:#(\d+)|#x([0-9a-fA-F]+)|(quot|apos|lt|gt|amp));/g, (_, dec, hex, name) =>
    dec ? String.fromCodePoint(+dec) : hex ? String.fromCodePoint(parseInt(hex, 16)) : named[name],
  );
const dataset = {};
for (const m of tag.matchAll(/\sdata-([\w-]+)=(?:"([^"]*)"|'([^']*)'|([^\s>]+))/g)) {
  const key = m[1].replace(/-(\w)/g, (_, c) => c.toUpperCase());
  dataset[key] = decode(m[2] ?? m[3] ?? m[4]);
}

// Answers like GitHub's releases API for a repo with these releases, newest first.
function github(releases, url) {
  const { pathname, searchParams } = new URL(url);
  const answer = (status, body) => ({
    ok: status === 200,
    status,
    json: async () => body,
  });
  if (pathname === "/repos/freenet/freenet-core/releases/latest") {
    const latest = releases.find((r) => !r.draft && !r.prerelease);
    return latest ? answer(200, latest) : answer(404, { message: "Not Found" });
  }
  if (pathname === "/repos/freenet/freenet-core/releases") {
    return answer(200, releases.slice(0, Number(searchParams.get("per_page") ?? 30)));
  }
  throw new Error(`unexpected request ${url}`);
}

// Resolves with the list the script renders after its GitHub fetch settles.
function render(...releases) {
  return renderWith({}, ...releases);
}

function renderWith(overrides, ...releases) {
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error("the News script never rendered")), 5000);
    const container = { dataset: { ...dataset, ...overrides } };
    Object.defineProperty(container, "innerHTML", {
      set: (html) => {
        clearTimeout(timer);
        resolve(html);
      },
    });
    const context = {
      document: {
        getElementById: (id) => (id === "latest-news-container" ? container : null),
      },
      fetch: async (url) => github(releases, url),
      // The script logs the failed fetch that one case below provokes.
      console: { ...console, error: () => {} },
      Date,
    };
    try {
      vm.runInNewContext(script, context);
    } catch (e) {
      clearTimeout(timer);
      reject(e);
    }
  });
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

// Static news entries carry this build's base URL (https://freenet.org on
// GitHub Pages, /v1/contract/web/<key> on the Freenet copy). The announcement
// link must use the same base, and the post must exist in this build.
const newsUrl = JSON.parse(dataset.newsItems).find((n) => n.type === "news")?.url ?? "";
const at = newsUrl.indexOf("/about/news/");
if (at < 0) throw new Error(`unexpected news URL ${newsUrl}`);
const base = newsUrl.slice(0, at);
const rendered = await render(release("v1.0.0"));
const announced = hrefFor(rendered, "Freenet v1.0.0 Released");
check(
  "v1.0.0 links to its announcement post",
  announced === `${base}/about/news/freenet-1-0/`,
  `${announced} (expected ${base}/about/news/freenet-1-0/)`,
);
check(
  "the announcement post is in this build",
  existsSync(join(site, "about/news/freenet-1-0/index.html")),
  join(site, "about/news/freenet-1-0/index.html"),
);
check(
  "the announcement appears once in the News list",
  rendered.split("/about/news/freenet-1-0/").length === 2,
  rendered,
);

const unannounced = hrefFor(await render(release("v99.0.0")), "Freenet v99.0.0 Released");
check(
  "a release with no announcement post links to GitHub",
  unannounced === "https://github.com/freenet/freenet-core/releases/tag/v99.0.0",
  unannounced,
);

const prerelease = { ...release("v99.0.0-rc1"), prerelease: true };
const draft = { ...release("v99.0.0"), draft: true };
const behindPrerelease = await render(draft, prerelease, release("v98.0.0"));
check(
  "a newer prerelease or draft does not hide the newest full release",
  behindPrerelease.includes("Freenet v98.0.0 Released") && !behindPrerelease.includes("v99.0.0"),
  behindPrerelease,
);

// Show every item: a broken release entry sorts last, where the page's own limit
// would cut it off.
const noRelease = await renderWith({ limit: "0" });
check(
  "static news still shows when GitHub answers with an error",
  noRelease.includes("/about/news/") &&
    !noRelease.includes("undefined") &&
    !noRelease.includes("Invalid Date"),
  noRelease,
);

if (failed) process.exit(1);
