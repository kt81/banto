//! banto binary: a clap CLI whose default action launches the TUI — the session
//! list and the hosted panes together (`embedded::run_emporium`).
//!
//! Agent homes follow `CLAUDE_CONFIG_DIR` / `CODEX_HOME`, then the agent's
//! default (`~/.claude` / `~/.codex`). The UI requires absolute environment
//! values so that each pane reads the same home. `_mcp` receives the resolved
//! homes from its parent because agents need not preserve their environment.
//!
//! Everything under the resolved Claude home, and under the resolved Codex
//! home, is treated as strictly read-only.
//! banto's own database (groups, pins, archive, brigades) lives under
//! `Config.db_path`, falling back to `banto.db` in the data directory. That is
//! `--data-dir`, else `BANTO_DATA_DIR`, else `Config.data_dir`, else
//! `banto_io::data_dir::DataDir::default_root`; one inside an agent's home is
//! refused, as is a `db_path` inside one.
//!
//! `config.toml` itself is located by `banto_io::config::resolve_config_path`'s
//! resolution order. A banto that was itself started by another banto (`_mcp`,
//! `_hook`) is told what its parent resolved and uses that instead of
//! resolving for itself: see [`startup`].
//!
//! `Config.agents` gates which products get discovered at all — resolved
//! once here via `banto_core::config::resolve_agents` into `resolved_agents`
//! and passed down to every entry point, since `session::discover_all` (not
//! any of these) is what actually decides which provider runs. A name in
//! `agents` that is not a product never gets this far: the config refuses it
//! when it is read.

mod agy_cli;
mod agy_hook;
mod agy_launch;
mod archive_cli;
mod briefing;
mod build_info;
mod codex_trust;
mod embedded;
mod exe;
mod help;
mod hook;
mod launch;
mod ledger_cli;
mod line_input;
mod list_json;
mod mcp;
mod memory_cli;
mod memory_import;
mod memory_sync;
mod session;
mod setup;
mod single_instance;
mod startup;
mod wake;

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};

use banto_core::model::{AgentKind, BrigadeRole, NO_TITLE, SessionMeta};
use banto_core::status::AgeThresholds;
use banto_io::agent_versions::{
    read_claude_last_auto_update, read_codex_current_version, read_codex_release_history,
    read_codex_session_version,
};
use banto_io::agy_home::AgyHome;
use banto_io::claude_home::ClaudeHome;
use banto_io::codex_home::CodexHome;
use banto_io::codex_liveness::{SysinfoStartTime, live_thread_ids};
use banto_io::memory::{GitRepository, read_origin_url};
use banto_io::provider::SessionProvider;
use banto_io::provider::codex::CodexProvider;
use banto_io::store::Store;

use session::{Loaded, load_rows, thresholds_from};

// The help texts are `help`'s, not doc comments: a bare `about` takes Cargo.toml's
// description and ignores a doc comment, which is how this one used to say Claude
// Code only. An option's description is a doc comment and must stay one line (see
// `help`): `wrap_help` is off, so a long one prints as one long line.
#[derive(Parser)]
#[command(
    name = "banto",
    version = build_info::version(),
    about = help::ABOUT,
    after_help = help::top(),
)]
struct Cli {
    /// Internal: the Claude home resolved by the parent.
    #[arg(long, global = true, hide = true, value_name = "PATH")]
    claude_home: Option<PathBuf>,

    /// Internal: the Codex home resolved by the parent.
    #[arg(long, global = true, hide = true, value_name = "PATH")]
    codex_home: Option<PathBuf>,

    /// Internal: the agy home (`~/.gemini`) resolved by the parent.
    #[arg(long, global = true, hide = true, value_name = "PATH")]
    gemini_home: Option<PathBuf>,

    /// Use this config.toml instead of searching for one; only `setup` may make it
    #[arg(
        long,
        global = true,
        value_name = "PATH",
        conflicts_with_all = ["parent_config", "parent_no_config"]
    )]
    config: Option<PathBuf>,

    /// Internal: the database path a parent banto resolved. Passed to every
    /// banto process the parent starts (`_mcp`), so none of them
    /// re-resolves it from its own environment and working directory.
    #[arg(long, global = true, hide = true, value_name = "PATH")]
    db_path: Option<PathBuf>,

    /// Same as config `data_dir`; a config `db_path` still decides the database
    //
    // A parent banto also passes the data directory it resolved to every banto it
    // starts (`_mcp`), like `--db-path`: the child then takes this flag alone. Unlike
    // `--config` it is not in conflict with `--parent-config`, which would break
    // every such child.
    #[arg(long, global = true, value_name = "PATH")]
    data_dir: Option<PathBuf>,

    /// Internal: the config file a parent banto loaded, loaded again the same
    /// way. Passed like `--db-path`.
    #[arg(
        long,
        global = true,
        hide = true,
        value_name = "PATH",
        conflicts_with = "parent_no_config"
    )]
    parent_config: Option<PathBuf>,

    /// Internal: the parent banto loaded no config file (defaults).
    #[arg(long, global = true, hide = true)]
    parent_no_config: bool,

    #[command(subcommand)]
    command: Option<Command>,
}

/// What `banto agy` does: put agy's side of a Brigade in place, take it out, or ask.
#[derive(Subcommand)]
enum AgyAction {
    #[command(about = help::AGY_INSTALL_ABOUT)]
    Install,
    #[command(about = help::AGY_UNINSTALL_ABOUT)]
    Uninstall,
    #[command(about = help::AGY_CHECK_ABOUT)]
    Check,
}

