"""Rewrite links in Hugo HTML output for Freenet hosting.

Usage: python3 rewrite-paths.py <output-dir> <base-path>
       python3 rewrite-paths.py --self-test

Hugo templates use relURL which respects baseURL, but raw HTML in markdown
content uses absolute paths like href="/about/news/" or src="/img/foo.webp"
that must be rewritten to include the Freenet contract base path.

This script rewrites ALL href/src/srcset URLs that start with "/" (but not
"//" protocol-relative or external URLs) to prepend the base path. Paths that
already start with the base path are left unchanged.

`cargo make build-freenet` leaves the Ghost Key pages and the slides of talks out
of the Freenet copy, because they do not work there. Links to them go to
freenet.org instead, and sitemap.xml does not list them.
"""

import os
import re
import sys

PUBLIC_SITE = "https://freenet.org"

# The pages that build-freenet in Makefile.toml deletes.
# /ghostkey, /ghostkey/create/, /ghostkey?x, /ghostkey#y; not /ghostkey-news/.
NOT_IN_COPY = re.compile(r"/(?:ghostkey|presentations)(?![^/?#])")

SITEMAP_ENTRY = re.compile(r"<url>\s*<loc>([^<]*)</loc>.*?</url>\s*", re.DOTALL)

# A start tag. Only text inside one is rewritten, so that a page can show
# `href="/about/"` as an example.
TAG = re.compile(r"""<[a-zA-Z](?:[^>"']|"[^"]*"|'[^']*')*>""")

# An attribute value that is double-quoted, single-quoted or, as Hugo's minifier
# writes most of them, unquoted. A value must start with "/" (srcset: contain
# one) so that script text such as `'<a href=' + url` is not taken for HTML.
LINK_ATTR = re.compile(
    r"""((?:href|src)=)(?:"(/[^"]*)"|'(/[^']*)'|(/[^\s>]*))"""
)
SRCSET_ATTR = re.compile(
    r"""(srcset=)(?:"([^"]*/[^"]*)"|'([^']*/[^']*)'|([^\s"'>][^\s>]*))"""
)

# One srcset candidate: separators, the URL, then its descriptor. As in the HTML
# standard, a URL runs to the next whitespace, so a comma inside it (every data:
# URL has one) does not end it, but a comma at its very end does.
SRCSET_CANDIDATE = re.compile(r"([\s,]*)(\S*[^\s,])(,+(?=\s|$)|[^,]*)")


def rewrite_url(url, base, is_link=True):
    if not url.startswith("/") or url.startswith("//"):
        return url
    in_base = url.startswith(base) and url[len(base) :][:1] in ("", "/", "?", "#")
    path = url[len(base) :] if in_base else url
    if is_link and NOT_IN_COPY.match(path):
        return PUBLIC_SITE + path
    return base + path


def rewrite_srcset(srcset, base):
    return SRCSET_CANDIDATE.sub(
        lambda m: m.group(1) + rewrite_url(m.group(2), base, False) + m.group(3), srcset
    )


def rewrite_html(content, base):
    def with_value(rewrite):
        def replace(m):
            # Exactly one of groups 2 to 4 matched; the rest of the match is
            # the attribute name and any quotes.
            group = m.lastindex
            start, end = m.start(group) - m.start(), m.end(group) - m.start()
            return m.group(0)[:start] + rewrite(m, m.group(group)) + m.group(0)[end:]

        return replace

    def rewrite_tag(m):
        # A <link> loads its href, so only these two can lead to another site.
        is_link = re.match(r"<(?:a|area)\s", m.group(0), re.IGNORECASE) is not None
        tag = LINK_ATTR.sub(
            with_value(lambda _attr, url: rewrite_url(url, base, is_link)), m.group(0)
        )
        return SRCSET_ATTR.sub(with_value(lambda _attr, srcset: rewrite_srcset(srcset, base)), tag)

    return TAG.sub(rewrite_tag, content)


def prune_sitemap(content, base):
    """Drop the entries of pages that are only on freenet.org."""

    def keep(m):
        return "" if rewrite_url(m.group(1).strip(), base).startswith(PUBLIC_SITE) else m.group(0)

    return SITEMAP_ENTRY.sub(keep, content)


