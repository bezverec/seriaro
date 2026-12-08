use chrono::Days;
use rusqlite::{params, Connection};

use crate::{parse_date, BackupStatus, CoreError, Result};

const REMINDER_DAYS: u64 = 7;

pub(crate) fn migrate(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE backup_state (
            id INTEGER PRIMARY KEY CHECK (id = 1),
            revision INTEGER NOT NULL,
            saved_revision INTEGER NOT NULL DEFAULT 0,
            saved_on TEXT,
            dirty_since TEXT,
            reminded_on TEXT
         );
         INSERT INTO backup_state(id, revision)
         SELECT 1, EXISTS(SELECT 1 FROM following) OR EXISTS(SELECT 1 FROM planned_series)
                   OR EXISTS(SELECT 1 FROM labels);",
    )?;
    for table in [
        "following",
        "planned_series",
        "watched",
        "labels",
        "series_labels",
        "episode_deferrals",
    ] {
        for event in ["INSERT", "DELETE"] {
            add_trigger(conn, table, event, event, "")?;
        }
    }
    for (table, event, when) in [
        (
            "following",
            "UPDATE OF archived, paused, pinned, premiere_policy",
            "WHEN OLD.archived IS NOT NEW.archived OR OLD.paused IS NOT NEW.paused
            OR OLD.pinned IS NOT NEW.pinned OR OLD.premiere_policy IS NOT NEW.premiere_policy",
        ),
        (
            "watched",
            "UPDATE OF watched_on",
            "WHEN OLD.watched_on IS NOT NEW.watched_on",
        ),
        ("labels", "UPDATE OF name", "WHEN OLD.name IS NOT NEW.name"),
        (
            "episode_deferrals",
            "UPDATE OF until_date",
            "WHEN OLD.until_date IS NOT NEW.until_date",
        ),
    ] {
        add_trigger(conn, table, "UPDATE", event, when)?;
    }
    Ok(())
}

pub(crate) fn migrate_personal_data(conn: &Connection) -> Result<()> {
    for table in ["personal_notes", "rewatches", "saved_views"] {
        for event in ["INSERT", "DELETE"] {
            add_trigger(conn, table, event, event, "")?;
        }
    }
    for (table, when) in [
        ("personal_notes", "WHEN OLD.body IS NOT NEW.body"),
        (
            "rewatches",
            "WHEN OLD.watched_on IS NOT NEW.watched_on OR OLD.series_id IS NOT NEW.series_id",
        ),
        ("saved_views", "WHEN OLD.label_id IS NOT NEW.label_id"),
    ] {
        add_trigger(conn, table, "UPDATE", "UPDATE", when)?;
    }
    Ok(())
}

fn add_trigger(conn: &Connection, table: &str, name: &str, event: &str, when: &str) -> Result<()> {
    conn.execute_batch(&format!(
        "CREATE TRIGGER backup_{table}_{name} AFTER {event} ON {table} {when} BEGIN
            UPDATE backup_state SET revision = revision + 1 WHERE id = 1;
         END;"
    ))?;
    Ok(())
}

pub(crate) fn revision(conn: &Connection) -> Result<u64> {
    Ok(conn.query_row(
        "SELECT revision FROM backup_state WHERE id = 1",
        [],
        |row| row.get(0),
    )?)
}

pub(crate) fn status(conn: &Connection, today: &str) -> Result<BackupStatus> {
    conn.execute(
        "UPDATE backup_state SET dirty_since = ? WHERE id = 1
         AND revision > saved_revision AND dirty_since IS NULL",
        [today],
    )?;
    let (saved_on, changed, since, reminded): (
        Option<String>,
        bool,
        Option<String>,
        Option<String>,
    ) = conn.query_row(
        "SELECT saved_on, revision > saved_revision, dirty_since, reminded_on
             FROM backup_state WHERE id = 1",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    )?;
    let cutoff = parse_date(today)?
        .checked_sub_days(Days::new(REMINDER_DAYS))
        .ok_or(CoreError::InvalidDate)?
        .to_string();
    let reminder_due = changed
        && [since.as_ref(), reminded.as_ref(), saved_on.as_ref()]
            .into_iter()
            .flatten()
            .all(|date| date <= &cutoff);
    Ok(BackupStatus {
        last_saved_on: saved_on,
        changed,
        reminder_due,
    })
}

pub(crate) fn saved(conn: &Connection, revision: u64, today: &str) -> Result<()> {
    if revision > self::revision(conn)? {
        return Err(CoreError::InvalidItem);
    }
    conn.execute(
        "UPDATE backup_state SET saved_revision = ?1, saved_on = ?2,
             dirty_since = CASE WHEN revision = ?1 THEN NULL ELSE ?2 END,
             reminded_on = NULL
         WHERE id = 1 AND saved_revision <= ?1",
        params![revision, today],
    )?;
    Ok(())
}

pub(crate) fn reminded(conn: &Connection, today: &str) -> Result<()> {
    conn.execute(
        "UPDATE backup_state SET reminded_on = ? WHERE id = 1 AND revision > saved_revision",
        [today],
    )?;
    Ok(())
}
