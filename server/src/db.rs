//! SQLite storage: opening the database and running the embedded migrations.

use rusqlite::{Connection, Transaction};
use std::fmt;
use std::path::Path;

/// One schema step, plain SQL. Its version is its position in
/// [`MIGRATIONS`] (first = 1); the database stores the version it has reached
/// in `PRAGMA user_version`.
#[derive(Debug, Clone, Copy)]
pub struct Migration {
    pub name: &'static str,
    pub sql: &'static str,
}

/// All migrations, oldest first. Only ever append; never edit one that has
/// reached `main`.
pub const MIGRATIONS: &[Migration] = &[
    Migration {
        name: "0001_init",
        sql: include_str!("../migrations/0001_init.sql"),
    },
    Migration {
        name: "0002_data_model",
        sql: include_str!("../migrations/0002_data_model.sql"),
    },
    Migration {
        name: "0003_news",
        sql: include_str!("../migrations/0003_news.sql"),
    },
    Migration {
        name: "0004_news_stop_ids",
        sql: include_str!("../migrations/0004_news_stop_ids.sql"),
    },
    Migration {
        name: "0005_news_link_distance",
        sql: include_str!("../migrations/0005_news_link_distance.sql"),
    },
    Migration {
        name: "0006_news_newsworthiness",
        sql: include_str!("../migrations/0006_news_newsworthiness.sql"),
    },
    Migration {
        name: "0007_encounters",
        sql: include_str!("../migrations/0007_encounters.sql"),
    },
    Migration {
        name: "0008_loot",
        sql: include_str!("../migrations/0008_loot.sql"),
    },
];

#[derive(Debug)]
pub enum DbError {
    Io(std::io::Error),
    Sqlite(rusqlite::Error),
    /// The database was written by a newer server than this one.
    TooNew {
        found: u32,
        known: u32,
    },
    Migration {
        name: &'static str,
        source: rusqlite::Error,
    },
}

impl fmt::Display for DbError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DbError::Io(e) => write!(f, "cannot create the database directory: {e}"),
            DbError::Sqlite(e) => write!(f, "database error: {e}"),
            DbError::TooNew { found, known } => write!(
                f,
                "database schema version {found} is newer than this server knows ({known}); \
                 update the server"
            ),
            DbError::Migration { name, source } => write!(f, "migration {name} failed: {source}"),
        }
    }
}

impl std::error::Error for DbError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            DbError::Io(e) => Some(e),
            DbError::Sqlite(e) | DbError::Migration { source: e, .. } => Some(e),
            DbError::TooNew { .. } => None,
        }
    }
}

impl From<rusqlite::Error> for DbError {
    fn from(e: rusqlite::Error) -> Self {
        DbError::Sqlite(e)
    }
}

/// Opens (or creates) the database file, creating missing parent directories,
/// and brings the schema up to date.
pub fn open(path: &Path) -> Result<Connection, DbError> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(DbError::Io)?;
    }
    let mut conn = Connection::open(path)?;
    // WAL lets readers continue while a write is in progress; returns the mode.
    conn.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))?;
    prepare(&mut conn)?;
    Ok(conn)
}

/// A fresh, fully migrated database that lives only in memory (tests).
pub fn open_in_memory() -> Result<Connection, DbError> {
    let mut conn = Connection::open_in_memory()?;
    prepare(&mut conn)?;
    Ok(conn)
}

fn prepare(conn: &mut Connection) -> Result<(), DbError> {
    conn.pragma_update(None, "foreign_keys", true)?;
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    migrate(conn, MIGRATIONS)?;
    Ok(())
}

pub fn schema_version(conn: &Connection) -> rusqlite::Result<u32> {
    conn.query_row("PRAGMA user_version", [], |row| row.get(0))
}

/// Applies every migration the database has not seen yet, each in its own
/// transaction. Returns the resulting schema version.
pub fn migrate(conn: &mut Connection, migrations: &[Migration]) -> Result<u32, DbError> {
    let known = migrations.len() as u32;
    let current = schema_version(conn)?;
    if current > known {
        return Err(DbError::TooNew {
            found: current,
            known,
        });
    }
    for (index, migration) in migrations.iter().enumerate().skip(current as usize) {
        let version = index as u32 + 1;
        let tx = conn.transaction()?;
        apply(&tx, migration, version).map_err(|source| DbError::Migration {
            name: migration.name,
            source,
        })?;
        tx.commit()?;
    }
    Ok(known)
}

