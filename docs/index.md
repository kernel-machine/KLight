---
layout: home

hero:
  name: KLight
  text: DMX lighting control for live shows
  tagline: Built to never go dark. Free software for Windows, macOS and Linux.
  image:
    light: /logo-light.svg
    dark: /logo-dark.svg
    alt: KLight
  actions:
    - theme: brand
      text: Your first show
      link: /tutorials/first-show
    - theme: alt
      text: Install
      link: /install
    - theme: alt
      text: GitHub
      link: https://github.com/kernel-machine/KLight

features:
  - title: The lights never go dark
    details: The engine runs on its own, watched by a supervisor that restarts it if it hangs. The interface can fail without stopping the show, and every change is saved as you make it.
    link: /concepts/safety
  - title: Say what you want, not which channel
    details: Ask for "the front wash in amber" or "the moving heads fanned out", and KLight works out the values for each light.
    link: /concepts/intentions
  - title: See it in 3D
    details: The 3D view draws every light as it is sent, beams included. Program the whole show with no lights connected.
    link: /reference/screens/stage
  - title: In time with the music
    details: Chasers and effects follow the tempo you tap, Ableton Link or VirtualDJ.
    link: /concepts/tempo
---

::: warning KLight is in its very first steps
It may still have bugs and has not been proven in real shows yet. Use it with
care at live events: try your show well in advance and keep a backup plan for
the lights.
:::

## See your show before the lights are there

The 3D view draws every light with the color, intensity and position it is
sent: program a whole show on a laptop, on the train, and find it on stage.

![The 3D view of KLight: pars, moving heads and a pixel bar playing a look](./images/shots/stage-3d.png)

## Where to start

- **New to KLight?** Follow [Your first show](/tutorials/first-show): from an
  empty show to lights you control.
- **Need to do something specific?** The [how-to guides](/how-to/programming/cue-lists)
  have one task per page.
- **Looking for what a button does?** The [reference](/reference/screens/fixtures)
  describes every screen.
- **Want to know why it works this way?** Read the [concepts](/concepts/intentions).
