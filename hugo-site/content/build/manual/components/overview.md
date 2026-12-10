---
title: "Overview"
date: 2025-04-13
draft: false
weight: 1
aliases:
  - /resources/manual/components/overview/
---

## Components of Decentralized Software

Delegates, contracts, and user interfaces (UIs) each serve distinct roles in the Freenet ecosystem.
[Contracts](/build/manual/components/contracts) control public data, or "shared state".
[Delegates](/build/manual/components/delegates) act as the user's agent and can store private data
on the user's behalf, while [User Interfaces](/build/manual/components/ui) provide an interface
between these and the user through a web browser. UIs are distributed through the P2P network via
contracts and connect to the node through a client SDK; see
[Client SDKs](/build/manual/#client-sdks).

![Architectural Primitives Diagram](/components.svg)

## Freenet Core

The Freenet Core is the software that enables a user's computer to connect to the Freenet network.
Its primary functions are:

- Providing a user-friendly interface to access Freenet via a web browser
- Host the user's [delegates](/build/manual/components/delegates) and the private data they store
- Host [contracts](/build/manual/components/contracts) and their associated data on behalf of the
  network
- Manage communication between contracts, delegates, and UI components

Built with Rust, the core ships as a single self-contained binary (about 75 MB on Linux x86-64) and
is designed to be efficient and capable of running on a variety of devices such as desktop computers
and embedded devices.
