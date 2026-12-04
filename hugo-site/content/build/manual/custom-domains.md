---
title: "Use Your Own Domain"
date: 2026-12-02
draft: false
weight: 0
---

You can serve a Freenet web app from your own domain, for example `https://www.example.com/`. There
is no server to run and no account to create. HTTPS certificates are issued automatically. The
site's data and logic stay on Freenet; your domain only points visitors at it.

You set this up with two DNS records: one that sends visitors to the public Freenet web proxy, and
one that says which web app to show.

---

## Before You Start

You need a published web container and its contract key. If you have not published one yet, follow
[Publish a Static Website](/build/manual/publish-a-website/). `fdev website list` shows the
contract key for each of your sites.

In the examples below, `web.freenet.org` is the hostname of the public Freenet web proxy, and
`<key>` stands for your contract key. The proxy's older name, `try.freenet.org`, also works as a
target.

---

## Subdomain (www.example.com)

Add these two records at your DNS provider:

| Name           | Type  | Value              |
| -------------- | ----- | ------------------ |
| `www`          | CNAME | `web.freenet.org.` |
| `_freenet.www` | TXT   | `contract=<key>`   |

As a zone file:

```
www.example.com.            IN CNAME  web.freenet.org.
_freenet.www.example.com.   IN TXT    "contract=3ZZ98ojKWUJsixNyJsgRwkBZhLxN4CV2Z5AT8dVWJh48"
```

Many DNS providers add your domain to the name automatically, so you enter `www` and `_freenet.www`,
not the full names. If yours does not, enter the full names.

Then go to [Verify and Activate](#verify-and-activate).

---

## Root Domain (example.com)

A standard CNAME record is not allowed at the root of a domain, so you need one of these.

**Option 1: an alias record.** Some DNS providers let you point the root at a hostname with an
ALIAS, ANAME, or "flattened" CNAME record. Cloudflare (CNAME flattening) and DNSimple (ALIAS) both
do. Create that record at the root with the target `web.freenet.org`, and add the TXT record:

| Name       | Type                              | Value             |
| ---------- | --------------------------------- | ----------------- |
| `@`        | ALIAS / ANAME / CNAME (flattened) | `web.freenet.org` |
| `_freenet` | TXT                               | `contract=<key>`  |

Amazon Route 53 alias records can only point at AWS resources, so they cannot be used for this.

**Option 2: use `www` and redirect the root.** Set up the `www` subdomain as above. Then use your
registrar's URL forwarding (sometimes called "domain forwarding" or "redirect") to send
`example.com` to `https://www.example.com/`.

**Option 3: A and AAAA records (discouraged).** Run `dig +short web.freenet.org A` and
`dig +short web.freenet.org AAAA`, and create matching records at the root. If the public proxy's
addresses ever change, your site stops working until you update them, so use this only if the other
options are unavailable.

---

## The TXT Record

The TXT record tells a Freenet web proxy which web app belongs to a hostname.

- Name: `_freenet.<hostname>`, for example `_freenet.www.example.com`.
- Value: `contract=<key>`, where `<key>` is the contract key of your web container.
- One contract per hostname. If the records at that name name more than one distinct contract, the
  mapping is rejected as ambiguous.
- Other TXT records at the same name are ignored, as are other `key=value` entries in the same
  record.

This is an open convention. Any Freenet web proxy can implement it, so the same records work with a
proxy other than the public one, as long as your hostname also points at that proxy. The full
specification, for anyone building a server or tool that reads these records, is
[Custom Domain DNS Convention](/build/manual/architecture/custom-domain-dns/).

---

## Verify and Activate

Open the verification page on the public proxy:

**<https://web.freenet.org/v1/hosted/domains>**

Enter your domain. The page shows each check: whether the hostname is valid, whether the TXT record
was found and which contract it names, which addresses the domain resolves to, and whether those
addresses point at the proxy. When every check passes, press **Activate**. This provisions the HTTPS
certificate, which usually takes a few seconds and can take up to a minute; the page retries by
itself. Your site is then live at your domain. If a check fails, the page shows the exact record to
add.

You can check the same things by hand:

```bash
dig +short TXT _freenet.www.example.com
dig +short www.example.com
dig +short web.freenet.org
```

The TXT answer should show `"contract=<key>"`. The second command should print `web.freenet.org.`
followed by addresses that also appear in the third command's output.

---

## Updating Your Site

To publish new content, update the site as usual:

```bash
fdev website update ./my-site/ --key my-blog
```

The contract and the DNS records stay the same, and visitors get the new version.

To point the domain at a different contract, edit the TXT record. The change takes effect after the
old answer expires from caches. The proxy caches DNS answers for the record's TTL, limited to
between 30 seconds and 1 hour. If you plan to switch contracts, lower the TTL a while beforehand.

---

## Privacy and Trust

- Your domain is its own browser origin. A visitor's in-browser Freenet identity on your domain is
  separate from their identity on the public proxy (`web.freenet.org` or `try.freenet.org`).
  Visiting one does not sign them in to the other.
- Whoever controls the domain's DNS controls what visitors get, as with any website. If you change
  the TXT record, visitors see the new app. Protect your DNS account accordingly.
- A custom domain serves only the one app named in its TXT record. It cannot be used to open other
  apps.

An app on a custom domain cannot use these paths, which the proxy keeps for itself:

- `/v1/contract/command` and `/v2/contract/command`
- `/permission/...`
- `/v1/version` and `/v2/version`
- `/v1/hosted/export`, `/v1/hosted/migrate/mint` and `/v1/hosted/migrate/pull`, and the same paths
  under `/v2/`
- `/freenet-notify-sw.js`

---

## Troubleshooting

**"TXT record not found" on the verification page.** Check the record name: it must be `_freenet.`
followed by the full hostname. Some providers append your domain automatically, so entering the full
name creates `_freenet.www.example.com.example.com`. Compare with the `dig` output above. For
`www.example.com` the name is `_freenet.www`, not `_freenet`, and not `www` itself. New records can
take a few minutes to propagate. The verification page always checks afresh, but the site itself can
keep a failed answer for about a minute after you fix a record.

**The domain does not point at the proxy.** The CNAME or alias record is missing or wrong. If your
DNS provider also runs a CDN or proxy in front of your domain (for example Cloudflare's orange
cloud), turn it off for this record so it is "DNS only". Otherwise the domain resolves to the CDN's
addresses, not the proxy's. A CNAME cannot sit next to other records on the same name, so delete any
existing A, AAAA or CNAME records for that name before adding it.

**The certificate is not issued.** Check these:

- Every check on the verification page must pass first; the proxy refuses certificates for a domain
  it cannot verify.
- DNS has not finished propagating. Wait a few minutes and press Activate again.
- If your domain has CAA records, one must allow `letsencrypt.org`. Having no CAA records is fine.
- Let's Encrypt limits how many certificates it issues for a domain in a given period. If you have
  requested many for the same domain recently, wait and try again later.
- The proxy itself approves only a limited number of new domains per hour. If many domains were
  added recently, activation can fail for a while; try again an hour later.

**The browser shows "not set up for Freenet".** The proxy received the request but does not have a
valid mapping for the hostname. Run the verification page again and fix whichever check fails.

**The app loads but shows an old version.** If you updated the site, reload the page. If you changed
the TXT record, the old mapping stays cached until its TTL runs out (up to 1 hour).