/// What `banto memory` does. `Import` is a page of instructions: it takes no argument
/// and has no help of its own, because `memory_import::PAGE` is what both `import` and
/// `import --help` print (`override_help`). Not `arg_required_else_help`, which would
/// print that page to standard error and exit 2.
#[derive(Subcommand)]
enum MemoryAction {
    #[command(
        about = help::MEMORY_LIST_ABOUT,
        after_help = help::memory_see_help("list"),
        after_long_help = help::memory_list_page(),
    )]
    List,
    #[command(
        about = help::MEMORY_SEARCH_ABOUT,
        after_help = help::memory_see_help("search"),
        after_long_help = help::memory_search_page(),
    )]
    Search {
        #[arg(required = true, value_name = "WORD", help = help::WORDS_ARG)]
        words: Vec<String>,
    },
    #[command(about = memory_import::ABOUT, override_help = memory_import::PAGE)]
    Import,
    #[command(
        about = help::MEMORY_SYNC_ABOUT,
        after_help = help::memory_see_help("sync"),
        after_long_help = help::memory_sync_page(),
    )]
    Sync {
        #[arg(long, value_name = "CODE", help = help::YES_FLAG)]
        yes: Option<String>,
    },
}

#[derive(Subcommand)]
enum Command {
    #[command(
        about = help::LIST_ABOUT,
        after_help = help::list_see_help(),
        after_long_help = help::list_page(),
    )]
    List {
        #[arg(long, help = help::JSON_FLAG)]
        json: bool,
    },
    #[command(
        about = help::ledger_about(archive_cli::Direction::Archive),
        after_help = help::ledger_see_help(archive_cli::Direction::Archive),
        after_long_help = help::ledger_page(archive_cli::Direction::Archive),
    )]
    Archive {
        #[arg(required = true, value_name = "ID", help = help::IDS_ARG)]
        ids: Vec<String>,
    },
    #[command(
        about = help::ledger_about(archive_cli::Direction::Unarchive),
        after_help = help::ledger_see_help(archive_cli::Direction::Unarchive),
        after_long_help = help::ledger_page(archive_cli::Direction::Unarchive),
    )]
    Unarchive {
        #[arg(required = true, value_name = "ID", help = help::IDS_ARG)]
        ids: Vec<String>,
    },
    #[command(
        about = help::MEMORY_ABOUT,
        after_help = help::MEMORY_AFTER,
        arg_required_else_help = true
    )]
    Memory {
        #[command(subcommand)]
        action: MemoryAction,
    },
    #[command(about = help::VERSIONS_ABOUT)]
    Versions,
    #[command(about = help::AGY_ABOUT, arg_required_else_help = true)]
    Agy {
        #[command(subcommand)]
        action: AgyAction,
    },
    /// Internal: banto's MCP server on stdio (the brigade Director<->Worker
    /// mediation channel). Spawned by an embedded `claude` via `--mcp-config`;
    /// not meant to be invoked directly.
    #[command(name = "_mcp", hide = true)]
    Mcp {
        /// The calling session's id (echoed by the ping tool; the fallback
        /// used to resolve membership when `--member` is absent, for
        /// `--mcp-config` files written before it existed).
        #[arg(long)]
        session: Option<String>,
        /// The brigade this session belongs to — enables the message tools.
        #[arg(long)]
        brigade: Option<i64>,
        /// This session's banto-owned member token within the brigade
        /// (`director`, `worker-1`, `worker-2`, ..., or `goinkyo`).
        #[arg(long)]
        member: Option<String>,
        /// This session's role in the brigade: `director`, `worker` or `goinkyo`.
        /// Parsed for compatibility with `--mcp-config` files already on
        /// disk; the live role always comes from the store instead.
        #[arg(long)]
        role: Option<String>,
        /// The project whose shared memory this pane reads and writes. With no
        /// `--brigade`, `--member` or `--session`, the server is a standalone
        /// pane's: the memory tools alone, and no database.
        #[arg(long)]
        project_id: Option<String>,
    },
    #[command(about = help::SETUP_ABOUT, after_long_help = help::setup_page())]
    Setup,
    /// Internal: the Codex `SessionStart` hook process (see `crate::hook`'s
    /// module doc). Takes no arguments, deliberately, forever: Codex trusts
    /// a hook by hashing its literal command string, and adding so much as a
    /// flag here would silently break that trust for every brigade launch
    /// site already approved. Member identity travels through
    /// `BANTO_BRIGADE`/`BANTO_MEMBER`/`BANTO_ROLE` in the environment
    /// instead.
    #[command(name = "_hook", hide = true)]
    Hook,
    /// Internal: the agy `PreInvocation` / `Stop` hook process, run through the
    /// `BANTO_AGY_HOOK` variable of an agy pane banto started (see
    /// `banto_core::agy_hook`). Not `_hook`, which is Codex's and takes no
    /// argument forever; this one has none either, because everything it needs is
    /// in the environment.
    #[command(name = "_agy_hook", hide = true)]
    AgyHook,
    /// Internal: banto's MCP server on stdio for an agy pane, run through the
    /// `BANTO_AGY_MCP` variable. The same server as `_mcp`, with its identity
    /// read from the environment (`BANTO_BRIGADE`/`BANTO_MEMBER`/`BANTO_ROLE`) and
    /// the parent's answers from `BANTO_PARENT_*`, because the command agy was
    /// registered with can carry no argument. The project of `--project-id` is
    /// `BANTO_MEMORY_PROJECT_ID`, and `BANTO_MEMORY_ENABLED` says the memory
    /// is on where there is no project to name.
    #[command(name = "_agy_mcp", hide = true)]
    AgyMcp,
}