def rewrite_feed(content, base):
    """Point a feed's <link> and <guid> at freenet.org for pages that are only there."""
    return re.sub(
        r"(?<=>)[^<>\s]+(?=</(?:link|guid)>)", lambda m: rewrite_url(m.group(0), base), content
    )


def self_test():
    import contextlib
    import io
    import tempfile

    base = "/v1/contract/web/KEY"
    # (input, expected output), with BASE standing for the contract base path.
    cases = [
        ('<a href="/about/">', '<a href="BASE/about/">'),
        ("<a href='/about/'>", "<a href='BASE/about/'>"),
        ("<a href=/about/ class=x>", "<a href=BASE/about/ class=x>"),
        ("<a href=/about/>About</a>", "<a href=BASE/about/>About</a>"),
        ('<a href="/">', '<a href="BASE/">'),
        ("<a href=/>Home</a>", "<a href=BASE/>Home</a>"),
        ("<a href=/ class=x>", "<a href=BASE/ class=x>"),
        ('<img src="/img/a b.png">', '<img src="BASE/img/a b.png">'),
        # Left alone: already rewritten, other sites, relative, in-page.
        ("<a href=BASE/about/>", "<a href=BASE/about/>"),
        ('<a href="BASE/">', '<a href="BASE/">'),
        ('<a href="BASE#top">', '<a href="BASE#top">'),
        ('<script src="//cdn.example/x.js">', '<script src="//cdn.example/x.js">'),
        ("<a href=https://example.com/a/>", "<a href=https://example.com/a/>"),
        ('<a href="faq/"><a href="#top">', '<a href="faq/"><a href="#top">'),
        # An example shown on the page is not a link.
        ('<code>href="/about/"</code> <a href=/b/>', '<code>href="/about/"</code> <a href=BASE/b/>'),
        ('<a title="a > b" href="/about/">', '<a title="a > b" href="BASE/about/">'),
        # Script text is not an attribute.
        ("s='<a href='+u+' title=\"/x\">'", "s='<a href='+u+' title=\"/x\">'"),
        # Every srcset candidate, with or without spaces after the commas.
        ('<img srcset="/a.png 1x, /b.png 2x">', '<img srcset="BASE/a.png 1x, BASE/b.png 2x">'),
        ('<img srcset="/a.png 1x,/b.png 2x">', '<img srcset="BASE/a.png 1x,BASE/b.png 2x">'),
        ("<img srcset='/a.png, /b.png 2x'>", "<img srcset='BASE/a.png, BASE/b.png 2x'>"),
        (
            '<img srcset="https://example.com/a.png 1x, /b.png 2x">',
            '<img srcset="https://example.com/a.png 1x, BASE/b.png 2x">',
        ),
        ("<source srcset=/a.webp type=image/webp>", "<source srcset=BASE/a.webp type=image/webp>"),
        ("<source srcset=/a.png><img src=/b.png>", "<source srcset=BASE/a.png><img src=BASE/b.png>"),
        # A JPEG's base64 starts with /9j/, right after the comma.
        (
            '<img srcset="data:image/jpeg;base64,/9j/4AAQ 1x, /b.png 2x">',
            '<img srcset="data:image/jpeg;base64,/9j/4AAQ 1x, BASE/b.png 2x">',
        ),
        # Ghost Key links keep their text and lead to the public site.
        (
            "<p>Issues a <a href=/ghostkey/>Ghost Key</a>, an ID",
            "<p>Issues a <a href=https://freenet.org/ghostkey/>Ghost Key</a>, an ID",
        ),
        (
            '<a class=b href="BASE/ghostkey/create/?a=1#b"><span>Get one</span></a>',
            '<a class=b href="https://freenet.org/ghostkey/create/?a=1#b"><span>Get one</span></a>',
        ),
        (
            "introduced <a href=https://freenet.org/ghostkey/>Ghost Keys</a>, a",
            "introduced <a href=https://freenet.org/ghostkey/>Ghost Keys</a>, a",
        ),
        ("<a href=/ghostkey>", "<a href=https://freenet.org/ghostkey>"),
        ("<a href=/ghostkey-news/>", "<a href=BASE/ghostkey-news/>"),
        # So do links to the slides of a talk.
        ("<a href=/presentations/a-talk/>", "<a href=https://freenet.org/presentations/a-talk/>"),
        # An image, script or stylesheet cannot: a Freenet peer blocks those of other sites.
        # check-links.py then reports it as missing.
        ("<img src=/ghostkey/a.png>", "<img src=BASE/ghostkey/a.png>"),
        ('<img srcset="/ghostkey/a.png 2x">', '<img srcset="BASE/ghostkey/a.png 2x">'),
        ("<link rel=stylesheet href=/ghostkey/a.css>", "<link rel=stylesheet href=BASE/ghostkey/a.css>"),
        ("<AREA href=/ghostkey/>", "<AREA href=https://freenet.org/ghostkey/>"),
    ]
    failed = 0
    for source, expected in cases:
        source, expected = source.replace("BASE", base), expected.replace("BASE", base)
        once = rewrite_html(source, base)
        # Running it on its own output must change nothing.
        for got in (once, rewrite_html(once, base)):
            if got != expected:
                print("FAIL %s\n  got  %s\n  want %s" % (source, got, expected), file=sys.stderr)
                failed += 1
                break

    entry = "<url><loc>" + base + "%s</loc><lastmod>2026-01-01</lastmod></url>"
    kept = entry % "/about/" + entry % "/ghostkey-news/"
    sitemap = "<urlset>%s</urlset>"
    full = entry % "/ghostkey/" + kept + entry % "/ghostkey/create/"

    # The same through main(), on files.
    with tempfile.TemporaryDirectory(prefix="rewrite-paths-selftest-") as root:
        page, other = os.path.join(root, "a", "index.html"), os.path.join(root, "a.txt")
        os.mkdir(os.path.dirname(page))
        for path in (page, other):
            with open(path, "w", encoding="utf-8") as f:
                f.write("<a href=/café/>")
        sitemap_path = os.path.join(root, "sitemap.xml")
        with open(sitemap_path, "w", encoding="utf-8") as f:
            f.write(sitemap % full)
        feed_path = os.path.join(root, "a", "feed.xml")
        feed = "<link>%s/about/</link><guid>%s/presentations/a-talk/</guid>"
        with open(feed_path, "w", encoding="utf-8") as f:
            f.write(feed % (base, base))
        with contextlib.redirect_stdout(io.StringIO()):
            status = main(["rewrite-paths.py", root, base + "/"])
        for path, expected in (
            (page, "<a href=%s/café/>" % base),
            (other, "<a href=/café/>"),
            (sitemap_path, sitemap % kept),
            (feed_path, feed % (base, PUBLIC_SITE)),
        ):
            with open(path, encoding="utf-8") as f:
                got = f.read()
            if status != 0 or got != expected:
                print("FAIL %s: status %s, got %s" % (path, status, got), file=sys.stderr)
                failed += 1

    if failed:
        print("self-test FAILED (%d failures)" % failed, file=sys.stderr)
        return 1
    print("self-test passed (%d cases)" % len(cases))
    return 0


def main(argv):
    if argv[1:] == ["--self-test"]:
        return self_test()
    if len(argv) != 3:
        print(__doc__, file=sys.stderr)
        return 2
    output_dir, base = argv[1], argv[2].rstrip("/")
    count = 0
    for root, _dirs, files in os.walk(output_dir):
        for fname in files:
            path = os.path.join(root, fname)
            if fname.endswith(".html"):
                rewrite = rewrite_html
            elif path == os.path.join(output_dir, "sitemap.xml"):
                rewrite = prune_sitemap
            elif fname == "feed.xml":
                rewrite = rewrite_feed
            else:
                continue
            with open(path, encoding="utf-8") as f:
                content = f.read()
            new_content = rewrite(content, base)
            if new_content != content:
                with open(path, "w", encoding="utf-8") as f:
                    f.write(new_content)
                count += 1
    print(f"Rewrote paths in {count} files")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
