---
title: "Running a River room anyone can join"
description: "What happens when you let anyone join your River room, what you are responsible for, and the tools you have when something goes wrong."
date: 2026-12-01
draft: false
---

When you tick **Anyone can join (needs moderation)** on a public River room,
people no longer need an invitation. A newcomer's browser solves a small puzzle,
usually in a few seconds, and they are in. That is the whole point, and it also
means anyone at all can post in your room, including people who mean harm.

**Nobody moderates your room except you and the people you choose.** River does
not set up a moderator for you. Read this page before you open a room, and keep
it handy.

## What newcomers can and cannot do

Someone who joins by solving the puzzle is a **newcomer** until a member of the
room sponsors them.

- A newcomer can read the room, post, react and set a nickname.
- A newcomer cannot invite anyone, send direct messages, or ban anyone.
- The room keeps only a newcomer's **2 most recent messages**. Reactions and
  edits count as messages here. When they post another, their oldest drops out
  of the room. River tells them so. (In a room set to keep fewer than 20
  messages of history, the limit is 1.)
- Newcomers share a small part of the room: by default up to 8 newcomers, and
  at most a tenth of the room's recent history (set when you open the room).
  Members always keep at least nine tenths of the history.

When the newcomer slots are full, a new newcomer takes the place of the one who
has been quiet longest, along with that person's messages. Nobody is turned
away in the ordinary way. This also means a flood of new identities can push
real newcomers out of the room. Newcomers are listed in their own group in the
members panel, marked "new". A newcomer can pick a name like yours or a
deputy's; the panel marks a likely copy with a warning sign.

## Your tools

You find these in the room's settings, on a newcomer's message, or on their row
in the members panel. The room settings work only on a device that holds your
owner key.

| What happened | What to do |
|---|---|
| One newcomer is posting junk or abuse | **Ban newcomer**, from their message's menu or the **Ban** button on their row in the members panel. Their messages disappear from the room. |
| You want help moderating | Make trusted members your **deputies** (click a member, then **Deputize**). A deputy you appoint can ban newcomers from their own device. They can also ban full members, so choose people you trust. |
| Many newcomers arrive at once (a raid) | **Make joining harder**. It makes the puzzle harder and starts a new round: every current newcomer and their messages are removed, including people who meant well, and puzzles solved before now stop working. The first step takes a phone about 10 seconds; at the hardest step it usually takes under a minute, sometimes a few minutes. |
| You want to clear the newcomers without making it harder | **New puzzle round**. Same clearing, same difficulty. |
| Things are calm again | **Make easier again** returns the puzzle to the default. Nobody is removed. |
| You want to stop it altogether | Untick **Anyone can join**. Every newcomer, their messages and the newcomer bans are cleared, and joining needs an invitation again. Your members are not affected. |

Opening a room raises its member ban limit to at least 100. Banned newcomers
stay banned when you start a new puzzle round. The newcomer
ban list holds 16 bans by default. When it is full, the oldest ban is dropped to
make room, River tells you which, and that person can come back.

### The notice

River shows you, and your deputies, a notice on an open room when:

- **Many newcomers are being pushed out.** At default settings that is 17 or
  more different newcomers pushed out of the slots in 10 minutes: a sign of
  a flood of new identities crowding out real newcomers. A few newcomers
  chatting back and forth do not trigger it.
- **3 or more newcomers were banned in the last 10 minutes.** The room may be
  under attack; consider making joining harder.
- **New people are being turned away.** This happens only in unusual cases,
  such as the newcomer slots being held by messages dated in the future. The
  visitor sees "This room has no free spot for a new person right now."

River can only count what it sees while the room is open on your screen, so a
flood that happens while the room is in a background tab may show up late or
not at all. You can dismiss the notice; it comes back if the problem happens
again. Only you get the link to the room settings; deputies are told what the
owner can do.

## What a ban can and cannot do

A ban removes the person and their messages from the room for everyone who loads
it afterwards. It cannot take back what has already left the room:

- people who already read a message may have copied it or taken a screenshot;
- other computers may still hold an older copy of the room for a while;
- anything archived outside the room is beyond your reach.

A banned newcomer can come back with a new identity by solving the puzzle again.
If someone keeps doing that, make joining harder, or close the room for a while.

## Illegal content

If someone posts something illegal, ban them straight away: that removes the
content from the room. Then consider making joining harder or closing the room
until things settle. Remember that a ban cannot recall copies that have already
left the room (see above).

## Things to know before you open

- **Anyone with the link can read a public room**, and everything already in
  the room is visible to newcomers.
- **Sponsoring a newcomer** (making them a full member) currently needs the
  `riverctl member sponsor` command; it is not in the app yet.
- An automatic moderator for River rooms exists but is not yet something you can
  install yourself. Until it is, plan to check on your room, and give deputies
  to people you trust in other time zones.
