# banto on macOS: what daily use and the terminals showed (2026-11)

Moved here from the README on 2026-12-24. The keys that need an iTerm2 setting are in
[docs/keys.md](../keys.md).

macOS is in daily use. Since 2026-11-26 the maintainer's everyday banto has
been a build of main on an Apple silicon Mac, in Ghostty 1.4.0. Resume (across banto
restarts too), brigades with Claude and Codex Workers and a Goinkyo, the list
following session files, the pane keys (newline, word delete and move, the prefix),
copying text out of a pane, and the bell and the desktop notification work there;
Ghostty needs `bell-features = system` for the bell to make a sound. v0.1.0 and
v0.3.0 installed with `install.sh` with no Gatekeeper prompt. With v0.4.0 running,
`install.sh` refused to replace it and installed once that banto had quit. A pane
hang-up ends Claude and Codex in under a second, and a child that ignores it is
force-killed 5 s later. A browser-downloaded v0.4.0 was blocked by Gatekeeper until
its quarantine attribute was removed. Terminal.app and iTerm2, each at its default
settings (2026-11-30), draw banto correctly and run the prefix, and neither shows
the desktop notification: both swallow the OSC 777 without printing anything.
Terminal.app's bell bounces and badges the Dock icon but makes no sound until
Audible bell is ticked (Profiles → Advanced → Bell); iTerm2's sounds at its defaults
but neither bounces nor badges the icon. While Japanese text is being
composed in Terminal.app, the rest of that line, the pane border included, is
pushed right until the text is committed.
