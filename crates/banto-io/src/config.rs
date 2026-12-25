//! Loading `banto_core::config`'s types from disk.
//!
//! `config.toml`'s location is resolved by [`resolve_config_path`], first
//! hit wins: an explicit `--config`/`BANTO_CONFIG` override, then
//! `$XDG_CONFIG_HOME/banto/config.toml`, then `~/.config/banto/config.toml`,
//! then the platform default `dirs::config_dir()/banto/config.toml`. Data
//! (sqlite and the working files) lives in the data directory,
//! `dirs::data_local_dir()/banto` unless `data_dir` (here), `BANTO_DATA_DIR` or
//! `--data-dir` names another. banto writes only there and to its config file,
//! never in an agent's home — which is why `banto::startup` refuses a data
//! directory or database path inside one.
//!
//! A file that is there must be usable. Only a *missing* file is normal, and
//! means all defaults; one that cannot be read, is not valid TOML, or gives a
//! known key a value of the wrong TOML type, or a string that is not one of the
//! words that key takes, is an error ([`load`]), and normal startup stops on
//! it: falling back to the defaults would run the operator's agents on settings
//! they did not choose, with nothing to show that their file was never read.
//! Which words a key takes is `banto_core::config`'s, whose deserializers give
//! `toml` the error to report with its line and column; unknown keys are the
//! one thing left ignored. The two explicit overrides differ in one respect only — see
//! [`load_explicit`]: a missing file is *also* an error there, since a typo in a
//! path the operator named on purpose would otherwise go unnoticed.
//! [`load_or_default`] is the one tolerant load, kept for the `_hook` process,
//! which runs inside the operator's own agent and must never fail it over
//! banto's configuration.

use std::path::{Path, PathBuf};

use banto_core::config::legacy_brigade_keys_in;
pub use banto_core::config::{
    ActivityConfig, AttentionConfig, BrigadeConfig, Config, HostNotify, KeysConfig, MemoryConfig,
    RelayMode,
};

/// `dirs::config_dir()/banto/config.toml`
/// (e.g. `%APPDATA%\banto\config.toml` on Windows,
/// `~/.config/banto/config.toml` on Linux).
pub fn default_config_path() -> Option<PathBuf> {
    dirs::config_dir().map(|dir| dir.join("banto").join("config.toml"))
}

/// Errors from the strict [`load`] and [`load_explicit`]. Its `Display` spells
/// the path with `{:?}`; to show one to the operator use [`ConfigError::path`]
/// and [`ConfigError::reason`].
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// The file does not exist. Only [`load_explicit`] treats this as an
    /// error; [`load`] treats a missing file as "use the defaults".
    #[error("config file not found: {path:?}")]
    Missing { path: PathBuf },
    /// The file exists but could not be read.
    #[error("failed to read config file {path:?}: {source}")]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    /// The file is not valid TOML (or a field has the wrong shape).
    #[error("failed to parse config file {path:?}: {source}")]
    Parse {
        path: PathBuf,
        #[source]
        source: toml::de::Error,
    },
}

impl ConfigError {
    /// The file the error is about.
    pub fn path(&self) -> &Path {
        match self {
            Self::Missing { path } | Self::Read { path, .. } | Self::Parse { path, .. } => path,
        }
    }

    /// Why the file could not be used, as the failing layer words it and without
    /// the path (the `Display` of this error spells the path with `{:?}`, which
    /// doubles every backslash of a Windows path; a caller that shows the path
    /// itself uses [`Self::path`] and this). A parse error is `toml`'s own text:
    /// line, column, the offending line and what was expected, which is why it
    /// is not paraphrased here.
    pub fn reason(&self) -> String {
        match self {
            Self::Missing { .. } => "the file does not exist".to_string(),
            Self::Read { source, .. } => source.to_string(),
            Self::Parse { source, .. } => source.to_string().trim_end().to_string(),
        }
    }
}

/// Reads and parses `path`, distinguishing "file does not exist" (`Ok(None)`)
/// from every other outcome, so [`load`] and [`load_explicit`] can each
/// decide what a missing file means without duplicating the read/parse
/// logic.
fn read_and_parse(path: &Path) -> Result<Option<Config>, ConfigError> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => {
            return Err(ConfigError::Read {
                path: path.to_path_buf(),
                source: err,
            });
        }
    };
    parse(path, &text).map(Some)
}

