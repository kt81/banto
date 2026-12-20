//! What `banto agy install`, `uninstall` and `check` decide, apart from the
//! reading and writing: the registration banto asks `agy mcp add` for, whether what
//! is found in agy's home is banto's own, and what each command may do about it.
//!
//! The files themselves are `banto_io::agy_install`; the processes and the printing
//! are `banto`'s `agy_cli`. Everything here takes text and facts and answers a
//! value, so a test needs neither an agy nor a home directory.
//!
//! The one rule behind all of it: banto changes only what it can show is its own.
//! `agy mcp add` replaces an entry of the same name outright, and a directory
//! called `banto` under `plugins/` could be anyone's, so a registration that is
//! not banto's shape and a plugin directory that does not carry banto's manifest
//! mark stop the command before it changes anything.

use serde_json::Value;

use crate::agy_hook::{
    AgyShell, ENV_AGY_MCP, MCP_SERVER_NAME, PLUGIN_JSON, PLUGIN_VERSION, is_banto_manifest,
};
use crate::config::AgyInstall;

/// The `command` of banto's registration for [`AgyShell::Cmd`]. agy starts a
/// registered MCP server without a shell (measured: the server's parent is
/// `agy.exe` itself), so the shell that expands `%BANTO_AGY_MCP%` is `cmd`, named
/// here.
pub const MCP_COMMAND: &str = "cmd";

/// The `command` of banto's registration for [`AgyShell::Sh`]. agy starts the
/// command directly there too (measured on macOS, agy 1.5.28, with a command of
/// several words in one string, which failed to start), and does not expand `$VAR`
/// in `command` or `args`, at `agy mcp add` or at start. So the shell that reads
/// the variable is `sh`, named here, and it takes its script as one `-c` argument.
pub const MCP_COMMAND_SH: &str = "/bin/sh";

/// The script of [`AgyShell::Sh`]'s registration: run the executable the variable
/// holds as the MCP server, and with no variable do nothing, which agy shows as
/// `/mcp` with a cross and nothing else. The variable is quoted and `exec`ed, never
/// evaluated, so what it holds is only a path (measured with names holding a space,
/// `$`, a backtick and both kinds of quote). Written out as a literal;
/// a test holds it to [`ENV_AGY_MCP`] and the subcommand.
pub const MCP_SH_SCRIPT: &str =
    r#"if [ -n "${BANTO_AGY_MCP-}" ]; then exec "$BANTO_AGY_MCP" _agy_mcp; fi"#;

/// The `args` of banto's registration: `cmd /d /c if defined BANTO_AGY_MCP
/// %BANTO_AGY_MCP%`. The command line itself is in the variable, set only in a pane
/// banto started, so the registration names no executable and an agy outside banto
/// ends it at once (`/mcp` shows a ✗ there and nothing else does; measured, see
/// `docs/requirements/agy-data-sources-observed-2026-12-08.md`).
pub fn mcp_args() -> Vec<String> {
    ["/d", "/c", "if", "defined"]
        .into_iter()
        .map(str::to_string)
        .chain([ENV_AGY_MCP.to_string(), format!("%{ENV_AGY_MCP}%")])
        .collect()
}

/// The `command` banto registers under `shell`.
pub fn mcp_command(shell: AgyShell) -> &'static str {
    match shell {
        AgyShell::Cmd => MCP_COMMAND,
        AgyShell::Sh => MCP_COMMAND_SH,
    }
}

/// The `args` banto registers under `shell`. For `sh` they are `-c` and the
/// script, and no `--` before them: agy stores one that is given, but only the
/// arguments after it (measured), and takes `-c` as the command's own without it.
pub fn mcp_args_for(shell: AgyShell) -> Vec<String> {
    match shell {
        AgyShell::Cmd => mcp_args(),
        AgyShell::Sh => vec!["-c".to_string(), MCP_SH_SCRIPT.to_string()],
    }
}

/// The arguments of `agy` that register banto's MCP server.
pub fn mcp_add_command(shell: AgyShell) -> Vec<String> {
    ["mcp", "add", MCP_SERVER_NAME, mcp_command(shell)]
        .into_iter()
        .map(str::to_string)
        .chain(mcp_args_for(shell))
        .collect()
}

/// The arguments of `agy` that remove it.
pub fn mcp_remove_command() -> Vec<String> {
    ["mcp", "remove", MCP_SERVER_NAME]
        .into_iter()
        .map(str::to_string)
        .collect()
}

// ---------------------------------------------------------------------------
// What is in agy's home.
// ---------------------------------------------------------------------------

/// What `mcp_config.json` holds under banto's name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Registration {
    /// No entry (a missing or empty file included: agy reads an empty one as "no
    /// servers").
    Absent,
    /// An entry with the `command` and `args` banto registers on this platform.
    /// `disabled` is agy's own flag, which `agy mcp disable` sets and which keeps
    /// the server from starting.
    Banto { disabled: bool },
    /// An entry with the `command` and `args` banto registers on another platform
    /// (a `~/.gemini` kept in sync between machines, or one banto wrote when it
    /// registered in another form): banto's, and not one that works here. `install`
    /// registers again and `uninstall` removes it, as for a disabled one.
    BantoOtherShape,
    /// An entry of that name that is not banto's.
    Foreign,
    /// The file could not be read or is not the JSON object agy writes, so what it
    /// holds is not known.
    Unreadable,
}

