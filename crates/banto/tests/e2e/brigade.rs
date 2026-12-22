//! A brigade formed the way the operator forms one: `B` on a session in the
//! list. banto opens the Director's pane on that session and a pane for each
//! Worker with its default arguments, and writes the members to its database.
//! Judged by banto's own records (the database) and the panes on its screen,
//! never by what an agent draws inside one.

use std::time::Instant;

use banto_core::model::{
    AgentKind, BrigadeId, BrigadeMember, BrigadeRole, DIRECTOR_TOKEN, SessionId,
};
use banto_io::store::Store;
use serde_json::Value;

use crate::driver::{Key, Place, Ui};
use crate::env::Sandbox;
use crate::mcp;

pub struct Brigade {
    pub id: BrigadeId,
    /// When `B` was sent: every member's agent started after it, so none may be
    /// ended before [`crate::driver::YOUNG`] has passed since.
    pub formed_at: Instant,
    /// A reader of the database the UI writes, at the schema it migrated to.
    store: Store,
}

impl Brigade {
    /// Presses `B` with the list's selected row on `director`, and waits until
    /// the database holds a brigade with that session as its Director and the
    /// keys have moved to a pane, where banto puts them after forming one. The
    /// next key the scenario sends goes to that pane unless it moves them back
    /// (`F2`, [`Place::Pane`]).
    pub fn form(ui: &mut Ui, sandbox: &Sandbox, director: &SessionId) -> Brigade {
        let store = Store::open_current(&sandbox.db())
            .unwrap_or_else(|error| panic!("cannot read the UI's database: {error}"));
        let formed_at = Instant::now();
        let mut found = None;
        ui.press(
            Place::List,
            Key::Char('B'),
            "a brigade under the selected session, with the keys in a pane",
            |screen| {
                if found.is_none() {
                    found = match store.brigade_of_session(director) {
                        Ok(Some((id, _, BrigadeRole::Director))) => Some(id),
                        Ok(Some((_, _, role))) => panic!("the session joined as a {role:?}"),
                        Ok(None) => None,
                        Err(error) => panic!("cannot read the brigade: {error}"),
                    };
                }
                found.is_some() && Place::Pane.shown(screen)
            },
        );
        Brigade {
            id: found.expect("the wait ends only with a brigade"),
            formed_at,
            store,
        }
    }

    /// The brigade `director` leads, if banto has written one by now. Presses
    /// nothing: for a scenario that answers banto's dialogs itself between `B` and
    /// the brigade (`formed_at` is when it pressed `B`).
    pub fn find(sandbox: &Sandbox, director: &SessionId, formed_at: Instant) -> Option<Brigade> {
        let store = Store::open_current(&sandbox.db())
            .unwrap_or_else(|error| panic!("cannot read the UI's database: {error}"));
        match store.brigade_of_session(director) {
            Ok(Some((id, _, BrigadeRole::Director))) => Some(Brigade {
                id,
                formed_at,
                store,
            }),
            Ok(Some((_, _, role))) => panic!("the session joined as a {role:?}"),
            Ok(None) => None,
            Err(error) => panic!("cannot read the brigade: {error}"),
        }
    }

    /// The tokens of the brigade's members, in the order they joined.
    pub fn tokens(&self) -> Vec<String> {
        self.store
            .brigade_members_in_join_order(self.id)
            .expect("read the members")
            .into_iter()
            .map(|member| member.token)
            .collect()
    }

    /// Waits until banto has recorded `token`'s session, and returns it. A
    /// Worker's pane opens before its agent has a session; banto finds the
    /// session from the agent's process and writes it then.
    pub fn session_of(&self, ui: &mut Ui, token: &str) -> SessionId {
        let mut session = None;
        ui.wait_for(&format!("{token}'s session in the database"), |_| {
            session = self.member(token).and_then(|member| member.session_id);
            session.is_some()
        });
        session.expect("the wait ends only with a session")
    }

    /// `token`'s row as banto has it now, or `None` while it has none.
    pub fn member(&self, token: &str) -> Option<BrigadeMember> {
        self.store
            .brigade_members(self.id)
            .expect("read the members")
            .into_iter()
            .find(|member| member.token == token)
    }

    /// Calls `tool` as the member `token`, on a second copy of that member's own
    /// MCP server (`mcp/brigade.rs`): how a scenario puts a message into the brigade
    /// without typing into an agent.
    pub fn call_as(
        &self,
        sandbox: &Sandbox,
        token: &str,
        tool: &str,
        arguments: Value,
    ) -> (String, bool) {
        let member = self
            .member(token)
            .unwrap_or_else(|| panic!("no member {token} in brigade {}", self.id));
        // Codex and agy members have no config file of their own: their agent starts
        // the server from an override of the launch (Codex) or a registration (agy).
        if matches!(member.agent, Some(AgentKind::Codex | AgentKind::Agy)) {
            let server = mcp::codex_member_server(sandbox, self.id, token, member.role);
            return mcp::call_server(sandbox, server, tool, arguments);
        }
        let config = mcp::member_config(sandbox, self.id, token);
        mcp::call_tool(sandbox, &config, tool, arguments)
    }

    /// Whether an agy member's hook holds its turn waiting for mail: the `Stop`
    /// hold of a Director, the `PostInvocation` hold of a Worker. banto's own
    /// record of it (the member row), which is what wakes the member.
    pub fn agy_hold_armed(&self, token: &str) -> bool {
        self.store
            .agy_director_view(self.id, token)
            .expect("read the hold")
            .is_some_and(|view| view.hold_armed)
    }

    /// One line per member of what banto's own rows say of an agy member's hold and
    /// turn, and whether it has mail it has not read: what a red scenario prints, as
    /// the screen cannot tell a hold nobody woke from a wake agy did not take.
    pub fn describe_agy_members(&self) -> String {
        self.tokens()
            .iter()
            .map(|token| {
                let role = BrigadeRole::of_member_token(token).expect("a member token");
                format!(
                    "{token}: view={:?} unseen_mail={:?}",
                    self.store.agy_director_view(self.id, token),
                    self.store.has_unseen_brigade_messages(self.id, token, role),
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// The value `token`'s MCP server is started with for `flag`, as banto
    /// wrote it into the member's config.
    pub fn server_arg(&self, sandbox: &Sandbox, token: &str, flag: &str) -> Option<String> {
        let (_, args) = mcp::server_command(&mcp::member_config(sandbox, self.id, token));
        let at = args.iter().position(|arg| arg == flag)?;
        args.get(at + 1).cloned()
    }

    /// [`Brigade::call_as`] the Director.
    pub fn call_as_director(&self, sandbox: &Sandbox, tool: &str, arguments: Value) -> String {
        let (text, error) = self.call_as(sandbox, DIRECTOR_TOKEN, tool, arguments);
        assert!(!error, "{tool} failed: {text}");
        text
    }
}

/// The activity word on the title row of `token`'s tile (`┌ worker-1 ─── Claude
/// · busy ─┐`): busy, waiting or idle, as banto reads the member's agent. `None`
/// while the tile is not on screen or shows no word.
pub fn tile_word(screen: &str, token: &str) -> Option<&'static str> {
    let label = format!("\u{250c} {token} ");
    screen.lines().find_map(|line| {
        let title = &line[line.find(&label)?..];
        let title = &title[..title.find('\u{2510}').unwrap_or(title.len())];
        ["busy", "waiting", "idle"]
            .into_iter()
            .find(|word| title.contains(&format!("\u{b7} {word}")))
    })
}
