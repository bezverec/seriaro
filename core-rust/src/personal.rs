use std::collections::HashSet;

use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

use crate::{parse_date, CoreError, EpisodeKey, PersonalNote, Result};

#[derive(Serialize, Deserialize)]
pub(crate) struct Rewatch {
    id: String,
    key: EpisodeKey,
    watched_on: Option<String>,
}

pub(crate) fn migrate(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE rewatches (
            id TEXT PRIMARY KEY NOT NULL,
            series_id INTEGER NOT NULL REFERENCES following(id) ON DELETE CASCADE,
            season INTEGER NOT NULL,
            number INTEGER NOT NULL CHECK (number > 0),
            watched_on TEXT
         );
         CREATE INDEX rewatches_by_series ON rewatches(series_id, season, number);
         CREATE TABLE personal_notes (
            series_id INTEGER NOT NULL REFERENCES following(id) ON DELETE CASCADE,
            season INTEGER NOT NULL,
            number INTEGER NOT NULL,
            body TEXT NOT NULL,
            PRIMARY KEY (series_id, season, number)
         );",
    )?;
    Ok(())
}

pub(crate) fn add_rewatch(conn: &Connection, key: &EpisodeKey, date: &str) -> Result<String> {
    conn.query_row(
        "INSERT INTO rewatches(id, series_id, season, number, watched_on)
         SELECT lower(hex(randomblob(16))), w.series_id, w.season, w.number, ?1
         FROM watched w JOIN episodes USING (series_id, season, number)
         WHERE (w.series_id, w.season, w.number) = (?2, ?3, ?4) RETURNING id",
        params![date, key.series_id, key.season, key.number],
        |row| row.get(0),
    )
    .optional()?
    .ok_or(CoreError::InvalidItem)
}

pub(crate) fn update_rewatch(conn: &Connection, id: &str, date: Option<&str>) -> Result<()> {
    if conn.execute(
        "UPDATE rewatches SET watched_on = ? WHERE id = ?",
        params![date, id],
    )? == 0
    {
        return Err(CoreError::InvalidItem);
    }
    Ok(())
}

pub(crate) fn remove_rewatch(conn: &Connection, id: &str) -> Result<()> {
    conn.execute("DELETE FROM rewatches WHERE id = ?", [id])?;
    Ok(())
}

fn read_note(row: &Row<'_>) -> rusqlite::Result<PersonalNote> {
    let series_id = row.get(0)?;
    let number: u32 = row.get(2)?;
    let episode = if number == 0 {
        None
    } else {
        Some(EpisodeKey {
            series_id,
            season: row.get(1)?,
            number,
        })
    };
    Ok(PersonalNote {
        series_id,
        episode,
        text: row.get(3)?,
    })
}

pub(crate) fn notes(conn: &Connection, series_id: Option<u32>) -> Result<Vec<PersonalNote>> {
    let mut stmt = conn.prepare(
        "SELECT series_id, season, number, body FROM personal_notes
         WHERE ?1 IS NULL OR series_id = ?1 ORDER BY series_id, season, number",
    )?;
    let notes = stmt
        .query_map([series_id], read_note)?
        .collect::<rusqlite::Result<_>>()?;
    Ok(notes)
}

fn note_target(note: &PersonalNote) -> Result<(u32, u32)> {
    match &note.episode {
        None => Ok((0, 0)),
        Some(key) if key.series_id == note.series_id && key.number > 0 => {
            Ok((key.season, key.number))
        }
        _ => Err(CoreError::InvalidItem),
    }
}

fn note_text(text: &str) -> Result<&str> {
    let text = text.trim();
    if text.chars().count() > 2000
        || text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err(CoreError::InvalidNote);
    }
    Ok(text)
}

pub(crate) fn set_note(conn: &Connection, note: &PersonalNote) -> Result<()> {
    let (season, number) = note_target(note)?;
    let text = note_text(&note.text)?;
    if text.is_empty() {
        conn.execute(
            "DELETE FROM personal_notes WHERE (series_id, season, number) = (?, ?, ?)",
            params![note.series_id, season, number],
        )?;
    } else {
        let changed = conn.execute(
            "INSERT INTO personal_notes(series_id, season, number, body)
             SELECT f.id, ?2, ?3, ?4 FROM following f WHERE f.id = ?1 AND (
                 ?3 = 0 OR EXISTS (SELECT 1 FROM episodes WHERE (series_id, season, number) = (?1, ?2, ?3))
             ) ON CONFLICT(series_id, season, number) DO UPDATE SET body = excluded.body",
            params![note.series_id, season, number, text],
        )?;
        if changed == 0 {
            return Err(CoreError::InvalidItem);
        }
    }
    Ok(())
}

pub(crate) fn rewatches(conn: &Connection) -> Result<Vec<Rewatch>> {
    let mut stmt = conn
        .prepare("SELECT id, series_id, season, number, watched_on FROM rewatches ORDER BY id")?;
    let entries = stmt
        .query_map([], |row| {
            Ok(Rewatch {
                id: row.get(0)?,
                key: EpisodeKey {
                    series_id: row.get(1)?,
                    season: row.get(2)?,
                    number: row.get(3)?,
                },
                watched_on: row.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(entries)
}

pub(crate) fn validate(
    notes: &[PersonalNote],
    rewatches: &[Rewatch],
    followed: &HashSet<u32>,
) -> Result<()> {
    let mut targets = HashSet::new();
    for note in notes {
        let target = note_target(note).map_err(|_| CoreError::InvalidBackup)?;
        let text = note_text(&note.text).map_err(|_| CoreError::InvalidBackup)?;
        if text.is_empty()
            || !followed.contains(&note.series_id)
            || !targets.insert((note.series_id, target))
        {
            return Err(CoreError::InvalidBackup);
        }
    }
    let mut ids = HashSet::new();
    for entry in rewatches {
        if entry.id.len() != 32
            || !entry
                .id
                .bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
            || !ids.insert(&entry.id)
            || entry.key.number == 0
            || !followed.contains(&entry.key.series_id)
            || entry
                .watched_on
                .as_deref()
                .is_some_and(|date| parse_date(date).is_err())
        {
            return Err(CoreError::InvalidBackup);
        }
    }
    Ok(())
}

pub(crate) fn restore(
    conn: &Connection,
    notes: Vec<PersonalNote>,
    rewatches: Vec<Rewatch>,
) -> Result<()> {
    let mut insert = conn.prepare_cached(
        "INSERT OR IGNORE INTO personal_notes(series_id, season, number, body) VALUES (?, ?, ?, ?)",
    )?;
    for note in notes {
        let (season, number) = note_target(&note)?;
        insert.execute(params![note.series_id, season, number, note.text.trim()])?;
    }
    let mut insert = conn.prepare_cached(
        "INSERT OR IGNORE INTO rewatches(id, series_id, season, number, watched_on) VALUES (?, ?, ?, ?, ?)",
    )?;
    for entry in rewatches {
        insert.execute(params![
            entry.id,
            entry.key.series_id,
            entry.key.season,
            entry.key.number,
            entry.watched_on
        ])?;
    }
    Ok(())
}

pub(crate) fn relink(conn: &Connection, old: u32, new: u32) -> Result<()> {
    conn.execute(
        "UPDATE rewatches SET series_id = ? WHERE series_id = ?",
        params![new, old],
    )?;
    conn.execute(
        "INSERT OR IGNORE INTO personal_notes(series_id, season, number, body)
         SELECT ?, season, number, body FROM personal_notes WHERE series_id = ?",
        params![new, old],
    )?;
    Ok(())
}