/// Read banto's entry out of the text of `mcp_config.json` as `shell` registers it;
/// `None` is a file that is not there. Only `command` and `args` decide: agy adds
/// `disabled` and an operator may add `tools` or `env`, and neither makes the entry
/// someone else's. An entry in the form of the other shell is
/// [`Registration::BantoOtherShape`]: every form banto has written is banto's, so
/// that a registration made elsewhere is replaced and not refused as foreign.
pub fn classify_registration(shell: AgyShell, mcp_config: Option<&str>) -> Registration {
    let Some(text) = mcp_config.filter(|text| !text.trim().is_empty()) else {
        return Registration::Absent;
    };
    let Ok(Value::Object(root)) = serde_json::from_str::<Value>(text) else {
        return Registration::Unreadable;
    };
    let servers = match root.get("mcpServers") {
        None | Some(Value::Null) => return Registration::Absent,
        Some(Value::Object(servers)) => servers,
        Some(_) => return Registration::Unreadable,
    };
    let Some(entry) = servers.get(MCP_SERVER_NAME) else {
        return Registration::Absent;
    };
    let is_form = |form: AgyShell| {
        entry.get("command").and_then(Value::as_str) == Some(mcp_command(form))
            && entry
                .get("args")
                .and_then(Value::as_array)
                .is_some_and(|args| {
                    args.iter()
                        .map(Value::as_str)
                        .eq(mcp_args_for(form).iter().map(|arg| Some(arg.as_str())))
                })
    };
    if is_form(shell) {
        Registration::Banto {
            disabled: entry.get("disabled").and_then(Value::as_bool) == Some(true),
        }
    } else if [AgyShell::Cmd, AgyShell::Sh].into_iter().any(is_form) {
        Registration::BantoOtherShape
    } else {
        Registration::Foreign
    }
}

/// What was found at `plugins/banto/`, as text: the shell reads the three files and
/// says whether the path is a plain directory.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PluginDir {
    /// Something is at the path.
    pub exists: bool,
    /// It is a real directory: not a file and not a link, which could lead out of
    /// the plugins directory.
    pub plain: bool,
    /// It is a directory with nothing in it.
    pub empty: bool,
    /// Something inside it that `install` writes to is not what it should be: a link
    /// (a write would go through it, to wherever it leads), or a directory where a
    /// file belongs and the other way round.
    pub not_plain_inside: bool,
    /// Every name in it is one `install` writes (`plugin.json`, `hooks.json`,
    /// `scripts/hook.cmd` or `scripts/hook.sh`, and the temporary file
    /// `plugin.json` is renamed from), so that it can only be what a banto that
    /// stopped halfway left.
    pub only_banto_names: bool,
    /// `plugin.json` is not there. Apart from `plugin_json` being `None`, which is
    /// also what a file that cannot be read gives: a manifest that is there and
    /// cannot be read (a byte-order mark, bytes that are not UTF-8, a trailing
    /// comma) is someone else's, and must not be taken for what a stop halfway left.
    pub manifest_missing: bool,
    pub plugin_json: Option<String>,
    pub hooks_json: Option<String>,
    /// The hook script of the shell this was read for (`scripts/hook.cmd` or
    /// `scripts/hook.sh`).
    pub hook_script: Option<String>,
}

/// Whether `plugins/banto/` is banto's and as banto would write it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginState {
    /// Nothing there.
    Absent,
    /// Banto's manifest, and the three files are byte for byte what `install` writes
    /// on this platform.
    Current,
    /// A newer compatible banto plugin with the files this shell needs.
    Newer,
    /// A newer major version whose compatibility is not promised.
    NewerMajor,
    /// A newer banto manifest whose required files are missing or unreadable.
    NewerIncomplete,
    /// Banto's manifest, but a file is missing or differs (an older banto wrote it,
    /// another platform's banto wrote it, an install stopped halfway, or someone
    /// edited it); or the directory is empty;
    /// or it holds only the names banto writes and no manifest at all (`install`
    /// writes the manifest last, by a rename, so that a stop halfway leaves exactly
    /// this): banto's to rewrite and to remove.
    Stale,
    /// A directory named `banto` that does not carry banto's manifest mark, or that
    /// is not a plain directory: not banto's to touch.
    Foreign,
}

fn parse_version(version: &str) -> Option<(u64, u64, u64)> {
    let mut parts = version.split('.');
    let mut component = || {
        let part = parts.next()?;
        if part.is_empty()
            || (part.len() > 1 && part.starts_with('0'))
            || !part.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        part.parse().ok()
    };
    let result = (component()?, component()?, component()?);
    if parts.next().is_some() {
        None
    } else {
        Some(result)
    }
}

pub fn classify_plugin(shell: AgyShell, dir: &PluginDir) -> PluginState {
    if !dir.exists {
        return PluginState::Absent;
    }
    if !dir.plain {
        return PluginState::Foreign;
    }
    // A link inside is judged before anything is read through it, and whatever the
    // directory is called: banto writes into this directory.
    if dir.not_plain_inside {
        return PluginState::Foreign;
    }
    if dir.empty {
        return PluginState::Stale;
    }
    // Only a manifest that is not there can be banto's own leftover. One that is
    // there and that is not banto's, or cannot be read, is someone else's.
    if dir.manifest_missing && dir.only_banto_names {
        return PluginState::Stale;
    }
    let Some(manifest) = dir.plugin_json.as_deref().filter(|m| is_banto_manifest(m)) else {
        return PluginState::Foreign;
    };
    let installed = serde_json::from_str::<Value>(manifest)
        .ok()
        .and_then(|value| value.get("version")?.as_str().and_then(parse_version));
    if let Some((found, expected)) = installed.zip(parse_version(PLUGIN_VERSION))
        && found > expected
    {
        return if found.0 > expected.0 {
            PluginState::NewerMajor
        } else if dir.hooks_json.is_some() && dir.hook_script.is_some() {
            PluginState::Newer
        } else {
            PluginState::NewerIncomplete
        };
    }
    let same = |found: &Option<String>, wanted: &str| found.as_deref() == Some(wanted);
    if manifest == PLUGIN_JSON
        && same(&dir.hooks_json, shell.hooks_json())
        && same(&dir.hook_script, shell.hook_script())
    {
        PluginState::Current
    } else {
        PluginState::Stale
    }
}

