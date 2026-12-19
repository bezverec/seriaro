use std::collections::{HashMap, HashSet};

use chrono::{Datelike, Days, Weekday};
use rusqlite::{params, Connection};

use crate::{parse_date, Catalog, CoreError, EpisodeKey, PremiereChange, Result};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub(crate) struct DeferredEpisode {
    pub key: EpisodeKey,
    pub until: String,
}

pub(crate) fn migrate(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE episode_deferrals (
            series_id INTEGER NOT NULL REFERENCES following(id) ON DELETE CASCADE,
            season INTEGER NOT NULL,
            number INTEGER NOT NULL CHECK (number > 0),
            until_date TEXT NOT NULL,
            PRIMARY KEY (series_id, season, number)
         );
         CREATE TABLE premiere_changes (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            series_id INTEGER NOT NULL REFERENCES following(id) ON DELETE CASCADE,
            season INTEGER NOT NULL,
            number INTEGER NOT NULL,
            old_date TEXT,
            new_date TEXT,
            detected_on TEXT NOT NULL,
            notified INTEGER NOT NULL DEFAULT 0,
            UNIQUE (series_id, season, number)
         );",
    )?;
    Ok(())
}

pub(crate) fn next_weekend(today: &str) -> Result<String> {
    let today = parse_date(today)?;
    let offset =
        (7 + Weekday::Sat.num_days_from_monday() - today.weekday().num_days_from_monday()) % 7;
    today
        .checked_add_days(Days::new(u64::from(if offset == 0 { 7 } else { offset })))
        .map(|date| date.to_string())
        .ok_or(CoreError::InvalidDate)
}

pub(crate) fn set_deferral(
    conn: &Connection,
    key: &EpisodeKey,
    until: Option<&str>,
    today: &str,
) -> Result<()> {
    if let Some(until) = until {
        if until <= today {
            return Err(CoreError::InvalidDate);
        }
        let changed = conn.execute(
            "INSERT INTO episode_deferrals(series_id, season, number, until_date)
             SELECT e.series_id, e.season, e.number, ?1
             FROM episodes e JOIN following f ON f.id = e.series_id
             WHERE e.series_id = ?2 AND e.season = ?3 AND e.number = ?4
               AND e.air_date < ?5 AND f.paused = 0 AND f.archived = 0
               AND NOT EXISTS (
                 SELECT 1 FROM watched w WHERE (w.series_id, w.season, w.number) =
                      (e.series_id, e.season, e.number)
               )
             ON CONFLICT(series_id, season, number) DO UPDATE SET until_date = excluded.until_date",
            params![until, key.series_id, key.season, key.number, today],
        )?;
        if changed == 0 {
            return Err(CoreError::InvalidItem);
        }
    } else {
        conn.execute(
            "DELETE FROM episode_deferrals WHERE (series_id, season, number) = (?, ?, ?)",
            params![key.series_id, key.season, key.number],
        )?;
    }
    Ok(())
}

