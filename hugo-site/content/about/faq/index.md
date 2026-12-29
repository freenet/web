---
title: "Frequently Asked Questions"
date: 2024-06-24
draft: false
summary: >-
  Common questions about Freenet: what it is, how it works, how it relates to the original Freenet,
  and how to support the project.
aliases:
  - /faq/
---

{{< toc >}}

# What is Freenet? {#what-is-freenet}

Freenet is a fully decentralized, peer-to-peer network built as an alternative to the centralized
web. It operates as a global shared computer, providing a platform for sophisticated decentralized
software systems. Freenet allows developers to create decentralized alternatives to centralized
services, including messaging, social media, email, and e-commerce. It's designed for simplicity and
flexibility and can be used through your web browser. The platform's decentralized applications are
scalable, interoperable, and secured with cryptography.

# How does Freenet work? {#how-does-freenet-work}

Freenet is a global key-value store that relies on
[small world routing](https://en.wikipedia.org/wiki/Small-world_routing) for decentralization and
scalability. Keys in this key-value store are
[WebAssembly](https://en.wikipedia.org/wiki/WebAssembly) code which specify:

- When is a value permitted under this key?
  - eg. verify that the value is cryptographically signed with a particular public key
- Under what circumstances may the value be modified
  - eg. modifications must be signed
- How can the value be efficiently synchronized between peers in the network

These webassembly keys are also known as
[contracts](https://freenet.org/build/manual/components/contracts/), and the values are also known
as the contract's **state**.

Like the web, most people will interact with Freenet through their web browser. Freenet provides a
local [HTTP proxy](https://freenet.org/build/manual/components/ui/) that allows data such as a
[single-page application](https://en.wikipedia.org/wiki/Single-page_application) to be downloaded to
a web browser. This application can then connect to the Freenet peer through a
[websocket](https://en.wikipedia.org/wiki/WebSocket) connection and through this interact with the
Freenet network, including creating, reading, and modifying contracts and their state.

For a much more detailed explanation please see our
[user manual](https://freenet.org/build/manual/introduction/).

# What is the project's history? {#what-is-the-projects-history}

Freenet was initially developed by Ian Clarke at the University of Edinburgh in 1999 as a
decentralized system for information storage and retrieval, offering users the ability to publish or
retrieve information anonymously. The 2001 paper,
["Freenet: A distributed anonymous information storage and retrieval system"](https://scholar.google.com/scholar?cluster=17926651926152536224&hl=en&as_sdt=0,44)
([PDF](/pdf/ADAISARS.pdf)), which describes the foundational work led by Ian Clarke and
contributions from a team of volunteers, has been cited over 3,700 times. This places it among the
most frequently cited computer science papers of its year, reflecting its broad influence on the
fields of distributed computing, peer-to-peer networking, and online anonymity. That paper and the
others published on the original design are archived on our [research papers](/about/papers/) page.

In 2019, Ian began work on a successor to the original Freenet, which was internally known as
"Locutus." This project, a redesign from the ground up, incorporated lessons learned from the
original Freenet's development and operation, and adapted to today's challenges. In March 2023, the
original version of Freenet was separated into its
[own project](https://www.hyphanet.org/pages/about.html), and what was known as "Locutus" was
officially renamed to "Freenet."

# How do the previous and current versions of Freenet differ? {#how-do-the-previous-and-current-versions-of-freenet-differ}

The previous and current versions of Freenet have several key differences:

- Functionality: The previous version was analogous to a decentralized hard drive, while the current
  version is analogous to a full decentralized computer.

- Real-time Interaction: The current version allows users to subscribe to data and be notified
  immediately if it changes. This is essential for systems like instant messaging or group chat.

- Programming Language: Unlike the previous version, which was developed in Java, the current
  Freenet is implemented in Rust. This allows for better efficiency and integration into a wide
  variety of platforms (Windows, macOS, Linux, etc).

- Browser experience: Interactive web applications are published on the network itself and run in a
  standard web browser, whereas sites published on the previous version were static and interactive
  features required separately installed plugins or programs.

- Anonymity: While the previous version was designed with a focus on anonymity, the current version
  does not offer built-in anonymity. Instead, anonymity systems can be implemented as services on
  Freenet, so each application can choose the approach that suits it. See
  [Does Freenet provide anonymity like Tor or I2P?](#does-freenet-provide-anonymity-like-tor-or-i2p)
  below.

# Does Freenet provide anonymity like Tor or I2P? {#does-freenet-provide-anonymity-like-tor-or-i2p}

Freenet, I2P, and Tor all use request chains where no single peer sees the entire path. This is the
basic mechanism that provides anonymity.

The difference is in what each system is trying to achieve. Tor and I2P are designed to provide
anonymous access to services that are ultimately centralized. Freenet is designed to provide
decentralized services. The same request-chain structure exists in Freenet, but it falls out of how
routing works rather than being a guarantee the network sets out to make. Freenet does not claim to
be an anonymity system and should not be relied on as one.

Instead, Freenet provides a platform on which people can build services that offer much stronger
anonymity than the network offers on its own.

This separation has important advantages. Strong anonymity inevitably comes with tradeoffs in
latency, bandwidth, and complexity. By treating anonymity as a service rather than baking a single
approach into the network itself, Freenet allows different applications and users to choose the
anonymity system that best fits their needs, instead of forcing the same tradeoff on everyone.

# Will the new Freenet be backwards compatible with the old Freenet? {#will-the-new-freenet-be-backwards-compatible-with-the-old-freenet}

No, the new Freenet is a fundamental redesign making backwards compatibility impractical.

# Why was Freenet rearchitected and rebranded? {#why-was-freenet-rearchitected-and-rebranded}

In 2019, Ian began developing a successor to the original Freenet, internally named "Locutus." This
redesign was a ground-up reimagining, incorporating lessons learned from the original Freenet and
addressing modern challenges. The original Freenet, although groundbreaking, was built for an
earlier era.

This isn't the first time Freenet has undergone significant changes. Around 2005, we transitioned
from version 0.5 to 0.7, which was a complete rewrite introducing "friend-to-friend" networking.

In March 2023, the original Freenet (developed from 2005 onwards) was spun off into an independent
project called "Hyphanet" under its existing maintainers. Concurrently, "Locutus" was rebranded as
"Freenet," also known as "Freenet 2023," to signal this new direction and focus. The rearchitected
Freenet is faster, more flexible, and better equipped to offer a robust, decentralized alternative
to the increasingly centralized web.

To ease the transition the old freenetproject.org domain was redirected to hyphanet's website, while
the recently acquired freenet.org domain was used for the new architecture.

It is important to note that the maintainers of the original Freenet did not agree with the decision
to rearchitect and rebrand. However, as the architect of the Freenet Project, and after over a year
of debate, Ian felt this was the necessary path forward to ensure the project's continued relevance
and success in a world far different than when he designed the previous architecture.

# How does Freenet compare to other decentralized systems? {#how-does-freenet-compare-to-other-decentralized-systems}

For short comparisons with Nostr, Bluesky, Holochain, IPFS and others, see
[How Freenet Compares](/about/comparison/). In general:

**1. Freenet is a Complete Solution**

Freenet functions as an end-to-end operating system for decentralized apps. Similar to how you
install a web browser once and gain access to applications like Gmail, Facebook, and Reddit without
installing additional software, Freenet provides access to decentralized applications directly
within your browser.

With Freenet, you can:

- Discover apps through a decentralized search engine.
- Obtain apps through Freenet.
- Use apps entirely on Freenet.

Additionally, you don't have to use Freenet through a browser. The "Freenet core" is a single
self-contained binary that can be embedded in other software, which can then communicate with the
Freenet core over an HTTP/WebSocket API.

In contrast, most other systems function more like toolkits for building decentralized apps, akin to
providing a crankshaft rather than a complete car. Developers use them to integrate peer-to-peer
functionality into existing applications, often requiring extra components and setup for end-users.

**2. Unique Architectural Approach**

Freenet operates as a global key-value store where keys correspond to WebAssembly (Wasm) code,
referred to as "contracts." These contracts define the properties and behavior of the associated
values (or "state"). Specifically, they govern:

1. **Validity:** Is the value valid for this key? For instance, the contract might verify that the
   data is signed by a specific public key.
2. **Modification Rules:** Under what circumstances can the value be modified? A contract might
   stipulate that any modification must be signed by a specific key.
3. **Efficient Synchronization:** How to efficiently synchronize values between peers? Freenet
   ensures eventual consistency by treating values as idempotent commutative monoids, allowing
   updates in any order, or applied more than once, while still producing the same result.

This unique architectural approach makes Freenet a powerful, general-purpose platform for building
decentralized systems that are scalable and interoperable by default.

**3. Truly Decentralized, not Federated**

Freenet is fully decentralized, unlike federated systems where multiple entities control different
servers. Moving from a centralized system to a federated one is like going from a dictatorship to
feudalism; an improvement, but users still have to trust the system operators. Freenet eliminates
this need for trust by distributing control, ensuring the sovereignty of each user.

# Does Freenet have decentralized domain names or DNS? {#does-freenet-have-decentralized-domain-names-or-dns}

Freenet does not have a built-in decentralized domain name registry, and this is mostly on purpose.
Domain names do three different jobs: identification, human-readable naming, and discovery. We prefer
to address these separately.

- **Identification:** Freenet identifies content and applications by contract hashes, which are
  content-addressed keys. They're fully decentralized and cryptographically verifiable, but not
  human-friendly.

- **Human-readable naming:** This is the problem captured by
  [Zooko's triangle](https://en.wikipedia.org/wiki/Zooko%27s_triangle): a name can be at most two of
  human-meaningful, secure, and decentralized. DNS gets memorability by being centralized. Freenet
  prefers local, personal naming instead: memorable nicknames each user keeps for the identities
  they care about, like the contacts list on your phone (a "petname" system). Because the names are
  personal rather than global, there's no central registry to control and no race to squat every
  good name.

- **Discovery:** "Find the thing I want" is really a search problem, not a naming one, and search
  and recommendation handle it better than a global namespace can. That's what we're building with
  [Atlas](https://github.com/freenet/atlas), a decentralized discovery layer.

Freenet also supports [conventional DNS domains](/build/manual/custom-domains/) for web apps.
A domain owner can publish a DNS TXT record pointing to a Freenet contract and use a compatible
web proxy to serve the app over HTTPS. This is an optional convenience: the underlying app remains
accessible through its contract identifier without relying on that domain.

Alternative naming systems can also be built on Freenet as services, without making a particular
registry a requirement of the core protocol.

# Who is behind Freenet? {#who-is-behind-freenet}

Freenet was started by Ian Clarke in 1999 and grew out of his undergraduate [paper](/pdf/DDISRS.pdf)
"A Distributed Decentralised Information Storage and Retrieval System."

To further the goals of the project, Ian Clarke and Steven Starr co-founded The Freenet Project, a
501c3 non-profit in 2001.

In <span id="board-year">2026</span>, The Freenet Project non-profit board of directors consists of
Ian Clarke, Steven Starr, and Michael Grube. Ian and Steven are actively involved in the day-to-day
operations of the project.
<script>document.getElementById("board-year").textContent=new Date().getFullYear();</script>

# How does Freenet handle harmful content? {#how-does-freenet-handle-harmful-content}

Freenet will address harmful content with a decentralized reputation system, inspired by the
original Freenet's very effective
[Web of Trust plugin](https://github.com/hyphanet/plugin-WebOfTrust/blob/master/developer-documentation/core-developers-manual/OadSFfF-version1.2-non-print-edition.pdf)
but generalized and improved.

This system will allow users to collaboratively filter content, putting them in direct control to
shape their experience according to their own preferences. Freenet’s
[Ghost Keys](https://freenet.org/ghostkey) allow users to establish reputations privately, laying
the foundation for a decentralized reputation system that respects privacy.

No filtering approach is perfect, especially in centralized systems, but we think a decentralized
method can work as well or better.

# Is it legal to run a Freenet peer? {#is-it-legal-to-run-a-freenet-peer}

Running a Freenet peer is like running any other network infrastructure that automatically handles
other people's traffic, a role many legal systems have long distinguished from intentionally
publishing material. Running a peer does not mean you endorse or intentionally publish every piece
of information it may automatically route or cache.

One example comes from U.S. law, used here for illustration rather than as a universal rule:
[17 U.S.C. §512](https://www.law.cornell.edu/uscode/text/17/512), part of the DMCA. It expressly
addresses "transitory digital network communications" (automatic transmission, routing, and
intermediate or transient storage) and "system caching" (certain automatic temporary storage of
third-party material). The [U.S. Copyright Office](https://www.copyright.gov/512/) likewise
describes §512 as covering service providers acting as conduits and providers that cache material
automatically. This is useful evidence that operating infrastructure which automatically handles
third-party information is a legally recognized role, separate from publishing that information.

That said, §512 covers only copyright, and its protections come with conditions, so it is best read
as a useful precedent rather than a blanket guarantee against legal risk. Legal treatment of network
and P2P software also varies by country, and not every jurisdiction draws the same line between
automatic and knowing conduct, so operators should weigh their own local laws too. Where that
distinction does apply, automatically routing or caching traffic is not the same as knowingly
facilitating unlawful activity. It's a different story for anyone hoping to use the network to hide
unlawful activity: the Freenet Platform wasn't designed to provide anonymity (see
[Does Freenet provide anonymity like Tor or I2P?](#does-freenet-provide-anonymity-like-tor-or-i2p))
and should not be relied on for that kind of cover.

# Can I follow Freenet on social media? {#can-i-follow-freenet-on-social-media}

Yes, you can follow [\@FreenetOrg](https://twitter.com/freenetorg) on Twitter/X or discuss
[r/freenet](https://www.reddit.com/r/Freenet/) on Reddit.

# How can I financially support Freenet development? {#how-can-i-financially-support-freenet-development}

Founded in 2001, Freenet is a 501c3 non-profit organization dedicated to the development and
propagation of technologies for open and democratic information distribution over the Internet. We
advocate for unrestricted exchange of intellectual, scientific, literary, social, artistic,
creative, human rights, and cultural expressions, free from interference by state, private, or
special interests.

You can [donate via credit card](/donate), or donate through our [Ghost Key](/ghostkey/) mechanism
to establish a verifiable cryptographic identity.

If you are in a position to make a larger contribution or grant please
{{< email-protect "gro.teneerf@nai" "email Ian" >}} or reach out to him on
[𝕏](https://x.com/sanity).

# Does Freenet have a cryptocurrency? {#does-freenet-have-a-cryptocurrency}

No. Freenet has no cryptocurrency or token, and none is required to use the network.

Third parties have independently created cryptocurrencies using the Freenet name. These are
unaffiliated with Freenet and were created without our authorization or endorsement.

Freenet Project Inc., the nonprofit behind Freenet, welcomes unconditional donations, including
donations derived from cryptocurrency trading fees, and has received such donations. Acceptance of a
donation does not imply endorsement.

We do not endorse or recommend purchasing any cryptocurrency. If you'd like to support Freenet, you
can [donate directly](/donate).

# Can I install Freenet on a drive other than C: on Windows? {#can-i-install-freenet-on-a-drive-other-than-c-on-windows}

Yes. The program and its data are stored separately, and the data is the part that grows.

**To store the data on another drive**, copy the data folder there and leave a directory junction
(a kind of shortcut that programs follow automatically) at the old location. This example uses
`D:\Freenet\data`; use any folder on another internal drive.

1. Open Windows PowerShell and stop Freenet. If it says Freenet may not be running, that is fine.
   Also close any window where you started Freenet yourself (for example with `freenet network`).
   ```powershell
   freenet service stop
   ```
2. Create an empty folder `D:\Freenet`. Paste `%LOCALAPPDATA%\The Freenet Project Inc\Freenet`
   into the File Explorer address bar, and copy the `data` folder into `D:\Freenet`, so that you
   have `D:\Freenet\data`. If Explorer reports any error or asks to skip a file, delete
   `D:\Freenet\data` and start again from step 1.
3. Right-click each of the two `data` folders and choose Properties. Check that the number of
   files and the size match. If they don't, delete `D:\Freenet\data` and copy again.
4. Rename the original `data` folder (the one on C:) to `data.old`. If Windows refuses, a file is
   still in use: close any Explorer window inside `data`, repeat step 1, and try again. Do not
   continue until the rename works.
5. In PowerShell, create the junction:
   ```powershell
   New-Item -ItemType Junction -Path "$env:LOCALAPPDATA\The Freenet Project Inc\Freenet\data" -Target "D:\Freenet\data"
   ```
   Open the new `data` folder on C: in File Explorer. It should show the same contents as
   `data.old` (such as `contracts` and `db`). If the command showed an error or the folder looks
   empty, delete the new `data` folder (this removes only the junction), rename `data.old` back to
   `data`, and start Freenet as in step 6. Your data is unchanged.
6. Start Freenet again:
   ```powershell
   freenet service start
   ```

Once Freenet is running normally, delete `data.old` to free the space on C:. Until then it is your
backup.

The other drive must be an internal NTFS drive that is always connected, not a network or USB
drive. Your configuration and logs stay on C:; they are small. Uninstalling Freenet
may leave the folder on the other drive in place. It holds your keys and rooms, so delete it only if
you want to [erase them for good](/uninstall/#delete-your-data). Editing `data_dir` in `config.toml` does not work at
the moment, because Freenet ignores that setting and rewrites it ([#6134](https://github.com/freenet/freenet-core/issues/6134)).

**To put the program itself on another drive**, use the PowerShell installer and set
`FREENET_INSTALL_DIR` first:

```powershell
$env:FREENET_INSTALL_DIR = "D:\Freenet\bin"
irm https://freenet.org/install.ps1 | iex
```

The downloadable `freenet.exe` always installs the program to `%LOCALAPPDATA%\Freenet\bin`. The
program is small, so moving it saves little space.

# How do I back up Freenet, or move it to another computer? {#how-do-i-back-up-freenet}

Stop Freenet and copy its data folder. That one folder holds your River rooms, your identities and
the data of every other Freenet app. The
[backup and restore steps](/configuration/#back-up-and-restore) give the folder for each system and
how to put it back. To move a single River room, use **Back up identity** in River instead. Keep any
copy safe: it contains your private keys.

# How do I uninstall Freenet? {#how-do-i-uninstall-freenet}

If you only want a newer version, don't uninstall: install it over the old one, and your rooms and
keys stay in place.

If you use the Freenet app on a Mac (it has a rabbit icon in the menu bar), follow the
[macOS app steps](/uninstall/#macos-dmg-install). Otherwise run:

```bash
freenet uninstall
```

This stops the service and removes the `freenet` and `fdev` binaries, then asks whether to delete
your data, config, cache, and logs too. Press Enter to keep them. Answering `y`, or passing
`--purge`, permanently destroys your keys and River rooms, so
[make a backup](/configuration/#back-up-and-restore) first if you might want them again.

On Linux, you need `sudo ~/.local/bin/freenet uninstall --system` instead if Freenet runs as a
system-wide service. It does if `/etc/systemd/system/freenet.service` exists (the installer sets that
up whenever it can use `sudo`), or if you set up a runit or OpenRC service, as on Void or Alpine. Use
`doas` if you have no `sudo`, and give the full path, because `~/.local/bin` is not on `sudo`'s PATH.
Otherwise do not use `sudo`: it would look for root's Freenet instead of yours. The
[uninstall guide](/uninstall/) has a command that tells you which kind you have.

If the `freenet` binary isn't on your PATH, invoke it by full path:
`~/.local/bin/freenet uninstall`.

If you installed with `cargo install freenet`, the binary is in `~/.cargo/bin/freenet`; run
`cargo uninstall freenet`, which leaves your data in place.

On Windows, `freenet uninstall` may leave the program folder `%LOCALAPPDATA%\Freenet\bin` behind;
delete it by hand.

The [Uninstall guide](/uninstall/) has the full per-platform manual-fallback snippets (Linux
systemd, runit and OpenRC, macOS launchd, Windows PowerShell) for when the binary is missing or broken, and the
separate steps to [delete your data](/uninstall/#delete-your-data).

# Where does Freenet store data, and how do I limit what it uses? {#where-does-freenet-store-data}

On macOS data and configuration live in
`~/Library/Application Support/The-Freenet-Project-Inc.Freenet`, with logs in
`~/Library/Logs/freenet`. On Linux it's `~/.local/share/freenet` for data and `~/.config/freenet`
for configuration. On Windows it's under `%LOCALAPPDATA%\The Freenet Project Inc\Freenet`.

You can limit upload speed from your peer's dashboard. Disk, memory and connection limits are set in
`config.toml`. The [data locations and resource limits](/configuration/) page lists the settings,
their defaults, and an example for a peer that should stay out of your way.

# What outbound requests does a Freenet peer make besides peer traffic? {#what-phones-home}

Beyond peer-to-peer traffic with other Freenet nodes, a Freenet peer makes only a small set of
outbound HTTPS requests:

- **Gateway list fetch (on startup):** downloads the current bootstrap gateway list from
  `freenet.org` so the peer can join the network. Pass `--skip-load-from-network` together with
  `--gateway` (or a local `gateways.toml`) on manual runs to skip this fetch.
- **Update check (periodic, on by default):** checks GitHub Releases for newer `freenet` versions
  and downloads signed release binaries when an update is available. Manual `freenet network` runs
  can pass `--disable-auto-update`, though release peers should leave auto-update on so they stay
  compatible as the network evolves.
- **Node telemetry (off by default, opt-in only):** only if you opt in during installation, in
  the local dashboard, or via `config.toml` / CLI / environment, the peer sends its public IP
  address and port, public key, peer connections, contract keys, OS/architecture, version, and
  operation timings over HTTPS to `https://telemetry.freenet.org/v1/logs`, where it appears on
  the public dashboard at [telemetry.freenet.org](https://telemetry.freenet.org/). Contract
  content is never sent. See [telemetry settings](/configuration/#telemetry).
- **Diagnostic bug reports (only when you run `freenet service report`):** uploads a sanitized
  log and config bundle only when you explicitly run the command and confirm the upload (or pass
  `--yes`). See [reporting a bug](/bug/).

# Why does the Freenet project use and mention AI tools? {#why-does-the-freenet-project-use-and-mention-ai-tools}

Freenet does not require AI, depend on AI, or embed AI into the platform. Users and contributors can
use, build on, or participate in Freenet without interacting with AI in any form.

AI coding tools are, however, used extensively in Freenet's development. They allow a small team to
implement, review, and iterate much more quickly than would otherwise be possible.

We evaluate code by the safeguards around it, not by whether it was first written by a person or an
AI tool. Changes go through multiple independent reviews by different AI models, along with unit
tests, integration tests, and simulations of complete networks of Freenet peers before they are
merged. Freenet has bugs; these layers are intended to catch defects and regressions early and help
us find and fix remaining problems quickly.
