---
title: "How Freenet Compares"
date: 2026-12-23
draft: false
type: "page"
description:
  "Why Freenet and not Nostr, Bluesky, Matrix, Holochain, IPFS, Ethereum, Veilid, Pear, Tor or
  Hyphanet? A short, honest answer for each."
aliases:
  - /compare/
---

Freenet is one peer-to-peer network that runs many apps. You install it once and open apps in your
browser. The apps and their shared data live on the peers of everyone taking part, so app makers
don't have to run a server. Each piece of shared data is controlled by a
[contract](/build/manual/components/contracts/), a small program that decides which changes are
valid and how to merge changes made at the same time. Your keys stay on your own device; shared data
is public unless the app encrypts it.

Many projects share some of these goals. Here is why you might pick Freenet over each of them, and
when you shouldn't.

[Nostr](#nostr) · [Bluesky](#at-protocol) · [Matrix and Mastodon](#federated) ·
[Holochain](#holochain) · [IPFS](#ipfs) · [Ethereum](#blockchains) · [Veilid](#veilid) ·
[Pear](#pear) · [Tor and I2P](#tor-and-i2p) · [Hyphanet](#hyphanet) ·
[When Freenet is the wrong choice](#when-not-freenet)

## Nostr {#nostr}

[Nostr](https://github.com/nostr-protocol/nostr) users sign their posts with their own keys and send
them to relays, which are servers that anyone can run. No single relay can silence you, but somebody
has to run and pay for each one, each sets its own rules, and your readers' apps have to work out
which ones you use. Freenet has no relays to choose: the network finds and hosts data by its
address. Some relays also enforce rules, such as who belongs to a group, but that depends on the
relay. A Freenet contract's rules travel with the data, so every peer that holds it checks them.

**Choose Nostr if** you want a social network with an established community and nothing to install.

## Bluesky and the AT Protocol {#at-protocol}

The [AT Protocol](https://atproto.com/), which Bluesky is built on, lets you move your account and
posts from one host to another. It still runs on servers: hosts store your data, and larger services
gather everyone's data to build feeds and search. You can change operators, but you can't do without
them. Freenet stores and syncs data on its users' computers, so there is no hosting operator to
change, though it has no built-in equivalent of those network-wide feeds and search.

**Choose the AT Protocol if** you are building a large public social app that needs network-wide
search, counts and feeds today.

## Matrix and Mastodon {#federated}

[Matrix](https://matrix.org/) and [Mastodon](https://joinmastodon.org/) are federated: many
independent servers talk to each other. That is a real improvement on a single company, but your
account lives on one server, and its administrator can suspend it or shut the server down. On
Freenet your identity is a key you hold, and no server holds your account. A new peer uses a public
gateway only to find its way into the network.

**Choose Matrix or Mastodon if** you want mature apps, or your organization wants to run and
moderate its own server.

## Holochain {#holochain}

[Holochain](https://www.holochain.org/) is one of the closest projects to Freenet: it is
peer-to-peer, has no global ledger, and has peers check data against each app's rules. The main
difference is who keeps an app alive. Each Holochain app forms its own separate network, hosted by
the people who use that app, so a new or small app usually has few computers behind it. All Freenet
apps share one network, so even a new app, while in use, can be hosted by peers whose owners have
never heard of it. Freenet also delivers the app itself over the network, so opening one is like
visiting a web page.

**Choose Holochain if** you want each community to run its own self-contained network, with a signed
history of what each member did.

## IPFS {#ipfs}

[IPFS](https://ipfs.tech/) finds files by a hash of their contents, which suits data that never
changes. Its naming system, IPNS, can point a fixed name at a new version, but the holder of one key
decides what that version is. Anything many people edit at once, such as a chat room, needs another
system on top. On Freenet, changing data is the starting point: many people can update the same
contract, subscribers see changes as they happen, and the contract merges them.

**Choose IPFS if** you are distributing files or datasets and can arrange for someone to keep them
pinned.

## Ethereum and other blockchains {#blockchains}

[Ethereum](https://ethereum.org/) puts every transaction into a single global order. Money needs
that, because it stops the same coin being spent twice, but it makes every write slower and charges
a fee for it. A chat message or a document edit doesn't need the whole world to agree on its order.
Freenet only needs the copies of each contract to end up the same, so there is no block to wait for,
no fee, and no token.

**Choose a blockchain if** you need to transfer scarce assets or have everyone agree on what
happened first. Freenet does not provide that by itself.

## Veilid {#veilid}

[Veilid](https://veilid.com/) is a peer-to-peer framework that developers build into their apps,
with private routing to hide users' IP addresses. Its shared storage uses a fixed set of rules: each
slot in a record has one designated writer, and the newest version wins. Freenet lets each app
supply its own rules for who may write and how changes combine, and it hosts whole apps that you
open in a browser.

**Choose Veilid if** hiding who is talking to whom matters most, or you are building a private
messenger for phones.

## Pear {#pear}

[Pear](https://pears.com/), built on Hypercore, connects users' devices directly and distributes
apps from peer to peer. To keep data reachable when its users are offline, someone has to arrange an
always-on helper, such as a "blind peer" that stores the data without being able to read it. Freenet
copies data to other peers automatically while people are using it, so you can usually catch up on a
conversation even when everyone else in it is offline.

**Choose Pear if** devices should talk directly to each other, as in video calls or large file
transfers.

## Tor and I2P {#tor-and-i2p}

[Tor](https://www.torproject.org/) and [I2P](https://i2p.net/) solve a different problem. They hide
who is talking to whom, but the site at the other end usually still runs on somebody's server, and
if that server goes, so does the site. Freenet removes the server, but it does not promise to hide
you.

**Choose Tor or I2P if** you need anonymity. Freenet [is not an anonymity
system](/about/faq/#does-freenet-provide-anonymity-like-tor-or-i2p) and should not be used as one.

## Hyphanet, the original Freenet {#hyphanet}

[Hyphanet](https://www.hyphanet.org/) is the software that was called Freenet until 2023, and Ian
Clarke started both. It is built for publishing and communicating anonymously, through static sites,
file sharing and forums. Today's Freenet is a new design that puts live, interactive web apps first,
and it gave up built-in anonymity along the way. The FAQ covers [the
differences](/about/faq/#how-do-the-previous-and-current-versions-of-freenet-differ) in more detail.

**Choose Hyphanet if** you want to publish, read or talk anonymously, or to connect only through
people you know.

## When Freenet is the wrong choice {#when-not-freenet}

- **You need anonymity.** Use Tor, I2P or Hyphanet.
- **You need one agreed order of events**, as with money. Use a blockchain or a conventional
  database.
- **You need guaranteed storage.** Peers drop data that nobody is using, so keep your own copy of
  anything you can't lose.
- **You need a phone app.** Freenet runs on Windows, macOS and Linux, and has no mobile app yet.
- **You need something proven at large scale.** Freenet works today, but its network is still small.

The [whitepaper](/whitepaper/) explains the design and its open problems in full. If we have
described a project unfairly, or it has changed, please [tell
us](https://github.com/freenet/web/issues).