// ---------------------------------------------------------------------------
// What the three commands do with it.
// ---------------------------------------------------------------------------

/// Everything the commands decide from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Facts {
    /// The shell banto's agy support runs its commands with on this operating
    /// system, or `None` where banto starts no agy members (Windows has `cmd`, macOS
    /// and Linux have `sh`). A parameter and not a `cfg!` here so that the rule is
    /// tested everywhere.
    pub shell: Option<AgyShell>,
    /// An agy executable was found where `[agent_binaries]` and `PATH` say.
    pub agy_found: bool,
    pub registration: Registration,
    pub plugin: PluginState,
}

impl Facts {
    /// What a Brigade needs to know: whether what `install` puts in agy's home is
    /// in place. From the files alone, so asking is cheap enough for the event
    /// loop. Whether an agy is found is not part of it: a pane that cannot start
    /// its agy says so itself.
    pub fn install(&self) -> AgyInstall {
        if self.shell.is_none() {
            AgyInstall::Unsupported
        } else if self.registration == (Registration::Banto { disabled: false })
            && matches!(self.plugin, PluginState::Current | PluginState::Newer)
        {
            AgyInstall::Ready
        } else {
            AgyInstall::NotInstalled
        }
    }

    /// What is missing or wrong, for `check`: empty when all of it is in place.
    pub fn problems(&self) -> Vec<Problem> {
        if self.shell.is_none() {
            return vec![Problem::UnsupportedHere];
        }
        let mut problems = Vec::new();
        if !self.agy_found {
            problems.push(Problem::AgyNotFound);
        }
        problems.extend(match self.registration {
            Registration::Banto { disabled: false } => None,
            Registration::Banto { disabled: true } => Some(Problem::RegistrationDisabled),
            Registration::BantoOtherShape => Some(Problem::RegistrationOtherShape),
            Registration::Absent => Some(Problem::NotRegistered),
            Registration::Foreign => Some(Problem::ForeignRegistration),
            Registration::Unreadable => Some(Problem::UnreadableConfig),
        });
        problems.extend(match self.plugin {
            PluginState::Current | PluginState::Newer => None,
            PluginState::NewerIncomplete => Some(Problem::NewerPluginIncomplete),
            PluginState::NewerMajor => Some(Problem::NewerPluginMajor),
            PluginState::Absent => Some(Problem::PluginMissing),
            PluginState::Stale => Some(Problem::PluginDiffers),
            PluginState::Foreign => Some(Problem::ForeignPlugin),
        });
        problems
    }
}

/// One thing `check` says is missing or wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    UnsupportedHere,
    AgyNotFound,
    NotRegistered,
    RegistrationDisabled,
    /// Registered the way banto does on another platform.
    RegistrationOtherShape,
    ForeignRegistration,
    UnreadableConfig,
    PluginMissing,
    PluginDiffers,
    NewerPluginIncomplete,
    NewerPluginMajor,
    ForeignPlugin,
}

impl Problem {
    /// The sentence, with what to do about it.
    pub fn sentence(self) -> &'static str {
        match self {
            Problem::UnsupportedHere => {
                "banto starts agy Brigade members on Windows, macOS and Linux only, so there is nothing to check here"
            }
            Problem::AgyNotFound => {
                "no agy executable was found; put it on PATH or set `agy` under [agent_binaries] in config.toml"
            }
            Problem::NotRegistered => {
                "agy has no MCP server named `banto`; run `banto agy install`"
            }
            Problem::RegistrationDisabled => {
                "agy's MCP server `banto` is disabled; run `banto agy install` to enable it"
            }
            Problem::RegistrationOtherShape => {
                "agy's MCP server `banto` is registered the way banto does on another platform; run `banto agy install` to register it for this one"
            }
            Problem::ForeignRegistration => {
                "agy's MCP server `banto` is not the one banto registers; `banto agy install` will not replace it"
            }
            Problem::UnreadableConfig => {
                "agy's mcp_config.json cannot be read as agy writes it; banto will not guess what is in it"
            }
            Problem::PluginMissing => {
                "banto's agy plugin is not installed; run `banto agy install`"
            }
            Problem::PluginDiffers => {
                "banto's agy plugin differs from this banto's; run `banto agy install` to rewrite it"
            }
            Problem::NewerPluginIncomplete => {
                "a newer banto plugin is incomplete; use a newer banto to repair it"
            }
            Problem::NewerPluginMajor => {
                "the installed banto plugin needs a newer banto with the same major version"
            }
            Problem::ForeignPlugin => {
                "agy's plugins directory has a `banto` that is not banto's plugin; `banto agy install` will not touch it"
            }
        }
    }
}

/// Why `install` or `uninstall` stopped before changing anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    UnsupportedHere,
    /// The registration has to be added or removed through agy, and no agy was found.
    AgyNotFound,
    UnreadableConfig,
    ForeignRegistration,
    ForeignPlugin,
    NewerPluginIncomplete,
    NewerPluginMajor,
}