impl Cli {
    /// `--config` next to a parent's hand-off is a contradiction (banto never
    /// generates it). clap rejects it when both flags sit on the same side of the
    /// subcommand name; a global flag given before the subcommand and another
    /// after it are parsed separately, so this covers that placement too.
    fn check_hand_off_flags(&self) -> std::result::Result<(), &'static str> {
        if self.config.is_some() && (self.parent_config.is_some() || self.parent_no_config) {
            return Err("--config cannot be used with --parent-config or --parent-no-config");
        }
        if (self.claude_home.is_some() || self.codex_home.is_some() || self.gemini_home.is_some())
            && self.parent_config.is_none()
            && !self.parent_no_config
        {
            return Err(
                "--claude-home, --codex-home and --gemini-home are internal; set CLAUDE_CONFIG_DIR or CODEX_HOME before starting banto",
            );
        }
        Ok(())
    }

    fn check_ui_home_variables(&self, env: &startup::Env) -> Result<()> {
        if self.command.is_none() {
            startup::check_agent_home_variables(env)?;
        }
        Ok(())
    }
}

/// What `main` does when resolving the locations failed because of a config
/// file that is there and unusable.
#[derive(Debug, PartialEq, Eq)]
enum ConfigStop {
    /// Print this to stderr and exit 1, before any terminal mode is touched.
    Exit(String),
    /// A `_mcp` process: answer through the refusing server, so the agent that
    /// started it reads why instead of seeing a server that failed to start.
    Serve(String),
}

/// `None` for any other failure, which `main` returns as it always did.
fn config_stop(error: &anyhow::Error, is_mcp: bool) -> Option<ConfigStop> {
    let error = error.downcast_ref::<banto_io::config::ConfigError>()?;
    Some(if is_mcp {
        ConfigStop::Serve(startup::mcp_refusal_message(error))
    } else {
        ConfigStop::Exit(startup::refusal_message(error))
    })
}

