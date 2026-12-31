#!/usr/bin/env python3
"""Fail the build if the generated site contains a broken internal link.

Usage: python3 scripts/check-links.py [output-dir [base-path]]
       python3 scripts/check-links.py --self-test

Checks every same-site reference in the built HTML for three failure modes:

* the target page or file does not exist in the output,
* the target page exists but has no element with the ``#fragment`` id, and
* an alias page (a meta-refresh stub) redirects to something that is not there.

The second one is what motivated this script: a FAQ entry was deleted in March
2025 but its table-of-contents link was left behind, so
``/about/faq/#what-is-the-status-of-freenet`` pointed at nothing for a year
before a user reported it. Hugo does not verify fragments, and neither did CI.

Links to other sites are left alone so the check stays deterministic and
offline. The site's own hostname is read from the generated sitemap, so a build
with a non-default ``baseURL`` is still checked rather than silently skipped.

Every page listed in sitemap.xml has to exist too.

Give the base path (``/v1/contract/web/<key>``) to check the copy of the site that
is published on Freenet. Every link to the copy itself has to start with it, since
anything else at that address belongs to the Freenet node, and a link to freenet.org
is then a link to another site. Images, scripts, stylesheets and frames of other sites
are refused, because a Freenet peer blocks them. What a script or a
stylesheet loads is not seen here.
"""

import os
import re
import sys
import urllib.parse
from html.parser import HTMLParser

# The production hostnames. Content links to these absolutely, so they count as
# internal whatever baseURL a particular build used; whatever host the build
# itself emitted is added to this set at run time (see site_hosts).
PRODUCTION_HOSTS = {"freenet.org", "www.freenet.org"}

# Stands for "this site" when checking the Freenet copy, which has no hostname of
# its own: any node can serve it.
FREENET_COPY_HOSTS = {"freenet-copy.invalid"}

# Attributes that name something which has to exist in the output. Anchors are
# the reason this script exists, but a missing image or stylesheet is just as
# user-visible and just as invisible to Hugo.
REFERENCE_ATTRS = {
    "a": ("href",),
    "area": ("href",),
    "audio": ("src",),
    "embed": ("src",),
    "iframe": ("src",),
    "img": ("src", "srcset"),
    "link": ("href",),
    "object": ("data",),
    "script": ("src",),
    "source": ("src", "srcset"),
    "track": ("src",),
    "video": ("poster", "src"),
}

# The kinds of <link> whose target the browser fetches. The rest (canonical,
# alternate, ...) only name an address.
LOADED_LINK_RELS = {
    "apple-touch-icon",
    "icon",
    "manifest",
    "modulepreload",
    "prefetch",
    "preload",
    "stylesheet",
}

# "top" always scrolls to the top of the document, with or without a matching
# element. https://html.spec.whatwg.org/multipage/browsing-the-web.html#scrolling-to-a-fragment
ALWAYS_VALID_FRAGMENTS = {"top"}

# Pages whose fragment is data their own JavaScript reads, not an anchor:
# /open's is a share link (/open#<contract-id>/<path>...). The page itself must
# still exist.
FRAGMENT_IS_DATA_PAGES = {"/open/index.html"}

MAX_REDIRECTS = 5

OUTSIDE_BASE = "does not start with the base path"
BLOCKED_BY_PEER = "loaded from another site, which a Freenet peer blocks"

# A reference that names a host, unlike data:, blob: and the like.
OTHER_SITE_RE = re.compile(r"\s*(?:https?:)?//", re.IGNORECASE)

# <meta http-equiv=refresh content="0; url=..."> — only meaningful in <head>,
# which is where Hugo puts it for an alias page.
REFRESH_URL_RE = re.compile(r"""url\s*=\s*['"]?([^'";\s]+)""", re.IGNORECASE)

SITEMAP_LOC_RE = re.compile(r"<loc>\s*([^<\s]+)\s*</loc>", re.IGNORECASE)


