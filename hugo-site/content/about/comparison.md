---
title: "How Freenet Compares"
date: 2026-12-23
draft: false
type: "page"
description:
  "How Freenet's design differs from federated systems, the AT Protocol, Nostr, IPFS, Holochain,
  Veilid, Pear, blockchains, Tor, I2P and Hyphanet."
aliases:
  - /compare/
---

An application server does several distinct jobs. It keeps data available while its author is
offline, checks that changes are legitimate, and reconciles changes made concurrently by different
people. Whoever operates the server also gains the power to moderate, surveil and remove its users.

Most decentralized systems either divide servers among more operators or replace only some of these
jobs. Freenet distributes the jobs themselves across a single peer-to-peer network. Each application
defines its validity and merge rules in a WebAssembly
[contract](/build/manual/components/contracts/), and every peer that hosts the application's state
executes those rules. The network handles storage, routing and synchronization for all applications.

[Mastodon and Matrix](#federated) · [AT Protocol](#at-protocol) · [Nostr](#nostr) ·
[IPFS](#ipfs) · [Holochain](#holochain) · [Veilid](#veilid) · [Pear](#pear) ·
[Blockchains](#blockchains) · [Tor and I2P](#tor-and-i2p) · [Hyphanet](#hyphanet) ·
[Limitations](#limitations)

## Mastodon and Matrix {#federated}

Federated systems divide users among independently operated servers. This removes the single central
operator but keeps the relationship between operator and user: an account belongs to one server,
whose administrator can suspend it, block other servers, or shut the server down. On Freenet an
identity is typically a cryptographic key held by the user. Moderation is a rule in an application's
contract, so the owner of a chat room can remove a member from that room but has no authority over
the infrastructure they share.

## Bluesky and the AT Protocol {#at-protocol}

The AT Protocol separates identity from hosting, so an account and its posts can move between
servers. Timelines, reply threads and like counts are assembled by separate services that index
activity across the network. Anyone may operate such a service, but indexing the whole network
requires substantial infrastructure, which limits who can do so in practice. Freenet has no
component that must process the whole network's activity. Each peer hosts a small share of the
state, and peers that subscribe to a contract also help to distribute it, so capacity is designed to
grow with demand.

## Nostr {#nostr}

Nostr identifies users by their public keys, as Freenet applications typically do, but stores and
delivers their signed messages through relays. A relay is a server whose operator bears its cost and
decides what it retains. Publishing to several relays reduces dependence on any one of them without
removing the dependence on relay operators. Freenet locates and replicates state by its key, with no
server for the user to select, and a contract's rules are the same on every peer that hosts it.

## IPFS {#ipfs}

IPFS identifies data by a hash of its content, which suits immutable files. Mutable data requires an
additional layer: IPNS provides an updatable pointer controlled by a single key, but does not
reconcile concurrent changes by several authors. A Freenet key is instead a hash of the contract's
code and parameters. The state can change continuously under the same key, concurrent updates are
merged by the contract, and subscribers receive changes as they occur.

## Holochain {#holochain}

Holochain resembles Freenet in using peers rather than servers and in validating data against
application-defined rules. It differs in scope: each Holochain application forms its own network or
networks, whose capacity comes from its participants and any hosting arranged for it. Freenet
applications share one network, and a new application can be hosted by peers that are already
running. The application itself is also delivered over the network and opens in an ordinary web
browser, through the user's local peer.

## Veilid {#veilid}

Veilid is a framework for building peer-to-peer applications, with private routing and a distributed
hash table. Its storage applies a fixed policy: each subkey of a record has an assigned writer, and
the value with the highest sequence number is retained. Richer behavior, such as merging edits by
several people to the same value, must be implemented in each client. A Freenet contract specifies
its own validity and merge rules, and the peers that host the state enforce them.

## Pear {#pear}

Pear, built on the Hypercore protocols, connects users' devices directly. Data is available only
while a device that holds it is online, so continuous availability requires someone to arrange an
always-on peer. On Freenet, replication is a function of the network. State in active use is hosted
by peers beyond its participants, and a conversation can remain available when all of its members are
offline.

## Ethereum and other blockchains {#blockchains}

Ethereum and similar blockchains place every transaction in a single global order. This is
reasonable for ledgers, but its latency and cost are difficult to justify for messaging, publishing
or collaboration, where two unrelated conversations have no need to agree on the order of their
messages. Freenet provides eventual consistency separately for each contract: replicas converge
without global consensus, transaction fees or a token.

## Tor and I2P {#tor-and-i2p}

Tor and I2P conceal who is communicating with whom. A service reached through them still runs on
servers chosen by its operator, and becomes unavailable if those are seized or switched off. Freenet
addresses the complementary problem of providing a service without a server. It is [not an anonymity
system](/about/faq/#does-freenet-provide-anonymity-like-tor-or-i2p).

## Hyphanet, the original Freenet {#hyphanet}

Hyphanet is the original Freenet, begun by Ian Clarke in 1999 and renamed in 2023. It provides
anonymous publication and retrieval of information. The current Freenet is a [ground-up
redesign](/about/faq/#how-do-the-previous-and-current-versions-of-freenet-differ) for interactive
applications. It retains small-world routing, adds shared mutable state whose rules are set by
contracts, and leaves anonymity to the application layer.

## Limitations {#limitations}

Freenet does not suit every application. It does not provide anonymity, and it does not support
applications that require a single global order of transactions. State that no peer is using may
disappear from the network, which should not be relied on for archival storage. Search is at an
early stage: a first version of [Atlas](/apps/#atlas) is live. The network is still small, its
behavior at much larger scale has yet to be measured, and there is no mobile application.

The [whitepaper](/whitepaper/) describes the design, its implementation status and its open problems
in detail. Corrections to this page are welcome on
[GitHub](https://github.com/freenet/web/issues).
