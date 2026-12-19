use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use crate::{CoreError, EpisodeKey, Result};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Bookmark {
    pub key: EpisodeKey,
    // Zero denotes a skipped episode. Clearing progress removes the row.
    pub minutes: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct SeasonReturn {
    pub key: EpisodeKey,
    pub series_name: String,
    pub air_date: Option<String>,
}

pub(crate) fn migrate(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE bookmarks (
             series_id INTEGER NOT NULL REFERENCES following(id) ON DELETE CASCADE,
             season INTEGER NOT NULL, number INTEGER NOT NULL,
             minutes INTEGER NOT NULL CHECK(minutes BETWEEN 0 AND 1439),
             PRIMARY KEY(series_id, season, number)
         );
         CREATE TRIGGER finish_episode AFTER INSERT ON watched BEGIN
             DELETE FROM bookmarks WHERE (series_id, season, number) =
                (NEW.series_id, NEW.season, NEW.number);
         END;
         CREATE VIEW pending_episodes AS
             SELECT e.*, b.minutes AS position_minutes,
                    MAX(1, e.runtime_minutes - COALESCE(b.minutes, 0)) AS remaining_minutes
             FROM episodes e LEFT JOIN bookmarks b USING(series_id, season, number)
             LEFT JOIN watched w USING(series_id, season, number)
             WHERE w.series_id IS NULL AND (b.minutes IS NULL OR b.minutes > 0);
         CREATE TABLE archive_seasons (
             series_id INTEGER PRIMARY KEY REFERENCES following(id) ON DELETE CASCADE,
             last_season INTEGER NOT NULL, notified_season INTEGER NOT NULL DEFAULT 0
         );
         INSERT INTO archive_seasons(series_id, last_season)
             SELECT f.id, COALESCE(MAX(e.season), 0) FROM following f
             LEFT JOIN episodes e ON e.series_id = f.id WHERE f.archived GROUP BY f.id;
         CREATE TRIGGER archive_baseline AFTER UPDATE OF archived ON following
             WHEN OLD.archived = 0 AND NEW.archived = 1 BEGIN
             INSERT INTO archive_seasons(series_id, last_season)
                 SELECT NEW.id, COALESCE(MAX(season), 0) FROM episodes WHERE series_id = NEW.id;
         END;
         CREATE TRIGGER clear_baseline AFTER UPDATE OF archived ON following
             WHEN NEW.archived = 0 BEGIN
             DELETE FROM archive_seasons WHERE series_id = NEW.id;
         END;",
    )?;
    for (event, row) in [("INSERT", "NEW"), ("UPDATE", "NEW"), ("DELETE", "OLD")] {
        conn.execute_batch(&format!(
            "CREATE TRIGGER progress_{event} AFTER {event} ON bookmarks BEGIN
                UPDATE following SET watch_revision = randomblob(16) WHERE id = {row}.series_id;
                UPDATE backup_state SET revision = revision + 1 WHERE id = 1;
             END;"
        ))?;
    }
    Ok(())
}

pub(crate) fn set(conn: &Connection, key: &EpisodeKey, minutes: Option<u32>) -> Result<()> {
    if let Some(value) = minutes {
        let changed = conn.execute(
            "INSERT INTO bookmarks(series_id, season, number, minutes)
             SELECT e.series_id, e.season, e.number, ?4 FROM episodes e
             LEFT JOIN watched w USING(series_id, season, number)
             WHERE e.series_id = ?1 AND e.season = ?2 AND e.number = ?3 AND w.series_id IS NULL
               AND ?4 < COALESCE(e.runtime_minutes, 1440)
             ON CONFLICT(series_id, season, number) DO UPDATE SET minutes = excluded.minutes",
            params![key.series_id, key.season, key.number, value],
        )?;
        if changed == 0 {
            return Err(CoreError::InvalidItem);
        }
    } else {
        conn.execute(
            "DELETE FROM bookmarks WHERE series_id = ? AND season = ? AND number = ?",
            params![key.series_id, key.season, key.number],
        )?;
    }
    Ok(())
}

pub(crate) fn bookmarks(conn: &Connection, id: Option<u32>) -> Result<Vec<Bookmark>> {
    let mut stmt = conn.prepare(
        "SELECT series_id, season, number, minutes FROM bookmarks
         WHERE ?1 IS NULL OR series_id = ?1 ORDER BY series_id, season, number",
    )?;
    let rows = stmt.query_map([id], |row| {
        Ok(Bookmark {
            key: EpisodeKey {
                series_id: row.get(0)?,
                season: row.get(1)?,
                number: row.get(2)?,
            },
            minutes: row.get(3)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub(crate) fn restore(conn: &Connection, items: &[Bookmark]) -> Result<()> {
    let mut stmt = conn.prepare(
        "INSERT OR IGNORE INTO bookmarks(series_id, season, number, minutes)
         SELECT ?1, ?2, ?3, ?4 WHERE NOT EXISTS(
             SELECT 1 FROM watched WHERE series_id = ?1 AND season = ?2 AND number = ?3
         )",
    )?;
    for item in items {
        let key = &item.key;
        stmt.execute(params![key.series_id, key.season, key.number, item.minutes])?;
    }
    Ok(())
}

pub(crate) fn archive_seasons(conn: &Connection) -> Result<Vec<(u32, u32)>> {
    let mut stmt =
        conn.prepare("SELECT series_id, last_season FROM archive_seasons ORDER BY series_id")?;
    let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub(crate) fn returns(conn: &Connection, pending: bool) -> Result<Vec<SeasonReturn>> {
    let mut stmt = conn.prepare(
        "SELECT f.id, f.name, e.season, e.number, e.air_date
         FROM archive_seasons a JOIN following f ON f.id = a.series_id
         JOIN episodes e ON e.rowid = (
             SELECT ep.rowid FROM episodes ep
             WHERE ep.series_id = f.id AND ep.season > a.last_season
             ORDER BY ep.season DESC, ep.number LIMIT 1
         )
         WHERE f.archived = 1 AND (?1 = 0 OR (f.premiere_policy <> 2 AND e.season > a.notified_season))
         AND EXISTS (SELECT 1 FROM pending_episodes p WHERE p.series_id = f.id AND p.season = e.season)
         ORDER BY e.air_date IS NULL, e.air_date, f.name, f.id",
    )?;
    let rows = stmt.query_map([pending], |row| {
        Ok(SeasonReturn {
            key: EpisodeKey {
                series_id: row.get(0)?,
                season: row.get(2)?,
                number: row.get(3)?,
            },
            series_name: row.get(1)?,
            air_date: row.get(4)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