def first_attr(attrs):
    """Fold a parsed attribute list into a dict, keeping the FIRST of any
    duplicate, which is the one a browser honours."""
    folded = {}
    for name, value in attrs:
        name = name.lower()
        if name not in folded:
            folded[name] = value
    return folded


class PageParser(HTMLParser):
    """Collect the anchor ids a page defines and the references it makes."""

    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.ids = set()
        self.references = []
        self.loaded = set()  # the references the browser fetches to show the page
        self.redirect_to = None
        self._in_head = False

    def handle_starttag(self, tag, attrs):
        tag = tag.lower()
        attrs = first_attr(attrs)

        if tag == "head":
            self._in_head = True
        elif tag == "body":
            self._in_head = False

        if attrs.get("id"):
            self.ids.add(attrs["id"])
        # Pre-HTML5 named anchors are still valid fragment targets.
        if tag == "a" and attrs.get("name"):
            self.ids.add(attrs["name"])

        # Hugo writes alias pages as a meta-refresh stub. Only honour one in
        # <head>: a manual page may legitimately *document* a refresh tag, and
        # treating that page as a redirect would send fragment checks
        # somewhere else entirely.
        if (
            tag == "meta"
            and self._in_head
            and self.redirect_to is None
            and (attrs.get("http-equiv") or "").strip().lower() == "refresh"
        ):
            match = REFRESH_URL_RE.search(attrs.get("content") or "")
            if match:
                self.redirect_to = match.group(1)

        first_reference = len(self.references)
        for attr in REFERENCE_ATTRS.get(tag, ()):
            value = attrs.get(attr)
            if not value:
                continue
            if attr == "srcset":
                # "a.png 1x, b.png 2x" -> each candidate URL. A data: URI
                # contains commas of its own, so leave the whole value alone.
                if value.strip().lower().startswith("data:"):
                    continue
                for candidate in value.split(","):
                    candidate = candidate.strip().split()
                    if candidate:
                        self.references.append(candidate[0])
            else:
                self.references.append(value)
        if tag == "link":
            loads = not LOADED_LINK_RELS.isdisjoint((attrs.get("rel") or "").lower().split())
        else:
            loads = tag not in ("a", "area")
        if loads:
            self.loaded.update(self.references[first_reference:])

    def handle_endtag(self, tag):
        if tag.lower() == "head":
            self._in_head = False


def load_pages(root):
    """Map each ``/path/to/page.html`` in the output to its parsed contents."""
    pages = {}
    for dirpath, _dirnames, filenames in os.walk(root):
        for name in filenames:
            if not name.endswith(".html"):
                continue
            path = os.path.join(dirpath, name)
            with open(path, encoding="utf-8", errors="replace") as handle:
                source = handle.read()
            parser = PageParser()
            parser.feed(source)
            parser.close()
            key = "/" + os.path.relpath(path, root).replace(os.sep, "/")
            pages[key] = parser
    return pages


def sitemap_locs(root):
    """The page URLs listed in sitemap.xml; none if there is no sitemap."""
    sitemap = os.path.join(root, "sitemap.xml")
    if not os.path.isfile(sitemap):
        return []
    with open(sitemap, encoding="utf-8", errors="replace") as handle:
        return SITEMAP_LOC_RE.findall(handle.read())


def site_hosts(root):
    """The hostnames that mean "this site".

    Hugo stamps the configured baseURL into sitemap.xml, so reading it back
    keeps the check honest for a build published under a different host
    instead of silently treating its own links as external.
    """
    hosts = set(PRODUCTION_HOSTS)
    for loc in sitemap_locs(root)[:1]:
        hostname = urllib.parse.urlparse(loc).hostname
        if hostname:
            hosts.add(hostname.lower())
    return hosts


