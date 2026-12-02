# Resuming a Codex turn cut off by a pane hang-up (2026-12-01)

What happens to a cut turn's rollout, the resumed pane's OSC 7501 state, and a
queued wake when Codex is resumed without typing?

**Measured:** one throwaway session, codex-cli 0.172.0 on Windows, driven through
the repository's `ptydrv` and ConPTY. No banto MCP server or brigade was attached.
The create and resume arguments used banto's notification overrides, including
non-boolean `-c` values; no model or effort was specified:

```text
codex -c 'tui.notifications=["approval-requested","async-question","plan-mode-prompt"]' -c 'tui.notification_method="bel"' -c 'tui.notification_condition="always"' -C <cwd> <prompt>
codex resume <thread> -c 'tui.notifications=["approval-requested","async-question","plan-mode-prompt"]' -c 'tui.notification_method="bel"' -c 'tui.notification_condition="always"' -C <cwd>
codex queue --thread <thread> --message <nudge>
```

The first prompt requested a 120 s sleep. After the shell tool call was recorded,
the driver hung up the PTY, as banto closes a pane; the driver did not kill the
child. The same thread was resumed, with no typing. At 12 s after resume launch,
the relay-shaped queue command was sent; the rollout was watched for 25 s after
that, then the resumed pane was hung up.

## Results

- **Lifecycle markers**, relative to the first `task_started`: `task_started` at
  0 s, then another `task_started` at +27.206 s. There was no end marker between
  them or during the 25 s observation after the queue. The second start was
  about 8.2 s after the queue command began.
- **Resume:** the rollout gained no bytes between the hang-up and the queue, so
  resume wrote no line during that interval. The queue returned success.
- **Resumed pane's OSC 7501**, relative to driver launch: `working` at +2.091 s,
  `idle` at +2.417 s, and `working` at +20.310 s. Times are those of the output
  chunks containing the sequences. A new turn started without anyone typing.

## Limits

The hang-up was before the requested sleep could finish; the sleep's child
process was not independently checked. The `check_messages` destination named by
the nudge was not connected. This was one run, on Windows only.
