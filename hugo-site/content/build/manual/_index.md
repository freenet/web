---
title: "Freenet Manual"
date: 2025-04-13
draft: false
layout: "single"
summary: >-
  Comprehensive documentation on Freenet's components, architecture, developer guide, client SDKs,
  and reference material.
aliases:
  - /resources/manual/
  - /manual/
---

This guide provides **comprehensive documentation** on Freenet's components, architecture, and
usage. Use the table of contents below to navigate through the manual.

---

## Table of Contents

1. [Introduction](introduction)
2. [Components](#components)
3. [Architecture](#architecture)
4. [Publishing a Static Website](#static-websites)
5. [Building an App](#developer-guide)
6. [Publishing and Sharing](#publishing-and-sharing)
7. [Client SDKs](#client-sdks)
8. [Examples](#examples)
9. [Community and Support](#community-and-support)
10. [Reference](#reference)
11. [Further reading](#further-reading)

---

## Introduction

Learn the basics of Freenet and its purpose.

- [Introduction](introduction)

---

## Components {#components}

Explore the key components of Freenet:

- [Overview](components/overview): A high-level overview of Freenet's components.
- [Contracts](components/contracts): Details about contracts in Freenet.
- [Delegates](components/delegates): Explanation of delegates and their roles.
- [User Interfaces](components/ui): Information on available user interfaces.

---

## Architecture {#architecture}

Understand Freenet's architecture and how it works:

- [P2P Network](architecture/p2p-network): Explore the peer-to-peer network structure.
- [Intelligent Routing](architecture/irouting): Understand Freenet's intelligent routing mechanisms.
- [Transport](architecture/transport): Learn about the transport layer in Freenet.

---

## Publishing a Static Website {#static-websites}

For content you publish and update yourself, such as a blog, documentation or a project page. No
programming is required.

- [Publish a Static Website](publish-a-website): Put a folder of HTML, CSS and JavaScript (or the
  output of Hugo, Jekyll and similar) on Freenet with `fdev website`.

If visitors need to create or change data (chat, comments, accounts, shared documents), you need an
app instead; see the next section.

---

## Building an App {#developer-guide}

For anything with shared or changing state: a contract holds the shared state on the network, a
delegate keeps private data on the user's device, and a web UI ties them together.

- **AI-assisted development (recommended starting point):** the
  [freenet-agent-skills](https://github.com/freenet/freenet-agent-skills) plugin teaches Claude
  Code and other coding agents to design and build contracts, delegates and UI, run a local node,
  and upgrade a live app safely. See [AI-Assisted Development](/build/#ai-assisted-development)
  for installation.
- [Tutorial: Create an App](tutorial): Step-by-step guide to creating a decentralized app.
- [Contract Interfaces](contract-interface): The Rust contract-authoring API (`ContractInterface`).
  Full API on [docs.rs](https://docs.rs/freenet-stdlib).
- [Contract and Delegate ABI](contract-abi): The raw WebAssembly boundary, for writing a contract or
  delegate in a language other than Rust.
- [Upgrading Contracts and Delegates](upgrading-contracts): Ship a new version without stranding
  users' state and secrets under the old key.
- [Manifest Format](manifest): Details about the `freenet.toml` configuration format.
- [Remote Access to a Node](remote-access): Safely reach your local node's API from another device
  (SSH tunnel, Tailscale).

---

## Publishing and Sharing {#publishing-and-sharing}

These apply to static websites and apps alike:

- [Use Your Own Domain](custom-domains): Serve your site or app at your own domain, with automatic
  HTTPS.
- [Share Links](share-links): Turn your app's local link into a `freenet.org/open` link that works
  whether or not the visitor has Freenet installed.

---

## Client SDKs {#client-sdks}

Libraries for connecting a user interface to a Freenet node over WebSocket:

- [TypeScript SDK](typescript-sdk): The browser/Node.js client -- `@freenetorg/freenet-stdlib`.
  Recommended for most UIs.
- Rust client (Dioxus): use `freenet-stdlib` with the `net` feature; see
  [docs.rs](https://docs.rs/freenet-stdlib) and [River](https://github.com/freenet/river) for the
  reference implementation.

---

## Examples {#examples}

- [Example Apps](example-app): Canonical apps to learn from -- freenet-ping (minimal Rust), Raven
  (TypeScript + Vite), and River (Dioxus).
- [Antiflood Tokens](examples/antiflood-tokens)
- [Blind Trust Tokens](examples/blind-trust-tokens)

---

## Community and Support {#community-and-support}

Get involved with the Freenet community:

- [Community](community)

---

## Reference {#reference}

Additional resources and glossary:

- [Glossary](glossary)

---

## Further reading {#further-reading}

Deep-dive articles on the design principles behind Freenet's architecture:

- [Understanding Small World Networks](/build/manual/further-reading/small-world-networks/): the
  routing intuition behind the P2P network. How Freenet finds destinations in just a few hops
  without a central index.
- [Understanding Freenet's Delta-Sync](/build/manual/further-reading/delta-sync/): how shared state
  stays consistent across the network using mergeable, additive updates rather than full snapshots.

See [Further reading](/build/manual/further-reading/) for the full collection.