fn main() -> Result<()> {
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("_wake")) {
        wake::run();
        return Ok(());
    }
    let cli = Cli::parse();
    if let Err(message) = cli.check_hand_off_flags() {
        use clap::CommandFactory;
        Cli::command()
            .error(clap::error::ErrorKind::ArgumentConflict, message)
            .exit();
    }
    // `Command::Hook` is dispatched before `load_config(...)?` runs at all
    // (and before it can fail): this process is spawned mid-startup of the
    // *operator's own* unrelated Codex session, so a broken --config/
    // BANTO_CONFIG the operator set for some other reason must never take
    // the hook down with it. `hook::run` resolves and loads its own config
    // independently, always leniently.
    if matches!(cli.command, Some(Command::Hook)) {
        hook::run();
        return Ok(());
    }
    // The same for the agy hook, and for the same reason: it runs inside the
    // operator's own agy.
    if matches!(cli.command, Some(Command::AgyHook)) {
        agy_hook::run_hook();
        return Ok(());
    }
    // The import page reads nothing, so it comes before the config does: a session sent
    // here by a broken `config.toml`'s own error message still gets its instructions.
    if matches!(
        cli.command,
        Some(Command::Memory {
            action: MemoryAction::Import
        })
    ) {
        memory_import::run();
        return Ok(());
    }
    let mut inputs = startup::Inputs {
        cli_config: cli.config.clone(),
        cli_claude_home: cli.claude_home.clone(),
        cli_codex_home: cli.codex_home.clone(),
        cli_gemini_home: cli.gemini_home.clone(),
        cli_db_path: cli.db_path.clone(),
        cli_data_dir: cli.data_dir.clone(),
        parent_config: cli.parent_config.clone(),
        parent_no_config: cli.parent_no_config,
        env: startup::Env::from_process(),
        // Optional: a working directory that cannot be read only leaves relative
        // paths as they were given, as before.
        cwd: std::env::current_dir().ok(),
    };
    if matches!(cli.command, Some(Command::AgyMcp)) {
        // No flag can reach this process, so the parent's answers come the way
        // the hook's do.
        inputs.apply_parent_env(|key| std::env::var(key).ok());
    }
    cli.check_ui_home_variables(&inputs.env)?;
    // Before the config is loaded: a named file that is not there yet is the one
    // to make, and loading it strictly would refuse.
    if matches!(cli.command, Some(Command::Setup)) {
        return run_setup(&inputs);
    }
    // Which MCP server this is, if one, is fixed before anything is resolved: a
    // server that cannot serve still lists by it.
    let mcp_start = match &cli.command {
        Some(Command::Mcp {
            session,
            brigade,
            member,
            role,
            project_id,
        }) => Some((
            mcp::TransportKind::Standard,
            mcp::ServerMode::from_flags(
                mcp::Identity {
                    session: session.clone(),
                    brigade: *brigade,
                    member: member.clone(),
                    role: role.as_deref().and_then(BrigadeRole::from_token),
                },
                project_id.clone(),
            ),
        )),
        Some(Command::AgyMcp) => {
            let env = |key: &str| std::env::var_os(key);
            let mode = mcp::ServerMode::from_env(env);
            Some((mcp::TransportKind::agy(&mode, env), mode))
        }
        _ => None,
    };
    // A refusal here lands on an ordinary terminal, before raw mode.
    let (config, resolved) = match startup::resolve(&inputs, startup::Strictness::Strict) {
        Ok(resolved) => resolved,
        Err(error) => {
            return match config_stop(&error, mcp_start.is_some()) {
                Some(ConfigStop::Serve(message)) => match &mcp_start {
                    Some((transport, mode)) => mcp::run_refusing_server(&message, *transport, mode),
                    None => Err(error),
                },
                Some(ConfigStop::Exit(message)) => {
                    eprintln!("{message}");
                    std::process::exit(1);
                }
                None => Err(error),
            };
        }
    };

    let resolved_agents = banto_core::config::resolve_agents(&config.agents);

    if let Some((transport, mode)) = mcp_start {
        if matches!(mode, mcp::ServerMode::Standalone { .. }) {
            startup::check_standalone_data_dir(&inputs, &resolved)?;
        }
        return serve_mcp(&resolved, &config, &resolved_agents, transport, mode);
    }

    match cli.command {
        Some(Command::List { json: true }) => {
            let claude_home = resolved.claude_home()?;
            let codex_home = resolved.codex_home();
            let agy_home = resolved.agy_home();
            let thresholds = thresholds_from(&config.activity);
            list_json::build(
                resolved.db_path()?,
                &ledger_cli::Homes {
                    claude: &claude_home,
                    codex: codex_home.as_ref(),
                    agy: agy_home.as_ref(),
                },
                &thresholds,
                &resolved_agents.enabled,
            )?
            .finish()
        }
        Some(Command::Archive { ids }) => run_archive(
            archive_cli::Direction::Archive,
            &ids,
            &resolved,
            &thresholds_from(&config.activity),
            &resolved_agents.enabled,
        ),
        Some(Command::Unarchive { ids }) => run_archive(
            archive_cli::Direction::Unarchive,
            &ids,
            &resolved,
            &thresholds_from(&config.activity),
            &resolved_agents.enabled,
        ),
        Some(Command::List { json: false }) => {
            let claude_home = resolved.claude_home()?;
            let codex_home = resolved.codex_home();
            let agy_home = resolved.agy_home();
            let thresholds = thresholds_from(&config.activity);
            run_list(
                &claude_home,
                codex_home.as_ref(),
                agy_home.as_ref(),
                &thresholds,
                &resolved_agents.enabled,
            )
        }
        Some(Command::Agy { action }) => run_agy(action, &resolved, &config),
        Some(Command::Memory {
            action: MemoryAction::Sync { yes },
        }) => run_memory_sync(
            yes.as_deref(),
            &resolved,
            config.memory.sync_repository.as_deref(),
            &command_line(&inputs),
        ),
        Some(Command::Memory { action }) => run_memory(&action, &resolved),
        Some(Command::Versions) => {
            let claude_home = resolved.claude_home()?;
            let codex_home = resolved.codex_home();
            run_versions(&claude_home, codex_home.as_ref())
        }
        Some(Command::Mcp { .. } | Command::AgyMcp) => unreachable!("served above"),
        Some(Command::Hook) => unreachable!("Command::Hook returns before load_config runs"),
        Some(Command::AgyHook) => unreachable!("Command::AgyHook returns before load_config runs"),
        Some(Command::Setup) => unreachable!("`setup` returns before the config is read"),
        None => {
            let claude_home = resolved.claude_home()?;
            let codex_home = resolved.codex_home();
            let agy_home = resolved.agy_home();
            let thresholds = thresholds_from(&config.activity);
            // Before the store: opening it migrates, and a migration under a
            // running older banto would leave that one unable to reopen its own
            // database. Only this arm claims; `_mcp` and `_hook` are this UI's
            // own children and open the same database. Held until `run_emporium`
            // returns, shutdown included.
            // Before the claim and the store: backing up and migrating a database
            // can take a while, and a banto replaced meanwhile would otherwise
            // become the baseline (Windows) or resolve to `<path> (deleted)`
            // (Linux); see `exe`.
            let banto_exe = exe::BantoExe::resolve();
            let single_instance::Claim {
                lock: _instance_lock,
                notice: instance_notice,
            } = single_instance::claim_database(resolved.db_path()?)?;
            // `Store`'s write methods take `&mut self` (they wrap a transaction)
            // and the store is shared by the event loop and its executors, so a
            // `RefCell` gives interior mutability without threading `&mut Store`
            // through every handler.
            let store = std::cell::RefCell::new(open_store(&resolved)?);
            embedded::run_emporium(
                &claude_home,
                codex_home.as_ref(),
                agy_home.as_ref(),
                &thresholds,
                &store,
                &embedded::EmporiumSettings {
                    brigade: &config.brigade,
                    keys: &config.keys,
                    kitty_keys: config
                        .keys
                        .kitty_keyboard
                        .asks(cfg!(unix), std::env::var_os("WT_SESSION").is_some()),
                    attention: &config.attention,
                    memory: &config.memory,
                    agent_binaries: &config.agent_binaries,
                    resolved_agents: &resolved_agents,
                    default_agent: config.default_agent,
                    home: inputs.env.home.as_deref(),
                    child: &resolved,
                    pane_env: &startup::pane_env(&inputs, &config, &resolved),
                    exe: &banto_exe,
                    boot_notices: startup::boot_notices(
                        &inputs,
                        &config,
                        &resolved,
                        instance_notice,
                    ),
                },
            )
        }
    }
}

/// Open (creating and migrating if needed) banto's own sqlite database at the
/// resolved path. The UI's only: its children use `Store::open_current`.
fn open_store(resolved: &startup::Resolved) -> Result<Store> {
    Store::open(resolved.db_path()?).context("failed to open banto's database")
}

