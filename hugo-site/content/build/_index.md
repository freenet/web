---
title: "Build on Freenet"
description: "Build decentralized apps with Rust and TypeScript and deploy them to Freenet's global peer-to-peer network, with no servers to maintain."
date: 2024-06-11T00:00:00Z
draft: false
aliases:
  - /dev/
  - /dev/platform/
---

## Getting Started

Build decentralized applications using familiar tools (Rust, TypeScript) and deploy them to a global
peer-to-peer network with no servers to maintain. Which path you take depends on what you are
building:

**A static website** (a blog, documentation, a project page): no programming needed. Publish a
folder of HTML, CSS and JavaScript, or the output of a generator like Hugo, with `fdev`.

- [Publish a Static Website](/build/manual/publish-a-website/) - Put a static site on Freenet in three commands
- [Use Your Own Domain](/build/manual/custom-domains/) - Serve it at your own domain with HTTPS

**An app** (anything where visitors create or change data: chat, comments, accounts, shared
documents): you write a contract for the shared state, optionally a delegate for private data, and
a web UI.

- [AI-Assisted Development](#ai-assisted-development) - The fastest way to start: let a coding agent build it with Freenet's skills
- [Tutorial](/build/manual/tutorial/) - Build your first Freenet app
- [Example Apps](/build/manual/example-app/) - Working apps to learn from and copy
- [TypeScript SDK](/build/manual/typescript-sdk/) - Connect a browser or Node.js UI to a node with `@freenetorg/freenet-stdlib`

The [Manual](/build/manual/) covers architecture, components and reference material for both.

## AI-Assisted Development {#ai-assisted-development}

Install the [dapp-builder](https://github.com/freenet/freenet-agent-skills/tree/main/skills/dapp-builder) skill for Claude Code:

```bash
/plugin marketplace add freenet/freenet-agent-skills
/plugin install freenet@freenet-agent-skills
```

This installs the `freenet` plugin, whose `dapp-builder` skill guides you through building
contracts, delegates, and UI for Freenet apps. The plugin also bundles `local-dev` and other
development skills.

Other coding agents can read the skill directly with no install: point yours at
[SKILL.md](https://raw.githubusercontent.com/freenet/freenet-agent-skills/main/skills/dapp-builder/SKILL.md);
the `references/` files it names are in a `references/` folder next to it.

## Developer Tools

[![GitHub](https://img.shields.io/badge/GitHub-freenet--core-blue?logo=github)](https://github.com/freenet/freenet-core)
[![Crates.io](https://img.shields.io/badge/Crates.io-freenet-orange?logo=rust)](https://crates.io/crates/freenet)

*   **[freenet-scaffold](https://github.com/freenet/freenet-scaffold)**: A Rust utility crate that simplifies the development of Freenet contracts by providing tools to implement efficient, mergeable state synchronization.

*   **[ghostkeys](https://github.com/freenet/ghostkeys)**: A Freenet delegate for managing [ghost key](/ghostkey/) identities, enabling trust verification without revealing identity through blind-signed cryptographic certificates.

## Example Apps {#example-apps}

See [Apps & Ecosystem](/apps/) for a current list of applications and components built on Freenet,
including links to the source code for each project.

A minimal worked example for developers:
[freenet-ping](https://github.com/freenet/freenet-core/tree/main/apps/freenet-ping): the smallest
useful Freenet app, demonstrating the contract / delegate / UI loop end-to-end.

## Recently Merged Features

{{< merged-pull-requests >}}