def resolves_to_file(root, path):
    """True if a URL path names a real file inside the output tree.

    A directory is not a valid target (the server 404s on it), and a path that
    escapes ``root`` via ".." is never satisfied by something outside the
    build.
    """
    candidate = os.path.realpath(os.path.join(root, path.lstrip("/")))
    root = os.path.realpath(root)
    if candidate != root and not candidate.startswith(root + os.sep):
        return False
    return os.path.isfile(candidate)


def page_key(pages, path):
    """Resolve a URL path to the HTML file that serves it, if any."""
    if path.endswith("/"):
        candidate = path + "index.html"
    elif path.endswith(".html"):
        candidate = path
    else:
        candidate = path + "/index.html"
    return candidate if candidate in pages else None


def locate(reference, source_key, hosts, base):
    """Resolve a reference made by the file ``source_key`` as a browser would.

    Returns ``None`` if it is not a link to this site, else ``(path, fragment)``.
    The path is relative to the output directory, or ``None`` if the link misses
    the base path the site is served under.
    """
    # Any of our own hosts will do: urljoin resolves the path the same way
    # whichever it is, and it only has to be one we call internal.
    page_url = "https://" + sorted(hosts)[0] + base + source_key
    url = urllib.parse.urlparse(urllib.parse.urljoin(page_url, reference))
    if url.scheme not in ("http", "https"):
        return None  # mailto:, data:, javascript:, ...
    if (url.hostname or "").lower() not in hosts:
        return None  # another site; not ours to verify
    # Hugo writes paths as raw UTF-8 but emits hrefs percent-encoded, so
    # everything downstream works on the decoded path.
    path = urllib.parse.unquote(url.path)
    if (path + "/").startswith(base + "/"):
        path = path[len(base) :] or "/"
    else:
        path = None
    return path, urllib.parse.unquote(url.fragment)


def follow_redirects(root, pages, hosts, base, key):
    """Chase meta-refresh alias stubs to the page that actually has content.

    Returns ``(key, None)`` on success, ``(None, None)`` if the chain leaves
    the site (not ours to verify) or ends at a file that is not a page (it has
    no ids to look up), or ``(None, reason)`` if it does not land anywhere real.
    """
    seen = set()
    # Bounded by iteration, not by len(seen): a two-page cycle revisits the
    # same keys forever without growing the set, so counting hops is what
    # guarantees termination and `seen` only names the reason.
    for _ in range(MAX_REDIRECTS + 1):
        page = pages[key]
        if not page.redirect_to:
            return key, None
        if key in seen:
            return None, "redirect loop"
        seen.add(key)
        target = locate(page.redirect_to, key, hosts, base)
        if target is None:
            return None, None  # redirected off-site; the fragment is not ours
        path, _fragment = target
        if path is None:
            return None, OUTSIDE_BASE
        next_key = page_key(pages, path)
        if next_key is None:
            if resolves_to_file(root, path):
                return None, None
            return None, "redirect target does not exist"
        key = next_key
    return None, "redirect chain longer than %d hops" % MAX_REDIRECTS


