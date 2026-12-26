use std::collections::HashSet;

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use crate::{CoreError, Result};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, uniffi::Record)]
pub struct Rating {
    pub series_id: u32,
    pub season: Option<u32>,
    pub number: Option<u32>,
    pub score: u32,
}

pub(crate) fn migrate(conn: &Connection) -> Result<()> {
    // -1 is the series, season zero is specials, number zero is a season rating.
    conn.execute_batch(
        "CREATE TABLE ratings (
             series_id INTEGER NOT NULL REFERENCES following(id) ON DELETE CASCADE,
             season INTEGER NOT NULL CHECK(season >= -1),
             number INTEGER NOT NULL CHECK(number >= 0 AND (season >= 0 OR number = 0)),
             score INTEGER NOT NULL CHECK(score BETWEEN 1 AND 10),
             PRIMARY KEY(series_id, season, number)
         );",
    )?;
    for event in ["INSERT", "UPDATE", "DELETE"] {
        conn.execute_batch(&format!(
            "CREATE TRIGGER rating_{event} AFTER {event} ON ratings BEGIN
                 UPDATE backup_state SET revision = revision + 1 WHERE id = 1;
             END;"
        ))?;
    }
    Ok(())
}

pub(crate) fn read(conn: &Connection, series: Option<u32>) -> Result<Vec<Rating>> {
    let mut stmt = conn.prepare(
        "SELECT series_id, NULLIF(season,-1), NULLIF(number,0), score FROM ratings
         WHERE ?1 IS NULL OR series_id = ?1 ORDER BY series_id, season, number",
    )?;
    let rows = stmt.query_map([series], |row| {
        Ok(Rating {
            series_id: row.get(0)?,
            season: row.get(1)?,
            number: row.get(2)?,
            score: row.get(3)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn valid_target(season: Option<u32>, number: Option<u32>) -> bool {
    number.is_none() || (season.is_some() && number != Some(0))
}

pub(crate) fn set(
    conn: &Connection,
    id: u32,
    season: Option<u32>,
    number: Option<u32>,
    score: Option<u32>,
) -> Result<()> {
    if !valid_target(season, number) {
        return Err(CoreError::InvalidItem);
    }
    let s = season.map_or(-1, i64::from);
    let n = number.unwrap_or(0);
    if let Some(value) = score {
        if !(1..=10).contains(&value) {
            return Err(CoreError::InvalidItem);
        }
        let changed = conn.execute(
            "INSERT INTO ratings(series_id,season,number,score)
             SELECT id, ?2, ?3, ?4 FROM following WHERE id = ?1
               AND (?2 = -1 OR EXISTS(SELECT 1 FROM episodes WHERE series_id = ?1
                    AND season = ?2 AND (?3 = 0 OR number = ?3)))
             ON CONFLICT(series_id,season,number) DO UPDATE SET score=excluded.score",
            params![id, s, n, value],
        )?;
        if changed == 0 {
            return Err(CoreError::InvalidItem);
        }
    } else {
        conn.execute(
            "DELETE FROM ratings WHERE series_id = ? AND season = ? AND number = ?",
            params![id, s, n],
        )?;
    }
    Ok(())
}

pub(crate) fn validate(items: &[Rating], series: &HashSet<u32>) -> Result<()> {
    let mut seen = HashSet::new();
    for item in items {
        if !series.contains(&item.series_id)
            || !(1..=10).contains(&item.score)
            || !valid_target(item.season, item.number)
            || !seen.insert((item.series_id, item.season, item.number))
        {
            return Err(CoreError::InvalidBackup);
        }
    }
    Ok(())
}

pub(crate) fn restore(conn: &Connection, items: &[Rating]) -> Result<()> {
    let mut stmt = conn.prepare(
        "INSERT OR IGNORE INTO ratings(series_id,season,number,score) VALUES (?, ?, ?, ?)",
    )?;
    for item in items {
        stmt.execute(params![
            item.series_id,
            item.season.map_or(-1, i64::from),
            item.number.unwrap_or(0),
            item.score,
        ])?;
    }
    Ok(())
}
