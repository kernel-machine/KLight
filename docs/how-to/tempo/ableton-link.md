---
title: "Sync DMX lights with Ableton Link"
description: "Keep your light show in time with Ableton Live and other Link apps: KLight follows the tempo and the bar of the Link session on your network."
---

# Follow Ableton Link

[Ableton Link](https://www.ableton.com/link/) shares tempo and bars between
apps on the same network: Ableton Live and many other music apps.

1. In **Devices**, set **Tempo source** to **Ableton Link**.
2. KLight joins the Link session of the local network and follows its tempo
   and its bar. The status bar shows the number of peers.

KLight never changes the tempo of the others. If it is the first to join, the
session starts at the tempo KLight shows then.

A chaser in beats then changes step on the beat of Live, and starts its bars
with it.

## Tap and Sync

A tap takes over: KLight keeps your tempo until you press **Sync**. See [Tap
the tempo](/how-to/tempo/tap#a-tap-takes-over).

## Network

Link uses UDP multicast (224.76.78.75, port 20808) on the local network:

- allow it in the firewall;
- use a network that lets devices see each other. Guest Wi-Fi often does not.

If the network goes away, the tempo keeps running at its last value, and
KLight locks again when the network is back.
