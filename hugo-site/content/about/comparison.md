---
title: "Why Freenet and Not...?"
date: 2026-12-23
draft: false
type: "page"
description:
  "How Freenet differs from Mastodon, Matrix, Bluesky, Nostr, IPFS, Holochain, Veilid, Pear,
  Ethereum, Tor and Hyphanet."
aliases:
  - /compare/
---

Whoever runs the server decides who may use it, what they may say, and how long it stays up. That
power comes from the architecture, whatever the operator's intentions. So the question to ask of any
decentralized system is: **who still has to run a server?**

Servers exist because they do useful work. They keep data available while its author is offline,
check that changes are legitimate, and combine changes made by different people. Most alternatives
spread the servers among more owners, or replace only part of that work. Freenet hands the work
itself to the computers of the people using the network. Each app's rules are small programs called
[contracts](/build/manual/components/contracts/), and every computer holding the app's data runs
them, so the computer that gave you a copy can't break those rules.

[Mastodon and Matrix](#federated) · [Bluesky](#at-protocol) · [Nostr](#nostr) · [IPFS](#ipfs) ·
[Holochain](#holochain) · [Veilid](#veilid) · [Pear](#pear) · [Ethereum](#blockchains) ·
[Tor and I2P](#tor-and-i2p) · [Hyphanet](#hyphanet) · [Freenet's limits](#limits)

## Mastodon and Matrix {#federated}

**Federation lets you choose your ruler. Freenet doesn't have one.** If centralized social media is a
dictatorship, federation is feudalism: many lords, each with their own territory. Your account
belongs to one server, whose administrator can suspend you, cut off other servers, or shut down. On
Freenet your identity is a key you hold. A room's owner can still throw you out of that room, but
nobody can throw you off the network.

## Bluesky {#at-protocol}

**Being allowed to run a competing service is not the same as being able to afford one.** Bluesky's
AT Protocol lets you take your identity and posts to a new host, which is a real advance on
Mastodon. But the timelines, reply threads and like counts you see come from services that index
activity across the network, and doing that for everyone takes serious infrastructure. On Freenet, a
peer carries only the data it has a use for or is asked to host, and the more people want something,
the more computers there are to share the load.

## Nostr {#nostr}

**Nostr frees your identity from the server, but your posts still need one.** You sign posts with
your own key, then depend on relays to store and deliver them. Relays are servers: someone pays for
each one, and its operator decides what to keep. Using several helps, but you are still relying on
several operators. Freenet has no relays to pick. The network itself finds, stores and updates the
data, and an app's rules apply wherever that data goes instead of varying from relay to relay.

## IPFS {#ipfs}

**IPFS is built for files. Freenet is built for apps.** IPFS names data by its hash, which is
perfect for a photograph and awkward for a conversation, because every new message changes the hash.
Its fix, IPNS, is a pointer controlled by one key, and it can't merge what different people write.
Freenet hashes the *rules* instead of the data. A chat room keeps the same address while its
contents change many times a minute, and everyone subscribed sees each change as it happens.

## Holochain {#holochain}

**On Holochain, every app needs its own network. On Freenet, every app joins the same one.**
Holochain also uses peers rather than servers, and also checks data against each app's rules. But
each app is a separate network kept alive by its own users, so a new app starts with almost nobody
to host it. A new Freenet app can use peers that are already there, and opening it is like visiting
a web page.

## Veilid {#veilid}

**Veilid gives apps private connections and shared storage. Freenet runs their rules.** In Veilid's
shared storage, each slot has one assigned writer and the newest version wins. Anything richer, such
as moderating a room or merging edits, is left to the app on each user's device. A Freenet contract
can express those rules directly, and the peers storing the data enforce them.

## Pear {#pear}

**With Pear, you arrange for data to stay online. With Freenet, the network shares the job.** Pear
connects users' devices directly, so when they are all switched off, their data is unreachable
unless someone has arranged an always-on machine to hold it. Freenet copies data to other peers as a
matter of course. Everyone in a conversation can go to bed, and other peers can still have it ready
for whoever wakes up first.

## Ethereum and other blockchains {#blockchains}

**Two unrelated conversations don't need to agree on which message came first.** A blockchain puts
every transaction into one agreed order. That is worth the cost for money, and a waste for almost
everything else people do online. Freenet only requires that copies of the same data end up
matching, so there are no fees, no tokens, and no waiting for a block.

## Tor and I2P {#tor-and-i2p}

**Tor can hide a server. Freenet removes the need for one.** An onion site still lives on somebody's
machine, and when that machine is seized or switched off, the site goes dark. Tor and I2P protect who
you are, while Freenet protects what you build from being taken down. Freenet
[does not make you anonymous](/about/faq/#does-freenet-provide-anonymity-like-tor-or-i2p).

## Hyphanet, the original Freenet {#hyphanet}

**The original Freenet was a decentralized hard drive. Today's is a decentralized computer.** Ian
Clarke started both. The original, renamed Hyphanet in 2023, is designed for publishing and
retrieving information anonymously. The new Freenet was
[redesigned from scratch](/about/faq/#how-do-the-previous-and-current-versions-of-freenet-differ) to
run live, interactive apps in your browser, and leaves anonymity to the apps built on it.

## Freenet's limits {#limits}

Freenet is not the answer to everything. It doesn't provide anonymity, and it isn't suited to
ledgers that need one agreed order of transactions. Peers eventually drop data nobody uses, so it is
not an archive. Searching across everything on the network is still being built, in a project called
[Atlas](/apps/#atlas). The network is still small, and there is no mobile app yet.

The [whitepaper](/whitepaper/) explains how it all works. The quickest way to judge for yourself is
to [try River](/try/), our group chat. If we have something wrong about another project, please
[tell us](https://github.com/freenet/web/issues).