/// What a file holding `text` at `path` loads as: the parse every load above
/// makes, for `config_edit` to hold a file it has not written yet to.
pub(crate) fn parse(path: &Path, text: &str) -> Result<Config, ConfigError> {
    let mut config: Config = toml::from_str(text).map_err(|source| ConfigError::Parse {
        path: path.to_path_buf(),
        source,
    })?;
    config.brigade.legacy_keys = legacy_brigade_keys_written(text);
    Ok(config)
}

/// The legacy flat keys `text` wrote under `[brigade]`. Asked of the file and
/// not of the parsed `Config`, whose flat fields hold the built-in when the
/// key is absent and so cannot say whether the file wrote the built-in itself.
/// `text` has already parsed, so a failure here only means there is nothing to
/// report.
fn legacy_brigade_keys_written(text: &str) -> Vec<&'static str> {
    let Ok(table) = text.parse::<toml::Table>() else {
        return Vec::new();
    };
    let Some(brigade) = table.get("brigade").and_then(toml::Value::as_table) else {
        return Vec::new();
    };
    legacy_brigade_keys_in(brigade.keys().map(String::as_str))
}

/// Strict load, for a file banto found for itself (or one a parent banto
/// handed down). A missing file yields all defaults (running without a config
/// file is normal), but an unreadable or unparsable file is an error.
pub fn load(path: &Path) -> Result<Config, ConfigError> {
    Ok(read_and_parse(path)?.unwrap_or_default())
}

/// Load for an explicit override (`--config` / `BANTO_CONFIG`): unlike
/// [`load`], a missing file is *also* an error — the operator named this
/// path on purpose, so silently falling back to defaults would hide a typo.
pub fn load_explicit(path: &Path) -> Result<Config, ConfigError> {
    read_and_parse(path)?.ok_or_else(|| ConfigError::Missing {
        path: path.to_path_buf(),
    })
}

/// Tolerant load: any read or parse failure silently falls back to the
/// defaults. Only the `_hook` process uses it (`startup::Strictness::Lenient`);
/// every other process refuses a file that is there and unusable. See the module
/// docs.
pub fn load_or_default(path: &Path) -> Config {
    load(path).unwrap_or_default()
}

/// Which tier of the resolution order in [`resolve_config_path`] produced a
/// config path, and therefore how strictly it should be loaded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigSource {
    /// `--config` or `BANTO_CONFIG`: named explicitly by the operator, so it
    /// must exist and parse — load with [`load_explicit`].
    Explicit(PathBuf),
    /// `$XDG_CONFIG_HOME/banto/config.toml` or `~/.config/banto/config.toml`,
    /// found by existence probing. Loaded with [`load`], like the platform
    /// default: the file must be usable, though not even there is fine for
    /// the default (the explicit overrides alone must exist).
    Discovered(PathBuf),
    /// `dirs::config_dir()/banto/config.toml`, the final, unconditional
    /// fallback. `None` only when the platform has no config dir at all.
    Default(Option<PathBuf>),
}