impl Refusal {
    pub fn sentence(self) -> &'static str {
        match self {
            Refusal::UnsupportedHere => Problem::UnsupportedHere.sentence(),
            Refusal::AgyNotFound => Problem::AgyNotFound.sentence(),
            Refusal::UnreadableConfig => Problem::UnreadableConfig.sentence(),
            Refusal::ForeignRegistration => {
                "agy already has an MCP server named `banto` that is not the one banto registers, \
                 and `agy mcp add` would replace it; nothing was changed"
            }
            Refusal::NewerPluginIncomplete => Problem::NewerPluginIncomplete.sentence(),
            Refusal::NewerPluginMajor => Problem::NewerPluginMajor.sentence(),
            Refusal::ForeignPlugin => {
                "the plugins directory already has a `banto` that is not banto's plugin; \
                 nothing was changed"
            }
        }
    }
}

/// What `install` has left to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InstallPlan {
    /// Run `agy mcp add`.
    pub register: bool,
    /// Write the plugin's files.
    pub write_plugin: bool,
}

/// `install` changes what is not in place and nothing else, so a second run does
/// nothing. Every refusal is decided before the first change.
pub fn plan_install(facts: &Facts) -> Result<InstallPlan, Refusal> {
    refuse_what_is_not_banto(facts)?;
    if facts.plugin == PluginState::NewerIncomplete {
        return Err(Refusal::NewerPluginIncomplete);
    }
    if facts.plugin == PluginState::NewerMajor {
        return Err(Refusal::NewerPluginMajor);
    }
    let plan = InstallPlan {
        register: facts.registration != (Registration::Banto { disabled: false }),
        write_plugin: !matches!(facts.plugin, PluginState::Current | PluginState::Newer),
    };
    if plan.register && !facts.agy_found {
        return Err(Refusal::AgyNotFound);
    }
    Ok(plan)
}

/// What `uninstall` has left to do. What agy made for banto's names (the copy of the
/// tool descriptions and the plugin's data directory) is removed whenever it is
/// there, so it is not a field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UninstallPlan {
    /// Run `agy mcp remove`.
    pub remove_registration: bool,
    /// Remove the plugin's directory.
    pub remove_plugin: bool,
}

pub fn plan_uninstall(facts: &Facts) -> Result<UninstallPlan, Refusal> {
    refuse_what_is_not_banto(facts)?;
    let plan = UninstallPlan {
        remove_registration: matches!(
            facts.registration,
            Registration::Banto { .. } | Registration::BantoOtherShape
        ),
        remove_plugin: facts.plugin != PluginState::Absent,
    };
    // The registration belongs to agy's own file, which banto does not edit, so
    // with no agy there is no way to remove it. Succeeding after removing the rest
    // would say "uninstalled" over an entry that is still there.
    if plan.remove_registration && !facts.agy_found {
        return Err(Refusal::AgyNotFound);
    }
    Ok(plan)
}