/// `banto archive` and `banto unarchive`: settle which ids the call means (the
/// arguments, or standard input for a lone `-`), then the shared path.
fn run_archive(
    direction: archive_cli::Direction,
    args: &[String],
    resolved: &startup::Resolved,
    thresholds: &AgeThresholds,
    enabled_agents: &BTreeSet<AgentKind>,
) -> Result<()> {
    let ids = match banto_core::archiving::request(args) {
        Ok(banto_core::archiving::Request::Ids(ids)) => ids,
        Ok(banto_core::archiving::Request::Stdin) => {
            let text = std::io::read_to_string(std::io::stdin())
                .context("failed to read the session ids from standard input")?;
            banto_core::archiving::ids_from_stdin(&text)
        }
        Err(mixed) => {
            use clap::CommandFactory;
            Cli::command()
                .error(clap::error::ErrorKind::ArgumentConflict, mixed)
                .exit()
        }
    };
    let claude_home = resolved.claude_home()?;
    let codex_home = resolved.codex_home();
    let agy_home = resolved.agy_home();
    archive_cli::run(
        direction,
        &ids,
        resolved.db_path()?,
        &ledger_cli::Homes {
            claude: &claude_home,
            codex: codex_home.as_ref(),
            agy: agy_home.as_ref(),
        },
        thresholds,
        enabled_agents,
    )?
    .finish()
}

/// `banto list`: one line per session — activity tag, id, title, cwd. A product
/// whose sessions could not be read is not among them: the others are printed in
/// full, the reason goes on standard error and the exit status is
/// [`ledger_cli::EXIT_UNREADABLE`], as for `banto list --json`.
fn run_list(
    claude_home: &ClaudeHome,
    codex_home: Option<&CodexHome>,
    agy_home: Option<&AgyHome>,
    thresholds: &AgeThresholds,
    enabled_agents: &BTreeSet<AgentKind>,
) -> Result<()> {
    list_done(load_rows(
        claude_home,
        codex_home,
        agy_home,
        thresholds,
        enabled_agents,
    ))
    .finish()
}

/// How `banto list` ends over what was read: every readable row on standard
/// output, and for a product that could not be read the same short answer as
/// `list --json` ([`ledger_cli::Done::Partial`]).
fn list_done(loaded: Loaded) -> ledger_cli::Done {
    let mut text = String::new();
    for row in &loaded.rows {
        let title = row.title().unwrap_or(NO_TITLE);
        let cwd = row
            .cwd
            .as_ref()
            .map_or_else(|| "-".to_string(), |path| path.display().to_string());
        text.push_str(&format!(
            "{:<5}  {}  {}  {}\n",
            row.activity.tag(),
            row.id,
            title,
            cwd
        ));
    }
    if loaded.unreadable.is_empty() {
        ledger_cli::Done::Stdout(text)
    } else {
        ledger_cli::Done::Partial {
            stdout: text,
            notice: banto_core::listing::unreadable_notice("banto list", &loaded.unreadable),
            code: ledger_cli::EXIT_UNREADABLE,
        }
    }
}

/// `banto agy install|uninstall|check`. The one place these commands ask the
/// operating system anything: where the agy executable is, and whether this is a
/// platform banto starts agy members on.
fn run_agy(
    action: AgyAction,
    resolved: &startup::Resolved,
    config: &banto_core::config::Config,
) -> Result<()> {
    let name = launch::agent_binary(AgentKind::Agy, &config.agent_binaries);
    let found = agy_cli::locate(
        &name,
        std::env::var_os("PATH").as_deref(),
        std::env::var_os("PATHEXT").as_deref(),
    );
    let process = found.clone().map(banto_io::agy_install::AgyProcess::new);
    let agy = match (&found, &process) {
        (Some(path), Some(runner)) => Some(agy_cli::Agy { path, runner }),
        _ => None,
    };
    agy_cli::run(
        match action {
            AgyAction::Install => agy_cli::Action::Install,
            AgyAction::Uninstall => agy_cli::Action::Uninstall,
            AgyAction::Check => agy_cli::Action::Check,
        },
        agy_launch::agy_shell_here(),
        resolved.gemini_home.as_deref(),
        agy,
    )
    .finish()
}

/// `banto memory list|search`: the working directory's project, read and not
/// registered ([`memory_cli`]).
fn run_memory(action: &MemoryAction, resolved: &startup::Resolved) -> Result<()> {
    let cwd = std::env::current_dir().context("could not read the working directory")?;
    let query;
    let action = match action {
        MemoryAction::List => memory_cli::Action::List,
        MemoryAction::Search { words } => {
            query = words.join(" ");
            memory_cli::Action::Search { query: &query }
        }
        MemoryAction::Import => unreachable!("`memory import` returns before the config is read"),
        MemoryAction::Sync { .. } => unreachable!("served by run_memory_sync"),
    };
    memory_cli::run(&action, resolved.data_dir().as_ref(), &cwd).finish()
}

/// `banto` with the global options that choose what a command reads, as the
/// operator gave them: a command named for them to run next has to choose the
/// same.
fn command_line(inputs: &startup::Inputs) -> String {
    let mut line = String::from("banto");
    for (flag, value) in [
        ("--config", &inputs.cli_config),
        ("--data-dir", &inputs.cli_data_dir),
    ] {
        if let Some(value) = value {
            let value = shell_word(cfg!(windows), &value.display().to_string());
            line.push_str(&format!(" {flag} {value}"));
        }
    }
    line
}

