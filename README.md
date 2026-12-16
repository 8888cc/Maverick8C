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

The viewport is being built as the foundation for object editing, mesh selection, transforms, and the mobile modeling workflow. Android packaging and device-level performance validation are still in progress; this is not yet a finished Android release.

## Android integration

The repository now includes Miniquad Java-injection configuration and an Android Storage Access Framework adapter under `java/`. The adapter is designed to open user-selected documents and create destination documents without broad storage permissions.

The Android adapter is infrastructure only at this stage: the Rust JNI callbacks and the File menu integration are the next implementation step. Until those are connected, the existing in-app file browser remains the active import/export workflow.

An Android APK build can be run with the Miniquad-compatible `cargo-quad-apk` toolchain:

```sh
cargo quad-apk build --release --target aarch64-linux-android
```

## Workspace UI

The workspace uses a Blender-inspired desktop layout adapted for touch devices:

- Main menu and workspace tabs across the top.
- Vertical tool shelf beside the viewport.
- Docked Outliner and Properties areas on wide displays.
- Timeline dock along the bottom.
- Object/Edit mode selector and viewport status bar.
- Adjustable UI scale (55%–160%) from the display settings button or keyboard `+` / `-`.
- Tool shortcuts: `Q` select, `G` move, `R` rotate, `S` scale, and `Tab` toggle Object/Edit mode.

The current UI pass establishes the layout and interaction shell. Tool operations, persistence of display preferences, and full Blender-style panel behavior are subsequent implementation work.

## Local AI / MCP integration

Maverick-8C is adding a local-first Model Context Protocol (MCP) interface. The protocol core exposes a bounded modeling-command queue and validated tools for adding primitives, transforming objects, and extruding the selected face. Scene mutations are designed to be applied by the render thread rather than a network thread.

The MCP core is the first integration layer; the Android LAN transport, pairing UI, and connection controls are separate follow-up work. Until those are added, this build does not yet accept connections from AI clients. The intended deployment is same-network only, with explicit pairing and no VPS, hosted relay, or subscription.
