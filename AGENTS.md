# Notes for coding agents

Read [CONTRIBUTING.md](CONTRIBUTING.md) before making changes; the same standards apply to automated and human contributors. Read [docs/VISION.md](docs/VISION.md) for the project's direction and [docs/AGENT_GUIDE.md](docs/AGENT_GUIDE.md) for a condensed API reference.

Key guidelines:

- Build and test in the foreground with `cargo` (or `scripts/check` for the full workspace verification gate), and wait for builds and tests to finish before concluding.
- Keep edits scoped to the requested task and avoid modifying unrelated files.
- Do not record unapproved suggestions as settled design decisions.
- Run graphical and UI tests headlessly (via `mara-testing`, `mara-headless`, or `tools/shot` under Xvfb). Never open interactive windows, dialogs, or audio on a user's desktop session.
- Inspect rendered PNG outputs enlarged before marking visual changes complete.