/// A path as one word of a command someone pastes into a shell. On Windows the
/// shell may be Git Bash, PowerShell or cmd, and all three take only double
/// quotes; a `$`, a backtick or a `%` is still read by one of them.
fn shell_word(windows: bool, value: &str) -> String {
    let plain = !value.is_empty()
        && value
            .chars()
            .all(|c| c.is_alphanumeric() || "/._-:+=,".contains(c));
    if plain {
        return value.to_string();
    }
    if !windows {
        return format!("'{}'", value.replace('\'', r"'\''"));
    }
    // Git Bash halves a doubled backslash, as a UNC path starts with, and a last
    // one would escape the closing quote. Windows takes `/` for either.
    if value.contains(r"\\") || value.ends_with('\\') {
        format!("\"{}\"", value.replace('\\', "/"))
    } else {
        format!("\"{value}\"")
    }
}

/// `banto setup` ([`setup`]).
fn run_setup(inputs: &startup::Inputs) -> Result<()> {
    use std::io::IsTerminal as _;

    let place = startup::setup_place(inputs)?;
    let shell = agy_launch::agy_shell_here();
    let layout = place
        .gemini_home
        .as_deref()
        .map(banto_io::agy_install::Layout::new);
    #[cfg(windows)]
    let ansi = crossterm::ansi_support::supports_ansi();
    #[cfg(not(windows))]
    let ansi = true;
    let no_color = std::env::var_os("NO_COLOR");
    let term = std::env::var_os("TERM");
    let colour = setup::colour_wanted(no_color.as_deref(), term.as_deref(), ansi);
    let (code, message) = setup::run(
        &setup::Call {
            place: &place,
            colour,
            startup_check: &|| {
                startup::resolve(inputs, startup::Strictness::Strict)
                    .and_then(|(_, resolved)| resolved.db_path().map(drop))
                    .map_err(|error| format!("{error:#}"))
            },
            interactive: std::io::stdin().is_terminal() && std::io::stdout().is_terminal(),
            command_line: &command_line(inputs),
            path_var: std::env::var_os("PATH").as_deref(),
            pathext: std::env::var_os("PATHEXT").as_deref(),
            agy_support: agy_launch::agy_support_here(),
            agy_listable: banto_io::agy_presence::READABLE_HERE,
            agy_install: &|| {
                use agy_launch::AgyInstallProbe as _;
                agy_cli::FilesProbe::new(layout.clone(), shell).read()
            },
        },
        &mut memory_sync::Terminal {
            input: &mut line_input::Console,
            out: &mut std::io::stdout(),
        },
    );
    if let Some(message) = message {
        let marked = colour && std::io::stderr().is_terminal();
        eprintln!("{}", setup::mark_error(&message, marked));
    }
    if code != 0 {
        std::process::exit(code);
    }
    Ok(())
}

/// `banto memory sync` ([`memory_sync`]).
fn run_memory_sync(
    yes: Option<&str>,
    resolved: &startup::Resolved,
    repository: Option<&str>,
    command_line: &str,
) -> Result<()> {
    use std::io::IsTerminal as _;

    let cwd = std::env::current_dir().context("could not read the working directory")?;
    let interactive = std::io::stdin().is_terminal() && std::io::stdout().is_terminal();
    let data_dir = resolved.data_dir();
    let end = memory_sync::run(
        &memory_sync::Call {
            data_dir: data_dir.as_ref(),
            cwd: &cwd,
            repository,
            interactive,
            yes,
            command_line,
        },
        &memory_sync::Outside {
            repository: &|clone, url| Box::new(GitRepository::new(clone, url, interactive)),
            origin: &read_origin_url,
        },
        &mut memory_sync::Terminal {
            input: &mut line_input::Console,
            out: &mut std::io::stdout(),
        },
    );
    if let Some(message) = end.message {
        eprintln!("{message}");
    }
    if end.code != 0 {
        std::process::exit(end.code);
    }
    Ok(())
}

