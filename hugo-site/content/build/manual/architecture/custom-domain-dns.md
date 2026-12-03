---
title: "Custom Domain DNS Convention"
date: 2026-12-03
draft: false
weight: 4
---

This page specifies how a domain is mapped to a Freenet web app through DNS. A domain owner
publishes the records described here, and any server that implements this convention can serve the
app at that domain. The public Freenet web proxy implements it; so can anyone else who runs a
Freenet node with a web front end.

If you only want to put your site on your own domain, the step-by-step guide is
[Use Your Own Domain](/build/manual/custom-domains/). This page is for people building servers,
gateways or tools that read or write these records.

The key words "MUST", "MUST NOT", "SHOULD" and "MAY" are used as described in
[RFC 2119](https://www.rfc-editor.org/rfc/rfc2119).

**Version:** 1 (December 2026). Later versions will only add keys; a record valid under version 1
stays valid.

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

The two records are independent. The address record says where the domain is served; the TXT record
says what is served there.

---

## The TXT Record

### Name

The record MUST be named `_freenet.` followed by the full hostname being mapped. For
`www.example.com` that is `_freenet.www.example.com`; for the apex `example.com` it is
`_freenet.example.com`. Each hostname is mapped on its own: a record for `example.com` does not map
`www.example.com`, and there are no wildcard mappings.

### Parsing

A server MUST read the record as follows:

1. Collect every TXT record at the name.
2. In each record, join its character-strings with nothing between them. (DNS splits a record longer
   than 255 bytes into several strings.)
3. Split the result on ASCII whitespace into tokens. Each token of the form `key=value` is a
   key-value pair; split it at the first `=`.
4. Compare keys case-insensitively. Ignore unknown keys, and ignore records with no `contract` key,
   so the name can carry other TXT data.

### The `contract` key

- The value MUST be the base58 encoding (Bitcoin alphabet) of a 32-byte contract instance id. A
  server MUST reject a value that does not decode to exactly 32 bytes. A server SHOULD reject a
  value longer than 44 characters before decoding it, since no 32-byte value is longer.
- Across all records at the name, exactly one distinct contract id MUST appear. The same id in
  several records is allowed. If two different ids appear, the mapping is ambiguous and the server
  MUST NOT serve either.

### Other keys

No other keys are defined in version 1. A server MUST ignore keys it does not know, so that later
versions can add keys without breaking existing servers.

---

## Pointing at the Server

A server MUST serve a hostname only if the hostname resolves (A or AAAA, following CNAMEs) to at
least one address that one of the server's own target hostnames also resolves to.

This check works the same way for a CNAME, an apex alias or copied A/AAAA records, so domain owners
never need to know the server's addresses. It also stops anyone from mapping a domain to a server it
is not pointed at: the TXT record alone is not enough.

The public Freenet web proxy's target hostnames are `web.freenet.org` (the one to use) and
`try.freenet.org` (its older name).

---

## Hostnames

A server SHOULD normalize and check a hostname before any DNS lookup:

- Lowercase it, and remove a trailing dot and a `:443` or `:80` port.
- Accept only letters, digits and hyphens, in labels of 1 to 63 characters that do not start or end
  with a hyphen, with at least two labels.
- Accept at most 244 characters, so that `_freenet.<hostname>` fits in 253.
- Refuse IP addresses, `localhost` and names under `.localhost`, and the server's own hostnames.

---

## Caching

DNS answers change, so a server caches mappings and refreshes them. The values below are the ones
the reference implementation uses; other servers MAY choose differently, but SHOULD respect the
records' TTLs.

- A verified mapping is cached for the smallest TTL among the TXT record, the hostname's addresses
  and the target's addresses, clamped to between 30 seconds and 1 hour.
- A definite failure (no TXT record, an invalid or ambiguous one, no addresses, or addresses that
  are not the server's) is cached for 60 seconds.
- A transient failure (a timeout, SERVFAIL, or a target that did not resolve) is cached for 15
  seconds.
- When a verified mapping expires and refreshing it fails transiently, the old mapping is still
  served for up to 1 hour past its expiry. A definite failure ends it at once.

For domain owners this means a change to the TXT record takes effect within the record's TTL, and at
most an hour later. Lowering the TTL before switching contracts makes the switch faster.

---

## Serving

A server that maps a hostname to a contract:

- MUST serve that contract's web content at the hostname's paths, so `https://www.example.com/about`
  is the contract's `/about`.
- MUST NOT serve any other contract's web content at that hostname. Each custom domain is its own
  browser origin, so an app at that origin can read whatever the browser stores for it; letting
  another app run there would expose that data.
- SHOULD obtain HTTPS certificates only for hostnames that pass the checks above, and SHOULD limit
  how many new hostnames it accepts per hour, so the convention cannot be used to make it request
  certificates for arbitrary names.

The reference implementation keeps a few paths for itself on every custom domain (the WebSocket API,
permission prompts, version and data-export endpoints, and the notification service worker), and
redirects a followed link to another contract to the same path on the server's public hostname.
Those are implementation choices, not part of the convention. The list is in the operator
documentation linked below.

---

## Security Considerations

- **The domain owner controls the origin.** Whoever controls a domain's DNS decides which app is
  served there, and can repoint the domain at any time, as with any website. Visitors trust the
  domain owner. Nothing they hold on one domain is available on another domain or on the server's
  public hostname.
- **The TXT record is not authentication.** It only names an app. The address check is what ties a
  domain to a server, and the contract's own signature is what makes its content authentic.
- **DNS spoofing.** A server that resolves through an untrusted network could be fed a false
  mapping. Servers SHOULD use a trusted resolver; DNSSEC validation is recommended where available.

---

## Reference Implementation

- Source:
  [`crates/core/src/server/custom_domains.rs`](https://github.com/freenet/freenet-core/blob/main/crates/core/src/server/custom_domains.rs)
  in freenet-core.
- Operator documentation, including the node and reverse-proxy configuration:
  [`docs/custom-domains.md`](https://github.com/freenet/freenet-core/blob/main/docs/custom-domains.md).
- Domain owners can check a domain's records with the public proxy's verification page at
  <https://web.freenet.org/v1/hosted/domains>.