fn refuse_what_is_not_banto(facts: &Facts) -> Result<(), Refusal> {
    if facts.shell.is_none() {
        return Err(Refusal::UnsupportedHere);
    }
    match facts.registration {
        Registration::Unreadable => return Err(Refusal::UnreadableConfig),
        Registration::Foreign => return Err(Refusal::ForeignRegistration),
        Registration::Absent | Registration::Banto { .. } | Registration::BantoOtherShape => {}
    }
    if facts.plugin == PluginState::Foreign {
        return Err(Refusal::ForeignPlugin);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agy_hook::{HOOK_CMD, HOOK_SH, HOOKS_JSON, HOOKS_JSON_SH, SUBCOMMAND_MCP};

    const CONFIG: &str = r#"{
  "mcpServers": {
    "banto": {
      "args": ["/d", "/c", "if", "defined", "BANTO_AGY_MCP", "%BANTO_AGY_MCP%"],
      "command": "cmd",
      "disabled": false
    }
  }
}"#;

    fn current_dir() -> PluginDir {
        PluginDir {
            exists: true,
            plain: true,
            empty: false,
            not_plain_inside: false,
            only_banto_names: true,
            manifest_missing: false,
            plugin_json: Some(PLUGIN_JSON.to_string()),
            hooks_json: Some(HOOKS_JSON.to_string()),
            hook_script: Some(HOOK_CMD.to_string()),
        }
    }

    fn facts(registration: Registration, plugin: PluginState) -> Facts {
        Facts {
            shell: Some(AgyShell::Cmd),
            agy_found: true,
            registration,
            plugin,
        }
    }

    const BANTO: Registration = Registration::Banto { disabled: false };

    #[test]
    fn the_registration_is_the_command_the_lab_measured() {
        assert_eq!(
            mcp_add_command(AgyShell::Cmd).join(" "),
            "mcp add banto cmd /d /c if defined BANTO_AGY_MCP %BANTO_AGY_MCP%"
        );
        assert_eq!(mcp_remove_command().join(" "), "mcp remove banto");
    }

    #[test]
    fn what_agy_writes_for_the_registration_is_banto_s() {
        assert_eq!(classify_registration(AgyShell::Cmd, Some(CONFIG)), BANTO);
        let disabled = CONFIG.replace("\"disabled\": false", "\"disabled\": true");
        assert_eq!(
            classify_registration(AgyShell::Cmd, Some(&disabled)),
            Registration::Banto { disabled: true }
        );
        // agy adds nothing else to a plain registration, but an operator may.
        let extra = CONFIG.replace(
            "\"command\": \"cmd\",",
            "\"command\": \"cmd\", \"tools\": {\"x\": {\"eager\": true}},",
        );
        assert_eq!(classify_registration(AgyShell::Cmd, Some(&extra)), BANTO);
    }

    #[test]
    fn a_config_with_no_banto_entry_has_none() {
        for text in [
            None,
            Some(""),
            Some("  \n"),
            Some("{}"),
            Some(r#"{"mcpServers": {}}"#),
            Some(r#"{"mcpServers": null}"#),
            Some(r#"{"mcpServers": {"other": {"command": "x"}}}"#),
        ] {
            assert_eq!(
                classify_registration(AgyShell::Cmd, text),
                Registration::Absent,
                "{text:?}"
            );
        }
    }

    #[test]
    fn a_banto_entry_of_another_shape_is_foreign() {
        let wrong_args = CONFIG.replace("\"/d\", ", "");
        let wrong_command = CONFIG.replace("\"command\": \"cmd\"", "\"command\": \"python\"");
        let http = r#"{"mcpServers": {"banto": {"serverUrl": "https://example.invalid/mcp"}}}"#;
        let extra_arg = CONFIG.replace("\"%BANTO_AGY_MCP%\"", "\"%BANTO_AGY_MCP%\", \"x\"");
        for text in [wrong_args, wrong_command, http.to_string(), extra_arg] {
            assert_eq!(
                classify_registration(AgyShell::Cmd, Some(&text)),
                Registration::Foreign,
                "{text}"
            );
        }
    }

    #[test]
    fn a_config_that_is_not_what_agy_writes_is_unreadable_not_empty() {
        for text in [
            "not json",
            "[]",
            "\"x\"",
            r#"{"mcpServers": []}"#,
            r#"{"mcpServers": "x"}"#,
        ] {
            assert_eq!(
                classify_registration(AgyShell::Cmd, Some(text)),
                Registration::Unreadable,
                "{text}"
            );
        }
    }

    #[test]
    fn a_plugin_directory_is_banto_s_by_its_manifest_and_current_by_its_files() {
        assert_eq!(
            classify_plugin(AgyShell::Cmd, &PluginDir::default()),
            PluginState::Absent
        );
        assert_eq!(
            classify_plugin(AgyShell::Cmd, &current_dir()),
            PluginState::Current
        );

        let mut older = current_dir();
        older.hook_script = Some(HOOK_CMD.replace("exit /b 0", "exit /b 1"));
        assert_eq!(classify_plugin(AgyShell::Cmd, &older), PluginState::Stale);

        let mut halfway = current_dir();
        halfway.hook_script = None;
        assert_eq!(classify_plugin(AgyShell::Cmd, &halfway), PluginState::Stale);

        let mut empty = PluginDir {
            exists: true,
            plain: true,
            empty: true,
            ..PluginDir::default()
        };
        assert_eq!(classify_plugin(AgyShell::Cmd, &empty), PluginState::Stale);
        empty.empty = false;
        assert_eq!(classify_plugin(AgyShell::Cmd, &empty), PluginState::Foreign);
    }

    #[test]
    fn what_a_banto_that_stopped_halfway_leaves_is_banto_s_and_a_stranger_s_files_are_not() {
        // No manifest, and nothing but banto's names.
        let mut halfway = current_dir();
        halfway.plugin_json = None;
        halfway.manifest_missing = true;
        assert_eq!(classify_plugin(AgyShell::Cmd, &halfway), PluginState::Stale);
        // The same with a name banto never writes: someone else's directory.
        halfway.only_banto_names = false;
        assert_eq!(
            classify_plugin(AgyShell::Cmd, &halfway),
            PluginState::Foreign
        );
        // A manifest that is there and cannot be read, or reads as cut short, is
        // someone else's however plain the names are: banto's own is renamed into
        // place whole, so it never leaves one.
        for plugin_json in [
            None,
            Some(String::new()),
            Some(PLUGIN_JSON[..PLUGIN_JSON.len() / 2].to_string()),
            Some(format!("\u{feff}{PLUGIN_JSON}")),
        ] {
            let mut theirs = current_dir();
            theirs.plugin_json = plugin_json.clone();
            assert_eq!(
                classify_plugin(AgyShell::Cmd, &theirs),
                PluginState::Foreign,
                "{plugin_json:?}"
            );
        }
        // A manifest that reads, and says it is someone else's, is theirs whatever the
        // names are.
        let mut other = current_dir();
        other.plugin_json = Some(r#"{"name":"banto","description":"mine"}"#.into());
        assert_eq!(classify_plugin(AgyShell::Cmd, &other), PluginState::Foreign);
    }

    #[test]
    fn a_link_inside_makes_the_directory_not_banto_s_to_write_into() {
        let mut linked = current_dir();
        linked.not_plain_inside = true;
        assert_eq!(
            classify_plugin(AgyShell::Cmd, &linked),
            PluginState::Foreign
        );
        let mut empty = PluginDir {
            exists: true,
            plain: true,
            empty: true,
            ..PluginDir::default()
        };
        empty.not_plain_inside = true;
        assert_eq!(classify_plugin(AgyShell::Cmd, &empty), PluginState::Foreign);
    }

    #[test]
    fn a_banto_directory_without_banto_s_mark_is_foreign() {
        let mut other = current_dir();
        other.plugin_json = Some(r#"{"name":"banto","version":"2","description":"mine"}"#.into());
        assert_eq!(classify_plugin(AgyShell::Cmd, &other), PluginState::Foreign);

        let mut wrong_name = current_dir();
        wrong_name.plugin_json = Some(PLUGIN_JSON.replace("\"name\":\"banto\"", "\"name\":\"x\""));
        assert_eq!(
            classify_plugin(AgyShell::Cmd, &wrong_name),
            PluginState::Foreign
        );

        let mut not_a_directory = current_dir();
        not_a_directory.plain = false;
        assert_eq!(
            classify_plugin(AgyShell::Cmd, &not_a_directory),
            PluginState::Foreign
        );
    }

    #[test]
    fn plugin_version_controls_compatibility_and_preserves_incomplete_newer() {
        for shell in [AgyShell::Cmd, AgyShell::Sh] {
            let mut dir = current_dir();
            dir.hooks_json = Some(shell.hooks_json().into());
            dir.hook_script = Some(shell.hook_script().into());
            assert_eq!(classify_plugin(shell, &dir), PluginState::Current);
            for version in ["0.9.9", "1.0.0", "1", "1.0", "1.0.0-alpha", "01.0.0", "bad"] {
                dir.plugin_json = Some(PLUGIN_JSON.replace("1.1.0", version));
                assert_eq!(
                    classify_plugin(shell, &dir),
                    PluginState::Stale,
                    "{version}"
                );
            }
            dir.plugin_json = Some(PLUGIN_JSON.replace("1.1.0", "1.2.0"));
            dir.hooks_json = Some("new hooks".into());
            dir.hook_script = Some("new script".into());
            assert_eq!(classify_plugin(shell, &dir), PluginState::Newer);
            let ready = facts(BANTO, PluginState::Newer);
            assert_eq!(ready.install(), AgyInstall::Ready);
            assert!(ready.problems().is_empty());
            assert_eq!(
                plan_install(&ready).unwrap(),
                InstallPlan {
                    register: false,
                    write_plugin: false
                }
            );
            assert!(plan_uninstall(&ready).unwrap().remove_plugin);
            for registration in [Registration::Absent, Registration::Banto { disabled: true }] {
                let f = facts(registration, PluginState::Newer);
                assert_eq!(f.install(), AgyInstall::NotInstalled);
                assert_eq!(
                    plan_install(&f),
                    Ok(InstallPlan {
                        register: true,
                        write_plugin: false
                    })
                );
                let mut no_agy = f;
                no_agy.agy_found = false;
                assert_eq!(plan_install(&no_agy), Err(Refusal::AgyNotFound));
            }
            let mut incompatible = dir.clone();
            incompatible.plugin_json = Some(PLUGIN_JSON.replace("1.1.0", "2.0.0"));
            assert_eq!(
                classify_plugin(shell, &incompatible),
                PluginState::NewerMajor
            );
            let major = facts(BANTO, PluginState::NewerMajor);
            assert_eq!(major.install(), AgyInstall::NotInstalled);
            assert_eq!(plan_install(&major), Err(Refusal::NewerPluginMajor));
            assert!(plan_uninstall(&major).unwrap().remove_plugin);
            for missing_script in [false, true] {
                let mut incomplete = dir.clone();
                if missing_script {
                    incomplete.hook_script = None;
                } else {
                    incomplete.hooks_json = None;
                }
                assert_eq!(
                    classify_plugin(shell, &incomplete),
                    PluginState::NewerIncomplete
                );
                assert_eq!(
                    plan_install(&facts(BANTO, PluginState::NewerIncomplete)),
                    Err(Refusal::NewerPluginIncomplete)
                );
                assert!(
                    plan_uninstall(&facts(BANTO, PluginState::NewerIncomplete))
                        .unwrap()
                        .remove_plugin
                );
            }
            dir.plugin_json =
                Some(r#"{"name":"banto","version":"2.0.0","description":"mine"}"#.into());
            assert_eq!(classify_plugin(shell, &dir), PluginState::Foreign);
        }
    }

    #[test]
    fn a_brigade_may_start_an_agy_director_only_when_both_halves_are_in_place() {
        assert_eq!(
            facts(BANTO, PluginState::Current).install(),
            AgyInstall::Ready
        );
        for (registration, plugin) in [
            (Registration::Absent, PluginState::Current),
            (Registration::Banto { disabled: true }, PluginState::Current),
            (Registration::Foreign, PluginState::Current),
            (Registration::Unreadable, PluginState::Current),
            (BANTO, PluginState::Absent),
            (BANTO, PluginState::Stale),
            (BANTO, PluginState::Foreign),
        ] {
            assert_eq!(
                facts(registration, plugin).install(),
                AgyInstall::NotInstalled,
                "{registration:?} {plugin:?}"
            );
        }
        let mut elsewhere = facts(BANTO, PluginState::Current);
        elsewhere.shell = None;
        assert_eq!(elsewhere.install(), AgyInstall::Unsupported);
        // An agy that is not found does not change what is installed.
        let mut no_agy = facts(BANTO, PluginState::Current);
        no_agy.agy_found = false;
        assert_eq!(no_agy.install(), AgyInstall::Ready);
    }

    #[test]
    fn check_names_each_thing_that_is_missing() {
        assert!(facts(BANTO, PluginState::Current).problems().is_empty());
        assert_eq!(
            facts(Registration::Absent, PluginState::Absent).problems(),
            vec![Problem::NotRegistered, Problem::PluginMissing]
        );
        let mut no_agy = facts(Registration::Foreign, PluginState::Stale);
        no_agy.agy_found = false;
        assert_eq!(
            no_agy.problems(),
            vec![
                Problem::AgyNotFound,
                Problem::ForeignRegistration,
                Problem::PluginDiffers
            ]
        );
        let mut elsewhere = facts(BANTO, PluginState::Current);
        elsewhere.shell = None;
        assert_eq!(elsewhere.problems(), vec![Problem::UnsupportedHere]);
        for problem in [
            Problem::UnsupportedHere,
            Problem::AgyNotFound,
            Problem::NotRegistered,
            Problem::RegistrationDisabled,
            Problem::ForeignRegistration,
            Problem::UnreadableConfig,
            Problem::PluginMissing,
            Problem::PluginDiffers,
            Problem::ForeignPlugin,
        ] {
            assert!(!problem.sentence().is_empty());
        }
    }

    #[test]
    fn install_does_what_is_missing_and_a_second_run_does_nothing() {
        let first = plan_install(&facts(Registration::Absent, PluginState::Absent)).unwrap();
        assert_eq!(
            first,
            InstallPlan {
                register: true,
                write_plugin: true
            }
        );
        let second = plan_install(&facts(BANTO, PluginState::Current)).unwrap();
        assert_eq!(
            second,
            InstallPlan {
                register: false,
                write_plugin: false
            }
        );
        // A disabled entry and an out-of-date plugin are banto's own to put right.
        let repair = plan_install(&facts(
            Registration::Banto { disabled: true },
            PluginState::Stale,
        ))
        .unwrap();
        assert_eq!(
            repair,
            InstallPlan {
                register: true,
                write_plugin: true
            }
        );
    }

    #[test]
    fn install_refuses_what_is_not_banto_s_before_changing_anything() {
        assert_eq!(
            plan_install(&facts(Registration::Foreign, PluginState::Absent)),
            Err(Refusal::ForeignRegistration)
        );
        assert_eq!(
            plan_install(&facts(Registration::Absent, PluginState::Foreign)),
            Err(Refusal::ForeignPlugin)
        );
        assert_eq!(
            plan_install(&facts(Registration::Unreadable, PluginState::Absent)),
            Err(Refusal::UnreadableConfig)
        );
        let mut elsewhere = facts(Registration::Absent, PluginState::Absent);
        elsewhere.shell = None;
        assert_eq!(plan_install(&elsewhere), Err(Refusal::UnsupportedHere));
    }

    #[test]
    fn install_needs_an_agy_only_when_it_has_to_register() {
        let mut none = facts(Registration::Absent, PluginState::Absent);
        none.agy_found = false;
        assert_eq!(plan_install(&none), Err(Refusal::AgyNotFound));
        let mut registered = facts(BANTO, PluginState::Absent);
        registered.agy_found = false;
        assert_eq!(
            plan_install(&registered),
            Ok(InstallPlan {
                register: false,
                write_plugin: true
            })
        );
    }

    #[test]
    fn uninstall_removes_what_is_there_and_a_second_run_does_nothing() {
        let first = plan_uninstall(&facts(BANTO, PluginState::Current)).unwrap();
        assert_eq!(
            first,
            UninstallPlan {
                remove_registration: true,
                remove_plugin: true
            }
        );
        let stale = plan_uninstall(&facts(
            Registration::Banto { disabled: true },
            PluginState::Stale,
        ))
        .unwrap();
        assert!(stale.remove_registration && stale.remove_plugin);
        let second = plan_uninstall(&facts(Registration::Absent, PluginState::Absent)).unwrap();
        assert_eq!(
            second,
            UninstallPlan {
                remove_registration: false,
                remove_plugin: false
            }
        );
    }

    #[test]
    fn uninstall_refuses_what_is_not_banto_s_and_an_entry_it_cannot_remove() {
        assert_eq!(
            plan_uninstall(&facts(Registration::Foreign, PluginState::Current)),
            Err(Refusal::ForeignRegistration)
        );
        assert_eq!(
            plan_uninstall(&facts(BANTO, PluginState::Foreign)),
            Err(Refusal::ForeignPlugin)
        );
        let mut none = facts(BANTO, PluginState::Current);
        none.agy_found = false;
        assert_eq!(plan_uninstall(&none), Err(Refusal::AgyNotFound));
        // No entry to remove: nothing needs agy.
        let mut none = facts(Registration::Absent, PluginState::Current);
        none.agy_found = false;
        assert!(plan_uninstall(&none).is_ok());
    }

    // ---- the `sh` form -------------------------------------------------------

    const SH_CONFIG: &str = r#"{
  "mcpServers": {
    "banto": {
      "args": ["-c", "if [ -n \"${BANTO_AGY_MCP-}\" ]; then exec \"$BANTO_AGY_MCP\" _agy_mcp; fi"],
      "command": "/bin/sh",
      "disabled": false
    }
  }
}"#;

    fn sh_facts(registration: Registration, plugin: PluginState) -> Facts {
        Facts {
            shell: Some(AgyShell::Sh),
            ..facts(registration, plugin)
        }
    }

    fn sh_dir() -> PluginDir {
        PluginDir {
            hooks_json: Some(HOOKS_JSON_SH.to_string()),
            hook_script: Some(HOOK_SH.to_string()),
            ..current_dir()
        }
    }

    #[test]
    fn the_sh_registration_is_a_bin_sh_c_script_with_no_double_dash() {
        assert_eq!(
            mcp_add_command(AgyShell::Sh),
            [
                "mcp",
                "add",
                "banto",
                "/bin/sh",
                "-c",
                r#"if [ -n "${BANTO_AGY_MCP-}" ]; then exec "$BANTO_AGY_MCP" _agy_mcp; fi"#
            ]
        );
        assert!(!mcp_add_command(AgyShell::Sh).contains(&"--".to_string()));
        assert_eq!(mcp_remove_command().join(" "), "mcp remove banto");
    }

    #[test]
    fn the_sh_script_reads_the_variable_and_runs_the_subcommand_the_constants_name() {
        assert_eq!(
            MCP_SH_SCRIPT,
            format!(
                "if [ -n \"${{{ENV_AGY_MCP}-}}\" ]; then exec \"${ENV_AGY_MCP}\" {SUBCOMMAND_MCP}; fi"
            )
        );
    }

    #[test]
    fn what_agy_writes_for_each_form_is_banto_s_and_current_only_in_the_forms_own_shell() {
        // Each form is current under its own shell.
        assert_eq!(classify_registration(AgyShell::Sh, Some(SH_CONFIG)), BANTO);
        assert_eq!(classify_registration(AgyShell::Cmd, Some(CONFIG)), BANTO);
        // Under the other it is banto's and to be registered again, not foreign.
        assert_eq!(
            classify_registration(AgyShell::Sh, Some(CONFIG)),
            Registration::BantoOtherShape
        );
        assert_eq!(
            classify_registration(AgyShell::Cmd, Some(SH_CONFIG)),
            Registration::BantoOtherShape
        );
        // `disabled` and an operator's extra keys do not change that.
        let disabled = SH_CONFIG.replace("\"disabled\": false", "\"disabled\": true");
        assert_eq!(
            classify_registration(AgyShell::Sh, Some(&disabled)),
            Registration::Banto { disabled: true }
        );
        // A mix of the two forms is neither.
        let mixed = SH_CONFIG.replace("/bin/sh", "cmd");
        let altered = SH_CONFIG.replace("exec ", "exec -a x ");
        for text in [mixed, altered] {
            for shell in [AgyShell::Cmd, AgyShell::Sh] {
                assert_eq!(
                    classify_registration(shell, Some(&text)),
                    Registration::Foreign,
                    "{shell:?} {text}"
                );
            }
        }
    }

    #[test]
    fn a_plugin_is_current_only_in_the_files_of_its_own_shell() {
        assert_eq!(
            classify_plugin(AgyShell::Sh, &sh_dir()),
            PluginState::Current
        );
        assert_eq!(
            classify_plugin(AgyShell::Cmd, &current_dir()),
            PluginState::Current
        );
        // One written for the other shell is banto's, so stale and not foreign.
        assert_eq!(
            classify_plugin(AgyShell::Sh, &current_dir()),
            PluginState::Stale
        );
        assert_eq!(
            classify_plugin(AgyShell::Cmd, &sh_dir()),
            PluginState::Stale
        );
        // hooks.json right and the script missing or edited is stale too.
        let mut edited = sh_dir();
        edited.hook_script = Some(HOOK_SH.replace("exit 0", "exit 1"));
        assert_eq!(classify_plugin(AgyShell::Sh, &edited), PluginState::Stale);
        edited.hook_script = None;
        assert_eq!(classify_plugin(AgyShell::Sh, &edited), PluginState::Stale);
    }

    #[test]
    fn a_registration_in_the_other_shape_is_banto_s_to_replace_and_to_remove() {
        let other = Registration::BantoOtherShape;
        assert_eq!(
            sh_facts(other, PluginState::Current).install(),
            AgyInstall::NotInstalled
        );
        assert_eq!(
            sh_facts(other, PluginState::Current).problems(),
            vec![Problem::RegistrationOtherShape]
        );
        assert_eq!(
            plan_install(&sh_facts(other, PluginState::Current)),
            Ok(InstallPlan {
                register: true,
                write_plugin: false
            })
        );
        assert_eq!(
            plan_uninstall(&sh_facts(other, PluginState::Current)),
            Ok(UninstallPlan {
                remove_registration: true,
                remove_plugin: true
            })
        );
        // Registering needs an agy, as for a disabled one.
        let mut no_agy = sh_facts(other, PluginState::Current);
        no_agy.agy_found = false;
        assert_eq!(plan_install(&no_agy), Err(Refusal::AgyNotFound));
        assert!(!Problem::RegistrationOtherShape.sentence().is_empty());
    }

    #[test]
    fn with_sh_a_current_install_is_ready_and_a_second_run_does_nothing() {
        let ready = sh_facts(BANTO, PluginState::Current);
        assert_eq!(ready.install(), AgyInstall::Ready);
        assert!(ready.problems().is_empty());
        assert_eq!(
            plan_install(&ready),
            Ok(InstallPlan {
                register: false,
                write_plugin: false
            })
        );
    }

    #[test]
    fn where_there_is_no_shell_every_command_declines_before_looking_at_anything() {
        // An OS that runs no agy member. Whatever the files say, none of the three
        // goes on.
        for (registration, plugin) in [
            (Registration::Absent, PluginState::Absent),
            (BANTO, PluginState::Current),
            (Registration::Foreign, PluginState::Foreign),
            (Registration::Unreadable, PluginState::Stale),
        ] {
            let nowhere = Facts {
                shell: None,
                ..facts(registration, plugin)
            };
            assert_eq!(nowhere.install(), AgyInstall::Unsupported);
            assert_eq!(nowhere.problems(), vec![Problem::UnsupportedHere]);
            assert_eq!(plan_install(&nowhere), Err(Refusal::UnsupportedHere));
            assert_eq!(plan_uninstall(&nowhere), Err(Refusal::UnsupportedHere));
        }
        assert!(
            Problem::UnsupportedHere
                .sentence()
                .contains("Windows, macOS and Linux")
        );
    }
}