/// `banto versions`: a deliberately pull-only juxtaposition of upstream
/// version facts.  It does not persist a second ledger: Codex retains its
/// release history itself, while Claude retains only its most recent
/// automatic-update result.
fn run_versions(claude_home: &ClaudeHome, codex_home: Option<&CodexHome>) -> Result<()> {
    println!("Claude Code");
    match read_claude_last_auto_update(&claude_home.last_update_result_path()) {
        Some(update) => {
            let from = update.version_from.as_deref().unwrap_or("unknown");
            let to = update.version_to.as_deref().unwrap_or("unknown");
            println!(
                "  last auto-update attempt by a Claude Code binary: {from} -> {to} at {}",
                update.timestamp
            );
        }
        None => println!("  last auto-update attempt by a Claude Code binary: unknown"),
    }
    println!(
        "  history before that last hop is not retained upstream; banto does not fabricate it."
    );
    println!(
        "  currently running session versions (not listed means no live process was detected):"
    );
    let live = banto_io::status::read_live_sessions(&claude_home.sessions_dir());
    if live.is_empty() {
        println!("    none detected");
    }
    for session in live {
        let id = session
            .session_id
            .unwrap_or_else(|| format!("pid {}", session.pid));
        println!(
            "    {id}: {}",
            session.version.as_deref().unwrap_or("unknown")
        );
    }

    println!("Codex");
    let Some(codex_home) = codex_home else {
        println!("  current standalone package: unknown");
        println!("  release history: unavailable (no Codex home)");
        println!("  session versions: unknown");
        return Ok(());
    };
    match read_codex_current_version(&codex_home.standalone_current_package_path()) {
        Some(version) => println!("  current standalone package: {version}"),
        None => println!("  current standalone package: unknown"),
    }
    println!("  retained standalone release history (landed on this machine):");
    let releases = read_codex_release_history(&codex_home.standalone_releases_dir());
    if releases.is_empty() {
        println!("    unknown");
    } else {
        for release in releases {
            println!(
                "    {} at {}",
                release.version,
                format_timestamp(release.modified)
            );
        }
    }
    println!(
        "  currently running session CLI versions (not listed means no live process was detected):"
    );
    // This is intentionally not `gather_reload`/discovery work.  Codex
    // discovery reads its sqlite index and only metadata of each rollout;
    // this pull reads a rollout head solely to expose session_meta.cli_version.
    let metas = CodexProvider::new(codex_home.clone())
        .discover()
        .unwrap_or_default();
    // Resolve liveness in one logs-db connection, then pay rollout-head I/O
    // only for the small running subset rather than every retained session.
    let live_codex = live_thread_ids(codex_home, &SysinfoStartTime);
    let is_live_codex = |meta: &SessionMeta| match meta.agent {
        AgentKind::ClaudeCode | AgentKind::Agy => false,
        AgentKind::Codex => live_codex.contains(&meta.id.0),
    };
    let has_codex_sessions = metas.iter().any(is_live_codex);
    for meta in metas.into_iter().filter(is_live_codex) {
        let version =
            read_codex_session_version(&meta.source_path).unwrap_or_else(|| "unknown".into());
        println!("    {}: {version}", meta.id);
    }
    if !has_codex_sessions {
        println!("    none detected");
    }
    Ok(())
}

fn format_timestamp(time: Option<SystemTime>) -> String {
    let Some(duration) = time.and_then(|time| time.duration_since(UNIX_EPOCH).ok()) else {
        return "unknown".to_string();
    };
    let seconds = duration.as_secs();
    let days = i64::try_from(seconds / 86_400).unwrap_or(i64::MAX);
    let seconds_of_day = seconds % 86_400;
    let (year, month, day) = civil_date_from_unix_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        seconds_of_day / 3_600,
        (seconds_of_day % 3_600) / 60,
        seconds_of_day % 60
    )
}

/// Serves banto's MCP on stdio; the body of `_mcp` and `_agy_mcp`, which differ
/// in where the mode comes from and in what they list.
fn serve_mcp(
    resolved: &startup::Resolved,
    config: &banto_core::config::Config,
    resolved_agents: &banto_core::config::ResolvedAgents,
    transport: mcp::TransportKind,
    mode: mcp::ServerMode,
) -> Result<()> {
    // The data directory is the parent's (`--data-dir`), so the memory, the
    // consultation request written here, the member configs and the message log
    // all sit where the emporium that reads and sweeps them looks.
    let data_dir = resolved.data_dir();
    let (identity, project_id) = match mode {
        // Before the database and the Claude home: a standalone pane needs
        // neither, and must not fail for them.
        mcp::ServerMode::Standalone { project_id } => {
            return mcp::run_standalone_server(transport, data_dir.as_ref(), &project_id);
        }
        mcp::ServerMode::Brigade {
            identity,
            project_id,
        } => (identity, project_id),
    };
    // Never migrates: only the UI does. A schema that is not this
    // build's is served as a refusal the agent can read.
    let store = match Store::open_current(resolved.db_path()?) {
        Ok(store) => store,
        Err(err) => {
            let mode = mcp::ServerMode::Brigade {
                identity,
                project_id,
            };
            return mcp::run_refusing_server(&err.to_string(), transport, &mode);
        }
    };
    let claude_home = resolved.claude_home()?;
    let codex_home = resolved.codex_home();
    let dirs = mcp::MemberDirs {
        goinkyo: data_dir.as_ref().map(|dir| dir.goinkyo_dir()),
        planner: data_dir.as_ref().map(|dir| dir.planner_dir()),
        plans: data_dir.as_ref().map(|dir| dir.plans_dir()),
        agy_home: resolved.agy_home(),
        config_file: match &resolved.config_file {
            startup::ConfigFile::File(path) => Some(path.clone()),
            startup::ConfigFile::None => None,
        },
    };
    // Opt-in; the directory is banto's own, whatever the config says.
    let message_log = mcp::message_log_for(
        config.brigade.message_log,
        data_dir.as_ref().map(|dir| dir.logs_dir()),
    );
    // A member whose directory has no memory still has its brigade.
    let memory = project_id.and_then(|id| mcp::project_memory(data_dir.as_ref(), &id).ok());
    mcp::run_stdio_server(
        mcp::BrigadeServer {
            store,
            identity,
            claude_home,
            codex_home,
            dirs,
            goinkyo_policy: mcp::GoinkyoPolicy {
                setting: config.brigade.goinkyo_agent,
                planner_setting: config.brigade.planner_agent,
                review: config.brigade.goinkyo_consult(),
                enabled: resolved_agents.enabled.clone(),
                hook_launchable: exe::BantoExe::resolve().hook_launchable(),
            },
            message_log,
        },
        transport,
        memory,
    )
}

