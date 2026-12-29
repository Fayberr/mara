# What Mara is

**If you can see it on a PC, you should be able to build it with Mara, and it should be lighter and faster than it would be with any comparable toolkit.**

This page sets the direction of the project. If another document, comment, or example disagrees with it, this page is right and the other one needs fixing.

## Goals

### Show anything

I want Mara to show everything you can imagine on a PC, not just apps: overlays, a taskbar, replacements for parts of Windows, effects, and things nobody has thought of yet. Nothing visual should be impossible.

This comes from experience. While moving an app to another Rust toolkit, I kept running into visuals it couldn't draw. I don't want Mara to have walls like that. At the very least it should manage anything [Tauri](https://tauri.app) can, which means anything a web page can show, without shipping a browser.

So "Mara cannot show that" is never a final answer. It is a gap: it gets written down in [STATE.md](STATE.md), and nothing in the core may be built in a way that rules that kind of picture out for good.

### Lighter and faster

I want Mara to be better than its competitors, such as Iced and egui, on every number that matters: memory, CPU, GPU, build time, build folder size, and speed. That is a goal, not a claim. Nothing is called better here unless it was measured, and the current numbers are in [ROADMAP.md](ROADMAP.md).

### Not a kit of ready-made parts

Mara is not a website builder for desktop apps. It shouldn't push you into snapping finished blocks together. It gives you the means to draw and arrange whatever you want.

### From the start

- Windows and Linux. macOS follows once there is a Mac to test on.
- No CPU use when nothing happens.
- Smooth animation, smooth edges, and care for small details.
- No HTML or CSS engine.
- Pleasant to write in Rust, for people and for coding agents.

## What this means in practice

- Mara does not decide what your program looks like or what kind of program it is.
- Buttons, text fields, lists, and the like are included for convenience. You can restyle them or ignore them. They are not the point of the project.
- Parts that belong to one kind of app, such as profile cards or chat bubbles, do not belong in Mara, not even as templates.
- You only pay for what you use. A small taskbar stays tiny even though Mara can do much more, and heavy abilities are optional.
- Comparisons are like for like: a small window against a small window, a 3D scene against a 3D scene.
- Mara shows things and puts them in the right place on the screen. What a program does, such as listing running programs or changing the volume, is that program's job. Mara is also not a game engine: no physics, no levels.

## Examples are not goals

When a program is mentioned here or in an issue (a chat client, a password manager, a taskbar, a game overlay), it is an example of something that has to be possible. Mara is not built for any one of them.

It is easy to get this wrong: take one example as the target and spend weeks on the parts that only it needs, while things that many programs need stay missing. Before starting a piece of work, ask:

- Does it let Mara show something new, or make it lighter or faster? If it does neither, it is probably not worth doing.
- Would very different programs need it? Think of a game overlay, a drawing program, and a taskbar, not three kinds of chat app.

## Still open

- How real 3D should work.
- Which ordinary parts should be included, and how far each of them should go.

The order of work is in [ROADMAP.md](ROADMAP.md).
