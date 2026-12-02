---
title: "Running a River room anyone can join"
description: "What happens when you let anyone join your River room, what you are responsible for, and the tools you have when something goes wrong."
date: 2026-12-01
draft: false
---

When you tick **Anyone can join** on a public River room, people no longer need an
invitation. A newcomer's browser solves a small puzzle, usually in a few seconds,
and they are in. That is the whole point, and it also means anyone at all can
post in your room, including people who mean harm.

**Nobody moderates your room except you and the people you choose.** River does
not set up a moderator for you. Read this page before you open a room, and keep
it handy.

## What newcomers can and cannot do

Someone who joins by solving the puzzle is a **newcomer** until a member of the
room sponsors them.

- A newcomer can read the room, post, react and set a nickname.
- A newcomer cannot invite anyone, send direct messages, or ban anyone.
- The room keeps only a newcomer's **2 most recent messages** (1 in very small
  rooms). When they post another, their oldest drops out of the room. River tells
  them so.
- Only a limited number of newcomers fit at once (8 by default), and their
  messages can fill at most a tenth of the room's recent history, so they can
  never push the members' own messages out.

When the newcomer slots are full, new people see "room full" until a slot frees
up. Newcomers are listed in their own group in the members panel, marked "new".

## Your tools

You find all of these in the room's settings, or on a newcomer's message or row
in the members panel. They work only on a device that holds your owner key.

| What happened | What to do |
|---|---|
| One newcomer is posting junk or abuse | **Ban newcomer**, from their message's menu or their row in the members panel. Their messages disappear from the room. |
| You want help moderating | Make trusted members your **deputies**. Your deputies can ban newcomers too. |
| Many newcomers arrive at once (a raid) | **Make joining harder**. It makes the puzzle harder and starts a new round: every current newcomer and their messages are removed, and puzzles solved before now stop working. On a phone the harder puzzle usually takes under a minute, sometimes a few minutes. |
| The puzzle is already as hard as it goes | **New puzzle round**. Same clearing, without making the puzzle harder. |
| Things are calm again | **Make easier again** returns the puzzle to the default. Nobody is removed. |
| You want to stop it altogether | Untick **Anyone can join**. Every newcomer, their messages and the newcomer bans are cleared, and joining needs an invitation again. Your members are not affected. |

River shows you a notice on an open room when the newcomer slots fill up or
several newcomers are banned in a short time. That is your cue to look.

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

- **Anyone with the link can read a public room**, and opening it makes it much
  easier for strangers to find. Everything already in the room is visible to
  them.
- **Sponsoring a newcomer** (making them a full member) currently needs the
  `riverctl member sponsor` command; it is not in the app yet.
- An automatic moderator for River rooms exists but is not yet something you can
  install yourself. Until it is, plan to check on your room, and give deputies
  to people you trust in other time zones.