/// Resolves which `config.toml` banto should load, first hit wins:
///
/// 1. `cli_override` (`--config`) — must exist, loaded via [`load_explicit`].
/// 2. `env_override` (`BANTO_CONFIG`) — same strictness.
/// 3. `$XDG_CONFIG_HOME/banto/config.toml`, honored on every platform
///    (including Windows, for operators who set it deliberately) when
///    `xdg_config_home` is set and non-empty *and* the file exists.
/// 4. `~/.config/banto/config.toml` (`home`-based), on every platform, if it
///    exists.
/// 5. `default_path` (what [`default_config_path`] returns), unconditionally:
///    a missing file there just means defaults (a broken one is an error, as
///    for every file found on the way).
///
/// Takes every input, the final tier's path included, as a parameter rather
/// than reading it itself, so this stays a pure function of its arguments and
/// tests need no real environment mutation and never name the real config
/// directory; `startup::Env::from_process` reads the real values.
pub fn resolve_config_path(
    cli_override: Option<&Path>,
    env_override: Option<&Path>,
    xdg_config_home: Option<&Path>,
    home: Option<&Path>,
    default_path: Option<PathBuf>,
) -> ConfigSource {
    if let Some(path) = cli_override {
        return ConfigSource::Explicit(path.to_path_buf());
    }
    if let Some(path) = env_override {
        return ConfigSource::Explicit(path.to_path_buf());
    }
    if let Some(xdg) = xdg_config_home.filter(|path| !path.as_os_str().is_empty()) {
        let candidate = xdg.join("banto").join("config.toml");
        if candidate.exists() {
            return ConfigSource::Discovered(candidate);
        }
    }
    if let Some(home) = home {
        let candidate = home.join(".config").join("banto").join("config.toml");
        if candidate.exists() {
            return ConfigSource::Discovered(candidate);
        }
    }
    ConfigSource::Default(default_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_config(dir: &tempfile::TempDir, text: &str) -> PathBuf {
        let path = dir.path().join("config.toml");
        std::fs::write(&path, text).unwrap();
        path
    }

    #[test]
    fn missing_file_yields_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("does-not-exist.toml");
        assert_eq!(load(&path).unwrap(), Config::default());
        assert_eq!(load_or_default(&path), Config::default());
    }

    #[test]
    fn a_populated_file_round_trips_through_load() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_config(
            &dir,
            "agents = \"codex\"\n[brigade]\nworkers = 3\nworker_model = \"opus\"\n",
        );
        let config = load(&path).unwrap();
        assert_eq!(config.agents, "codex");
        assert_eq!(config.brigade.workers, 3);
        assert_eq!(config.brigade.worker_model, "opus");
    }

    #[test]
    fn invalid_toml_errors_strictly_and_defaults_tolerantly() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_config(&dir, "agents = [not toml");
        assert!(matches!(load(&path), Err(ConfigError::Parse { .. })));
        assert_eq!(load_or_default(&path), Config::default());
    }

    #[test]
    fn wrong_field_type_is_a_parse_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_config(&dir, "claude_home = 5\n");
        assert!(matches!(load(&path), Err(ConfigError::Parse { .. })));
        assert_eq!(load_or_default(&path), Config::default());
    }

    #[test]
    fn load_records_which_legacy_brigade_keys_the_file_wrote() {
        let dir = tempfile::tempdir().unwrap();
        // A legacy key that holds the built-in is still written; the same name
        // inside a product table, or at the top level, is not a legacy key.
        let path = write_config(
            &dir,
            "worker_model = \"top level, not [brigade]\"\n\
             [brigade]\nworkers = 2\nworker_model = \"sonnet\"\nworker_effort_codex = \"low\"\n\
             [brigade.claude]\nworker_effort = \"high\"\n\
             [other]\ngoinkyo_model = \"x\"\n",
        );
        let config = load(&path).unwrap();
        assert_eq!(
            config.brigade.legacy_keys,
            ["worker_model", "worker_effort_codex"]
        );
        // Strict, explicit and tolerant loads all say so: `_hook` reads the same file.
        assert_eq!(load_explicit(&path).unwrap().brigade.legacy_keys.len(), 2);
        assert_eq!(load_or_default(&path).brigade.legacy_keys.len(), 2);
    }

    #[test]
    fn a_file_with_no_legacy_key_records_none_and_has_no_notice() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_config(
            &dir,
            "[brigade]\nworkers = 2\n[brigade.claude]\nworker_model = \"opus\"\n\
             [brigade.codex]\nworker_effort = \"low\"\n",
        );
        let config = load(&path).unwrap();
        assert!(config.brigade.legacy_keys.is_empty());
        assert_eq!(config.brigade.legacy_key_notice(), None);
        assert_eq!(
            load(&dir.path().join("absent.toml")).unwrap(),
            Config::default()
        );
    }

    #[test]
    fn a_file_with_a_legacy_key_and_its_table_loads_with_the_table_winning_and_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_config(
            &dir,
            "[brigade]\nworker_model_codex = \"old\"\nworker_effort = \"low\"\n\
             [brigade.codex]\nworker_model = \"new\"\n",
        );
        let config = load(&path).unwrap();
        assert_eq!(
            config
                .brigade
                .worker_model_for(banto_core::model::AgentKind::Codex),
            Some("new")
        );
        assert_eq!(
            config
                .brigade
                .worker_effort_for(banto_core::model::AgentKind::ClaudeCode),
            Some("low")
        );
        assert_eq!(
            config.brigade.legacy_key_notice().as_deref(),
            Some(
                "config: legacy [brigade] keys (worker_effort, worker_model_codex) moved to \
                 [brigade.claude]/[brigade.codex]; see README; 1 ignored (the table wins)"
            )
        );
    }

    #[test]
    fn a_wrong_type_in_a_product_table_or_a_legacy_key_stops_the_load() {
        let dir = tempfile::tempdir().unwrap();
        for text in [
            "[brigade.claude]\nworker_model = 5\n",
            "[brigade]\nworker_model = 5\n",
        ] {
            let path = write_config(&dir, text);
            assert!(
                matches!(load(&path), Err(ConfigError::Parse { .. })),
                "{text}"
            );
        }
    }

    #[test]
    fn a_plain_brigade_key_written_below_a_product_table_stops_the_load_at_its_line() {
        let dir = tempfile::tempdir().unwrap();
        for (text, line, key) in [
            (
                "[brigade.claude]
worker_model = \"x\"
relay = \"typo\"
",
                3,
                "relay",
            ),
            (
                "[brigade.codex]
workers = 5
",
                2,
                "workers",
            ),
            (
                "[brigade.claude]
worker_model_codex = \"terra\"
",
                2,
                "worker_model_codex",
            ),
        ] {
            let path = write_config(&dir, text);
            for error in [load(&path).unwrap_err(), load_explicit(&path).unwrap_err()] {
                assert!(matches!(error, ConfigError::Parse { .. }), "{text}");
                let reason = error.reason();
                assert!(
                    reason.starts_with(&format!("TOML parse error at line {line}, column ")),
                    "{reason}"
                );
                assert!(reason.contains(&format!("`{key}` ")), "{reason}");
            }
            // `_hook` loads leniently and must go on without the file.
            assert_eq!(load_or_default(&path), Config::default());
        }
    }

    /// The first TOML block under `heading` in a document, as `load` reads it.
    fn load_example(document: &str, heading: &str) -> Config {
        // CI's Windows checkout converts the documents to CRLF.
        let document = &document.replace("\r\n", "\n");
        let section = document.find(heading).expect("the Configuration section");
        let from = section
            + document[section..].find("```toml\n").expect("a toml block")
            + "```toml\n".len();
        let example = &document[from..from + document[from..].find("```").expect("its end")];
        let dir = tempfile::tempdir().unwrap();
        load(&write_config(&dir, example)).unwrap()
    }

    /// The full example, held in both languages to the same thing: the file
    /// parses, it uses no legacy key, and every product-table line says what
    /// the built-in is, so an example that drifts from the defaults fails here.
    fn full_example_matches_the_built_ins(document: &str, heading: &str) {
        use banto_core::model::AgentKind::{ClaudeCode, Codex};
        let config = load_example(document, heading);
        let (brigade, built_in) = (&config.brigade, BrigadeConfig::default());
        assert!(brigade.legacy_keys.is_empty());
        // Written out, it means what leaving it out does.
        assert_eq!(config.default_agent, Some(ClaudeCode));
        assert_eq!(brigade.claude.worker_model.as_deref(), Some("sonnet"));
        assert_eq!(brigade.codex.worker_model.as_deref(), Some("terra"));
        for agent in [ClaudeCode, Codex] {
            assert_eq!(
                brigade.worker_model_for(agent),
                built_in.worker_model_for(agent)
            );
            assert_eq!(
                brigade.worker_effort_for(agent),
                built_in.worker_effort_for(agent)
            );
        }
        assert_eq!(brigade.goinkyo_model(), built_in.goinkyo_model());
        assert_eq!(brigade.goinkyo_effort(), built_in.goinkyo_effort());
        assert_eq!(
            brigade.goinkyo_agent,
            banto_core::config::GoinkyoAgentSetting::Inherit
        );
        // A Codex Goinkyo's and Planner's keys are written as the built-in words.
        assert_eq!(brigade.codex.goinkyo_model.as_deref(), Some("sol"));
        assert_eq!(brigade.codex.goinkyo_effort.as_deref(), Some("xhigh"));
        assert_eq!(brigade.codex.planner_model.as_deref(), Some("sol"));
        assert_eq!(brigade.codex.planner_effort.as_deref(), Some("xhigh"));
        for agent in [ClaudeCode, Codex] {
            assert_eq!(
                brigade.goinkyo_model_for(agent),
                built_in.goinkyo_model_for(agent)
            );
            assert_eq!(
                brigade.goinkyo_effort_for(agent),
                built_in.goinkyo_effort_for(agent)
            );
        }
        assert_eq!(brigade.goinkyo_model_for(Codex), Some("sol"));
        for agent in [ClaudeCode, Codex] {
            assert_eq!(
                brigade.planner_model_for(agent),
                built_in.planner_model_for(agent)
            );
            assert_eq!(
                brigade.planner_effort_for(agent),
                built_in.planner_effort_for(agent)
            );
        }
        assert_eq!(
            brigade.worker_permission_mode(),
            built_in.worker_permission_mode()
        );
        assert_eq!(
            brigade.goinkyo_permission_mode(),
            built_in.goinkyo_permission_mode()
        );
        // The plain keys written above the tables are still the plain keys.
        assert_eq!(brigade.workers, 1);
        assert_eq!(brigade.relay, RelayMode::Auto);
        assert!(brigade.request_attention);
        assert!(!config.memory.enabled);
    }

    #[test]
    fn the_full_configuration_example_loads_and_matches_the_built_ins() {
        full_example_matches_the_built_ins(
            include_str!("../../../docs/configuration.md"),
            "# Configuration\n",
        );
        full_example_matches_the_built_ins(
            include_str!("../../../docs/configuration.ja.md"),
            "# 設定\n",
        );
    }

    /// The short example in the READMEs writes only built-in values, so a file
    /// copied from it behaves as no file does.
    #[test]
    fn the_readmes_configuration_example_loads_and_matches_the_built_ins() {
        use banto_core::model::AgentKind::{ClaudeCode, Codex};
        for (readme, heading) in [
            (include_str!("../../../README.md"), "\n## Configuration\n"),
            (include_str!("../../../README.ja.md"), "\n## 設定\n"),
        ] {
            let config = load_example(readme, heading);
            let (brigade, built_in) = (&config.brigade, BrigadeConfig::default());
            assert!(brigade.legacy_keys.is_empty());
            // Left out, it is "", which means the same.
            assert_eq!(config.agents, "all");
            assert_eq!(brigade.workers, built_in.workers);
            assert_eq!(brigade.relay, built_in.relay);
            assert_eq!(brigade.claude.worker_model.as_deref(), Some("sonnet"));
            assert_eq!(brigade.codex.worker_model.as_deref(), Some("terra"));
            for agent in [ClaudeCode, Codex] {
                assert_eq!(
                    brigade.worker_model_for(agent),
                    built_in.worker_model_for(agent)
                );
            }
            assert!(!config.memory.enabled);
        }
    }

    /// A config file written when `opener` was a setting still loads, through
    /// every way of loading one — strict, explicit and tolerant — whatever shape
    /// the leftover takes, and the rest of the file is read as written.
    #[test]
    fn a_leftover_opener_setting_is_not_an_error_on_any_load_path() {
        let dir = tempfile::tempdir().unwrap();
        for text in [
            "opener = \"psmux\"\n[brigade]\nworkers = 3\n",
            "opener = \"no-such-backend\"\n[brigade]\nworkers = 3\n",
            "[opener]\nmode = \"windows-terminal\"\n[brigade]\nworkers = 3\n",
        ] {
            let path = write_config(&dir, text);
            for config in [
                load(&path).unwrap(),
                load_explicit(&path).unwrap(),
                load_or_default(&path),
            ] {
                assert_eq!(config.brigade.workers, 3, "{text:?}");
            }
        }
    }

    #[test]
    fn default_config_path_ends_in_banto_directory() {
        // Only inspects the computed path; never creates or writes it.
        if let Some(path) = default_config_path() {
            assert!(path.ends_with(Path::new("banto").join("config.toml")));
        }
    }

    #[test]
    fn load_explicit_errors_on_a_missing_file_unlike_load() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("does-not-exist.toml");
        assert_eq!(load(&path).unwrap(), Config::default());
        assert!(matches!(
            load_explicit(&path),
            Err(ConfigError::Missing { .. })
        ));
    }

    #[test]
    fn load_explicit_round_trips_an_existing_file_like_load() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_config(&dir, "agents = \"codex\"\n");
        assert_eq!(load_explicit(&path).unwrap(), load(&path).unwrap());
    }

    #[test]
    fn load_explicit_still_surfaces_a_parse_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_config(&dir, "agents = [not toml");
        assert!(matches!(
            load_explicit(&path),
            Err(ConfigError::Parse { .. })
        ));
    }

    // -- resolve_config_path -------------------------------------------

    /// The final tier's path in these tests: synthetic, so no test depends on
    /// (or names) the platform's real config directory.
    fn synthetic_default() -> Option<PathBuf> {
        Some(PathBuf::from("/synthetic/default/banto/config.toml"))
    }

    fn resolve(
        cli_override: Option<&Path>,
        env_override: Option<&Path>,
        xdg_config_home: Option<&Path>,
        home: Option<&Path>,
    ) -> ConfigSource {
        resolve_config_path(
            cli_override,
            env_override,
            xdg_config_home,
            home,
            synthetic_default(),
        )
    }

    fn banto_dir(root: &Path) -> PathBuf {
        root.join("banto")
    }

    fn touch_config(root: &Path) -> PathBuf {
        let dir = banto_dir(root);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        std::fs::write(&path, "").unwrap();
        path
    }

    #[test]
    fn explicit_cli_override_wins_over_everything_even_if_nothing_else_exists() {
        let cli = PathBuf::from("/synthetic/cli-config.toml");
        let source = resolve(Some(&cli), None, None, None);
        assert_eq!(source, ConfigSource::Explicit(cli));
    }

    #[test]
    fn explicit_env_override_wins_when_no_cli_override_is_given() {
        let env = PathBuf::from("/synthetic/env-config.toml");
        let source = resolve(None, Some(&env), None, None);
        assert_eq!(source, ConfigSource::Explicit(env));
    }

    #[test]
    fn cli_override_beats_env_override_when_both_are_given() {
        let cli = PathBuf::from("/synthetic/cli-config.toml");
        let env = PathBuf::from("/synthetic/env-config.toml");
        let source = resolve(Some(&cli), Some(&env), None, None);
        assert_eq!(source, ConfigSource::Explicit(cli));
    }

    #[test]
    fn xdg_config_home_is_used_when_set_non_empty_and_the_file_exists() {
        let xdg_root = tempfile::tempdir().unwrap();
        let expected = touch_config(xdg_root.path());

        let source = resolve(None, None, Some(xdg_root.path()), None);
        assert_eq!(source, ConfigSource::Discovered(expected));
    }

    #[test]
    fn xdg_config_home_is_ignored_when_the_file_does_not_exist_there() {
        let xdg_root = tempfile::tempdir().unwrap();
        // banto/config.toml is never created under xdg_root.

        let source = resolve(None, None, Some(xdg_root.path()), None);
        assert_eq!(source, ConfigSource::Default(synthetic_default()));
    }

    #[test]
    fn xdg_config_home_set_to_an_empty_path_is_treated_as_unset() {
        let xdg_root = tempfile::tempdir().unwrap();
        touch_config(xdg_root.path());

        let source = resolve(None, None, Some(Path::new("")), None);
        assert_eq!(source, ConfigSource::Default(synthetic_default()));
    }

    #[test]
    fn xdg_config_home_beats_home_dot_config_when_both_have_the_file() {
        let xdg_root = tempfile::tempdir().unwrap();
        let home_root = tempfile::tempdir().unwrap();
        let expected = touch_config(xdg_root.path());
        std::fs::create_dir_all(home_root.path().join(".config").join("banto")).unwrap();
        std::fs::write(
            home_root
                .path()
                .join(".config")
                .join("banto")
                .join("config.toml"),
            "",
        )
        .unwrap();

        let source = resolve(None, None, Some(xdg_root.path()), Some(home_root.path()));
        assert_eq!(source, ConfigSource::Discovered(expected));
    }

    #[test]
    fn home_dot_config_is_used_when_xdg_is_unset_and_the_file_exists() {
        let home_root = tempfile::tempdir().unwrap();
        let dotconfig = home_root.path().join(".config");
        let dir = dotconfig.join("banto");
        std::fs::create_dir_all(&dir).unwrap();
        let expected = dir.join("config.toml");
        std::fs::write(&expected, "").unwrap();

        let source = resolve(None, None, None, Some(home_root.path()));
        assert_eq!(source, ConfigSource::Discovered(expected));
    }

    #[test]
    fn home_dot_config_is_ignored_when_the_file_does_not_exist_there() {
        let home_root = tempfile::tempdir().unwrap();
        // ~/.config/banto/config.toml is never created under home_root.

        let source = resolve(None, None, None, Some(home_root.path()));
        assert_eq!(source, ConfigSource::Default(synthetic_default()));
    }

    #[test]
    fn falls_back_to_the_supplied_default_when_nothing_else_is_set() {
        let source = resolve(None, None, None, None);
        assert_eq!(source, ConfigSource::Default(synthetic_default()));
    }
}
