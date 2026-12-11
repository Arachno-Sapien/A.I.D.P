//! Commands the user chose to always allow in a folder (decision 0030) or in any
//! folder (decision 0038).

use rusqlite::{params, Connection};
use serde::Serialize;
use specta::Type;

/// The `folder` of a command allowed everywhere. No folder's path is a bare `*`.
pub const ANY_FOLDER: &str = "*";

#[derive(Serialize, Type, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AllowedCommand {
    /// The folder's path, or `*` for any folder.
    pub folder: String,
    pub command: String,
}

/// Remembers `command` for `folder`. Only its ends are trimmed, so a match is exact.
pub fn allow(conn: &Connection, folder: &str, command: &str) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO allowed_commands (folder, command) VALUES (?1, ?2);",
        params![folder, command.trim()],
    )?;
    Ok(())
}

pub fn is_allowed(conn: &Connection, folder: &str, command: &str) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM allowed_commands WHERE folder IN (?1, ?3) AND command = ?2);",
        params![folder, command.trim(), ANY_FOLDER],
        |row| row.get(0),
    )
}

pub fn list(conn: &Connection) -> rusqlite::Result<Vec<AllowedCommand>> {
    let mut stmt =
        conn.prepare("SELECT folder, command FROM allowed_commands ORDER BY folder, command;")?;
    let rows = stmt.query_map([], |row| {
        Ok(AllowedCommand {
            folder: row.get(0)?,
            command: row.get(1)?,
        })
    })?;
    rows.collect()
}

pub fn remove(conn: &Connection, folder: &str, command: &str) -> rusqlite::Result<usize> {
    conn.execute(
        "DELETE FROM allowed_commands WHERE folder = ?1 AND command = ?2;",
        params![folder, command],
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;

    #[test]
    fn a_command_allowed_in_any_folder_is_allowed_in_each() {
        let conn = open_in_memory().unwrap();
        allow(&conn, "C:/work/app", "npm test").unwrap();
        allow(&conn, ANY_FOLDER, "git status").unwrap();

        assert!(is_allowed(&conn, "C:/work/app", "git status").unwrap());
        assert!(is_allowed(&conn, "C:/work/other", "git status").unwrap());
        assert!(!is_allowed(&conn, "C:/work/other", "git status -s").unwrap());
        // One folder's command stays in its folder.
        assert!(!is_allowed(&conn, "C:/work/other", "npm test").unwrap());

        // Listed first, and removed like any other.
        assert_eq!(list(&conn).unwrap()[0].folder, ANY_FOLDER);
        assert_eq!(remove(&conn, ANY_FOLDER, "git status").unwrap(), 1);
        assert!(!is_allowed(&conn, "C:/work/app", "git status").unwrap());
    }

    #[test]
    fn allowed_command_is_exact() {
        let conn = open_in_memory().unwrap();
        let f = "C:/work/app";
        allow(&conn, f, "npm test").unwrap();
        allow(&conn, f, " npm test ").unwrap(); // the same command, stored once
        assert!(is_allowed(&conn, f, "  npm test\n").unwrap());
        assert!(!is_allowed(&conn, f, "npm test && del /q *").unwrap());
        assert!(!is_allowed(&conn, f, "npm  test").unwrap());
        assert!(!is_allowed(&conn, "C:/work/other", "npm test").unwrap());
        assert_eq!(
            list(&conn).unwrap(),
            vec![AllowedCommand { folder: f.into(), command: "npm test".into() }]
        );
        assert_eq!(remove(&conn, f, "npm test").unwrap(), 1);
        assert!(!is_allowed(&conn, f, "npm test").unwrap());
        assert_eq!(remove(&conn, f, "npm test").unwrap(), 0);
    }
}
