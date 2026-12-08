use std::collections::{HashMap, HashSet};

use rusqlite::{params, Connection, ErrorCode};
use serde::{Deserialize, Serialize};

use crate::{CoreError, Result, SeriesLabel};

#[derive(Serialize, Deserialize)]
pub(crate) struct BackupLabel {
    pub(crate) name: String,
    series_ids: Vec<u32>,
}

pub(crate) fn normalized_name(value: &str) -> Result<(&str, String)> {
    let name = value.trim();
    if name.is_empty() || name.chars().count() > 50 || name.chars().any(char::is_control) {
        return Err(CoreError::InvalidLabel);
    }
    Ok((name, name.to_lowercase()))
}

pub(crate) fn read(conn: &Connection) -> Result<Vec<SeriesLabel>> {
    let mut stmt = conn.prepare("SELECT id, name FROM labels ORDER BY name_key, id")?;
    let labels = stmt
        .query_map([], |row| {
            Ok(SeriesLabel {
                id: row.get(0)?,
                name: row.get(1)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(labels)
}

pub(crate) fn read_assignments(conn: &Connection) -> Result<HashMap<u32, Vec<u32>>> {
    read_links(
        conn,
        "SELECT sl.series_id, sl.label_id FROM series_labels sl JOIN labels l ON l.id = sl.label_id
         ORDER BY sl.series_id, l.name_key, l.id",
    )
}

fn read_links(conn: &Connection, sql: &str) -> Result<HashMap<u32, Vec<u32>>> {
    let mut stmt = conn.prepare(sql)?;
    let mut rows = stmt.query([])?;
    let mut links = HashMap::<_, Vec<_>>::new();
    while let Some(row) = rows.next()? {
        links.entry(row.get(0)?).or_default().push(row.get(1)?);
    }
    Ok(links)
}

pub(crate) fn create(conn: &Connection, value: &str) -> Result<()> {
    let (name, key) = normalized_name(value)?;
    let inserted = conn.execute(
        "INSERT INTO labels(name, name_key) VALUES (?, ?) ON CONFLICT(name_key) DO NOTHING",
        params![name, key],
    )?;
    if inserted == 0 {
        return Err(CoreError::DuplicateLabel);
    }
    Ok(())
}

pub(crate) fn rename(conn: &Connection, id: u32, value: &str) -> Result<()> {
    let (name, key) = normalized_name(value)?;
    let result = conn.execute(
        "UPDATE labels SET name = ?, name_key = ? WHERE id = ?",
        params![name, key, id],
    );
    match result {
        Ok(0) => Err(CoreError::InvalidItem),
        Ok(_) => Ok(()),
        Err(error) if error.sqlite_error_code() == Some(ErrorCode::ConstraintViolation) => {
            Err(CoreError::DuplicateLabel)
        }
        Err(error) => Err(error.into()),
    }
}

pub(crate) fn delete(conn: &Connection, id: u32) -> Result<()> {
    conn.execute("DELETE FROM labels WHERE id = ?", [id])?;
    Ok(())
}

pub(crate) fn assign(
    conn: &Connection,
    series_id: u32,
    label_id: u32,
    assigned: bool,
) -> Result<()> {
    let sql = if assigned {
        "INSERT OR IGNORE INTO series_labels(series_id, label_id) VALUES (?, ?)"
    } else {
        "DELETE FROM series_labels WHERE series_id = ? AND label_id = ?"
    };
    match conn.execute(sql, params![series_id, label_id]) {
        Ok(_) => Ok(()),
        Err(error) if error.sqlite_error_code() == Some(ErrorCode::ConstraintViolation) => {
            Err(CoreError::InvalidItem)
        }
        Err(error) => Err(error.into()),
    }
}

pub(crate) fn export(conn: &Connection) -> Result<Vec<BackupLabel>> {
    let mut links = read_links(
        conn,
        "SELECT label_id, series_id FROM series_labels ORDER BY label_id, series_id",
    )?;
    Ok(read(conn)?
        .into_iter()
        .map(|label| BackupLabel {
            name: label.name,
            series_ids: links.remove(&label.id).unwrap_or_default(),
        })
        .collect())
}

pub(crate) fn validate_backup(labels: &mut [BackupLabel], followed: &HashSet<u32>) -> Result<()> {
    let mut names = HashSet::new();
    for label in labels {
        let (name, key) = normalized_name(&label.name).map_err(|_| CoreError::InvalidBackup)?;
        let mut assigned = HashSet::new();
        if !names.insert(key)
            || label
                .series_ids
                .iter()
                .any(|id| !followed.contains(id) || !assigned.insert(id))
        {
            return Err(CoreError::InvalidBackup);
        }
        label.name = name.to_owned();
    }
    Ok(())
}

pub(crate) fn restore(conn: &Connection, labels: Vec<BackupLabel>) -> Result<()> {
    for label in labels {
        let (name, key) = normalized_name(&label.name)?;
        conn.execute(
            "INSERT INTO labels(name, name_key) VALUES (?, ?) ON CONFLICT(name_key) DO NOTHING",
            params![name, key],
        )?;
        let id = conn.query_row("SELECT id FROM labels WHERE name_key = ?", [key], |row| {
            row.get(0)
        })?;
        for series_id in label.series_ids {
            assign(conn, series_id, id, true)?;
        }
    }
    Ok(())
}
