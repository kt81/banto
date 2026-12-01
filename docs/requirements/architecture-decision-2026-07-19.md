# Architecture decision (2026-07-19)

*Status (2026-11-13): superseded by the 2026-07-22 entry (banto became a
multiplexer after all) and, for its "external terminal control", retired by the
2026-11-13 entry. Kept as the record of what banto started as.*

**TUI launcher + external terminal control.** No built-in multiplexer.
banto does no terminal emulation of its own; resuming is delegated to a real
terminal (psmux / Windows Terminal). `banto-core` (lib) and `banto` (bin:
TUI/CLI) are separated so that a future Tauri GUI or a "single-screen
switcher" built-in view (portable-pty + tui-term) can evolve on the same core.

