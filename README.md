# Maverick-8C

A mobile-first 3D modeling application built with Rust.

## Current milestone: viewport foundation

The first application milestone establishes a working 3D viewport with:

- A default cube at the world origin.
- A perspective workspace grid with X, Y, and Z axes.
- An orbit camera with bounded zoom.
- Desktop mouse controls and Android touch gesture handling.
- Ray-based cube selection with visible selection feedback.
- A minimal viewport HUD showing the current mode and navigation hints.

## Run locally

Install the stable Rust toolchain, then run:

```sh
cargo run
```

## Viewport controls

| Action | Desktop | Touch |
| --- | --- | --- |
| Orbit | Left mouse drag | One-finger drag |
| Pan | Right mouse drag | Two-finger drag |
| Zoom | Mouse wheel | Pinch |
| Select cube | Left click | Tap |

## Project direction

The viewport is being built as the foundation for object editing, mesh selection, transforms, and the mobile modeling workflow. Android packaging and device-level performance validation are subsequent setup tasks; this initial commit is the interactive rendering prototype, not a finished Android release.
