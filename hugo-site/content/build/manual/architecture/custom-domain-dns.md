---
title: "Custom Domain DNS Convention"
date: 2026-12-03
draft: false
weight: 4
---

This page specifies how a domain is mapped to a Freenet web app through DNS. A domain owner
publishes the records described here, and any server that implements this convention can serve the
app at that domain. The public Freenet web proxy implements it, and so can anyone else who runs a
Freenet node with a web front end.

If you only want to put your site on your own domain, the step-by-step guide is
[Use Your Own Domain](/build/manual/custom-domains/). This page is for people building servers,
gateways or tools that read or write these records.

The key words "MUST", "MUST NOT", "SHOULD" and "MAY" are used as described in
[RFC 2119](https://www.rfc-editor.org/rfc/rfc2119). Where this page describes what the reference
implementation does beyond those requirements, it says so.

**Version:** 1 (December 2026). Servers ignore keys they do not know, so later versions can add keys
without breaking version 1 records.

---

## Records

A domain is mapped by two DNS records:

```text
www.example.com.            CNAME  web.freenet.org.
_freenet.www.example.com.   TXT    "contract=3ZZ98ojKWUJsixNyJsgRwkBZhLxN4CV2Z5AT8dVWJh48"
```

- The **address record** makes the hostname resolve to the server. It is usually a CNAME to one of
  the server's published hostnames. At a zone apex, where a CNAME is not allowed, it can be an
  ALIAS, ANAME or flattened CNAME, or A/AAAA records copied from the server's hostname.
- The **TXT record** names the web app: the contract instance id of a web-container contract.

The two records are independent. The address record says where the domain is served, and the TXT
record says what is served there.

---

## The TXT Record

### Name

The record is named `_freenet.` followed by the full hostname being mapped. For `www.example.com`
that is `_freenet.www.example.com`, and for the apex `example.com` it is `_freenet.example.com`.

A server looks the record up separately for each hostname. The convention has no wildcard syntax of
its own, but ordinary DNS wildcards still apply: if `*.example.com` has address records and
`_freenet.*.example.com` has a TXT record, every name under `example.com` resolves to a mapping. A
CNAME at the `_freenet` name is followed like any other DNS lookup.

### Parsing

A server MUST read the record as follows:

1. Collect every TXT record in the answer. No TXT records at all means the hostname is not mapped.
2. In each record, join its character-strings with nothing between them. (DNS splits a record longer
   than 255 bytes into several strings.)
3. Split the result on ASCII whitespace (space, tab, line feed, form feed, carriage return) into
   tokens. Skip a token that has no `=`. Otherwise split it at the first `=` into a key and a value.
4. Compare keys case-insensitively. Values are case-sensitive, and quote characters are not special:
   `contract="abc"` has the value `"abc"`, quotes included.
5. Ignore unknown keys, and ignore records with no `contract` key, so the name can carry other TXT
   data.

### The `contract` key

- The value MUST be the base58 encoding (Bitcoin alphabet) of a 32-byte contract instance id, in
  canonical form: decoding it and encoding the result again gives the same string. Since no 32-byte
  value encodes to more than 44 characters, a server SHOULD reject a longer value before decoding
  it.
- If any `contract` value at the name is invalid, the whole mapping is invalid, even if another
  token or record holds a valid id.
- Across all records at the name, exactly one distinct contract id MUST appear. The same id in
  several records is allowed. If two different ids appear, the mapping is ambiguous and the server
  MUST NOT serve either.

---

## Pointing at the Server

A server MUST serve a hostname only if the hostname resolves (A or AAAA, following CNAMEs) to at
least one address that also belongs to the addresses of the server's own target hostnames, taken
together.

This check works the same way for a CNAME, an apex alias or copied A/AAAA records, so domain owners
never need to know the server's addresses. It also stops anyone from mapping a domain to a server it
is not pointed at: the TXT record alone is not enough.

The public Freenet web proxy's target hostnames are `web.freenet.org` (the one to use) and
`try.freenet.org` (its older name).

---

## Hostnames

A server SHOULD normalize and check a hostname before any DNS lookup. The reference implementation:

- trims surrounding whitespace and lowercases, removes a `:443` or `:80` port and refuses any other
  port, then removes a trailing dot;
- accepts only ASCII letters, digits and hyphens, so internationalized names must already be in
  punycode (`xn--...`), in labels of 1 to 63 characters that do not start or end with a hyphen, with
  at least two labels;
- accepts at most 244 characters, so that `_freenet.<hostname>` fits in 253;
- refuses IP addresses (including names whose last label is all digits), `localhost` and names under
  `.localhost`, and the server's own hostnames.

---

## Failures and Caching

A lookup ends in one of three ways:

- **Verified:** the TXT record names exactly one valid contract and the address check passes.
- **Definite failure:** no TXT record, an invalid or ambiguous one, no address records (NXDOMAIN or
  no data), or addresses that are not the server's.
- **Transient failure:** any other DNS error (timeout, SERVFAIL, REFUSED, a network error), or one
  of the server's own targets failing to resolve before any address matched.

A definite failure takes precedence over a transient one: a missing TXT record is a definite failure
even if the address lookup timed out.

Servers cache results and SHOULD respect the records' TTLs. The reference implementation:

- caches a verified mapping for the smallest TTL of any record in the TXT, hostname and target
  answers (CNAMEs included), clamped to between 30 seconds and 1 hour. When some targets failed to
  resolve, the target addresses, and so the mapping, are cached for only 15 seconds;
- caches a definite failure for 60 seconds and a transient failure for 15 seconds;
- when a verified mapping expires and refreshing it fails transiently, keeps serving the old mapping
  for up to 1 hour past its expiry, retrying every 15 seconds. A definite failure ends it at once;
- limits each DNS query to 3 seconds and a whole lookup to 5 seconds.

For domain owners this means a change to the TXT record takes effect within the record's TTL, and at
most an hour later. Lowering the TTL before switching contracts makes the switch faster.

---

## Serving

A server that maps a hostname to a contract:

- MUST serve that contract's web content at the hostname's paths, so `https://www.example.com/about`
  is the contract's `/about`, except for paths the server reserves for its own endpoints.
- MUST NOT serve any other contract's web content at that hostname. Each custom domain is its own
  browser origin, so an app at that origin can read whatever the browser stores for it, and letting
  another app run there would expose that data.
- SHOULD keep anything a visitor holds in the browser (for example an identity key) separate per
  origin. The reference implementation enables custom domains only in hosted mode, where each
  browser origin has its own identity.
- SHOULD obtain HTTPS certificates only for hostnames that pass the checks above, and SHOULD limit
  how many new hostnames it accepts per hour, so the convention cannot be used to make it request
  certificates for arbitrary names.

The reference implementation reserves these paths on every custom domain: `/v1/contract/command` and
`/v2/contract/command` (the WebSocket API), `/permission/*`, `/v1/version` and `/v2/version`,
`/v1/hosted/export`, `/v1/hosted/migrate/mint` and `/v1/hosted/migrate/pull` (and their `/v2/`
forms), and `/freenet-notify-sw.js`. It redirects a followed link to another contract to the same
path on the server's public hostname. It accepts at most 30 never-before-approved hostnames per hour
for certificates, at most 5 of them backed by wildcard DNS, and always re-approves a hostname it
approved before unless DNS definitely rejects it.

---

## Security Considerations

- **The domain owner controls the origin.** Whoever controls a domain's DNS decides which app is
  served there, and can repoint the domain at any time, as with any website. Visitors trust the
  domain owner. Nothing they hold on one domain is available on another domain or on the server's
  public hostname.
- **The TXT record is not authentication.** It only names an app. The address check is what ties a
  domain to a server, and the contract's own signature is what makes its content authentic.
- **DNS spoofing.** A server that resolves through an untrusted network could be fed a false
  mapping. Servers SHOULD use a trusted resolver. The reference implementation uses the system
  resolver and does not validate DNSSEC.

---

## Reference Implementation

- Source:
  [`crates/core/src/server/custom_domains.rs`](https://github.com/freenet/freenet-core/blob/main/crates/core/src/server/custom_domains.rs)
  in freenet-core.
- Operator documentation, including the node and reverse-proxy configuration:
  [`docs/custom-domains.md`](https://github.com/freenet/freenet-core/blob/main/docs/custom-domains.md).
- Domain owners can check a domain's records with the public proxy's verification page at
  <https://web.freenet.org/v1/hosted/domains>.