fn apply(tx: &Transaction, migration: &Migration, version: u32) -> rusqlite::Result<()> {
    tx.execute_batch(migration.sql)?;
    tx.pragma_update(None, "user_version", version)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST_MIGRATIONS: &[Migration] = &[
        Migration {
            name: "one",
            sql: "CREATE TABLE a (x INTEGER);",
        },
        Migration {
            name: "two",
            sql: "CREATE TABLE b (y INTEGER);",
        },
    ];

    fn table_exists(conn: &Connection, name: &str) -> bool {
        conn.query_row(
            "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
            [name],
            |row| row.get::<_, i64>(0),
        )
        .unwrap()
            == 1
    }

    #[test]
    fn in_memory_db_is_fully_migrated() {
        let conn = open_in_memory().unwrap();
        assert_eq!(schema_version(&conn).unwrap(), MIGRATIONS.len() as u32);
        for table in [
            "server_meta",
            "users",
            "campaigns",
            "memberships",
            "objects",
        ] {
            assert!(table_exists(&conn, table), "{table}");
        }
    }

    /// The number in a migration's name is its version, the same on every
    /// branch, so branches can be merged in any order.
    #[test]
    fn migration_names_match_their_version() {
        for (i, migration) in MIGRATIONS.iter().enumerate() {
            let prefix = format!("{:04}_", i + 1);
            assert!(
                migration.name.starts_with(&prefix),
                "{} should start with {prefix}",
                migration.name
            );
            let file = format!("../migrations/{}.sql", migration.name);
            let on_disk = std::fs::read_to_string(
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("src")
                    .join(&file),
            )
            .unwrap();
            assert_eq!(migration.sql, on_disk, "{file}");
        }
    }

    #[test]
    fn migrate_applies_all_then_nothing() {
        let mut conn = Connection::open_in_memory().unwrap();
        assert_eq!(migrate(&mut conn, &TEST_MIGRATIONS[..1]).unwrap(), 1);
        assert!(table_exists(&conn, "a"));
        assert!(!table_exists(&conn, "b"));

        // A newer binary picks up where the old one stopped.
        assert_eq!(migrate(&mut conn, TEST_MIGRATIONS).unwrap(), 2);
        assert!(table_exists(&conn, "b"));

        // Running again is a no-op (would fail with "table a already exists").
        assert_eq!(migrate(&mut conn, TEST_MIGRATIONS).unwrap(), 2);
    }

    #[test]
    fn failed_migration_is_rolled_back() {
        let broken = &[
            TEST_MIGRATIONS[0],
            Migration {
                name: "broken",
                sql: "CREATE TABLE c (z INTEGER); THIS IS NOT SQL;",
            },
        ];
        let mut conn = Connection::open_in_memory().unwrap();
        let err = migrate(&mut conn, broken).unwrap_err();
        assert!(matches!(err, DbError::Migration { name: "broken", .. }));
        assert_eq!(schema_version(&conn).unwrap(), 1);
        assert!(!table_exists(&conn, "c"));
    }

    #[test]
    fn newer_database_is_refused() {
        let mut conn = Connection::open_in_memory().unwrap();
        migrate(&mut conn, TEST_MIGRATIONS).unwrap();
        let err = migrate(&mut conn, &TEST_MIGRATIONS[..1]).unwrap_err();
        assert!(matches!(err, DbError::TooNew { found: 2, known: 1 }));
    }

    #[test]
    fn open_creates_directory_and_keeps_data() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("test.sqlite");
        let created_at: String = {
            let conn = open(&path).unwrap();
            conn.query_row(
                "SELECT value FROM server_meta WHERE key = 'created_at'",
                [],
                |row| row.get(0),
            )
            .unwrap()
        };
        let conn = open(&path).unwrap();
        let again: String = conn
            .query_row(
                "SELECT value FROM server_meta WHERE key = 'created_at'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(created_at, again);
    }
}
