# Decision (2026-12-02): agent homes follow the agent environment

banto no longer accepts its own `claude_home` and `codex_home` settings or public
home flags. Set `CLAUDE_CONFIG_DIR` or `CODEX_HOME` before starting banto; without
one, the agent's default home is used. The UI refuses relative variable values.
The internal hand-off to `_mcp` remains. The behaviour is in
[MCP mediation server](mcp-mediation-server.md).

Separate homes let the list, resume, relay wake, hook trust and duplicate-resume
check consult a different home from the pane. In particular, the same thread ID in
both homes can defeat the duplicate-resume check.

- A warning alone leaves that guarantee broken.
- Refusing a mismatch leaves an override that can effectively only name the default.
- Passing a home to panes changes where Claude keeps `.claude.json`, splitting trust
  and account records, and makes banto decide where the agent keeps its home.
