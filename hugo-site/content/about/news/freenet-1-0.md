+++
title = "Freenet 1.0"
date = 2026-12-25T09:00:00-06:00
author = "Ian Clarke"
author_link = "https://x.com/sanity"
tags = ["announcement"]
release = "v1.0.0"
description = "Freenet 1.0 is out: a decentralized replacement for the World Wide Web, hosted collectively by the computers of its users."
summary = "Freenet 1.0 is out: a decentralized replacement for the World Wide Web, hosted collectively by the computers of its users."
+++

*December 25, 2026 · Ian Clarke*

Today we're releasing Freenet 1.0.

Freenet is a decentralized replacement for the World Wide Web. It allows developers to build
real-time applications without servers, and without giving anyone, including the application's
creator, inherent control over its users.

People reach Freenet the same way they reach the web: through a web browser, or through native apps
that talk to Freenet's API. Every website runs on servers that someone owns, pays for, and controls.
Freenet apps need no servers. Freenet is a collective of its users: everyone running a node
contributes a little bandwidth, storage, and processing power, and together those computers host
every app on the network. Developers write an app, publish it to Freenet, and people load it
straight from the network. As more people use an app, more peers hold and serve its data, so
capacity grows with demand.

People are already building their own systems on it: group chat (River), forums and imageboards
(Fora), games like FreeChess and a shared 3D voxel world (VoxRedux), a collaborative pixel canvas
(FreePlace), encrypted file transfer (FreeHole), microblogging (Freebird), search (clover-search),
and dozens of blogs and independent publications. You can browse over 180 of them on
[Atlas](https://atlas.freenet.org/), a discovery directory built on Freenet.

### Why 1.0?

The network has now been up and running for a year. We've spent that year finding and fixing bugs,
improving performance, and learning how routing and synchronization behave under real-world
conditions.

In many respects Freenet is still experimental. As our whitepaper notes, there are plenty of things
we'd like to improve, open problems left to solve, and undoubtedly plenty of bugs we haven't
discovered yet. I think we're ready for a larger audience, though. In fact, we need one: some things
you can't learn about a decentralized network until enough people are using it. If that exposes
problems we haven't anticipated, we'll fix them.

### What does 1.0 mean for developers?

1.0 is a commitment to backwards compatibility for applications. We'll keep improving the contract
and delegate interfaces, but in ways that preserve compatibility with contracts already deployed on
the network. You can build on Freenet today with confidence that your app will keep working as
Freenet evolves.

To read more about the design, see the [Freenet whitepaper](/whitepaper/), or check out the
[Quickstart](/quickstart/), [Tutorial](/build/manual/tutorial/), and [Manual](/build/manual/) to get
started.

### Get involved

You can [try Freenet in your browser](/try/) through a gateway we host, or [download and run your
own node](/quickstart/).

If you'd like to meet other Freenet users and developers, come and join us on
[River](https://river.freenet.org/), our decentralized group chat application.

Finally, I'd like to thank everyone who has contributed to Freenet, whether by writing code, running
a node, reporting bugs, donating money, or helping to spread the word.

Merry Christmas!

Ian Clarke<br>
Founder, Freenet
