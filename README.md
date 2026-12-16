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


## Local AI connection (MCP)

Maverick-8C includes an optional, local-network MCP server. Open **AI MCP** in the top bar and start the server while the phone and the compatible AI client are on the same Wi-Fi network. The panel displays the MCP endpoint and a cryptographically random bearer pairing token. Keep that token private; anyone holding it can edit the open scene. Stopping the server revokes the current token.

The server binds to the active local IPv4 interface on port 8765 and does not use a VPS, hosted relay, cloud account, or paid service. Use a trusted private Wi-Fi network: the HTTP connection is not encrypted, so do not use the pairing token on public or untrusted Wi-Fi. It requires the client to send Streamable HTTP JSON-RPC requests to `/mcp` with `Authorization: Bearer <token>`, `Content-Type: application/json`, and `Accept: application/json, text/event-stream`. After initialization, clients must send `MCP-Protocol-Version: 2025-11-25`. The server rejects remote browser origins, oversized requests, unauthenticated calls, and unsupported methods.

Available tools include adding primitives, creating custom polygon meshes, transforming objects, selecting faces, extruding faces, adding a humanoid armature, and generating automatic weights. Commands are validated and queued; the app's render thread applies scene changes and records undo snapshots. This does not enable arbitrary code execution or direct filesystem access.

**Client compatibility:** use an MCP client that supports Streamable HTTP and custom endpoint + bearer-token authentication. The ChatGPT mobile app does not automatically connect to arbitrary private-LAN MCP endpoints; an MCP-capable client/connector is required. Cloud AI services also cannot reach this private endpoint unless they have a supported local-network bridge.
