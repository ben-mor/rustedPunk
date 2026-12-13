//! Server configuration, read from environment variables.

use std::fmt;
use std::net::SocketAddr;
use std::path::PathBuf;

/// Loopback only: the server holds GM secrets and has no login yet (#48).
/// Until then it runs in local mode, which refuses any other address.
pub const DEFAULT_BIND: &str = "127.0.0.1:8047";

/// Overrides the bind address, e.g. `127.0.0.1:9000`.
pub const ENV_BIND: &str = "RUSTEDPUNK_BIND";
/// Overrides the database path.
pub const ENV_DB: &str = "RUSTEDPUNK_DB";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub bind: SocketAddr,
    pub db_path: PathBuf,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ConfigError {
    InvalidBind(String),
    /// Local mode logs everyone in as GM, so it must not be reachable from
    /// other machines.
    NotLoopback(SocketAddr),
    /// Neither `RUSTEDPUNK_DB`, `XDG_DATA_HOME` nor `HOME` is usable.
    NoDataDir,
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConfigError::InvalidBind(value) => {
                write!(
                    f,
                    "{ENV_BIND}={value:?} is not an address like {DEFAULT_BIND}"
                )
            }
            ConfigError::NotLoopback(addr) => write!(
                f,
                "{ENV_BIND}={addr} is not a loopback address; without a login (#48) the server \
                 logs everyone in as GM and may only listen on 127.0.0.1 or [::1]"
            ),
            ConfigError::NoDataDir => write!(
                f,
                "cannot find a data directory (HOME is not set); set {ENV_DB} to the database file"
            ),
        }
    }
}

impl std::error::Error for ConfigError {}

impl Config {
    pub fn from_env() -> Result<Config, ConfigError> {
        Config::from_lookup(|key| std::env::var(key).ok())
    }

    /// Builds the config from any key lookup, so tests need not touch the
    /// process environment. Empty values count as unset.
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<Config, ConfigError> {
        let get = |key: &str| get(key).filter(|value| !value.is_empty());

        let bind_text = get(ENV_BIND).unwrap_or_else(|| DEFAULT_BIND.to_string());
        let bind: SocketAddr = bind_text
            .parse()
            .map_err(|_| ConfigError::InvalidBind(bind_text))?;
        if !bind.ip().is_loopback() {
            return Err(ConfigError::NotLoopback(bind));
        }

        let db_path = match get(ENV_DB) {
            Some(path) => PathBuf::from(path),
            None => default_db_path(get("XDG_DATA_HOME"), get("HOME"))?,
        };

        Ok(Config { bind, db_path })
    }
}

/// `$XDG_DATA_HOME/rustedpunk/rustedpunk.sqlite`, falling back to
/// `~/.local/share`. Deliberately outside the repository: the database holds
/// GM secrets.
fn default_db_path(
    xdg_data_home: Option<String>,
    home: Option<String>,
) -> Result<PathBuf, ConfigError> {
    // The XDG spec says to ignore relative paths.
    let xdg = xdg_data_home
        .map(PathBuf::from)
        .filter(|path| path.is_absolute());
    let data_dir = match (xdg, home) {
        (Some(xdg), _) => xdg,
        (None, Some(home)) => PathBuf::from(home).join(".local").join("share"),
        (None, None) => return Err(ConfigError::NoDataDir),
    };
    Ok(data_dir.join("rustedpunk").join("rustedpunk.sqlite"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn config_with(vars: &[(&str, &str)]) -> Result<Config, ConfigError> {
        let vars: HashMap<String, String> = vars
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        Config::from_lookup(|key| vars.get(key).cloned())
    }

    #[test]
    fn defaults_bind_loopback_and_db_under_home() {
        let config = config_with(&[("HOME", "/home/gm")]).unwrap();
        assert_eq!(config.bind, "127.0.0.1:8047".parse().unwrap());
        assert_eq!(
            config.db_path,
            PathBuf::from("/home/gm/.local/share/rustedpunk/rustedpunk.sqlite")
        );
    }

    #[test]
    fn xdg_data_home_wins_over_home() {
        let config = config_with(&[("HOME", "/home/gm"), ("XDG_DATA_HOME", "/data")]).unwrap();
        assert_eq!(
            config.db_path,
            PathBuf::from("/data/rustedpunk/rustedpunk.sqlite")
        );
    }

    #[test]
    fn relative_xdg_data_home_is_ignored() {
        let config = config_with(&[("HOME", "/home/gm"), ("XDG_DATA_HOME", "data")]).unwrap();
        assert!(config.db_path.starts_with("/home/gm/.local/share"));
    }

    #[test]
    fn env_overrides_bind_and_db() {
        let config = config_with(&[
            (ENV_BIND, "127.0.0.1:9000"),
            (ENV_DB, "/tmp/campaign.sqlite"),
        ])
        .unwrap();
        assert_eq!(config.bind, "127.0.0.1:9000".parse().unwrap());
        assert_eq!(config.db_path, PathBuf::from("/tmp/campaign.sqlite"));
    }

    #[test]
    fn empty_values_count_as_unset() {
        let config = config_with(&[(ENV_BIND, ""), (ENV_DB, ""), ("HOME", "/home/gm")]).unwrap();
        assert_eq!(config.bind, "127.0.0.1:8047".parse().unwrap());
        assert!(config.db_path.starts_with("/home/gm"));
    }

    #[test]
    fn invalid_bind_is_an_error() {
        assert_eq!(
            config_with(&[(ENV_BIND, "localhost"), ("HOME", "/home/gm")]),
            Err(ConfigError::InvalidBind("localhost".to_string()))
        );
    }

    #[test]
    fn local_mode_refuses_addresses_other_machines_can_reach() {
        for addr in ["0.0.0.0:8047", "192.168.1.5:8047", "[::]:8047"] {
            assert_eq!(
                config_with(&[(ENV_BIND, addr), ("HOME", "/home/gm")]),
                Err(ConfigError::NotLoopback(addr.parse().unwrap())),
                "{addr}"
            );
        }
        for addr in ["127.0.0.1:9000", "127.0.0.2:9000", "[::1]:9000"] {
            assert!(config_with(&[(ENV_BIND, addr), ("HOME", "/home/gm")]).is_ok());
        }
    }

    #[test]
    fn no_home_and_no_db_is_an_error() {
        assert_eq!(config_with(&[]), Err(ConfigError::NoDataDir));
    }
}
