// Builds the site twice, for freenet.org and for the copy published on Freenet,
// and checks how each offers what needs another site. A page served by a Freenet
// peer may only load from and connect to that peer, so the Freenet copy must link
// to freenet.org for a River invitation and to YouTube for a video, instead of
// showing a button that cannot work or a blank player.
//
// Usage: node hugo-site/tests/freenet-copy.test.mjs  (needs hugo and python3)

import { execFileSync } from "node:child_process";
import { mkdtempSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const repo = join(dirname(fileURLToPath(import.meta.url)), "..", "..");

// Use the base URL `cargo make build-freenet` uses, so the two cannot drift.
const makefile = readFileSync(join(repo, "Makefile.toml"), "utf8");
const baseURL = makefile
  .match(/hugo --minify --baseURL "([^"]*\$\{CONTRACT_KEY\}[^"]*)"/)?.[1]
  ?.replace("${CONTRACT_KEY}", "E4m5WbaC4cdbpDjL82WfYUnrM9iMnfaaN8Tsn7UHPMjZ");
if (!baseURL) throw new Error("no hugo --baseURL for the Freenet copy in Makefile.toml");

const out = mkdtempSync(join(tmpdir(), "freenet-copy-"));
let failures = 0;
const check = (ok, message) => {
  if (ok) return;
  failures++;
  console.error(`FAIL ${message}`);
};

try {
  const site = join(out, "site");
  const copy = join(out, "copy");
  const hugo = (...args) =>
    execFileSync("hugo", ["--minify", "--quiet", ...args], {
      cwd: join(repo, "hugo-site"),
      stdio: "inherit",
    });
  hugo("-d", site);
  hugo("--baseURL", baseURL, "-d", copy);
  execFileSync("python3", [
    join(repo, "scripts/rewrite-paths.py"),
    copy,
    baseURL.replace(/\/$/, ""),
  ]);

  for (const page of ["try", "quickstart"]) {
    const onSite = readFileSync(join(site, page, "index.html"), "utf8");
    check(/id="?get-invite-btn\b/.test(onSite), `freenet.org /${page}/ has no invite button`);
    // The link from the Freenet copy, and one in freenet-core's dashboard, land here.
    check(/id="?invite-form\b/.test(onSite), `freenet.org /${page}/ has no #invite-form`);

    const onCopy = readFileSync(join(copy, page, "index.html"), "utf8");
    check(!onCopy.includes("get-invite-btn"), `Freenet copy of /${page}/ has the invite button`);
    check(!onCopy.includes("/invite-challenge"), `Freenet copy of /${page}/ calls the invite API`);
    const url = `https://freenet.org/${page}/#invite-form`;
    const link = [...onCopy.matchAll(/<a\s[^>]*>/g)].map((m) => m[0]).find((a) => a.includes(url));
    check(link, `Freenet copy of /${page}/ does not link to ${url}`);
    // The page runs in the peer's iframe, where freenet.org would not load.
    check(!link || /target="?_blank\b/.test(link), `that link on /${page}/ opens in the iframe`);
  }

  // Every post with a video. Some ids in the content carry a "?si=..." suffix.
  const news = join(repo, "hugo-site/content/about/news");
  let videos = 0;
  for (const file of readdirSync(news)) {
    const id = readFileSync(join(news, file), "utf8").match(/{{< youtube id="([\w-]+)/)?.[1];
    if (!id) continue;
    videos++;
    const page = `about/news/${file.replace(/\.md$/, "")}`;
    const onSite = readFileSync(join(site, page, "index.html"), "utf8");
    check(onSite.includes(`https://www.youtube.com/embed/${id}`), `/${page}/ has no player`);
    const onCopy = readFileSync(join(copy, page, "index.html"), "utf8");
    const link = [...onCopy.matchAll(/<a\s[^>]*>/g)]
      .map((m) => m[0])
      .find((a) => new RegExp(`href="?https://www\\.youtube\\.com/watch\\?v=${id}["\\s>]`).test(a));
    check(link, `Freenet copy of /${page}/ does not link to its video`);
    check(!link || /target="?_blank\b/.test(link), `that link on /${page}/ opens in the iframe`);
  }
  check(videos > 0, "no news post with a video found");

  const talks = "about/video-talks/index.html";
  check(/<img[^>]*i\.ytimg\.com/.test(readFileSync(join(site, talks), "utf8")), "no thumbnails");
  const cards = readFileSync(join(copy, talks), "utf8");
  check(/class="?talk-card-play\b/.test(cards), "Freenet copy has no video cards");
  check(!cards.includes("i.ytimg.com"), "Freenet copy loads thumbnails from YouTube");

  // The chart scripts run as soon as they load and need d3 by then.
  const charts = "build/manual/further-reading/small-world-networks/index.html";
  for (const [name, dir] of Object.entries({ "freenet.org": site, "Freenet copy": copy })) {
    const html = readFileSync(join(dir, charts), "utf8");
    const d3 = html.search(/<script src="?[^"\s>]*\/js\/d3\.v7\.min\.js/);
    const chart = html.search(/<script src="?[^"\s>]*\/js\/small-world-/);
    check(chart >= 0, `${name}: no chart script on /${charts}`);
    check(d3 >= 0 && d3 < chart, `${name}: /${charts} does not load d3 before its charts`);
  }
} finally {
  rmSync(out, { recursive: true, force: true });
}
if (failures) process.exit(1);
console.log("ok: invitations and videos on freenet.org and on the Freenet copy");