def check(root, base=""):
    """Return ``(page_count, broken)`` where broken is a list of
    ``(page, reference, reason)``."""
    pages = load_pages(root)
    hosts = FREENET_COPY_HOSTS if base else site_hosts(root)
    broken = []
    for loc in sitemap_locs(root):
        target = locate(loc, "/sitemap.xml", hosts, base)
        if target is None or target[0] is None or page_key(pages, target[0]) is None:
            broken.append(("/sitemap.xml", loc, "not a page of this site"))
    for source_key, page in sorted(pages.items()):
        # Check every alias itself, not only the ones followed for a #fragment
        # below: most links to an alias have none, and an old URL that only
        # other sites link to has to work too.
        if page.redirect_to:
            _resolved, reason = follow_redirects(root, pages, hosts, base, source_key)
            if reason is not None:
                broken.append((source_key, page.redirect_to, reason))
        for reference in page.references:
            target = locate(reference, source_key, hosts, base)
            if target is None:
                if base and reference in page.loaded and OTHER_SITE_RE.match(reference):
                    broken.append((source_key, reference, BLOCKED_BY_PEER))
                continue
            path, fragment = target
            if path is None:
                broken.append((source_key, reference, OUTSIDE_BASE))
                continue

            target_key = page_key(pages, path)
            if target_key is None:
                # Not a page, so it has to be a file that exists — a directory
                # with no index.html is a 404, not a valid target.
                if not resolves_to_file(root, path):
                    broken.append((source_key, reference, "target does not exist"))
                continue

            if not fragment or fragment.lower() in ALWAYS_VALID_FRAGMENTS:
                continue
            if target_key in FRAGMENT_IS_DATA_PAGES:
                continue
            # Check the page's own ids before following any redirect: a real
            # page can carry a meta refresh and still be the fragment's home.
            if fragment in pages[target_key].ids:
                continue
            resolved, reason = follow_redirects(root, pages, hosts, base, target_key)
            if resolved is None:
                if reason is not None:
                    broken.append((source_key, reference, reason))
            elif resolved in FRAGMENT_IS_DATA_PAGES:
                continue  # an alias of /open still hands the fragment to its JS
            elif fragment not in pages[resolved].ids:
                broken.append((source_key, reference, "no #%s on the target page" % fragment))
    return len(pages), broken


def report(root, base=""):
    total, broken = check(root, base)
    if total == 0:
        print("No HTML pages found in %s (build the site first)" % root, file=sys.stderr)
        return 2
    for source_key, reference, reason in broken:
        print("%s -> %s: %s" % (source_key, reference, reason), file=sys.stderr)
    if broken:
        print(
            "\n%d broken internal link(s) across %d page(s)." % (len(broken), total),
            file=sys.stderr,
        )
        return 1
    print("No broken internal links (%d pages checked)." % total)
    return 0


