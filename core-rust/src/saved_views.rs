use std::collections::HashSet;

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::labels::{self, BackupLabel};
use crate::{CoreError, Result, SavedView, ViewOptions};

#[derive(Serialize, Deserialize)]
pub(crate) struct BackupView {
    name: String,
    label: Option<String>,
    options: ViewOptions,
}

pub(crate) fn migrate(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE saved_views (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL,
            name_key TEXT NOT NULL,
            kind INTEGER NOT NULL,
            label_id INTEGER REFERENCES labels(id) ON DELETE SET NULL,
            options TEXT NOT NULL,
            UNIQUE (kind, name_key)
         );",
    )?;
    Ok(())
}

fn kind(options: &ViewOptions) -> u8 {
    match options {
        ViewOptions::Following { .. } => 0,
        ViewOptions::Queue { .. } => 1,
    }
}

fn view_name(name: &str) -> Result<(&str, String)> {
    labels::normalized_name(name).map_err(|_| CoreError::InvalidViewName)
}

fn valid_options(options: &ViewOptions) -> bool {
    match options {
        ViewOptions::Following { query, genre, .. } => {
            query.chars().count() <= 200 && genre.as_deref().is_none_or(crate::valid_genre)
        }
        ViewOptions::Queue { .. } => true,
    }
}

fn parse_options(json: &str) -> Result<ViewOptions> {
    serde_json::from_str(json).map_err(|_| CoreError::Database)
}

pub(crate) fn read(conn: &Connection) -> Result<Vec<SavedView>> {
    let mut stmt =
        conn.prepare("SELECT id, name, label_id, options FROM saved_views ORDER BY name_key, id")?;
    let mut rows = stmt.query([])?;
    let mut views = Vec::new();
    while let Some(row) = rows.next()? {
        views.push(SavedView {
            id: row.get(0)?,
            name: row.get(1)?,
            label_id: row.get(2)?,
            options: parse_options(&row.get::<_, String>(3)?)?,
        });
    }
    Ok(views)
}

pub(crate) fn save(
    conn: &Connection,
    name: &str,
    label: Option<u32>,
    options: &ViewOptions,
) -> Result<()> {
    let (name, key) = view_name(name)?;
    if !valid_options(options) {
        return Err(CoreError::InvalidItem);
    }
    if let Some(id) = label {
        let exists = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM labels WHERE id = ?)",
            [id],
            |row| row.get::<_, bool>(0),
        )?;
        if !exists {
            return Err(CoreError::InvalidItem);
        }
    }
    if insert(conn, name, key, label, options)? == 0 {
        return Err(CoreError::DuplicateSavedView);
    }
    Ok(())
}

fn insert(
    conn: &Connection,
    name: &str,
    key: String,
    label: Option<u32>,
    options: &ViewOptions,
) -> Result<usize> {
    let json = serde_json::to_string(options).map_err(|_| CoreError::Database)?;
    Ok(conn.execute(
        "INSERT INTO saved_views(name, name_key, kind, label_id, options) VALUES (?, ?, ?, ?, ?)
         ON CONFLICT(kind, name_key) DO NOTHING",
        params![name, key, kind(options), label, json],
    )?)
}

pub(crate) fn remove(conn: &Connection, id: u32) -> Result<()> {
    conn.execute("DELETE FROM saved_views WHERE id = ?", [id])?;
    Ok(())
}

pub(crate) fn export(conn: &Connection) -> Result<Vec<BackupView>> {
    let mut stmt = conn.prepare(
        "SELECT v.name, l.name, v.options FROM saved_views v LEFT JOIN labels l ON l.id = v.label_id
         ORDER BY v.kind, v.name_key",
    )?;
    let mut rows = stmt.query([])?;
    let mut views = Vec::new();
    while let Some(row) = rows.next()? {
        views.push(BackupView {
            name: row.get(0)?,
            label: row.get(1)?,
            options: parse_options(&row.get::<_, String>(2)?)?,
        });
    }
    Ok(views)
}

pub(crate) fn validate(views: &[BackupView], labels: &[BackupLabel]) -> Result<()> {
    let known: HashSet<_> = labels
        .iter()
        .map(|label| label.name.to_lowercase())
        .collect();
    let mut names = HashSet::new();
    for view in views {
        let (_, key) = view_name(&view.name).map_err(|_| CoreError::InvalidBackup)?;
        if !valid_options(&view.options)
            || !names.insert((kind(&view.options), key))
            || view
                .label
                .as_ref()
                .is_some_and(|label| !known.contains(&label.to_lowercase()))
        {
            return Err(CoreError::InvalidBackup);
        }
    }
    Ok(())
}

pub(crate) fn restore(conn: &Connection, views: Vec<BackupView>) -> Result<()> {
    for view in views {
        let (name, key) = view_name(&view.name)?;
        let label = if let Some(label) = view.label {
            conn.query_row(
                "SELECT id FROM labels WHERE name_key = ?",
                [label.to_lowercase()],
                |row| row.get(0),
            )
            .optional()?
        } else {
            None
        };
        insert(conn, name, key, label, &view.options)?;
    }
    Ok(())
}
