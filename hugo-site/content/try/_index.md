---
title: "Try Freenet in your browser"
description: "Open any public Freenet site in your browser, with no install. Chat on River, explore Atlas, or point your own domain at a Freenet site."
date: 2026-07-07
draft: false
---

Freenet sites normally open through a peer running on your own computer. If you don't have one yet,
**web.freenet.org** lets you open them in any browser, using a peer we run. It works for any public
Freenet site, with no account and no download.

## Start with a conversation

River is group chat that runs on Freenet. This button takes you to the live Freenet Official room,
where the project's developers and users talk.

Your keys are stored encrypted on our peer. [What that means](#our-peer)

{{< river-invite-button room="Freenet Official" base="https://web.freenet.org/v1/contract/web/raAqMhMG7KUpXBU2SxgCQ3Vh4PYjttxdSWd9ftV7RLv/" hosted="true" >}}

## Explore other sites

- **[Atlas](https://atlas.freenet.org/)**: search and browse what's on Freenet. Start here to find
  more sites.
- **[Delta](https://web.freenet.org/v1/contract/web/EqJ5YpEEV3XLqEvKWLQHFhGAac2qXzSUoE6k2zbdnXBr/)**:
  create and publish your own site.

**Have a site's key?** Open it at `web.freenet.org/v1/contract/web/<key>/`.

## These addresses are ordinary domains

atlas.freenet.org is an ordinary domain name pointed at a site on Freenet. You can do the same with
a domain you own: two DNS records, no server to run.
[Use your own domain](/build/manual/custom-domains/)

{{< alert type="warning" id="our-peer" >}} **You're using our peer, not your own.** Everything else
here is the real thing: the real apps, on the real Freenet network. The one difference is that the
peer talking to the network is one we host, so your keys live with us. They're encrypted with your
access key, so while you're not using it even we can't read them.
[Install your own peer](/quickstart/) anytime and export your data to it in one click.
{{< /alert >}}

## Ready to run your own peer?

What you do here really happens on Freenet, so the only piece you're borrowing is the peer itself.
Running your own takes a few seconds and closes that gap: your keys stay on your hardware, and your
computer joins the network instead of leaning on ours. Your private data moves across from our peer
in a single click.

[Install Freenet →](/quickstart/)