def self_test():
    """Prove the checker actually fails on the bugs it claims to catch.

    A link checker that silently stops checking is worse than none at all, so
    CI runs this before trusting a clean report on the real site. Every case
    below is one a previous version of this script got wrong.
    """
    import contextlib
    import io
    import shutil
    import tempfile

    root = scratch = tempfile.mkdtemp(prefix="check-links-selftest-")
    try:

        def write(path, body):
            full = os.path.join(scratch, path)
            os.makedirs(os.path.dirname(full), exist_ok=True)
            with open(full, "w", encoding="utf-8") as handle:
                handle.write(body)

        write(
            "faq/index.html",
            """
            <h1 id="what-is-freenet">What is Freenet?</h1>
            <a href="#what-is-freenet">good fragment</a>
            <a href="#deleted-section">BAD fragment</a>
            <a name="legacy-anchor"></a>
            <a href="#legacy-anchor">good named anchor</a>
            <a href="#top">good: #top always resolves</a>
            <a href="/about/">good page</a>
            <a href="/nope/">BAD page</a>
            <a href="/paper.pdf">good static file</a>
            <a href="/missing.pdf">BAD static file</a>
            <a href="/assets/">BAD: directory with no index.html</a>
            <img src="/logo.png">
            <img src="/missing.png">
            <img srcset="/logo.png 1x, /missing-2x.png 2x">
            <link rel="stylesheet" href="/site.css">
            <script src="/missing.js"></script>
            <a href="https://example.com/#whatever">external, not checked</a>
            <a href="mailto:x@example.com">mailto, not checked</a>
            <a href="/old-faq/#what-is-freenet">good through alias</a>
            <a href="/old-faq/#gone">BAD through alias</a>
            <a href="/loop-a/#anything">BAD: redirect loop</a>
            <a href="/chain-1/#anything">BAD: chain longer than the hop cap</a>
            <a href="/dangling-alias/#anything">BAD: alias to a page that is not there</a>
            <a href="/offsite-alias/#anything">good: alias leaves the site, not ours to check</a>
            <a href="/file-alias/#page=2">good: alias to a file, which has no ids to check</a>
            <a href="/documented/#really-here">good: refresh in body is not an alias</a>
            <a href="/body-refresh/#what-is-freenet">BAD: body refresh is not an alias to follow</a>
            <a href="/head-refresh-with-id/#own">good: page owns the id, so do not follow</a>
            <a href="/dup-attr/" href="/about/">BAD: a browser honours the first href</a>
            <a href="HTTPS://FREENET.ORG/nope/">BAD: uppercase host is still us</a>
            <a href="https://freenet.org:443/nope/">BAD: default port is still us</a>
            <a href="#TOP">good: #top is case-insensitive</a>
            <a href="/caf%C3%A9/">good: percent-encoded path, raw UTF-8 on disk</a>
            <a href="/caf%C3%A9/#accented">good: fragment through a percent-encoded path</a>
            <a href="/caf%C3%A9/#r%C3%A9sum%C3%A9">good: percent-encoded fragment too</a>
            <a href="/encoded-alias/#accented">good: alias whose refresh URL is encoded</a>
            <a href="/open/#6FzSeAUKcqJrveKyU8RJgGKc5jRB1Z2juvxXtwTA4Em9/">good: /open reads its fragment as data</a>
            <a href="/open#6FzSeAUKcqJrveKyU8RJgGKc5jRB1Z2juvxXtwTA4Em9/">good: same, without the slash</a>
            <a href="/old-open/#6FzSeAUKcqJrveKyU8RJgGKc5jRB1Z2juvxXtwTA4Em9/">good: through an alias of /open</a>
            <a href="/about/#6FzSeAUKcqJrveKyU8RJgGKc5jRB1Z2juvxXtwTA4Em9/">BAD: only /open is exempt</a>
            <a href="/%2e%2e/%2e%2e/etc/hostname">BAD: must not escape the output tree</a>
            <img srcset="data:image/png;base64,iVBORw0KGgo= 1x">
            <img src="https://example.com/a.png">
            <a href="https://sitemap-host.example/nope/">BAD: host taken from sitemap.xml</a>
            """,
        )
        # The build's own hostname comes from here, not just the hardcoded set.
        write(
            "sitemap.xml",
            '<?xml version="1.0"?><urlset><url><loc>https://sitemap-host.example/about/</loc>'
            "</url><url><loc>https://sitemap-host.example/unbuilt/</loc></url></urlset>",
        )
        write("about/index.html", "<p>hi</p>")
        write("open/index.html", "<p>reads location.hash</p>")
        write("old-open/index.html", '<head><meta http-equiv="refresh" content="0; url=/open/"></head>')
        write("old-faq/index.html", '<head><meta http-equiv="refresh" content="0; url=/faq/"></head>')
        write("loop-a/index.html", '<head><meta http-equiv="refresh" content="0; url=/loop-b/"></head>')
        write("loop-b/index.html", '<head><meta http-equiv="refresh" content="0; url=/loop-a/"></head>')
        for hop in range(1, MAX_REDIRECTS + 2):
            write(
                "chain-%d/index.html" % hop,
                '<head><meta http-equiv="refresh" content="0; url=/chain-%d/"></head>' % (hop + 1),
            )
        # The chain ends at a real page that has the id, so only its length can
        # make it fail, and only from its first page.
        write("chain-%d/index.html" % (MAX_REDIRECTS + 2), '<h1 id="anything">the end</h1>')
        write(
            "dangling-alias/index.html",
            '<head><meta http-equiv="refresh" content="0; url=/never-built/"></head>',
        )
        write(
            "offsite-alias/index.html",
            '<head><meta http-equiv="refresh" content="0; url=https://example.com/faq/"></head>',
        )
        write(
            "file-alias/index.html",
            '<head><meta http-equiv="refresh" content="0; url=/paper.pdf"></head>',
        )
        # Nothing links here: an old URL kept alive only for other sites' links
        # has to work too.
        write(
            "unlinked-alias/index.html",
            '<head><meta http-equiv="refresh" content="0; url=/removed-page/"></head>',
        )
        # A page can carry a head refresh and still be the fragment's own home;
        # its ids must be consulted before the redirect is followed.
        write(
            "head-refresh-with-id/index.html",
            '<head><meta http-equiv="refresh" content="30; url=/about/"></head>'
            '<body><h2 id="own">still the right page</h2></body>',
        )
        # Both decode calls need a fixture that only passes when they run: an
        # id that is non-ASCII (not just the path holding it), and an alias
        # whose refresh URL is itself percent-encoded.
        write("café/index.html", '<h2 id="accented">café</h2><h3 id="résumé">r</h3>')
        write(
            "encoded-alias/index.html",
            '<head><meta http-equiv="refresh" content="0; url=/caf%C3%A9/"></head>',
        )
        # A real page that merely *documents* a meta refresh must not be
        # mistaken for an alias stub.
        write(
            "documented/index.html",
            "<head><title>t</title></head><body><h2 id=really-here>x</h2>"
            "<pre>&lt;meta http-equiv=\"refresh\" content=\"0; url=/faq/\"&gt;</pre></body>",
        )
        # A refresh tag outside <head> does not make the page an alias, so a
        # fragment must be found on the page itself, not on the refresh target.
        write(
            "body-refresh/index.html",
            '<head><title>t</title></head><body><meta http-equiv="refresh" '
            'content="0; url=/faq/"><p>real content</p></body>',
        )
        write("paper.pdf", "%PDF-1.4")
        write("logo.png", "PNG")
        write("site.css", "body{}")
        write("assets/keep.txt", "not an index")

        _total, broken = check(root)
        found = sorted(reference for _src, reference, _reason in broken)
        expected = sorted(
            [
                "#deleted-section",
                "/nope/",
                "/missing.pdf",
                "/assets/",
                "/missing.png",
                "/missing-2x.png",
                "/missing.js",
                "/old-faq/#gone",
                "/loop-a/#anything",
                "/chain-1/#anything",
                "/dangling-alias/#anything",
                "/body-refresh/#what-is-freenet",
                "/dup-attr/",
                "/about/#6FzSeAUKcqJrveKyU8RJgGKc5jRB1Z2juvxXtwTA4Em9/",
                "HTTPS://FREENET.ORG/nope/",
                "https://freenet.org:443/nope/",
                "/%2e%2e/%2e%2e/etc/hostname",
                "https://sitemap-host.example/nope/",
                "https://sitemap-host.example/unbuilt/",
                # The alias pages themselves, named by where they redirect to.
                "/removed-page/",
                "/never-built/",
                "/loop-a/",
                "/loop-b/",
                "/chain-2/",
            ]
        )
        if found != expected:
            print("self-test FAILED", file=sys.stderr)
            print("  missing: %s" % sorted(set(expected) - set(found)), file=sys.stderr)
            print("  unexpected: %s" % sorted(set(found) - set(expected)), file=sys.stderr)
            return 1

        # report() owns the "nothing was built" guard, so exercise it here too:
        # check() alone cannot tell an empty tree from a clean one.
        empty = tempfile.mkdtemp(prefix="check-links-selftest-empty-")
        try:
            with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(
                io.StringIO()
            ):
                empty_status = report(empty)
            if empty_status != 2:
                print("self-test FAILED: empty output tree did not exit 2", file=sys.stderr)
                return 1
        finally:
            shutil.rmtree(empty, ignore_errors=True)

        # The copy published on Freenet, served under a base path.
        base = "/v1/contract/web/KEY"
        root = os.path.join(root, "freenet-copy")
        write(
            "freenet-copy/index.html",
            """
            <a href="BASE">good: the front page</a>
            <a href="BASE/about/#team">good page and fragment</a>
            <a href="about/">good relative link</a>
            <a href="https://freenet.org/ghostkey/">good: another site, seen from here</a>
            <a href="BASE/about/#gone">BAD fragment</a>
            <img src="BASE/slides/missing.svg?v=3">
            <a href="/about/">BAD: belongs to the node, not to the copy</a>
            <a href="BASE-2/about/">BAD: another contract</a>
            <img src="https://img.example/bad.png">
            <img srcset="BASE/logo.png 1x, //img.example/bad-2x.png 2x">
            <iframe src="https://video.example/bad"></iframe>
            <script src="HTTPS://js.example/bad.js"></script>
            <script src="https://freenet.org/bad.js"></script>
            <link rel="preload Stylesheet" href="https://css.example/bad.css">
            <link rel="canonical" href="https://freenet.org/">
            <link rel="alternate" href="https://freenet.org/feed.xml">
            <img src="data:image/png;base64,iVBORw0KGgo=">
            """.replace("BASE", base),
        )
        write("freenet-copy/logo.png", "PNG")
        write("freenet-copy/about/index.html", '<h2 id="team">Team</h2>')
        refresh = '<head><meta http-equiv="refresh" content="0; url=%s"></head>'
        write("freenet-copy/alias/index.html", refresh % (base + "/about/"))
        write("freenet-copy/lost-alias/index.html", refresh % "/about/?lost")
        write(
            "freenet-copy/sitemap.xml",
            "<urlset><url><loc>BASE/about/</loc></url>"
            "<url><loc>BASE/ghostkey/</loc></url><url><loc>/faq/</loc></url>"
            "<url><loc>https://freenet.org/</loc></url></urlset>".replace("BASE", base),
        )
        copy_found = sorted((ref, reason) for _src, ref, reason in check(root, base)[1])
        copy_expected = sorted(
            [
                (base + "/about/#gone", "no #gone on the target page"),
                (base + "/slides/missing.svg?v=3", "target does not exist"),
                ("/about/", OUTSIDE_BASE),
                (base + "-2/about/", OUTSIDE_BASE),
                ("/about/?lost", OUTSIDE_BASE),
                (base + "/ghostkey/", "not a page of this site"),
                ("/faq/", "not a page of this site"),
                ("https://freenet.org/", "not a page of this site"),
                ("https://img.example/bad.png", BLOCKED_BY_PEER),
                ("//img.example/bad-2x.png", BLOCKED_BY_PEER),
                ("https://video.example/bad", BLOCKED_BY_PEER),
                ("HTTPS://js.example/bad.js", BLOCKED_BY_PEER),
                ("https://freenet.org/bad.js", BLOCKED_BY_PEER),
                ("https://css.example/bad.css", BLOCKED_BY_PEER),
            ]
        )
        if copy_found != copy_expected:
            print("self-test FAILED for the Freenet copy", file=sys.stderr)
            print("  found:    %s" % copy_found, file=sys.stderr)
            print("  expected: %s" % copy_expected, file=sys.stderr)
            return 1

        print(
            "self-test passed (%d expected failures detected)"
            % (len(expected) + len(copy_expected))
        )
        return 0
    finally:
        shutil.rmtree(scratch, ignore_errors=True)


def main(argv):
    if "--self-test" in argv:
        return self_test()
    root = argv[1] if len(argv) > 1 else "hugo-site/public"
    if not os.path.isdir(root):
        print("No such directory: %s (build the site first)" % root, file=sys.stderr)
        return 2
    base = argv[2].rstrip("/") if len(argv) > 2 else ""
    if len(argv) > 2 and not base.startswith("/"):
        print("The base path must start with / and name a directory: %s" % argv[2], file=sys.stderr)
        return 2
    return report(root, base)


if __name__ == "__main__":
    sys.exit(main(sys.argv))
