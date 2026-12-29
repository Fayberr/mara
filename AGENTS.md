# Notes for coding agents

Read [CONTRIBUTING.md](CONTRIBUTING.md) before changing anything. It applies to agents the same way it applies to people. [docs/VISION.md](docs/VISION.md) explains what Mara is for, and [docs/AGENT_GUIDE.md](docs/AGENT_GUIDE.md) is a condensed API reference.

These are the points that are easiest to get wrong:

- Build with `scripts/cargo`, never plain `cargo`. Do not run `cargo clean`, and do not delete build folders that are not yours.
- Run builds and tests in the foreground, and do not finish while one is still running.
- Edit only the paths your task names.
- Never write your own suggestion down as a decision.
- Run graphical tests headless. Never open windows, dialogs or sounds on a desktop someone is using.
- Look at the pictures you produce, enlarged, before calling anything done.
