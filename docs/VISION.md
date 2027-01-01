# Vision

**If you can see it on a PC, you should be able to build it with Mara, and it should be lighter and faster than it would be with any comparable toolkit.**

This page defines the direction of the project. If another document, comment, or example conflicts with it, this document takes precedence.

## Goals

### Show anything

Mara is meant to render anything you can build on a desktop, not just standard application windows: overlays, taskbars, desktop widgets, custom shaders, and effects that do not fit into a fixed component library. Nothing visual should be fundamentally out of reach.

At a minimum, Mara aims to match what [Tauri](https://tauri.app) and a modern web page can render, without shipping a browser engine. When something cannot be drawn today, it is treated as a gap to track in [STATE.md](STATE.md) rather than a permanent limitation of the core architecture.

### Lighter and faster

Mara aims to beat comparable toolkits (such as Iced and egui) on the metrics that matter in practice: private memory, idle CPU, GPU usage, build time, build artifact size, and runtime speed. That is a goal, not an unverified claim. Measurements and comparisons are tracked in [ROADMAP.md](ROADMAP.md).

### A foundation, not a rigid widget kit

Mara is not a preset app template system. It gives you composable primitives for layout, painting, text, animation, and custom effects so you can build whatever interface you need.

### Core principles

- **Windows and Linux first.** macOS will follow once there is hardware available to test it properly.
- **Zero CPU when idle.** The event loop sleeps until input, a timer, or an explicit wakeup arrives.
- **Visual craft.** Clean antialiasing, crisp pixel snapping, smooth motion, and attention to detail at every scale factor.
- **No HTML or CSS engine.** Native Rust APIs and native rendering throughout.
- **Ergonomic Rust.** Plain functions, concrete types, and readable compiler errors for both humans and coding agents.

## What this means in practice

- Mara does not dictate what your application looks like or what kind of program it is.
- Standard widgets (buttons, text fields, lists, tables, dialogs) are included for convenience. You can restyle them, replace their parts, or skip them entirely.
- Domain-specific UI patterns (such as chat bubbles or profile cards) do not belong in the framework.
- You only pay for what you use. A lightweight taskbar or overlay stays small even though Mara supports 3D scenes and custom shaders behind opt-in features.
- Benchmarks compare like for like: a small window against a small window, a 3D scene against a 3D scene.
- Mara focuses on presentation, layout, and input. Application logic (such as querying OS processes or controlling system volume) belongs in the application. Mara is also not a game engine and does not aim to provide physics or level editors.

## Examples are not goals

Specific applications (such as a chat client, password manager, taskbar, or game overlay) are useful stress tests, not the scope of the framework. Before adding a new feature, ask:

- Does it let Mara render something new, or make it lighter or faster?
- Would very different kinds of programs benefit from it (for example, an overlay, a drawing tool, and a taskbar)?

## Open questions

- Which built-in widgets should be included in `mara-widgets`, and how far their default behavior should go.

The planned order of work is in [ROADMAP.md](ROADMAP.md).