pub(crate) fn read_deferrals(conn: &Connection) -> Result<Vec<DeferredEpisode>> {
    let mut stmt = conn.prepare(
        "SELECT series_id, season, number, until_date FROM episode_deferrals ORDER BY series_id, season, number",
    )?;
    let rows = stmt
        .query_map([], |row| {
            Ok(DeferredEpisode {
                key: EpisodeKey {
                    series_id: row.get(0)?,
                    season: row.get(1)?,
                    number: row.get(2)?,
                },
                until: row.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

pub(crate) fn restore_deferrals(conn: &Connection, deferrals: Vec<DeferredEpisode>) -> Result<()> {
    let mut stmt = conn.prepare_cached(
        "INSERT INTO episode_deferrals(series_id, season, number, until_date) VALUES (?, ?, ?, ?)
         ON CONFLICT(series_id, season, number) DO NOTHING",
    )?;
    for entry in deferrals {
        stmt.execute(params![
            entry.key.series_id,
            entry.key.season,
            entry.key.number,
            entry.until,
        ])?;
    }
    Ok(())
}

pub(crate) fn validate_deferrals(
    deferrals: &[DeferredEpisode],
    series: &HashSet<u32>,
) -> Result<()> {
    let mut seen = HashSet::new();
    if deferrals.iter().any(|entry| {
        entry.key.number == 0
            || !series.contains(&entry.key.series_id)
            || parse_date(&entry.until).is_err()
            || !seen.insert(&entry.key)
    }) {
        return Err(CoreError::InvalidBackup);
    }
    Ok(())
}

pub(crate) fn record_changes(conn: &Connection, catalog: &Catalog, today: &str) -> Result<()> {
    let series = catalog.series.id;
    let new_dates: HashMap<_, _> = catalog
        .episodes
        .iter()
        .filter_map(|episode| {
            episode
                .air_date
                .as_deref()
                .map(|date| ((episode.season, episode.number), date))
        })
        .collect();
    let mut previous = conn.prepare(
        "SELECT season, number, air_date FROM episodes WHERE series_id = ?1 AND air_date IS NOT NULL
         UNION ALL
         SELECT c.season, c.number, NULL FROM premiere_changes c
         WHERE c.series_id = ?1 AND c.new_date IS NULL AND NOT EXISTS (
             SELECT 1 FROM episodes e WHERE (e.series_id, e.season, e.number) =
                 (c.series_id, c.season, c.number) AND e.air_date IS NOT NULL
         )",
    )?;
    let previous = previous
        .query_map([series], |row| {
            Ok((
                (row.get::<_, u32>(0)?, row.get::<_, u32>(1)?),
                row.get::<_, Option<String>>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut insert = conn.prepare_cached(
        "INSERT OR REPLACE INTO premiere_changes(series_id, season, number, old_date, new_date, detected_on)
         VALUES (?, ?, ?, ?, ?, ?)",
    )?;
    for ((season, number), old) in previous {
        let new = new_dates.get(&(season, number)).copied();
        if old.as_deref() != new
            && (old.as_deref().is_some_and(|date| date >= today)
                || new.is_some_and(|date| date >= today))
        {
            insert.execute(params![series, season, number, old, new, today])?;
        }
    }
    Ok(())
}

pub(crate) fn recent_changes(
    conn: &Connection,
    today: &str,
    hide_paused: bool,
    only_pending: bool,
) -> Result<Vec<PremiereChange>> {
    let start = parse_date(today)?
        .checked_sub_days(Days::new(6))
        .ok_or(CoreError::InvalidDate)?
        .to_string();
    let mut stmt = conn.prepare(
        "SELECT c.id, c.series_id, c.season, c.number, f.name, c.old_date, c.new_date
         FROM premiere_changes c JOIN following f ON f.id = c.series_id
         WHERE c.detected_on BETWEEN ?1 AND ?2 AND (NOT ?3 OR f.paused = 0)
           AND (NOT ?4 OR (
               c.notified = 0 AND f.archived = 0 AND f.paused = 0
               AND (f.premiere_policy = 0 OR (f.premiere_policy = 1 AND c.season > 0 AND c.number = 1))
               AND NOT EXISTS (
                   SELECT 1 FROM bookmarks b WHERE b.minutes = 0 AND
                       (b.series_id, b.season, b.number) = (c.series_id, c.season, c.number)
               )
               AND NOT EXISTS (
                   SELECT 1 FROM watched w WHERE (w.series_id, w.season, w.number) =
                       (c.series_id, c.season, c.number)
               )
           ))
         ORDER BY c.id DESC",
    )?;
    let changes = stmt
        .query_map(params![start, today, hide_paused, only_pending], |row| {
            Ok(PremiereChange {
                id: row.get(0)?,
                key: EpisodeKey {
                    series_id: row.get(1)?,
                    season: row.get(2)?,
                    number: row.get(3)?,
                },
                series_name: row.get(4)?,
                old_date: row.get(5)?,
                new_date: row.get(6)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(changes)
}