/// Gregorian civil date for a count of whole days since 1970-01-01.
/// Kept local instead of adding a time-formatting dependency for one
/// pull-only display line.
fn civil_date_from_unix_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let month_prime = (5 * doy + 2) / 153;
    let day = doy - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    (year + i64::from(month <= 2), month as u32, day as u32)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_path_in_a_printed_command_is_one_word_to_the_shells_that_get_it() {
        for (windows, value, word) in [
            (false, "/home/a/banto.toml", "/home/a/banto.toml"),
            (false, "/tmp/banto data", "'/tmp/banto data'"),
            (false, r"/tmp/a\$b", r"'/tmp/a\$b'"),
            (false, "/tmp/it's", r"'/tmp/it'\''s'"),
            (true, "D:/banto", "D:/banto"),
            (
                true,
                r"C:\Users\a\config.toml",
                r#""C:\Users\a\config.toml""#,
            ),
            (true, r"C:\banto data", r#""C:\banto data""#),
            (true, r"C:\data\", r#""C:/data/""#),
            (true, r"\\host\share\d", r#""//host/share/d""#),
        ] {
            assert_eq!(shell_word(windows, value), word, "{windows} {value}");
        }
    }

    use std::time::Duration;

    use super::*;

    #[test]
    fn homes_are_internal_handoffs_and_relative_variables_refuse_only_the_ui() {
        for flag in ["--claude-home", "--codex-home", "--gemini-home"] {
            let standalone = Cli::try_parse_from(["banto", flag, "synthetic"]).unwrap();
            assert!(standalone.check_hand_off_flags().is_err());
            let child =
                Cli::try_parse_from(["banto", "_mcp", "--parent-no-config", flag, "synthetic"])
                    .unwrap();
            assert!(child.check_hand_off_flags().is_ok());
        }
        for (name, env) in [
            (
                "CLAUDE_CONFIG_DIR",
                startup::Env {
                    claude_config_dir: Some("relative".into()),
                    ..Default::default()
                },
            ),
            (
                "CODEX_HOME",
                startup::Env {
                    codex_home: Some("relative".into()),
                    ..Default::default()
                },
            ),
        ] {
            let ui = Cli::try_parse_from(["banto"]).unwrap();
            assert!(
                ui.check_ui_home_variables(&env)
                    .unwrap_err()
                    .to_string()
                    .contains(name)
            );
            for command in ["list", "versions"] {
                let cli = Cli::try_parse_from(["banto", command]).unwrap();
                assert!(cli.check_ui_home_variables(&env).is_ok());
            }
        }
    }

    fn broken_config_error(text: &str) -> anyhow::Error {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, text).unwrap();
        anyhow::Error::new(banto_io::config::load(&path).unwrap_err())
            .context("failed to load config file")
    }

    #[test]
    fn a_broken_config_stops_the_ui_with_a_message_and_a_child_mcp_with_a_refusal() {
        let error = broken_config_error("agents = [not toml");
        assert!(matches!(
            config_stop(&error, false),
            Some(ConfigStop::Exit(message)) if message.starts_with("banto: config file ")
        ));
        // `_mcp` is answered, not exited: the agent reads the words.
        assert!(matches!(
            config_stop(&error, true),
            Some(ConfigStop::Serve(message))
                if message.contains("reconnect banto's MCP server (Claude: /mcp)")
                    && message.contains("restart the member")
        ));
        // Anything else is not this function's to word.
        assert_eq!(config_stop(&anyhow::anyhow!("something else"), true), None);
        assert_eq!(config_stop(&anyhow::anyhow!("something else"), false), None);
    }

    #[test]
    fn formats_release_time_as_an_iso_utc_timestamp() {
        assert_eq!(
            format_timestamp(Some(UNIX_EPOCH + Duration::from_secs(1_786_066_319))),
            "2026-08-07T01:31:59Z"
        );
    }

    #[test]
    fn pre_epoch_release_time_is_unknown() {
        assert_eq!(
            format_timestamp(Some(UNIX_EPOCH - Duration::from_secs(1))),
            "unknown"
        );
    }

    fn listed(id: &str, agent: AgentKind) -> banto_core::model::SessionRow {
        banto_core::model::SessionRow {
            id: id.to_string(),
            agent,
            title: Some(format!("title {id}")),
            cwd: None,
            activity: banto_core::model::Activity::Alive,
            dialog_open: false,
            is_agent: false,
            preview: None,
            mtime: UNIX_EPOCH,
            size: 0,
            source_archived: false,
            archived: false,
        }
    }

    #[test]
    fn the_plain_list_is_whole_when_every_product_read() {
        let done = list_done(Loaded {
            rows: vec![listed("a", AgentKind::ClaudeCode)],
            unreadable: Vec::new(),
        });
        match done {
            ledger_cli::Done::Stdout(text) => {
                assert!(text.ends_with("title a  -\n"), "{text:?}");
                assert_eq!(text.lines().count(), 1);
            }
            _ => panic!("a list that read in full is plain standard output"),
        }
    }

    #[test]
    fn the_plain_list_prints_the_readable_rows_and_ends_with_exit_5_when_a_product_did_not_read() {
        let done = list_done(Loaded {
            rows: vec![listed("a", AgentKind::ClaudeCode)],
            unreadable: vec![banto_core::model::ProductUnreadable {
                agent: AgentKind::Agy,
                reason: "locked".to_string(),
            }],
        });
        match done {
            ledger_cli::Done::Partial {
                stdout,
                notice,
                code,
            } => {
                assert!(stdout.contains("title a"), "{stdout:?}");
                assert_eq!(
                    notice,
                    "banto list: agy: sessions could not be read \u{2014} locked"
                );
                assert_eq!(code, 5);
            }
            _ => panic!("a short list says so"),
        }
    }
}
