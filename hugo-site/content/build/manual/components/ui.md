---
title: "User Interface"
date: 2025-04-13
draft: false
aliases:
  - /resources/manual/components/ui/
---

On the normal web, a user might visit `https://gmail.com/`, their browser will download the Gmail
user interface which then runs in their browser and connects back to the Gmail servers.

On Freenet the user interface is downloaded from a Freenet contract, and it
[interacts](/build/manual/components/overview) with contracts and delegates by sending messages
through the Freenet core.

![Delegate, Contract, and UI Diagram](/ui_delegate_contract.svg)

These UIs are built using web technologies such as HTML, CSS, and JavaScript, and are distributed
over Freenet and run in a web browser. UIs can create, retrieve, and update contracts through a
WebSocket connection to the local Freenet peer, as well as communicate with delegates.

Because UIs run in a web browser, they can be built using any web framework, such as React, Angular,
Vue.js, Bootstrap, and so on. There are two first-class paths:

- **TypeScript + Vite**: a standard web frontend that talks to the node over WebSocket using the
  published TypeScript SDK (below). This is the recommended path for most apps.
- **Dioxus (Rust to WebAssembly)**: a Rust UI framework that lets you share types and logic with
  your contracts. See [River](https://github.com/freenet/river) for a complete example.

## The TypeScript SDK

The SDK is published to npm as
[`@freenetorg/freenet-stdlib`](https://www.npmjs.com/package/@freenetorg/freenet-stdlib). Install
the latest release (no version pin needed, npm fetches the current one):

```bash
npm install @freenetorg/freenet-stdlib
```

The essentials are below; for the complete API (every request/response class, update types,
streaming, and delegates) see the [TypeScript SDK reference](/build/manual/typescript-sdk/).

### Connecting to the node

The SDK's `FreenetWsApi` opens a WebSocket to the local node. Derive the URL from the page location
rather than hardcoding a host or port, because the host is not known ahead of time when your app is
served from a Freenet container:

```typescript
import {
  FreenetWsApi,
  ContractKey,
  GetRequest,
  SubscribeRequest,
  UpdateRequest,
  UpdateData,
  UpdateDataType,
  DeltaUpdate,
} from "@freenetorg/freenet-stdlib";

// The third argument is the auth token. When your app runs inside the
// Freenet web-container shell, leave it empty; the shell injects auth.
const wsUrl = new URL(`ws://${location.host}/v1/contract/command`);
const api = new FreenetWsApi(wsUrl, handler, "");
```

`handler` is a `ResponseHandler` object: the node pushes results and live updates to its callbacks
(`onContractGet`, `onContractUpdateNotification`, `onErr`, `onOpen`, and more). A minimal handler:

```typescript
const handler = {
  onOpen: () => console.log("[freenet] connected"),
  onContractGet: (r) => {
    /* initial state */
  },
  onContractUpdateNotification: (n) => {
    /* live delta from a subscription */
  },
  onContractPut: () => {},
  onContractUpdate: () => {},
  onContractNotFound: () => {},
  onDelegateResponse: () => {},
  onErr: (e) => console.error("[freenet]", e.cause),
};
```

### Reading, subscribing, and updating

The request methods are promise-based (`await`); each also fires the matching handler callback. The
default request timeout is 30 seconds.

```typescript
const contractKey = ContractKey.fromInstanceId("<base58-instance-id>");

// GET: fetch current state (pass true to also fetch the contract code)
const response = await api.get(new GetRequest(contractKey, true));
const state = JSON.parse(new TextDecoder().decode(Uint8Array.from(response.state)));

// SUBSCRIBE: receive real-time updates via onContractUpdateNotification
await api.subscribe(new SubscribeRequest(contractKey, []));

// UPDATE: send a delta
const deltaBytes = new TextEncoder().encode(JSON.stringify(myDelta));
const delta = new DeltaUpdate(Array.from(deltaBytes));
const update = new UpdateData(UpdateDataType.DeltaUpdate, delta);
await api.update(new UpdateRequest(contractKey, update));
```

Reads are not correlated to their responses: the SDK settles `get()` promises in FIFO order, so do
not run multiple `get()` calls concurrently; serialize them. See
[Request ordering](/build/manual/typescript-sdk/#request-ordering) in the SDK reference.

### Packaging notes

When your UI is served from a Freenet web container it runs inside a sandboxed iframe with a strict
Content Security Policy:

- Set `base: "./"` in your Vite config so assets resolve relative to the container URL.
- Prefer vendoring third-party CSS/JS locally (copy into `public/`); the gateway applies a Content
  Security Policy, so verify any remote origins (such as a font CDN) against a real gateway.

### Location (geolocation)

From Freenet 0.2.178, an app can use the standard `navigator.geolocation` API (`getCurrentPosition`,
`watchPosition`, `clearWatch`) with no changes. The sandboxed iframe cannot use geolocation itself,
so the node injects a small script that passes these calls to the Freenet page around your app. That
page asks the user for permission, then reads the location and passes it back.

What users see and what your app gets:

- The first request shows a bar from Freenet, outside your app, naming your app by its contract key:
  **Allow while this tab is open**, **Always allow this app** or **Deny**. The browser may then ask
  for its own permission for the node as well.
- Permission is per app. An app that has been allowed does not make other apps allowed, even though
  they are all served from the same node address.
- Until the user answers, your callbacks are not called. After **Deny**, requests fail at once with
  `PERMISSION_DENIED` (code 1) and the bar is not shown again for 24 hours, including after a
  reload. Handle the error callback. An app that removes the bar three times once it could be
  clicked (by navigating or calling `clearWatch` before the user answers) gets
  `POSITION_UNAVAILABLE` (code 2) on that page until the user answers.
- "Always" and a Deny are remembered by the browser for that node. Users can revoke "Always" or
  clear a Deny on the node's **Apps and permissions** page (`/permission/apps`); a watch running
  when "Always" is revoked ends with `PERMISSION_DENIED`. On a hosted node (for example
  web.freenet.org) or a custom domain, only **Allow while this tab is open** and **Deny** are
  offered, and a Deny lasts one hour.
- `navigator.permissions.query({name: 'geolocation'})` reports this app's state (`granted`, `denied`
  or `prompt`). The status object it returns does not fire `change` events.
- Positions are plain objects with the usual `coords` fields and `timestamp`;
  `instanceof GeolocationPosition` is false.
- Call geolocation from your app's scripts or a user action, not from a script in `<head>` that runs
  while the page is loading: such a script runs before Freenet's script and gets the browser's
  refusal.
- The node must be reached over https or on `localhost`. On a plain http address requests fail with
  `POSITION_UNAVAILABLE` (code 2).
- A tab can have at most 8 watches and 16 one-off requests running at once; extra requests fail with
  `POSITION_UNAVAILABLE`. A one-off request is given up after 10 minutes. Stopping a page or
  navigating away ends its watches.

See the [tutorial](/build/manual/tutorial/) for an end-to-end walkthrough and
[Raven](https://github.com/freenet/raven) (a decentralized microblogging app) for a complete
TypeScript + Vite reference.
