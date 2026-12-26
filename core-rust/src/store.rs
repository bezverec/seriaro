use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use chrono::{Datelike, Days, NaiveDate};
use rusqlite::{params, Connection, OptionalExtension, Row, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};

use crate::backup_state;
use crate::discovery;
use crate::labels::{self, BackupLabel};
use crate::personal::{self, Rewatch};
use crate::planning::{self, DeferredEpisode};
use crate::progress;
use crate::saved_views::{self, BackupView};
use crate::tvmaze::{catalog_url, clean_poster_url, is_tvmaze, CREDIT, ID_NAMESPACE};
use crate::{
    parse_date, validated_settings, BackupExport, BackupPreview, BackupStatus, BulkWatchUndo,
    Catalog, CoreError, Dashboard, Episode, EpisodeKey, EpisodeState, LibraryAction, NextEpisode,
    PersonalNote, Premiere, PremiereChange, PremierePolicy, Result, Series, SeriesProgress,
    Settings, TodayOverview, ViewOptions, WatchHistoryEntry, WatchStatistics, WatchWeek,
    WatchedSeriesCount,
};
use crate::{LibraryMatch, SeriesStatus, ViewingOptions, ViewingPlan};

pub(crate) const MAX_BACKUP_BYTES: usize = 32 * 1024 * 1024;
const SCHEMA_VERSION: u32 = 1;
const DB_VERSION: u32 = 12;

const SCHEMA_V1: &str = "
CREATE TABLE settings (id INTEGER PRIMARY KEY CHECK (id = 1), value TEXT NOT NULL);
CREATE TABLE following (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL,
    overview TEXT NOT NULL,
    first_air_date TEXT,
    catalog_language TEXT,
    last_refresh TEXT
);
CREATE TABLE episodes (
    series_id INTEGER NOT NULL REFERENCES following(id) ON DELETE CASCADE,
    season INTEGER NOT NULL,
    number INTEGER NOT NULL CHECK (number > 0),
    name TEXT NOT NULL,
    overview TEXT NOT NULL,
    air_date TEXT,
    PRIMARY KEY (series_id, season, number)
);
CREATE INDEX episodes_by_date ON episodes(air_date, series_id);
CREATE TABLE watched (
    series_id INTEGER NOT NULL REFERENCES following(id) ON DELETE CASCADE,
    season INTEGER NOT NULL,
    number INTEGER NOT NULL CHECK (number > 0),
    PRIMARY KEY (series_id, season, number)
);
CREATE TABLE notified (
    series_id INTEGER NOT NULL REFERENCES following(id) ON DELETE CASCADE,
    season INTEGER NOT NULL,
    number INTEGER NOT NULL,
    air_date TEXT NOT NULL,
    PRIMARY KEY (series_id, season, number, air_date)
);";

pub(crate) struct Store(Mutex<Connection>);

#[derive(Serialize, Deserialize)]
struct Backup {
    schema_version: u32,
    following: Vec<Catalog>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    planned: Vec<Series>,
    watched: Vec<EpisodeKey>,
    settings: Settings,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    catalog_attribution: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    premiere_preferences: Vec<PremierePreference>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    paused_series: Vec<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    watched_dates: Vec<WatchedDate>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pinned_series: Vec<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    labels: Vec<BackupLabel>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    episode_deferrals: Vec<DeferredEpisode>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    notes: Vec<PersonalNote>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    rewatches: Vec<Rewatch>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    saved_views: Vec<BackupView>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    bookmarks: Vec<progress::Bookmark>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    ratings: Vec<crate::Rating>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    archive_seasons: Vec<(u32, u32)>,
}

#[derive(Serialize, Deserialize)]
struct PremierePreference {
    series_id: u32,
    policy: PremierePolicy,
}

#[derive(Serialize, Deserialize)]
struct WatchedDate {
    key: EpisodeKey,
    date: String,
}

#[derive(Deserialize)]
struct BackupHeader {
    schema_version: u32,
}

impl Store {
    pub(crate) fn open(path: PathBuf) -> Result<Self> {
        let mut conn = Connection::open(path)?;
        conn.busy_timeout(Duration::from_secs(5))?;
        conn.pragma_update(None, "foreign_keys", true)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        migrate(&mut conn)?;
        Ok(Self(Mutex::new(conn)))
    }

    fn lock(&self) -> Result<MutexGuard<'_, Connection>> {
        self.0.lock().map_err(|_| CoreError::Database)
    }

    pub(crate) fn ratings(&self, id: u32) -> Result<Vec<crate::Rating>> {
        crate::ratings::read(&*self.lock()?, Some(id))
    }

    pub(crate) fn set_rating(
        &self,
        id: u32,
        season: Option<u32>,
        number: Option<u32>,
        score: Option<u32>,
    ) -> Result<()> {
        crate::ratings::set(&*self.lock()?, id, season, number, score)
    }

    pub(crate) fn set_bookmark(&self, key: &EpisodeKey, minutes: Option<u32>) -> Result<()> {
        progress::set(&*self.lock()?, key, minutes)
    }

    pub(crate) fn year_review(&self, year: i32) -> Result<crate::YearReview> {
        crate::wrapped::review(&*self.lock()?, year)
    }

    pub(crate) fn pending_season_returns(&self) -> Result<Vec<crate::SeasonReturn>> {
        progress::returns(&*self.lock()?, true)
    }

    pub(crate) fn acknowledge_season_return(&self, id: u32, season: u32) -> Result<()> {
        self.lock()?.execute(
            "UPDATE archive_seasons SET notified_season = MAX(notified_season, ?2)
             WHERE series_id = ?1 AND ?2 > last_season",
            params![id, season],
        )?;
        Ok(())
    }

    pub(crate) fn settings(&self) -> Result<Settings> {
        read_settings(&*self.lock()?)
    }

    pub(crate) fn set_settings(&self, settings: &Settings) -> Result<()> {
        write_settings(&*self.lock()?, settings)
    }

    pub(crate) fn dashboard(&self, start: &str, end: &str) -> Result<Dashboard> {
        self.dashboard_with_calendar(start, end, false)
    }

    pub(crate) fn dashboard_with_calendar(
        &self,
        start: &str,
        end: &str,
        hide_paused: bool,
    ) -> Result<Dashboard> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT f.id, f.name, f.overview, f.first_air_date, f.poster_url, f.archived,
                    (SELECT COUNT(*) FROM watched w JOIN episodes USING (series_id, season, number)
                     WHERE w.series_id = f.id),
                    (SELECT COUNT(*) FROM episodes e WHERE e.series_id = f.id),
                    f.premiere_policy, f.paused, f.pinned,
                    EXISTS(SELECT 1 FROM episodes e WHERE e.series_id = f.id AND e.air_date < ?1)
                    AND NOT EXISTS(
                        SELECT 1 FROM pending_episodes e WHERE e.series_id = f.id AND e.air_date < ?1
                    ),
                    (SELECT MIN(air_date) FROM episodes e WHERE e.series_id = f.id AND e.air_date >= ?1),
                    f.catalog_status, f.genres,
                    (SELECT COUNT(*) FROM bookmarks b JOIN episodes USING (series_id, season, number)
                     WHERE b.series_id = f.id AND b.minutes = 0),
                    EXISTS(SELECT 1 FROM bookmarks b JOIN episodes USING (series_id, season, number)
                           WHERE b.series_id = f.id),
                    (SELECT score FROM ratings WHERE series_id = f.id AND season = -1 AND number = 0)
             FROM following f ORDER BY f.pinned DESC, f.name COLLATE NOCASE, f.id",
        )?;
        let mut label_ids = labels::read_assignments(&conn)?;
        let mut following: Vec<SeriesProgress> = stmt
            .query_map([start], |row| {
                let series = read_series(row)?;
                Ok(SeriesProgress {
                    label_ids: label_ids.remove(&series.id).unwrap_or_default(),
                    series,
                    archived: row.get(5)?,
                    watched_count: row.get(6)?,
                    skipped_count: row.get(15)?,
                    rating: row.get(17)?,
                    started: row.get::<_, u32>(6)? > 0 || row.get(16)?,
                    episode_count: row.get(7)?,
                    premiere_policy: read_premiere_policy(row, 8)?,
                    paused: row.get(9)?,
                    pinned: row.get(10)?,
                    caught_up: row.get(11)?,
                    next_premiere: row.get(12)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        let archived: HashSet<_> = following
            .iter()
            .filter(|show| show.archived)
            .map(|show| show.series.id)
            .collect();
        let settings = read_settings(&conn)?;
        if settings.sort_by_rating {
            following.sort_by_key(|show| std::cmp::Reverse(show.rating));
        }
        let deferred: HashSet<_> = planning::read_deferrals(&conn)?
            .into_iter()
            .filter(|item| item.until.as_str() > start)
            .map(|item| (item.key.series_id, item.key.season, item.key.number))
            .collect();
        let mut today = TodayOverview {
            continuing: Vec::new(),
            rediscover: Vec::new(),
            tonight: None,
            date: start.to_owned(),
            premieres: read_premieres(&conn, start, start, PremiereSelection::Calendar, true)?
                .into_iter()
                .filter(|entry| {
                    !archived.contains(&entry.episode.series_id)
                        && !deferred.contains(&episode_id(&entry.episode))
                })
                .collect(),
            returned: read_queue(&conn, start, true, false, None, QueueMode::Returned)?,
        };
        let continue_watching = read_next_episodes(&conn, start, u32::MAX, None, false)?;
        organize_today(
            &conn,
            &mut today,
            &settings.today_sections,
            &following,
            &continue_watching,
        )?;
        let mut top_rated = following
            .iter()
            .filter_map(|show| {
                show.rating.map(|score| crate::RankedItem {
                    name: show.series.name.clone(),
                    count: score,
                })
            })
            .collect::<Vec<_>>();
        top_rated.sort_by_key(|item| std::cmp::Reverse(item.count));
        top_rated.truncate(5);
        Ok(Dashboard {
            today,
            top_rated,
            season_returns: progress::returns(&conn, false)?,
            saved_views: saved_views::read(&conn)?,
            settings,
            following,
            upcoming: read_premieres(&conn, start, end, PremiereSelection::Calendar, hide_paused)?,
            premiere_changes: planning::recent_changes(&conn, start, hide_paused, false)?,
            backup_status: backup_state::status(&conn, start)?,
            continue_watching,
            labels: labels::read(&conn)?,
            planned: read_planned(&conn)?,
        })
    }

    pub(crate) fn continue_watching(&self, today: &str, limit: u32) -> Result<Vec<NextEpisode>> {
        read_next_episodes(&*self.lock()?, today, limit, None, false)
    }

    pub(crate) fn episodes_within(&self, today: &str, minutes: u32) -> Result<Vec<NextEpisode>> {
        read_next_episodes(&*self.lock()?, today, u32::MAX, Some(minutes), false)
    }

    pub(crate) fn viewing_options(&self, today: &str, minutes: u32) -> Result<ViewingOptions> {
        let conn = self.lock()?;
        let choices = read_next_episodes(&conn, today, u32::MAX, Some(minutes), false)?;
        let plans = read_viewing_plans(&conn, &choices, today, minutes)?;
        Ok(ViewingOptions { choices, plans })
    }

    pub(crate) fn search_library(
        &self,
        query: &str,
        spoiler_free: bool,
    ) -> Result<Vec<LibraryMatch>> {
        discovery::search(&*self.lock()?, query, spoiler_free)
    }

    pub(crate) fn new_episodes(&self, today: &str, newest_first: bool) -> Result<Vec<NextEpisode>> {
        self.new_episodes_filtered(today, newest_first, false)
    }

    pub(crate) fn new_episodes_filtered(
        &self,
        today: &str,
        newest_first: bool,
        pinned_only: bool,
    ) -> Result<Vec<NextEpisode>> {
        self.new_episodes_with_label(today, newest_first, pinned_only, None)
    }

    pub(crate) fn new_episodes_with_label(
        &self,
        today: &str,
        newest_first: bool,
        pinned_only: bool,
        label_id: Option<u32>,
    ) -> Result<Vec<NextEpisode>> {
        self.queue(today, newest_first, pinned_only, label_id, false)
    }

    pub(crate) fn queue(
        &self,
        today: &str,
        newest_first: bool,
        pinned_only: bool,
        label_id: Option<u32>,
        deferred: bool,
    ) -> Result<Vec<NextEpisode>> {
        let mode = if deferred {
            QueueMode::Deferred
        } else {
            QueueMode::Ready
        };
        read_queue(
            &*self.lock()?,
            today,
            newest_first,
            pinned_only,
            label_id,
            mode,
        )
    }

    pub(crate) fn defer_with_undo(
        &self,
        key: EpisodeKey,
        until: String,
        today: &str,
    ) -> Result<crate::DeferralUndo> {
        let mut conn = self.lock()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let previous = tx.query_row(
            "SELECT until_date FROM episode_deferrals WHERE series_id=? AND season=? AND number=?",
            params![key.series_id, key.season, key.number],
            |row| row.get(0),
        ).optional()?;
        planning::set_deferral(&tx, &key, Some(&until), today)?;
        tx.commit()?;
        Ok(crate::DeferralUndo {
            key,
            until,
            previous,
        })
    }

    pub(crate) fn undo_deferral(&self, undo: &crate::DeferralUndo) -> Result<()> {
        let key = &undo.key;
        let mut conn = self.lock()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let removed = tx.execute(
            "DELETE FROM episode_deferrals WHERE series_id=? AND season=? AND number=? AND until_date=?",
            params![key.series_id, key.season, key.number, undo.until],
        )?;
        if removed == 0 {
            return Err(CoreError::UndoUnavailable);
        }
        if let Some(previous) = &undo.previous {
            tx.execute(
                "INSERT INTO episode_deferrals(series_id,season,number,until_date) VALUES(?,?,?,?)",
                params![key.series_id, key.season, key.number, previous],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn set_deferral(
        &self,
        key: &EpisodeKey,
        until: Option<&str>,
        today: &str,
    ) -> Result<()> {
        planning::set_deferral(&*self.lock()?, key, until, today)
    }

    pub(crate) fn watch_history(
        &self,
        since: Option<&str>,
        today: &str,
        undated: bool,
    ) -> Result<Vec<WatchHistoryEntry>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "WITH viewings AS (
                 SELECT series_id, season, number, watched_on, NULL AS rewatch_id FROM watched
                 UNION ALL
                 SELECT series_id, season, number, watched_on, id FROM rewatches
             )
             SELECT w.series_id, w.season, w.number, f.name, COALESCE(e.name, ''), w.watched_on, w.rewatch_id,
                    e.runtime_minutes
             FROM viewings w JOIN following f ON f.id = w.series_id
             LEFT JOIN episodes e USING (series_id, season, number)
             WHERE (?1 AND w.watched_on IS NULL)
                OR (NOT ?1 AND (?2 IS NULL OR w.watched_on BETWEEN ?2 AND ?3))
             ORDER BY w.watched_on DESC, f.name COLLATE NOCASE, f.id, w.season, w.number, w.rewatch_id",
        )?;
        let results = stmt
            .query_map(params![undated, since, today], |row| {
                Ok(WatchHistoryEntry {
                    key: EpisodeKey {
                        series_id: row.get(0)?,
                        season: row.get(1)?,
                        number: row.get(2)?,
                    },
                    series_name: row.get(3)?,
                    episode_name: row.get(4)?,
                    watched_on: row.get(5)?,
                    rewatch_id: row.get(6)?,
                    runtime_minutes: row.get(7)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(results)
    }

    pub(crate) fn record_rewatch(&self, key: &EpisodeKey, date: &str) -> Result<String> {
        personal::add_rewatch(&*self.lock()?, key, date)
    }

    pub(crate) fn update_rewatch(&self, id: &str, date: Option<&str>) -> Result<()> {
        personal::update_rewatch(&*self.lock()?, id, date)
    }

    pub(crate) fn remove_rewatch(&self, id: &str) -> Result<()> {
        personal::remove_rewatch(&*self.lock()?, id)
    }

    pub(crate) fn series_notes(&self, series: u32) -> Result<Vec<PersonalNote>> {
        personal::notes(&*self.lock()?, Some(series))
    }

    pub(crate) fn set_note(&self, note: &PersonalNote) -> Result<()> {
        personal::set_note(&*self.lock()?, note)
    }

    pub(crate) fn save_view(
        &self,
        name: &str,
        label: Option<u32>,
        options: &ViewOptions,
    ) -> Result<()> {
        let mut conn = self.lock()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        saved_views::save(&tx, name, label, options)?;
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn remove_view(&self, id: u32) -> Result<()> {
        saved_views::remove(&*self.lock()?, id)
    }

    pub(crate) fn watch_statistics(&self, today: NaiveDate) -> Result<WatchStatistics> {
        const WEEKS: u64 = 8;
        let conn = self.lock()?;
        let first = today
            .checked_sub_days(Days::new(
                u64::from(today.weekday().num_days_from_monday()) + 7 * (WEEKS - 1),
            ))
            .ok_or(CoreError::InvalidDate)?;
        let month = today.with_day(1).ok_or(CoreError::InvalidDate)?.to_string();
        let today = today.to_string();
        let (total, this_month, undated) = conn.query_row(
            "SELECT COUNT(*), COUNT(CASE WHEN watched_on BETWEEN ?1 AND ?2 THEN 1 END),
                    COUNT(CASE WHEN watched_on IS NULL THEN 1 END)
             FROM watched",
            params![month, today],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;

        let mut weeks = (0..WEEKS)
            .map(|index| {
                let start = first
                    .checked_add_days(Days::new(index * 7))
                    .ok_or(CoreError::InvalidDate)?;
                Ok(WatchWeek {
                    starts_on: start.to_string(),
                    count: 0,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let mut stmt = conn.prepare(
            "SELECT watched_on, COUNT(*) FROM watched
             WHERE watched_on BETWEEN ?1 AND ?2 GROUP BY watched_on",
        )?;
        let days = stmt.query_map(params![first.to_string(), today], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, u32>(1)?))
        })?;
        for day in days {
            let (date, count) = day?;
            let offset = parse_date(&date)?.signed_duration_since(first).num_days();
            if let Some(week) = usize::try_from(offset / 7)
                .ok()
                .and_then(|index| weeks.get_mut(index))
            {
                week.count += count;
            }
        }

        let mut stmt = conn.prepare(
            "SELECT f.id, f.name, COUNT(*) AS episodes
             FROM watched w JOIN following f ON f.id = w.series_id
             GROUP BY f.id ORDER BY episodes DESC, f.name COLLATE NOCASE, f.id LIMIT 5",
        )?;
        let top_series = stmt
            .query_map([], |row| {
                Ok(WatchedSeriesCount {
                    series_id: row.get(0)?,
                    series_name: row.get(1)?,
                    count: row.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(WatchStatistics {
            total,
            this_month,
            undated,
            weeks,
            top_series,
        })
    }

    pub(crate) fn update_watch_date(&self, key: &EpisodeKey, date: Option<&str>) -> Result<()> {
        let updated = self.lock()?.execute(
            "UPDATE watched SET watched_on = ? WHERE series_id = ? AND season = ? AND number = ?",
            params![date, key.series_id, key.season, key.number],
        )?;
        if updated == 0 {
            return Err(CoreError::InvalidItem);
        }
        Ok(())
    }

    pub(crate) fn save_catalog(&self, catalog: &Catalog, today: &str, follow: bool) -> Result<()> {
        catalog.validate()?;
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;
        let exists = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM following WHERE id = ?)",
            [catalog.series.id],
            |row| row.get::<_, bool>(0),
        )?;
        if exists {
            planning::record_changes(&tx, catalog, today)?;
        }
        if follow || exists {
            replace_catalog(&tx, catalog, Some(today))?;
        }
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn save_for_later(&self, series: &Series) -> Result<()> {
        insert_planned(&*self.lock()?, series)
    }

    pub(crate) fn remove_planned(&self, id: u32) -> Result<()> {
        self.lock()?
            .execute("DELETE FROM planned_series WHERE id = ?", [id])?;
        Ok(())
    }

    pub(crate) fn due(&self, today: &str) -> Result<Vec<u32>> {
        self.refreshable(Some(today))
    }

    pub(crate) fn refreshable(&self, today: Option<&str>) -> Result<Vec<u32>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id FROM following
             WHERE id > ?1 AND (?2 IS NULL OR last_refresh IS NULL OR last_refresh <> ?2)
             ORDER BY id",
        )?;
        let result = stmt
            .query_map(params![ID_NAMESPACE, today], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(result)
    }

    pub(crate) fn relink(&self, legacy_id: u32, catalog: &Catalog, today: &str) -> Result<()> {
        catalog.validate()?;
        if !(1..ID_NAMESPACE).contains(&legacy_id) || !is_tvmaze(catalog.series.id) {
            return Err(CoreError::InvalidItem);
        }
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;
        let exists = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM following WHERE id = ?)",
            [legacy_id],
            |row| row.get::<_, bool>(0),
        )?;
        if !exists {
            return Err(CoreError::InvalidItem);
        }
        let target_exists: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM following WHERE id = ?)",
            [catalog.series.id],
            |row| row.get(0),
        )?;
        replace_catalog(&tx, catalog, Some(today))?;
        let ids = params![catalog.series.id, legacy_id];
        if !target_exists {
            tx.execute(
                "UPDATE following
                 SET (paused, pinned) = (SELECT paused, pinned FROM following WHERE id = ?2)
                 WHERE id = ?1",
                ids,
            )?;
        }
        tx.execute(
            "INSERT INTO watched(series_id, season, number, watched_on)
             SELECT ?, season, number, watched_on FROM watched WHERE series_id = ?
             ON CONFLICT(series_id, season, number) DO UPDATE SET
                 watched_on = COALESCE(watched.watched_on, excluded.watched_on)",
            ids,
        )?;
        tx.execute(
            "INSERT OR IGNORE INTO notified(series_id, season, number, air_date)
             SELECT ?, season, number, air_date FROM notified WHERE series_id = ?",
            ids,
        )?;
        tx.execute(
            "UPDATE following SET archived = 1, paused = 0
             WHERE id = ? AND EXISTS(SELECT 1 FROM following WHERE id = ? AND archived = 1)",
            ids,
        )?;
        tx.execute(
            "UPDATE following SET premiere_policy = (SELECT premiere_policy FROM following WHERE id = ?2)
             WHERE id = ?1 AND premiere_policy = 0",
            ids,
        )?;
        tx.execute(
            "INSERT OR IGNORE INTO series_labels(series_id, label_id)
             SELECT ?, label_id FROM series_labels WHERE series_id = ?",
            ids,
        )?;
        tx.execute(
            "INSERT OR IGNORE INTO episode_deferrals(series_id, season, number, until_date)
             SELECT ?, season, number, until_date FROM episode_deferrals WHERE series_id = ?",
            ids,
        )?;
        let mut bookmarks = progress::bookmarks(&tx, Some(legacy_id))?;
        for entry in &mut bookmarks {
            entry.key.series_id = catalog.series.id;
        }
        progress::restore(&tx, &bookmarks)?;
        tx.execute(
            "INSERT OR IGNORE INTO ratings(series_id,season,number,score)
             SELECT ?,season,number,score FROM ratings WHERE series_id = ?",
            ids,
        )?;
        personal::relink(&tx, legacy_id, catalog.series.id)?;
        tx.execute("DELETE FROM following WHERE id = ?", [legacy_id])?;
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn unfollow(&self, id: u32) -> Result<()> {
        self.lock()?
            .execute("DELETE FROM following WHERE id = ?", [id])?;
        Ok(())
    }

    pub(crate) fn episodes(&self, id: u32) -> Result<Vec<EpisodeState>> {
        let conn = self.lock()?;
        read_episodes(&conn, id)
    }

    pub(crate) fn set_watched(
        &self,
        key: &EpisodeKey,
        watched: bool,
        date: Option<&str>,
    ) -> Result<()> {
        let conn = self.lock()?;
        let identity = params![key.series_id, key.season, key.number];
        if watched {
            let exists: bool = conn.query_row(
                "SELECT EXISTS(
                   SELECT 1 FROM episodes WHERE series_id = ?1 AND season = ?2 AND number = ?3
                   UNION ALL
                   SELECT 1 FROM watched WHERE series_id = ?1 AND season = ?2 AND number = ?3
                 )",
                identity,
                |row| row.get(0),
            )?;
            if !exists {
                return Err(CoreError::InvalidItem);
            }
            conn.execute(
                "INSERT OR IGNORE INTO watched(series_id, season, number, watched_on)
                 VALUES (?, ?, ?, ?)",
                params![key.series_id, key.season, key.number, date],
            )?;
        } else {
            conn.execute(
                "DELETE FROM watched WHERE series_id = ? AND season = ? AND number = ?",
                identity,
            )?;
        }
        Ok(())
    }

    pub(crate) fn mark_episode_watched(
        &self,
        key: &EpisodeKey,
        date: Option<&str>,
    ) -> Result<bool> {
        let changed = self.lock()?.execute(
            "INSERT OR IGNORE INTO watched(series_id, season, number, watched_on)
             SELECT series_id, season, number, ?4 FROM pending_episodes
             WHERE series_id = ?1 AND season = ?2 AND number = ?3",
            params![key.series_id, key.season, key.number, date],
        )?;
        Ok(changed > 0)
    }

    pub(crate) fn watch_with_undo(
        &self,
        key: &EpisodeKey,
        date: &str,
    ) -> Result<Option<BulkWatchUndo>> {
        let mut conn = self.lock()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let progress = progress::bookmarks(&tx, Some(key.series_id))?;
        let changes = watch_changes(
            &tx,
            "INSERT OR IGNORE INTO watched(series_id, season, number, watched_on)
             SELECT series_id, season, number, ?4 FROM pending_episodes
             WHERE series_id = ?1 AND season = ?2 AND number = ?3
             RETURNING season, number, watched_on",
            params![key.series_id, key.season, key.number, date],
        )?;
        finish_bulk_watch(tx, key.series_id, true, changes, progress)
    }

    pub(crate) fn mark_watched_through(&self, key: &EpisodeKey, date: Option<&str>) -> Result<()> {
        self.change_watched_through(key, date).map(|_| ())
    }

    pub(crate) fn change_watched_through(
        &self,
        key: &EpisodeKey,
        date: Option<&str>,
    ) -> Result<Option<BulkWatchUndo>> {
        let mut conn = self.lock()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let identity = params![key.series_id, key.season, key.number];
        let exists: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM episodes WHERE series_id = ? AND season = ? AND number = ?)",
            identity,
            |row| row.get(0),
        )?;
        if !exists {
            return Err(CoreError::InvalidItem);
        }
        let progress = progress::bookmarks(&tx, Some(key.series_id))?;
        let changes = watch_changes(
            &tx,
            "INSERT OR IGNORE INTO watched(series_id, season, number, watched_on)
             SELECT series_id, season, number, ?4 FROM episodes
             WHERE series_id = ?1 AND (season = 0) = (?2 = 0)
               AND (season < ?2 OR (season = ?2 AND number <= ?3))
             RETURNING season, number, watched_on",
            params![key.series_id, key.season, key.number, date],
        )?;
        finish_bulk_watch(tx, key.series_id, true, changes, progress)
    }

    pub(crate) fn set_premiere_policy(&self, id: u32, policy: PremierePolicy) -> Result<()> {
        write_premiere_policy(&*self.lock()?, id, policy)
    }

    pub(crate) fn mark_episodes_watched(
        &self,
        id: u32,
        season: Option<u32>,
        date: Option<&str>,
    ) -> Result<()> {
        self.change_watched(id, season, true, date).map(|_| ())
    }

    pub(crate) fn mark_episodes_unwatched(&self, id: u32, season: Option<u32>) -> Result<()> {
        self.change_watched(id, season, false, None).map(|_| ())
    }

    pub(crate) fn change_watched(
        &self,
        id: u32,
        season: Option<u32>,
        watched: bool,
        date: Option<&str>,
    ) -> Result<Option<BulkWatchUndo>> {
        let mut conn = self.lock()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let progress = progress::bookmarks(&tx, Some(id))?;
        let changes = if watched {
            watch_changes(
                &tx,
                "INSERT OR IGNORE INTO watched(series_id, season, number, watched_on)
                 SELECT series_id, season, number, ?3 FROM episodes
                 WHERE series_id = ?1 AND (?2 IS NULL OR season = ?2)
                 RETURNING season, number, watched_on",
                params![id, season, date],
            )?
        } else {
            watch_changes(
                &tx,
                "DELETE FROM watched WHERE series_id = ?1 AND (?2 IS NULL OR season = ?2)
                 RETURNING season, number, watched_on",
                params![id, season],
            )?
        };
        finish_bulk_watch(tx, id, watched, changes, progress)
    }

    pub(crate) fn undo_bulk_watch(&self, undo: &BulkWatchUndo) -> Result<()> {
        let mut conn = self.lock()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let current: Option<Vec<u8>> = tx
            .query_row(
                "SELECT watch_revision FROM following WHERE id = ?",
                [undo.series_id],
                |row| row.get::<_, Option<Vec<u8>>>(0),
            )
            .optional()?
            .flatten();
        if current.as_deref() != Some(&undo.revision) {
            return Err(CoreError::UndoUnavailable);
        }
        let sql = if undo.marked {
            "DELETE FROM watched WHERE series_id = ?1 AND season = ?2 AND number = ?3"
        } else {
            "INSERT INTO watched(series_id, season, number, watched_on) VALUES (?1, ?2, ?3, ?4)"
        };
        {
            let mut stmt = tx.prepare(sql)?;
            for (season, number, date) in &undo.episodes {
                if undo.marked {
                    stmt.execute(params![undo.series_id, season, number])?;
                } else {
                    stmt.execute(params![undo.series_id, season, number, date])?;
                }
            }
        }
        progress::restore(&tx, &undo.progress)?;
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn create_label(&self, name: &str) -> Result<()> {
        labels::create(&*self.lock()?, name)
    }

    pub(crate) fn rename_label(&self, id: u32, name: &str) -> Result<()> {
        labels::rename(&*self.lock()?, id, name)
    }

    pub(crate) fn delete_label(&self, id: u32) -> Result<()> {
        labels::delete(&*self.lock()?, id)
    }

    pub(crate) fn set_series_label(
        &self,
        series_id: u32,
        label_id: u32,
        assigned: bool,
    ) -> Result<()> {
        labels::assign(&*self.lock()?, series_id, label_id, assigned)
    }

    pub(crate) fn watched_seasons(&self, id: u32) -> Result<Vec<u32>> {
        let conn = self.lock()?;
        let mut stmt = conn
            .prepare("SELECT DISTINCT season FROM watched WHERE series_id = ? ORDER BY season")?;
        let seasons = stmt
            .query_map([id], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(seasons)
    }

    pub(crate) fn set_pinned(&self, id: u32, pinned: bool) -> Result<()> {
        let changed = self.lock()?.execute(
            "UPDATE following SET pinned = ? WHERE id = ?",
            params![pinned, id],
        )?;
        if changed == 0 {
            return Err(CoreError::InvalidItem);
        }
        Ok(())
    }

    pub(crate) fn set_paused(&self, id: u32, paused: bool) -> Result<()> {
        write_paused(&*self.lock()?, id, paused)
    }

    pub(crate) fn set_archived(&self, id: u32, archived: bool) -> Result<()> {
        write_archived(&*self.lock()?, id, archived)
    }

    pub(crate) fn apply_library_action(&self, ids: &[u32], action: LibraryAction) -> Result<()> {
        if ids.is_empty() {
            return Err(CoreError::InvalidItem);
        }
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;
        for &id in ids {
            match action {
                LibraryAction::AssignLabel { label_id } => labels::assign(&tx, id, label_id, true)?,
                LibraryAction::Pause => write_paused(&tx, id, true)?,
                LibraryAction::Archive => write_archived(&tx, id, true)?,
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn poster_url(&self, id: u32) -> Result<Option<Option<String>>> {
        Ok(self
            .lock()?
            .query_row(
                "SELECT poster_url FROM following WHERE id = ?",
                [id],
                |row| row.get(0),
            )
            .optional()?)
    }

    pub(crate) fn save_poster_if_unknown(&self, id: u32, url: Option<&str>) -> Result<()> {
        self.lock()?.execute(
            "UPDATE following SET poster_url = ? WHERE id = ? AND poster_url IS NULL",
            params![url.unwrap_or_default(), id],
        )?;
        Ok(())
    }

    pub(crate) fn premieres(
        &self,
        start: &str,
        end: &str,
        only_pending: bool,
    ) -> Result<Vec<Premiere>> {
        let conn = self.lock()?;
        let selection = if only_pending {
            PremiereSelection::DailyNotification
        } else {
            PremiereSelection::Calendar
        };
        read_premieres(&conn, start, end, selection, false)
    }

    pub(crate) fn premiere_by_key(&self, key: &EpisodeKey) -> Result<Premiere> {
        self.lock()?
            .query_row(
                "SELECT e.series_id, e.season, e.number, e.name, e.overview, e.air_date, f.name, e.runtime_minutes
                 FROM episodes e JOIN following f ON f.id = e.series_id
                 WHERE e.series_id = ?1 AND e.season = ?2 AND e.number = ?3 AND e.air_date IS NOT NULL",
                params![key.series_id, key.season, key.number],
                |row| {
                    Ok(Premiere {
                        episode: read_episode(row)?,
                        series_name: row.get(6)?,
                        watched: false,
                        position_minutes: None,
                        remaining_minutes: None,
                    })
                },
            )
            .optional()?
            .ok_or(CoreError::InvalidItem)
    }

    pub(crate) fn calendar_premieres(
        &self,
        start: &str,
        end: &str,
        hide_paused: bool,
    ) -> Result<Vec<Premiere>> {
        let conn = self.lock()?;
        read_premieres(&conn, start, end, PremiereSelection::Calendar, hide_paused)
    }

    pub(crate) fn weekly_premieres(&self, start: &str, end: &str) -> Result<Vec<Premiere>> {
        let conn = self.lock()?;
        read_premieres(&conn, start, end, PremiereSelection::WeeklyDigest, true)
    }

    pub(crate) fn mark_notified(&self, key: &EpisodeKey, date: &str) -> Result<()> {
        self.lock()?.execute(
            "INSERT OR IGNORE INTO notified(series_id, season, number, air_date)
             SELECT series_id, season, number, air_date FROM episodes
             WHERE series_id = ? AND season = ? AND number = ? AND air_date = ?",
            params![key.series_id, key.season, key.number, date],
        )?;
        Ok(())
    }

    pub(crate) fn pending_premiere_changes(&self, today: &str) -> Result<Vec<PremiereChange>> {
        planning::recent_changes(&*self.lock()?, today, true, true)
    }

    pub(crate) fn mark_premiere_change_notified(&self, id: u64) -> Result<()> {
        self.lock()?.execute(
            "UPDATE premiere_changes SET notified = 1 WHERE id = ?",
            [id],
        )?;
        Ok(())
    }

    pub(crate) fn backup_status(&self, today: &str) -> Result<BackupStatus> {
        backup_state::status(&*self.lock()?, today)
    }

    pub(crate) fn record_backup_reminder(&self, today: &str) -> Result<()> {
        backup_state::reminded(&*self.lock()?, today)
    }

    pub(crate) fn record_backup_saved(&self, revision: u64, today: &str) -> Result<()> {
        backup_state::saved(&*self.lock()?, revision, today)
    }

    pub(crate) fn export_backup(&self) -> Result<Vec<u8>> {
        Ok(self.prepare_backup()?.data)
    }

    pub(crate) fn prepare_backup(&self) -> Result<BackupExport> {
        let mut database = self.lock()?;
        // Read the data and its revision from the same SQLite snapshot.
        let conn = database.transaction()?;
        let mut stmt = conn.prepare(
            "SELECT id, name, overview, first_air_date, poster_url, archived, premiere_policy, paused, pinned,
                    catalog_status, genres
             FROM following ORDER BY id",
        )?;
        let series = stmt
            .query_map([], |row| {
                Ok((
                    read_series(row)?,
                    row.get(5)?,
                    read_premiere_policy(row, 6)?,
                    row.get::<_, bool>(7)?,
                    row.get::<_, bool>(8)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let premiere_preferences = series
            .iter()
            .filter_map(|(series, _, policy, _, _)| {
                (*policy != PremierePolicy::EveryEpisode).then_some(PremierePreference {
                    series_id: series.id,
                    policy: *policy,
                })
            })
            .collect();
        let paused_series = series
            .iter()
            .filter_map(|(series, _, _, paused, _)| paused.then_some(series.id))
            .collect();
        let pinned_series = series
            .iter()
            .filter_map(|(series, _, _, _, pinned)| pinned.then_some(series.id))
            .collect();
        let following = series
            .into_iter()
            .map(|(series, archived, _, _, _)| {
                let episodes = read_episodes(&conn, series.id)?
                    .into_iter()
                    .map(|state| state.episode)
                    .collect();
                Ok(Catalog {
                    series,
                    episodes,
                    archived,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let mut stmt = conn.prepare(
            "SELECT series_id, season, number, watched_on FROM watched ORDER BY series_id, season, number",
        )?;
        let mut watched = Vec::new();
        let mut watched_dates = Vec::new();
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let key = EpisodeKey {
                series_id: row.get(0)?,
                season: row.get(1)?,
                number: row.get(2)?,
            };
            if let Some(date) = row.get(3)? {
                watched_dates.push(WatchedDate {
                    key: key.clone(),
                    date,
                });
            }
            watched.push(key);
        }
        let planned = read_planned(&conn)?;
        let catalog_attribution = following
            .iter()
            .map(|item: &Catalog| &item.series)
            .chain(&planned)
            .any(|series| is_tvmaze(series.id))
            .then(|| CREDIT.to_owned());
        let backup = Backup {
            schema_version: SCHEMA_VERSION,
            following,
            planned,
            watched,
            settings: read_settings(&conn)?,
            catalog_attribution,
            premiere_preferences,
            paused_series,
            watched_dates,
            pinned_series,
            labels: labels::export(&conn)?,
            episode_deferrals: planning::read_deferrals(&conn)?,
            notes: personal::notes(&conn, None)?,
            rewatches: personal::rewatches(&conn)?,
            saved_views: saved_views::export(&conn)?,
            bookmarks: progress::bookmarks(&conn, None)?,
            ratings: crate::ratings::read(&conn, None)?,
            archive_seasons: progress::archive_seasons(&conn)?,
        };
        let bytes = serde_json::to_vec_pretty(&backup).map_err(|_| CoreError::InvalidBackup)?;
        if bytes.len() > MAX_BACKUP_BYTES {
            return Err(CoreError::FileTooLarge);
        }
        Ok(BackupExport {
            data: bytes,
            revision: backup_state::revision(&conn)?,
        })
    }

    pub(crate) fn preview_backup(&self, data: &[u8], merge: bool) -> Result<BackupPreview> {
        let backup = decode_backup(data)?;
        read_backup_preview(&*self.lock()?, &backup, merge)
    }

    pub(crate) fn import_backup(&self, data: &[u8], merge: bool) -> Result<()> {
        self.restore_backup(data, merge, None).map(|_| ())
    }

    pub(crate) fn import_reviewed_backup(
        &self,
        data: &[u8],
        merge: bool,
        reviewed: &BackupPreview,
    ) -> Result<Option<BackupPreview>> {
        self.restore_backup(data, merge, Some(reviewed))
    }

    fn restore_backup(
        &self,
        data: &[u8],
        merge: bool,
        reviewed: Option<&BackupPreview>,
    ) -> Result<Option<BackupPreview>> {
        let backup = decode_backup(data)?;
        let mut conn = self.lock()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if let Some(reviewed) = reviewed {
            let current = read_backup_preview(&tx, &backup, merge)?;
            if &current != reviewed {
                return Ok(Some(current));
            }
        }
        if !merge {
            tx.execute("DELETE FROM following", [])?;
            tx.execute("DELETE FROM labels", [])?;
            tx.execute("DELETE FROM saved_views", [])?;
            tx.execute("DELETE FROM planned_series", [])?;
            write_settings(&tx, &backup.settings)?;
        }
        let preferences: HashMap<_, _> = backup
            .premiere_preferences
            .into_iter()
            .map(|preference| (preference.series_id, preference.policy))
            .collect();
        let paused_series: HashSet<_> = backup.paused_series.into_iter().collect();
        let pinned_series: HashSet<_> = backup.pinned_series.into_iter().collect();
        let baselines: HashMap<_, _> = backup.archive_seasons.into_iter().collect();
        for catalog in backup.following {
            let id = catalog.series.id;
            let policy = preferences.get(&id);
            let paused = paused_series.contains(&id);
            let pinned = pinned_series.contains(&id);
            let keep_local = merge
                && (policy.is_some() || paused || pinned)
                && tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM following WHERE id = ?)",
                    [id],
                    |row| row.get::<_, bool>(0),
                )?;
            if merge {
                merge_catalog(&tx, &catalog)?;
            } else {
                replace_catalog(&tx, &catalog, None)?;
            }
            if catalog.archived {
                let latest = catalog
                    .episodes
                    .iter()
                    .map(|ep| ep.season)
                    .max()
                    .unwrap_or(0);
                tx.execute(
                    "INSERT OR IGNORE INTO archive_seasons(series_id, last_season)
                     SELECT id, ?2 FROM following WHERE id = ?1 AND archived",
                    params![id, baselines.get(&id).copied().unwrap_or(latest)],
                )?;
            }
            if let Some(&policy) = policy.filter(|_| !keep_local) {
                write_premiere_policy(&tx, id, policy)?;
            }
            if paused && !keep_local {
                tx.execute("UPDATE following SET paused = 1 WHERE id = ?", [id])?;
            }
            if pinned && !keep_local {
                tx.execute("UPDATE following SET pinned = 1 WHERE id = ?", [id])?;
            }
        }
        let dates: HashMap<_, _> = backup
            .watched_dates
            .into_iter()
            .map(|entry| (entry.key, entry.date))
            .collect();
        for key in backup.watched {
            tx.execute(
                "INSERT INTO watched(series_id, season, number, watched_on) VALUES (?, ?, ?, ?)
                 ON CONFLICT(series_id, season, number) DO UPDATE SET
                     watched_on = COALESCE(watched.watched_on, excluded.watched_on)",
                params![key.series_id, key.season, key.number, dates.get(&key)],
            )?;
        }
        progress::restore(&tx, &backup.bookmarks)?;
        crate::ratings::restore(&tx, &backup.ratings)?;
        labels::restore(&tx, backup.labels)?;
        saved_views::restore(&tx, backup.saved_views)?;
        personal::restore(&tx, backup.notes, backup.rewatches)?;
        planning::restore_deferrals(&tx, backup.episode_deferrals)?;
        for series in backup.planned {
            insert_planned(&tx, &series)?;
        }
        tx.commit()?;
        Ok(None)
    }
}

type WatchChanges = Vec<(u32, u32, Option<String>)>;

fn watch_changes(
    conn: &Connection,
    sql: &str,
    values: impl rusqlite::Params,
) -> Result<WatchChanges> {
    let mut stmt = conn.prepare(sql)?;
    let changes = stmt
        .query_map(values, |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(changes)
}

fn finish_bulk_watch(
    tx: Transaction<'_>,
    series_id: u32,
    marked: bool,
    episodes: WatchChanges,
    progress: Vec<progress::Bookmark>,
) -> Result<Option<BulkWatchUndo>> {
    let undo = if episodes.is_empty() {
        None
    } else {
        let revision = tx.query_row(
            "SELECT watch_revision FROM following WHERE id = ?",
            [series_id],
            |row| row.get(0),
        )?;
        Some(BulkWatchUndo {
            series_id,
            revision,
            progress,
            marked,
            episodes,
        })
    };
    tx.commit()?;
    Ok(undo)
}

fn read_backup_preview(conn: &Connection, backup: &Backup, merge: bool) -> Result<BackupPreview> {
    let mut stmt =
        conn.prepare("SELECT id FROM following UNION ALL SELECT id FROM planned_series")?;
    let local_series = stmt
        .query_map([], |row| row.get::<_, u32>(0))?
        .collect::<rusqlite::Result<HashSet<_>>>()?;
    let incoming_series: HashSet<_> = backup
        .following
        .iter()
        .map(|item| item.series.id)
        .chain(backup.planned.iter().map(|series| series.id))
        .collect();

    let mut stmt = conn.prepare("SELECT series_id, season, number, watched_on FROM watched")?;
    let local_watched = stmt
        .query_map([], |row| {
            Ok((
                EpisodeKey {
                    series_id: row.get(0)?,
                    season: row.get(1)?,
                    number: row.get(2)?,
                },
                row.get::<_, Option<String>>(3)?,
            ))
        })?
        .collect::<rusqlite::Result<HashMap<_, _>>>()?;
    let incoming_watched: HashSet<_> = backup.watched.iter().collect();
    let mut preview = BackupPreview {
        series_added: incoming_series.difference(&local_series).count() as u32,
        series_replaced: 0,
        series_removed: 0,
        watched_added: incoming_watched
            .iter()
            .filter(|&&key| !local_watched.contains_key(key))
            .count() as u32,
        watched_replaced: 0,
        watched_removed: 0,
        dates_filled: 0,
        date_conflicts: 0,
    };
    if merge {
        for entry in &backup.watched_dates {
            match local_watched.get(&entry.key) {
                Some(None) => preview.dates_filled += 1,
                Some(Some(local)) if local != &entry.date => preview.date_conflicts += 1,
                _ => {}
            }
        }
    } else {
        preview.series_replaced = incoming_series.intersection(&local_series).count() as u32;
        preview.series_removed = local_series.difference(&incoming_series).count() as u32;
        preview.watched_replaced = incoming_watched.len() as u32 - preview.watched_added;
        preview.watched_removed = local_watched
            .keys()
            .filter(|key| !incoming_watched.contains(key))
            .count() as u32;
    }
    Ok(preview)
}

fn migrate(conn: &mut Connection) -> Result<()> {
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let version = tx.pragma_query_value(None, "user_version", |row| row.get::<_, u32>(0))?;
    match version {
        DB_VERSION => return Ok(()),
        0 => tx.execute_batch(SCHEMA_V1)?,
        1..=11 => {}
        _ => return Err(CoreError::DatabaseVersion),
    }
    if version < 2 {
        tx.execute_batch(
            "ALTER TABLE following ADD COLUMN poster_url TEXT;
             ALTER TABLE following ADD COLUMN archived INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1));",
        )?;
    }
    if version < 3 {
        tx.execute_batch(
            "ALTER TABLE following ADD COLUMN premiere_policy INTEGER NOT NULL DEFAULT 0
             CHECK (premiere_policy IN (0, 1, 2));",
        )?;
    }
    if version < 4 {
        tx.execute_batch(
            "ALTER TABLE following ADD COLUMN paused INTEGER NOT NULL DEFAULT 0 CHECK (paused IN (0, 1));
             ALTER TABLE watched ADD COLUMN watched_on TEXT;",
        )?;
    }
    if version < 5 {
        tx.execute_batch(
            "ALTER TABLE following ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0 CHECK (pinned IN (0, 1));",
        )?;
    }
    if version < 6 {
        tx.execute_batch(
            "ALTER TABLE following ADD COLUMN watch_revision BLOB;
         CREATE TRIGGER watch_revision_insert AFTER INSERT ON watched BEGIN
             UPDATE following SET watch_revision = randomblob(16) WHERE id = NEW.series_id;
         END;
         CREATE TRIGGER watch_revision_update AFTER UPDATE ON watched BEGIN
             UPDATE following SET watch_revision = randomblob(16) WHERE id = NEW.series_id;
         END;
         CREATE TRIGGER watch_revision_delete AFTER DELETE ON watched BEGIN
             UPDATE following SET watch_revision = randomblob(16) WHERE id = OLD.series_id;
         END;
         CREATE TABLE labels (
             id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL, name_key TEXT NOT NULL UNIQUE
         );
         CREATE TABLE series_labels (
             series_id INTEGER NOT NULL REFERENCES following(id) ON DELETE CASCADE,
             label_id INTEGER NOT NULL REFERENCES labels(id) ON DELETE CASCADE,
             PRIMARY KEY (series_id, label_id)
         );
         CREATE INDEX series_labels_by_label ON series_labels(label_id, series_id);",
        )?;
    }
    if version < 7 {
        tx.execute_batch(
            "CREATE TABLE planned_series (
                id INTEGER PRIMARY KEY,
                name TEXT NOT NULL,
                overview TEXT NOT NULL,
                first_air_date TEXT,
                poster_url TEXT
             );",
        )?;
    }
    if version < 8 {
        planning::migrate(&tx)?;
        backup_state::migrate(&tx)?;
    }
    if version < 9 {
        personal::migrate(&tx)?;
        saved_views::migrate(&tx)?;
        backup_state::migrate_personal_data(&tx)?;
    }
    if version < 10 {
        tx.execute_batch(
            "ALTER TABLE following ADD COLUMN catalog_status INTEGER NOT NULL DEFAULT 0;
             ALTER TABLE following ADD COLUMN genres TEXT NOT NULL DEFAULT '[]';
             ALTER TABLE planned_series ADD COLUMN catalog_status INTEGER NOT NULL DEFAULT 0;
             ALTER TABLE planned_series ADD COLUMN genres TEXT NOT NULL DEFAULT '[]';
             ALTER TABLE episodes ADD COLUMN runtime_minutes INTEGER CHECK (runtime_minutes BETWEEN 1 AND 1440);",
        )?;
    }
    if version < 11 {
        progress::migrate(&tx)?;
    }
    crate::ratings::migrate(&tx)?;
    tx.pragma_update(None, "user_version", DB_VERSION)?;
    tx.commit()?;
    Ok(())
}

fn read_settings(conn: &Connection) -> Result<Settings> {
    let json: Option<String> = conn
        .query_row("SELECT value FROM settings WHERE id = 1", [], |row| {
            row.get(0)
        })
        .optional()?;
    match json {
        Some(json) => serde_json::from_str(&json).map_err(|_| CoreError::Database),
        None => Ok(Settings::default()),
    }
}

fn write_settings(conn: &Connection, settings: &Settings) -> Result<()> {
    let json = serde_json::to_string(settings).map_err(|_| CoreError::Database)?;
    conn.execute(
        "INSERT OR REPLACE INTO settings(id, value) VALUES (1, ?)",
        [json],
    )?;
    Ok(())
}

fn read_series(row: &Row<'_>) -> rusqlite::Result<Series> {
    let id = row.get(0)?;
    let status = match row.get::<_, u8>("catalog_status")? {
        1 => SeriesStatus::Running,
        2 => SeriesStatus::Ended,
        3 => SeriesStatus::ToBeDetermined,
        4 => SeriesStatus::InDevelopment,
        _ => SeriesStatus::Unknown,
    };
    let genre_index = row.as_ref().column_index("genres")?;
    let genre_json: String = row.get(genre_index)?;
    let genres = serde_json::from_str(&genre_json).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(
            genre_index,
            rusqlite::types::Type::Text,
            Box::new(error),
        )
    })?;
    Ok(Series {
        id,
        name: row.get(1)?,
        overview: row.get(2)?,
        first_air_date: row.get(3)?,
        catalog_url: catalog_url(id),
        poster_url: row
            .get::<_, Option<String>>(4)?
            .as_deref()
            .and_then(clean_poster_url),
        status,
        genres,
    })
}

fn read_planned(conn: &Connection) -> Result<Vec<Series>> {
    let mut stmt = conn.prepare(
        "SELECT id, name, overview, first_air_date, poster_url, catalog_status, genres
         FROM planned_series ORDER BY name COLLATE NOCASE, id",
    )?;
    let planned = stmt
        .query_map([], read_series)?
        .collect::<rusqlite::Result<_>>()?;
    Ok(planned)
}

fn insert_planned(conn: &Connection, series: &Series) -> Result<()> {
    let poster = series.poster_url.as_deref().and_then(clean_poster_url);
    conn.execute(
        "INSERT INTO planned_series(id, name, overview, first_air_date, poster_url, catalog_status, genres)
         SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7 WHERE NOT EXISTS(SELECT 1 FROM following WHERE id = ?1)
         ON CONFLICT(id) DO NOTHING",
        params![
            series.id,
            series.name,
            series.overview,
            series.first_air_date,
            poster,
            series.status as u8,
            genre_json(series)?,
        ],
    )?;
    Ok(())
}

fn read_episode(row: &Row<'_>) -> rusqlite::Result<Episode> {
    Ok(Episode {
        series_id: row.get(0)?,
        season: row.get(1)?,
        number: row.get(2)?,
        name: row.get(3)?,
        overview: row.get(4)?,
        air_date: row.get(5)?,
        runtime_minutes: row.get("runtime_minutes")?,
    })
}

const WATCHED_JOIN: &str = "LEFT JOIN watched w USING (series_id, season, number)";

fn read_episodes(conn: &Connection, id: u32) -> Result<Vec<EpisodeState>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT e.series_id, e.season, e.number, e.name, e.overview, e.air_date, w.series_id IS NOT NULL,
                e.runtime_minutes, b.minutes
         FROM episodes e {WATCHED_JOIN} LEFT JOIN bookmarks b USING(series_id, season, number) WHERE e.series_id = ? ORDER BY e.season, e.number"
    ))?;
    let results = stmt
        .query_map([id], |row| {
            Ok(EpisodeState {
                episode: read_episode(row)?,
                watched: row.get(6)?,
                skipped: row.get::<_, Option<u32>>(8)? == Some(0),
                position_minutes: row.get::<_, Option<u32>>(8)?.filter(|m| *m > 0),
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(results)
}

#[repr(u8)]
enum QueueMode {
    Ready,
    Deferred,
    Returned,
}

fn read_queue(
    conn: &Connection,
    today: &str,
    newest_first: bool,
    pinned_only: bool,
    label_id: Option<u32>,
    mode: QueueMode,
) -> Result<Vec<NextEpisode>> {
    let direction = if newest_first { "DESC" } else { "ASC" };
    let mut stmt = conn.prepare(&format!(
        "SELECT e.series_id, e.season, e.number, e.name, e.overview, e.air_date, f.name,
                CASE WHEN ?4 = 1 THEN d.until_date END, e.runtime_minutes, e.position_minutes, e.remaining_minutes
         FROM pending_episodes e JOIN following f ON f.id = e.series_id
         LEFT JOIN episode_deferrals d ON (d.series_id, d.season, d.number) =
              (e.series_id, e.season, e.number)
         WHERE (e.air_date < ?1 OR (?4 = 1 AND e.air_date = ?1)) AND f.archived = 0 AND f.paused = 0
           AND (NOT ?2 OR f.pinned = 1)
           AND (?3 IS NULL OR EXISTS(
               SELECT 1 FROM series_labels sl WHERE sl.series_id = f.id AND sl.label_id = ?3
           ))
           AND CASE WHEN ?4 = 2 THEN d.until_date = ?1
                   ELSE COALESCE(d.until_date > ?1, 0) = ?4 END
         ORDER BY CASE WHEN ?4 = 1 THEN d.until_date END, e.air_date {direction}, f.name COLLATE NOCASE, f.id, e.season, e.number",
    ))?;
    let results = stmt
        .query_map(params![today, pinned_only, label_id, mode as u8], |row| {
            Ok(NextEpisode {
                episode: read_episode(row)?,
                series_name: row.get(6)?,
                deferred_until: row.get(7)?,
                position_minutes: row.get("position_minutes")?,
                remaining_minutes: row.get("remaining_minutes")?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(results)
}

fn organize_today(
    conn: &Connection,
    today: &mut TodayOverview,
    sections: &[crate::TodaySection],
    following: &[SeriesProgress],
    continuation: &[NextEpisode],
) -> Result<()> {
    use crate::TodaySection::*;
    let date = parse_date(&today.date)?;
    let mut listed = HashSet::new();
    if sections.contains(&Premieres) {
        listed.extend(today.premieres.iter().map(|p| episode_id(&p.episode)));
    }
    if sections.contains(&Returned) {
        listed.extend(today.returned.iter().map(|p| episode_id(&p.episode)));
    }
    let eligible = |entry: &&NextEpisode| !listed.contains(&episode_id(&entry.episode));
    let mut dormant = HashSet::new();
    if sections.contains(&Rediscover) {
        let mut stmt = conn.prepare(
            "SELECT series_id FROM (
                SELECT series_id, watched_on FROM watched
                UNION ALL SELECT series_id, watched_on FROM rewatches
             ) GROUP BY series_id HAVING MAX(watched_on) <= date(?1, '-30 days')",
        )?;
        dormant = stmt
            .query_map([&today.date], |row| row.get::<_, u32>(0))?
            .collect::<rusqlite::Result<_>>()?;
    }
    let mut next = continuation
        .iter()
        .filter(eligible)
        .cloned()
        .collect::<Vec<_>>();
    if sections.contains(&Tonight) {
        let shows: HashMap<_, _> = following
            .iter()
            .map(|show| (show.series.id, show))
            .collect();
        let mut candidates = read_next_episodes(conn, &today.date, u32::MAX, None, true)?;
        candidates.retain(|entry| {
            let id = entry.episode.series_id;
            eligible(&entry)
                && entry.position_minutes.is_none()
                && (!dormant.contains(&id) || !sections.contains(&ContinueWatching))
        });
        // Prefer a new show, then a pinned or highly rated one. Rotate equal picks daily.
        let priority = |item: &NextEpisode| {
            let show = shows[&item.episode.series_id];
            (!show.started, show.pinned, show.rating.unwrap_or(0))
        };
        if let Some(best) = candidates.iter().map(priority).max() {
            candidates.retain(|item| priority(item) == best);
            let index = date.ordinal0() as usize % candidates.len();
            let pick = candidates.swap_remove(index);
            next.retain(|item| item.episode.series_id != pick.episode.series_id);
            today.tonight = Some(pick);
        }
    }
    (today.rediscover, today.continuing) = next.into_iter().partition(|item| {
        item.position_minutes.is_none() && dormant.contains(&item.episode.series_id)
    });
    Ok(())
}

fn episode_id(episode: &Episode) -> (u32, u32, u32) {
    (episode.series_id, episode.season, episode.number)
}

fn read_next_episodes(
    conn: &Connection,
    today: &str,
    limit: u32,
    time_budget: Option<u32>,
    include_new: bool,
) -> Result<Vec<NextEpisode>> {
    let mut stmt = conn.prepare(
        "SELECT e.series_id, e.season, e.number, e.name, e.overview, e.air_date, f.name,
                e.runtime_minutes, e.position_minutes, e.remaining_minutes
         FROM following f
         JOIN pending_episodes e ON e.series_id = f.id AND (e.season, e.number) = (
             SELECT candidate.season, candidate.number FROM pending_episodes candidate
             WHERE candidate.series_id = f.id AND candidate.season > 0
               AND (candidate.air_date < ?1 OR (candidate.air_date = ?1 AND candidate.position_minutes > 0))
             ORDER BY candidate.season, candidate.number LIMIT 1
         )
         WHERE f.archived = 0 AND f.paused = 0
         AND (?4 OR (?3 IS NOT NULL AND e.remaining_minutes <= ?3) OR (?3 IS NULL AND (
             EXISTS (SELECT 1 FROM watched w JOIN episodes known USING (series_id, season, number)
                     WHERE w.series_id = f.id AND w.season > 0)
             OR EXISTS (SELECT 1 FROM bookmarks b JOIN episodes known USING (series_id, season, number)
                        WHERE b.series_id = f.id AND b.season > 0)
         )))
         AND NOT EXISTS (
             SELECT 1 FROM episode_deferrals d WHERE (d.series_id, d.season, d.number) =
                  (e.series_id, e.season, e.number) AND d.until_date > ?1
         )
         ORDER BY f.name COLLATE NOCASE, f.id LIMIT ?2",
    )?;
    let results = stmt
        .query_map(params![today, limit, time_budget, include_new], |row| {
            Ok(NextEpisode {
                episode: read_episode(row)?,
                series_name: row.get(6)?,
                deferred_until: None,
                position_minutes: row.get("position_minutes")?,
                remaining_minutes: row.get("remaining_minutes")?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(results)
}

fn read_viewing_plans(
    conn: &Connection,
    choices: &[NextEpisode],
    today: &str,
    minutes: u32,
) -> Result<Vec<ViewingPlan>> {
    let mut statement = conn.prepare(
        "SELECT e.series_id, e.season, e.number, e.name, e.overview, e.air_date,
                EXISTS(SELECT 1 FROM episode_deferrals d
                    WHERE (d.series_id, d.season, d.number) = (e.series_id, e.season, e.number)
                      AND d.until_date > ?4),
                e.runtime_minutes, e.remaining_minutes,
                COALESCE(e.air_date < ?4 OR (e.air_date = ?4 AND e.position_minutes > 0), 0) AS available
         FROM pending_episodes e
         WHERE e.series_id = ?1 AND (e.season, e.number) > (?2, ?3)
         ORDER BY e.season, e.number",
    )?;
    let mut plans = Vec::new();
    for choice in choices {
        let first = &choice.episode;
        let Some(mut total_minutes) = choice.remaining_minutes else {
            continue;
        };
        let mut episodes = vec![first.clone()];
        let mut rows =
            statement.query(params![first.series_id, first.season, first.number, today])?;
        while let Some(row) = rows.next()? {
            let episode = read_episode(row)?;
            let Some(runtime) = row.get::<_, Option<u32>>("remaining_minutes")? else {
                break;
            };
            if total_minutes + runtime > minutes
                || !row.get::<_, bool>("available")?
                || row.get::<_, bool>(6)?
            {
                break;
            }
            total_minutes += runtime;
            episodes.push(episode);
        }
        if episodes.len() > 1 {
            plans.push(ViewingPlan {
                series_name: choice.series_name.clone(),
                episodes,
                total_minutes,
            });
        }
    }
    Ok(plans)
}

fn write_paused(conn: &Connection, id: u32, paused: bool) -> Result<()> {
    let updated = conn.execute(
        "UPDATE following SET paused = ? WHERE id = ? AND archived = 0",
        params![paused, id],
    )?;
    if updated == 0 {
        return Err(CoreError::InvalidItem);
    }
    Ok(())
}

fn write_archived(conn: &Connection, id: u32, archived: bool) -> Result<()> {
    let updated = conn.execute(
        "UPDATE following SET archived = ?1, paused = 0 WHERE id = ?2
         AND (?1 = 0 OR archived = 1 OR (
            EXISTS(SELECT 1 FROM episodes WHERE series_id = ?2)
            AND NOT EXISTS(
                SELECT 1 FROM pending_episodes e WHERE e.series_id = ?2
            )
         ))",
        params![archived, id],
    )?;
    match (updated, archived) {
        (0, true) => Err(CoreError::IncompleteSeries),
        (0, false) => Err(CoreError::InvalidItem),
        _ => Ok(()),
    }
}

fn read_premiere_policy(row: &Row<'_>, index: usize) -> rusqlite::Result<PremierePolicy> {
    match row.get::<_, u8>(index)? {
        0 => Ok(PremierePolicy::EveryEpisode),
        1 => Ok(PremierePolicy::SeasonPremiere),
        2 => Ok(PremierePolicy::Muted),
        value => Err(rusqlite::Error::IntegralValueOutOfRange(
            index,
            i64::from(value),
        )),
    }
}

fn write_premiere_policy(conn: &Connection, id: u32, policy: PremierePolicy) -> Result<()> {
    let changed = conn.execute(
        "UPDATE following SET premiere_policy = ? WHERE id = ?",
        params![policy as u8, id],
    )?;
    if changed == 0 {
        return Err(CoreError::InvalidItem);
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PremiereSelection {
    Calendar,
    DailyNotification,
    WeeklyDigest,
}

fn read_premieres(
    conn: &Connection,
    start: &str,
    end: &str,
    selection: PremiereSelection,
    hide_paused: bool,
) -> Result<Vec<Premiere>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT e.series_id, e.season, e.number, e.name, e.overview, e.air_date, f.name,
                w.series_id IS NOT NULL, e.runtime_minutes, b.minutes, MAX(1, e.runtime_minutes - b.minutes)
         FROM episodes e JOIN following f ON f.id = e.series_id {WATCHED_JOIN}
         LEFT JOIN bookmarks b ON (b.series_id, b.season, b.number) = (e.series_id, e.season, e.number)
         LEFT JOIN notified n ON n.series_id = e.series_id AND n.season = e.season
             AND n.number = e.number AND n.air_date = e.air_date
         WHERE e.air_date BETWEEN ?1 AND ?2
           AND (b.minutes IS NULL OR b.minutes > 0)
           AND (NOT ?3 OR f.paused = 0)
           AND (NOT ?4 OR f.archived = 0)
           AND (NOT ?5 OR n.series_id IS NULL)
           AND (NOT ?6 OR (
               w.series_id IS NULL
               AND (f.premiere_policy = 0 OR (f.premiere_policy = 1 AND e.season > 0 AND e.number = 1))
           ))
         ORDER BY e.air_date, f.name COLLATE NOCASE, e.series_id, e.season, e.number"
    ))?;
    let results = stmt
        .query_map(
            params![
                start,
                end,
                hide_paused,
                selection != PremiereSelection::Calendar,
                selection == PremiereSelection::DailyNotification,
                selection != PremiereSelection::Calendar,
            ],
            |row| {
                Ok(Premiere {
                    episode: read_episode(row)?,
                    series_name: row.get(6)?,
                    watched: row.get(7)?,
                    position_minutes: row.get(9)?,
                    remaining_minutes: row.get(10)?,
                })
            },
        )?
        .collect::<rusqlite::Result<_>>()?;
    Ok(results)
}

fn replace_catalog(tx: &Transaction<'_>, catalog: &Catalog, today: Option<&str>) -> Result<()> {
    let series = &catalog.series;
    let poster = series.poster_url.as_deref().and_then(clean_poster_url);
    let poster = poster
        .as_deref()
        .or_else(|| today.filter(|_| is_tvmaze(series.id)).map(|_| ""));
    tx.execute(
        "INSERT INTO following(id, name, overview, first_air_date, last_refresh, poster_url, archived, catalog_status, genres)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?) ON CONFLICT(id) DO UPDATE SET name=excluded.name,
         overview=excluded.overview, first_air_date=excluded.first_air_date,
         last_refresh=excluded.last_refresh, poster_url=excluded.poster_url,
         catalog_status=excluded.catalog_status, genres=excluded.genres",
        params![series.id, series.name, series.overview, series.first_air_date, today, poster, catalog.archived,
                series.status as u8, genre_json(series)?],
    )?;
    tx.execute("DELETE FROM episodes WHERE series_id = ?", [series.id])?;
    tx.execute("DELETE FROM planned_series WHERE id = ?", [series.id])?;
    insert_episodes(tx, catalog)
}

fn merge_catalog(tx: &Transaction<'_>, catalog: &Catalog) -> Result<()> {
    let series = &catalog.series;
    let poster = series.poster_url.as_deref().and_then(clean_poster_url);
    tx.execute(
        "INSERT INTO following(id, name, overview, first_air_date, poster_url, archived, catalog_status, genres)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?) ON CONFLICT(id) DO UPDATE
         SET poster_url=COALESCE(NULLIF(following.poster_url, ''), excluded.poster_url),
             catalog_status=COALESCE(NULLIF(following.catalog_status, 0), excluded.catalog_status),
             genres=COALESCE(NULLIF(following.genres, '[]'), excluded.genres)",
        params![
            series.id,
            series.name,
            series.overview,
            series.first_air_date,
            poster,
            catalog.archived,
            series.status as u8,
            genre_json(series)?,
        ],
    )?;
    tx.execute("DELETE FROM planned_series WHERE id = ?", [series.id])?;
    insert_episodes(tx, catalog)
}

fn genre_json(series: &Series) -> Result<String> {
    serde_json::to_string(&series.genres).map_err(|_| CoreError::Database)
}

fn insert_episodes(tx: &Transaction<'_>, catalog: &Catalog) -> Result<()> {
    let mut stmt = tx.prepare_cached(
        "INSERT INTO episodes(series_id, season, number, name, overview, air_date, runtime_minutes)
         VALUES (?, ?, ?, ?, ?, ?, ?) ON CONFLICT(series_id, season, number) DO UPDATE SET
         runtime_minutes = COALESCE(episodes.runtime_minutes, excluded.runtime_minutes)
         WHERE episodes.runtime_minutes IS NULL AND excluded.runtime_minutes IS NOT NULL",
    )?;
    for episode in &catalog.episodes {
        stmt.execute(params![
            episode.series_id,
            episode.season,
            episode.number,
            episode.name,
            episode.overview,
            episode.air_date,
            episode.runtime_minutes,
        ])?;
    }
    Ok(())
}

fn decode_backup(data: &[u8]) -> Result<Backup> {
    if data.len() > MAX_BACKUP_BYTES {
        return Err(CoreError::FileTooLarge);
    }
    let header: BackupHeader =
        serde_json::from_slice(data).map_err(|_| CoreError::InvalidBackup)?;
    if header.schema_version != SCHEMA_VERSION {
        return Err(CoreError::BackupVersion);
    }
    let mut backup: Backup = serde_json::from_slice(data).map_err(|_| CoreError::InvalidBackup)?;
    backup.settings = validated_settings(backup.settings).map_err(|_| CoreError::InvalidBackup)?;
    let mut seen = HashSet::new();
    for catalog in &backup.following {
        if !seen.insert(catalog.series.id) || catalog.validate().is_err() {
            return Err(CoreError::InvalidBackup);
        }
    }
    if backup
        .watched
        .iter()
        .any(|key| key.number == 0 || !seen.contains(&key.series_id))
    {
        return Err(CoreError::InvalidBackup);
    }
    let mut preference_ids = HashSet::new();
    if backup.premiere_preferences.iter().any(|preference| {
        !seen.contains(&preference.series_id) || !preference_ids.insert(preference.series_id)
    }) {
        return Err(CoreError::InvalidBackup);
    }
    let mut paused_ids = HashSet::new();
    let eligible_ids: HashSet<_> = backup
        .following
        .iter()
        .filter(|catalog| !catalog.archived)
        .map(|catalog| catalog.series.id)
        .collect();
    if backup
        .paused_series
        .iter()
        .any(|id| !eligible_ids.contains(id) || !paused_ids.insert(id))
    {
        return Err(CoreError::InvalidBackup);
    }
    let mut pinned_ids = HashSet::new();
    if backup
        .pinned_series
        .iter()
        .any(|id| !seen.contains(id) || !pinned_ids.insert(id))
    {
        return Err(CoreError::InvalidBackup);
    }
    let mut planned_ids = HashSet::new();
    for series in &backup.planned {
        if !is_tvmaze(series.id)
            || series.validate().is_err()
            || seen.contains(&series.id)
            || !planned_ids.insert(series.id)
        {
            return Err(CoreError::InvalidBackup);
        }
    }
    planning::validate_deferrals(&backup.episode_deferrals, &seen)?;
    crate::ratings::validate(&backup.ratings, &seen)?;
    labels::validate_backup(&mut backup.labels, &seen)?;
    saved_views::validate(&backup.saved_views, &backup.labels)?;
    personal::validate(&backup.notes, &backup.rewatches, &seen)?;
    let watched: HashSet<_> = backup.watched.iter().collect();
    let mut marked = HashSet::new();
    let mut archived = HashSet::new();
    if backup.bookmarks.iter().any(|entry| {
        entry.key.number == 0
            || entry.minutes >= 1440
            || !seen.contains(&entry.key.series_id)
            || watched.contains(&entry.key)
            || !marked.insert(&entry.key)
    }) || backup
        .archive_seasons
        .iter()
        .any(|(id, _)| !seen.contains(id) || eligible_ids.contains(id) || !archived.insert(id))
    {
        return Err(CoreError::InvalidBackup);
    }
    let mut dated = HashSet::new();
    if backup.watched_dates.iter().any(|entry| {
        parse_date(&entry.date).is_err()
            || !watched.contains(&entry.key)
            || !dated.insert(&entry.key)
    }) {
        return Err(CoreError::InvalidBackup);
    }
    Ok(backup)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Language, ThemeMode, ThemeSettings};

    const TODAY: &str = "2026-11-21";
    const KEY: EpisodeKey = EpisodeKey {
        series_id: 1,
        season: 1,
        number: 1,
    };

    fn catalog(id: u32) -> Catalog {
        Catalog {
            series: Series {
                id,
                name: format!("Series {id}"),
                overview: String::new(),
                first_air_date: None,
                catalog_url: catalog_url(id),
                poster_url: None,
                status: SeriesStatus::Unknown,
                genres: Vec::new(),
            },
            episodes: vec![Episode {
                series_id: id,
                season: 1,
                number: 1,
                name: "Pilot".into(),
                overview: String::new(),
                air_date: Some(TODAY.into()),
                runtime_minutes: None,
            }],
            archived: false,
        }
    }

    #[test]
    fn positions_skips_planning_and_undo_survive_refresh_and_restore() -> Result<()> {
        let tracker = crate::Tracker::open(":memory:".into())?;
        let store = &tracker.store;
        let mut show = catalog(1);
        show.episodes[0].air_date = Some("2026-11-18".into());
        show.episodes[0].runtime_minutes = Some(45);
        for number in 2..=3 {
            show.episodes.push(Episode {
                number,
                ..show.episodes[0].clone()
            });
        }
        let second = EpisodeKey { number: 2, ..KEY };
        store.save_catalog(&show, TODAY, true)?;
        assert!(tracker.set_episode_position(KEY, 45).is_err());
        tracker.set_episode_position(KEY, 23)?;
        tracker.set_skipped(second.clone(), true)?;
        store.save_catalog(&show, TODAY, false)?;
        assert!(store.episodes_within(TODAY, 21)?.is_empty());
        assert_eq!(
            store.continue_watching(TODAY, 1)?[0].remaining_minutes,
            Some(22)
        );
        let options = store.viewing_options(TODAY, 67)?;
        assert_eq!(options.plans[0].total_minutes, 67);
        assert_eq!(options.plans[0].episodes[1].number, 3);
        assert_eq!(store.new_episodes(TODAY, true)?.len(), 2);
        assert_eq!(store.year_review(2026)?.total, 0);
        let backup = store.export_backup()?;
        store.import_backup(&backup, false)?;
        let undo = store
            .change_watched(1, None, true, Some(TODAY))?
            .ok_or(CoreError::InvalidItem)?;
        assert!(store
            .episodes(1)?
            .iter()
            .all(|e| e.watched && !e.skipped && e.position_minutes.is_none()));
        store.undo_bulk_watch(&undo)?;
        assert_eq!(store.export_backup()?, backup);
        tracker.set_skipped(second, false)?;
        tracker.set_episode_position(KEY, 0)?;
        assert!(store.continue_watching(TODAY, 1)?.is_empty());
        store.set_watched(&KEY, true, Some(TODAY))?;
        store.import_backup(&backup, true)?;
        assert_eq!(store.continue_watching(TODAY, 1)?[0].episode.number, 3);
        assert_eq!(store.episodes(1)?[0].position_minutes, None);
        Ok(())
    }

    #[test]
    fn a_started_premiere_can_be_finished_today_and_undo_restores_its_position() -> Result<()> {
        let store = Store::open(":memory:".into())?;
        let mut show = catalog(1);
        show.episodes[0].runtime_minutes = Some(45);
        store.save_catalog(&show, TODAY, true)?;
        assert!(store.episodes_within(TODAY, 45)?.is_empty());
        store.set_bookmark(&KEY, Some(23))?;
        let dashboard = store.dashboard(TODAY, TODAY)?;
        assert_eq!(dashboard.today.premieres[0].remaining_minutes, Some(22));
        assert_eq!(store.episodes_within(TODAY, 22)?.len(), 1);
        let undo = store
            .watch_with_undo(&KEY, TODAY)?
            .ok_or(CoreError::InvalidItem)?;
        assert_eq!(store.year_review(2026)?.minutes, 45);
        store.undo_bulk_watch(&undo)?;
        assert_eq!(store.episodes(1)?[0].position_minutes, Some(23));
        Ok(())
    }

    #[test]
    fn skipped_specials_are_complete_but_never_count_as_watched() -> Result<()> {
        let store = Store::open(":memory:".into())?;
        let mut show = catalog(1);
        show.episodes.push(Episode {
            season: 0,
            ..show.episodes[0].clone()
        });
        store.save_catalog(&show, TODAY, true)?;
        store.set_bookmark(&EpisodeKey { season: 0, ..KEY }, Some(0))?;
        store.set_watched(&KEY, true, Some(TODAY))?;
        assert!(store.premieres(TODAY, TODAY, true)?.is_empty());
        store.set_archived(1, true)?;
        let entry = &store.dashboard(TODAY, TODAY)?.following[0];
        assert_eq!((entry.skipped_count, entry.watched_count), (1, 1));
        assert_eq!(store.year_review(2026)?.unknown, 1);
        Ok(())
    }

    #[test]
    fn archived_return_is_announced_once_per_new_season_and_respects_mute() -> Result<()> {
        let store = Store::open(":memory:".into())?;
        let mut show = catalog(1);
        store.save_catalog(&show, TODAY, true)?;
        store.set_watched(&KEY, true, None)?;
        store.set_archived(1, true)?;
        assert!(store.pending_season_returns()?.is_empty());
        show.episodes.push(Episode {
            season: 2,
            air_date: None,
            ..show.episodes[0].clone()
        });
        store.save_catalog(&show, TODAY, false)?;
        store.import_backup(&store.export_backup()?, false)?;
        store.set_premiere_policy(1, PremierePolicy::Muted)?;
        assert!(store.pending_season_returns()?.is_empty());
        assert_eq!(store.dashboard(TODAY, TODAY)?.season_returns.len(), 1);
        store.set_premiere_policy(1, PremierePolicy::SeasonPremiere)?;
        assert_eq!(store.pending_season_returns()?[0].key.season, 2);
        store.acknowledge_season_return(1, 2)?;
        store.save_catalog(&show, TODAY, false)?;
        assert!(store.pending_season_returns()?.is_empty());
        show.episodes.push(Episode {
            season: 3,
            ..show.episodes[0].clone()
        });
        store.save_catalog(&show, TODAY, false)?;
        assert_eq!(store.pending_season_returns()?[0].key.season, 3);
        assert!(store.premieres(TODAY, TODAY, true)?.is_empty());
        store.set_archived(1, false)?;
        assert!(store.dashboard(TODAY, TODAY)?.season_returns.is_empty());
        Ok(())
    }

    #[test]
    fn year_review_counts_leap_day_rewatches_and_only_dated_viewings() -> Result<()> {
        let store = Store::open(":memory:".into())?;
        let mut show = catalog(1);
        show.series.genres = vec!["Drama".into(), "Fantasy".into()];
        show.episodes[0].runtime_minutes = Some(42);
        store.save_catalog(&show, TODAY, true)?;
        store.set_watched(&KEY, true, Some("2024-02-28"))?;
        for day in ["2024-02-29", "2024-02-29", "2024-03-01", "2025-01-01"] {
            store.record_rewatch(&KEY, day)?;
        }
        store.save_catalog(&catalog(2), TODAY, true)?;
        store.set_watched(
            &EpisodeKey {
                series_id: 2,
                ..KEY
            },
            true,
            None,
        )?;
        let review = store.year_review(2024)?;
        assert_eq!(review.daily_counts.len(), 366);
        assert_eq!(review.daily_counts[59], 2);
        assert_eq!(
            (review.longest_streak, review.total, review.minutes),
            (3, 4, 168)
        );
        assert_eq!(review.series[0].count, 4);
        assert_eq!(review.genres[0].name, "Drama");
        assert_eq!(review.genres[1].count, 4);
        assert_eq!(store.year_review(2025)?.total, 1);
        assert_eq!(store.year_review(2023)?.longest_streak, 0);
        assert!(store.year_review(0).is_err());
        Ok(())
    }

    #[test]
    fn time_budget_uses_the_next_released_episode_with_a_known_duration() -> Result<()> {
        let store = Store::open(":memory:".into())?;
        let mut long = catalog(1);
        long.episodes[0].air_date = Some("2026-11-18".into());
        long.episodes[0].runtime_minutes = Some(60);
        long.episodes.push(Episode {
            number: 2,
            runtime_minutes: Some(20),
            ..long.episodes[0].clone()
        });
        let mut short = catalog(2);
        short.episodes[0].air_date = Some("2026-11-19".into());
        short.episodes[0].runtime_minutes = Some(45);
        let mut unknown = catalog(3);
        unknown.episodes[0].air_date = Some("2026-11-19".into());
        for show in [&long, &short, &unknown] {
            store.save_catalog(show, TODAY, true)?;
        }
        let choices = store.episodes_within(TODAY, 45)?;
        assert_eq!(choices.len(), 1);
        assert_eq!(choices[0].episode.series_id, 2);
        store.set_watched(&KEY, true, Some(TODAY))?;
        let deferred = EpisodeKey {
            series_id: 2,
            ..KEY
        };
        store.set_deferral(&deferred, Some("2026-11-22"), TODAY)?;
        let choices = store.episodes_within(TODAY, 45)?;
        assert_eq!(choices.len(), 1);
        assert_eq!(choices[0].episode.number, 2);
        Ok(())
    }

    #[test]
    fn viewing_plans_keep_episode_order_and_stop_at_unavailable_episodes() -> Result<()> {
        let store = Store::open(":memory:".into())?;
        let mut show = catalog(1);
        show.episodes[0].air_date = Some("2026-11-18".into());
        show.episodes[0].runtime_minutes = Some(42);
        for (number, runtime_minutes) in [(2, Some(42)), (3, None), (4, Some(6))] {
            show.episodes.push(Episode {
                number,
                runtime_minutes,
                ..show.episodes[0].clone()
            });
        }
        store.save_catalog(&show, TODAY, true)?;
        assert!(store.viewing_options(TODAY, 83)?.plans.is_empty());
        let plan = &store.viewing_options(TODAY, 90)?.plans[0];
        assert_eq!(plan.total_minutes, 84);
        assert_eq!(
            plan.episodes.iter().map(|ep| ep.number).collect::<Vec<_>>(),
            [1, 2]
        );
        store.set_deferral(&EpisodeKey { number: 2, ..KEY }, Some("2026-11-22"), TODAY)?;
        assert!(store.viewing_options(TODAY, 90)?.plans.is_empty());
        Ok(())
    }

    #[test]
    fn weekly_digest_respects_notification_policies_and_ignores_daily_delivery() -> Result<()> {
        let tracker = crate::Tracker::open(":memory:".into())?;
        let store = &tracker.store;
        let mut show = catalog(1);
        show.episodes[0].air_date = Some(TODAY.into());
        for (number, date) in [(2, "2026-11-27"), (3, "2026-11-28")] {
            show.episodes.push(Episode {
                number,
                air_date: Some(date.into()),
                ..show.episodes[0].clone()
            });
        }
        store.save_catalog(&show, TODAY, true)?;
        store.mark_notified(&KEY, TODAY)?;
        assert_eq!(tracker.weekly_premieres(TODAY.into())?.len(), 2);
        store.set_premiere_policy(1, PremierePolicy::SeasonPremiere)?;
        assert_eq!(tracker.weekly_premieres(TODAY.into())?.len(), 1);
        store.set_paused(1, true)?;
        assert!(tracker.weekly_premieres(TODAY.into())?.is_empty());
        Ok(())
    }

    #[test]
    fn local_search_can_find_plans_and_notes_without_leaking_unwatched_details() -> Result<()> {
        let store = Store::open(":memory:".into())?;
        let mut show = catalog(1);
        show.episodes[0].name = "Cliffhanger".into();
        store.save_catalog(&show, TODAY, true)?;
        store.set_note(&PersonalNote {
            series_id: 1,
            episode: Some(KEY),
            text: "Česká poznámka".into(),
        })?;
        let planned = catalog(ID_NAMESPACE + 2).series;
        store.save_for_later(&planned)?;
        assert!(store.search_library(&planned.name, true)?[0].planned);
        assert!(store.search_library("cliffhanger", true)?.is_empty());
        assert!(store.search_library("ČESKÁ", true)?.is_empty());
        let code = store.search_library("S01E01", true)?;
        assert_eq!(code[0].episode, Some(KEY));
        assert!(code[0].episode_name.is_none() && code[0].note.is_none());
        assert_eq!(
            store.search_library("česká", false)?[0].note.as_deref(),
            Some("Česká poznámka")
        );
        store.set_watched(&KEY, true, Some(TODAY))?;
        store.set_archived(1, true)?;
        assert!(store.search_library("Cliffhanger", true)?[0].archived);
        Ok(())
    }

    #[test]
    fn catalog_filters_and_period_counts_survive_a_backup() -> Result<()> {
        use crate::{filter_following_catalog, HistoryPeriod};

        let tracker = crate::Tracker::open(":memory:".into())?;
        let mut show = catalog(1);
        show.series.status = SeriesStatus::Ended;
        show.series.genres = vec!["Science-Fiction".into()];
        show.episodes[0].runtime_minutes = Some(45);
        show.episodes.push(Episode {
            number: 2,
            runtime_minutes: None,
            ..show.episodes[0].clone()
        });
        tracker.store.save_catalog(&show, TODAY, true)?;
        tracker.store.save_catalog(&catalog(2), TODAY, true)?;
        tracker.store.set_watched(&KEY, true, Some("2026-10-31"))?;
        tracker.store.record_rewatch(&KEY, "2026-11-02")?;
        tracker
            .store
            .set_watched(&EpisodeKey { number: 2, ..KEY }, true, Some(TODAY))?;
        let options = ViewOptions::Following {
            query: String::new(),
            filter: crate::FollowingFilter::All,
            status: Some(SeriesStatus::Ended),
            genre: Some("Science-Fiction".into()),
        };
        tracker
            .store
            .save_view("Ended science fiction", None, &options)?;
        let backup = tracker.store.export_backup()?;
        let restored = crate::Tracker::open(":memory:".into())?;
        restored.store.import_backup(&backup, false)?;
        let dashboard = restored.store.dashboard(TODAY, TODAY)?;
        assert_eq!(dashboard.saved_views[0].options, options);
        assert_eq!(
            filter_following_catalog(
                dashboard.following,
                String::new(),
                crate::FollowingFilter::All,
                None,
                Some(SeriesStatus::Ended),
                Some("Science-Fiction".into()),
            )
            .len(),
            1
        );
        let month = restored.history_for_period(TODAY.into(), HistoryPeriod::Month)?;
        assert_eq!((month.first_viewings, month.repeat_viewings), (1, 1));
        assert_eq!((month.known_minutes, month.unknown_durations), (45, 1));
        let custom = restored.history_for_period(
            TODAY.into(),
            HistoryPeriod::Custom {
                start: "2026-10-31".into(),
                end: "2026-11-02".into(),
            },
        )?;
        assert_eq!(
            (
                custom.first_viewings,
                custom.repeat_viewings,
                custom.known_minutes
            ),
            (1, 1, 90)
        );
        assert_eq!(
            restored.history_for_period(
                TODAY.into(),
                HistoryPeriod::Custom {
                    start: "2026-11-19".into(),
                    end: "2026-11-22".into(),
                }
            ),
            Err(CoreError::InvalidDate)
        );
        Ok(())
    }

    #[test]
    fn today_groups_active_premieres_and_episodes_that_return_on_the_selected_date() -> Result<()> {
        let store = Store::open(":memory:".into())?;
        let mut show = catalog(1);
        show.episodes[0].air_date = Some("2026-11-18".into());
        show.episodes.push(Episode {
            number: 2,
            air_date: Some(TODAY.into()),
            ..show.episodes[0].clone()
        });
        store.save_catalog(&show, TODAY, true)?;
        store.save_catalog(&catalog(2), TODAY, true)?;
        store.set_paused(2, true)?;
        store.set_deferral(&KEY, Some(TODAY), "2026-11-20")?;
        let today = store.dashboard(TODAY, "2026-11-30")?.today;
        assert_eq!(today.date, TODAY);
        assert_eq!(today.premieres.len(), 1);
        assert_eq!(today.premieres[0].episode.number, 2);
        assert_eq!(today.returned[0].episode.number, 1);
        assert!(store
            .dashboard("2026-11-22", "2026-11-30")?
            .today
            .returned
            .is_empty());
        Ok(())
    }

    #[test]
    fn rewatches_have_independent_dates_and_merge_without_duplicates() -> Result<()> {
        let store = Store::open(":memory:".into())?;
        store.save_catalog(&catalog(1), TODAY, true)?;
        assert!(store.record_rewatch(&KEY, TODAY).is_err());
        let original = "2026-11-18";
        store.set_watched(&KEY, true, Some(original))?;
        let first = store.record_rewatch(&KEY, TODAY)?;
        let second = store.record_rewatch(&KEY, TODAY)?;
        assert_ne!(first, second);
        store.update_rewatch(&first, Some("2026-11-20"))?;
        let history = store.watch_history(None, TODAY, false)?;
        assert_eq!(history.len(), 3);
        assert_eq!(history[0].rewatch_id.as_deref(), Some(second.as_str()));
        assert_eq!(history[2].watched_on.as_deref(), Some(original));
        assert!(history[2].rewatch_id.is_none());
        let target = Store::open(":memory:".into())?;
        let backup = store.export_backup()?;
        target.import_backup(&backup, false)?;
        target.import_backup(&backup, true)?;
        assert_eq!(target.watch_history(None, TODAY, false)?, history);
        target.remove_rewatch(&second)?;
        assert_eq!(target.watch_history(None, TODAY, false)?.len(), 2);
        assert_eq!(
            target.dashboard(TODAY, TODAY)?.following[0].watched_count,
            1
        );
        Ok(())
    }

    #[test]
    fn notes_survive_refresh_and_backup_merge_preserves_local_text() -> Result<()> {
        let source = Store::open(":memory:".into())?;
        let mut show = catalog(1);
        source.save_catalog(&show, TODAY, true)?;
        let series_note = PersonalNote {
            series_id: 1,
            episode: None,
            text: "Come back later".into(),
        };
        let episode_note = PersonalNote {
            series_id: 1,
            episode: Some(KEY),
            text: "At 12:00\nLook again".into(),
        };
        source.set_note(&series_note)?;
        source.set_note(&episode_note)?;
        show.episodes.clear();
        source.save_catalog(&show, TODAY, false)?;
        let backup = source.export_backup()?;
        let target = Store::open(":memory:".into())?;
        target.import_backup(&backup, false)?;
        assert_eq!(
            target.series_notes(1)?,
            vec![series_note.clone(), episode_note]
        );
        let local = PersonalNote {
            text: "Local update".into(),
            ..series_note
        };
        target.set_note(&local)?;
        target.import_backup(&backup, true)?;
        assert_eq!(target.series_notes(1)?[0], local);
        target.set_note(&PersonalNote {
            text: " ".into(),
            ..local
        })?;
        assert_eq!(target.series_notes(1)?.len(), 1);
        Ok(())
    }

    #[test]
    fn saved_views_resolve_label_names_after_restoring_into_a_different_library() -> Result<()> {
        let source = Store::open(":memory:".into())?;
        source.create_label("Monday")?;
        let original = source.dashboard(TODAY, TODAY)?.labels[0].id;
        let queue = ViewOptions::Queue {
            newest_first: false,
            pinned_only: true,
            deferred: false,
        };
        source.save_view("Next", Some(original), &queue)?;
        assert_eq!(
            source.save_view(" next ", None, &queue),
            Err(CoreError::DuplicateSavedView)
        );
        source.rename_label(original, "Evening")?;
        let target = Store::open(":memory:".into())?;
        target.create_label("Existing")?;
        let backup = source.export_backup()?;
        target.import_backup(&backup, true)?;
        let snapshot = target.dashboard(TODAY, TODAY)?;
        let label = snapshot
            .labels
            .iter()
            .find(|label| label.name == "Evening")
            .ok_or(CoreError::InvalidItem)?;
        assert_ne!(label.id, original);
        assert_eq!(snapshot.saved_views[0].label_id, Some(label.id));
        assert_eq!(snapshot.saved_views[0].options, queue);
        target.delete_label(label.id)?;
        assert_eq!(
            target.dashboard(TODAY, TODAY)?.saved_views[0].label_id,
            None
        );
        target.remove_view(snapshot.saved_views[0].id)?;
        assert!(target.dashboard(TODAY, TODAY)?.saved_views.is_empty());
        Ok(())
    }

    #[test]
    fn deferral_blocks_the_queue_without_skipping_episodes_and_survives_backup() -> Result<()> {
        let store = Store::open(":memory:".into())?;
        let mut show = catalog(1);
        show.episodes[0].air_date = Some("2026-11-18".into());
        for number in [2, 3] {
            show.episodes.push(Episode {
                number,
                ..show.episodes[0].clone()
            });
        }
        let next = EpisodeKey { number: 2, ..KEY };
        let until = "2026-11-28";
        store.save_catalog(&show, TODAY, true)?;
        store.set_watched(&KEY, true, Some(TODAY))?;
        assert_eq!(planning::next_weekend(TODAY)?, until);
        assert!(store.set_deferral(&next, Some(TODAY), TODAY).is_err());
        store.set_deferral(&next, Some(until), TODAY)?;
        store.save_catalog(&show, TODAY, false)?;
        assert!(store.continue_watching(TODAY, 4)?.is_empty());
        assert_eq!(store.new_episodes(TODAY, true)?[0].episode.number, 3);
        assert_eq!(
            store.queue(TODAY, true, false, None, true)?[0]
                .deferred_until
                .as_deref(),
            Some(until)
        );

        let restored = Store::open(":memory:".into())?;
        restored.import_backup(&store.export_backup()?, false)?;
        assert_eq!(
            restored.queue(TODAY, false, false, None, true)?[0]
                .episode
                .number,
            2
        );
        assert_eq!(restored.continue_watching(until, 4)?[0].episode.number, 2);
        restored.set_deferral(&next, None, TODAY)?;
        assert_eq!(restored.continue_watching(TODAY, 4)?[0].episode.number, 2);
        assert!(restored.queue(TODAY, false, false, None, true)?.is_empty());
        Ok(())
    }

    #[test]
    fn premiere_changes_track_moves_missing_dates_and_returning_dates_once() -> Result<()> {
        let store = Store::open(":memory:".into())?;
        let mut show = catalog(1);
        store.save_catalog(&show, TODAY, true)?;
        assert!(store.pending_premiere_changes(TODAY)?.is_empty());
        show.episodes[0].air_date = Some("2026-11-29".into());
        store.save_catalog(&show, TODAY, false)?;
        let change = &store.pending_premiere_changes(TODAY)?[0];
        assert_eq!(change.old_date.as_deref(), Some(TODAY));
        assert_eq!(change.new_date.as_deref(), Some("2026-11-29"));
        store.mark_premiere_change_notified(change.id)?;
        store.save_catalog(&show, TODAY, false)?;
        assert!(store.pending_premiere_changes(TODAY)?.is_empty());
        assert_eq!(store.dashboard(TODAY, TODAY)?.premiere_changes.len(), 1);

        let episode = show.episodes.remove(0);
        store.save_catalog(&show, TODAY, false)?;
        assert_eq!(store.pending_premiere_changes(TODAY)?[0].new_date, None);
        store.save_catalog(&show, TODAY, false)?;
        assert_eq!(store.pending_premiere_changes(TODAY)?.len(), 1);
        show.episodes.push(episode);
        store.save_catalog(&show, TODAY, false)?;
        let restored = &store.pending_premiere_changes(TODAY)?[0];
        assert_eq!(restored.old_date, None);
        assert_eq!(restored.new_date.as_deref(), Some("2026-11-29"));
        store.set_paused(1, true)?;
        assert!(store.pending_premiere_changes(TODAY)?.is_empty());
        assert!(store
            .dashboard_with_calendar(TODAY, TODAY, true)?
            .premiere_changes
            .is_empty());
        assert!(store
            .dashboard("2026-11-28", "2026-11-28")?
            .premiere_changes
            .is_empty());
        Ok(())
    }

    #[test]
    fn bulk_library_actions_are_atomic_and_preserve_archive_requirements() -> Result<()> {
        let store = Store::open(":memory:".into())?;
        store.save_catalog(&catalog(1), TODAY, true)?;
        store.save_catalog(&catalog(2), TODAY, true)?;
        store.set_watched(&KEY, true, Some(TODAY))?;
        assert_eq!(
            store.apply_library_action(&[1, 2], LibraryAction::Archive),
            Err(CoreError::IncompleteSeries)
        );
        assert!(store
            .dashboard(TODAY, TODAY)?
            .following
            .iter()
            .all(|show| !show.archived));
        assert!(store
            .apply_library_action(&[1, 3], LibraryAction::Pause)
            .is_err());
        assert!(store
            .dashboard(TODAY, TODAY)?
            .following
            .iter()
            .all(|show| !show.paused));

        store.create_label("Together")?;
        let label_id = store.dashboard(TODAY, TODAY)?.labels[0].id;
        store.apply_library_action(&[1, 2], LibraryAction::AssignLabel { label_id })?;
        store.apply_library_action(&[1, 2], LibraryAction::Pause)?;
        store.apply_library_action(&[1], LibraryAction::Archive)?;
        let shows = store.dashboard(TODAY, TODAY)?.following;
        assert!(shows.iter().all(|show| show.label_ids == [label_id]));
        assert!(shows[0].archived && !shows[0].paused);
        assert!(shows[1].paused);
        Ok(())
    }

    #[test]
    fn backup_reminders_follow_real_changes_and_acknowledge_the_exported_revision() -> Result<()> {
        let store = Store::open(":memory:".into())?;
        assert!(!store.backup_status(TODAY)?.changed);
        let mut show = catalog(1);
        store.save_catalog(&show, TODAY, true)?;
        assert!(store.backup_status(TODAY)?.changed);
        assert!(!store.backup_status(TODAY)?.reminder_due);
        assert!(store.backup_status("2026-11-28")?.reminder_due);
        store.record_backup_reminder("2026-11-28")?;
        assert!(!store.backup_status("2026-11-29")?.reminder_due);

        let old = store.prepare_backup()?;
        store.set_watched(&KEY, true, Some(TODAY))?;
        store.record_backup_saved(old.revision, "2026-11-29")?;
        assert!(store.backup_status("2026-11-29")?.changed);
        let current = store.prepare_backup()?;
        store.record_backup_saved(current.revision, "2026-11-30")?;
        store.record_backup_saved(old.revision, "2026-12-01")?;

        show.episodes[0].name = "Updated in TVmaze".into();
        store.save_catalog(&show, "2026-12-01", false)?;
        store.set_watched(&KEY, true, Some(TODAY))?;
        let status = store.backup_status("2026-12-07")?;
        assert_eq!(status.last_saved_on.as_deref(), Some("2026-11-30"));
        assert!(!status.changed && !status.reminder_due);
        store.set_paused(1, true)?;
        assert!(store.backup_status("2026-12-07")?.changed);
        Ok(())
    }

    #[test]
    fn planned_series_keeps_out_of_following_and_is_promoted_on_follow() -> Result<()> {
        let store = Store::open(":memory:".into())?;
        let show = catalog(ID_NAMESPACE + 200);
        let id = show.series.id;
        store.save_for_later(&show.series)?;
        store.save_for_later(&show.series)?;
        let dashboard = store.dashboard(TODAY, TODAY)?;
        assert_eq!(dashboard.planned.len(), 1);
        assert!(dashboard.following.is_empty());
        assert!(dashboard.upcoming.is_empty());
        assert!(store.premieres(TODAY, TODAY, true)?.is_empty());
        assert!(store.new_episodes("2026-11-22", true)?.is_empty());

        let planned_backup = store.export_backup()?;
        let restored = Store::open(":memory:".into())?;
        restored.import_backup(&planned_backup, false)?;
        assert_eq!(restored.export_backup()?, planned_backup);
        restored.save_catalog(&show, TODAY, true)?;
        restored.save_for_later(&show.series)?;
        restored.import_backup(&planned_backup, true)?;
        let after = restored.dashboard(TODAY, TODAY)?;
        assert!(after.planned.is_empty());
        assert_eq!(after.following[0].series.id, id);
        assert_eq!(after.upcoming.len(), 1);

        store.import_backup(&restored.export_backup()?, true)?;
        assert!(store.dashboard(TODAY, TODAY)?.planned.is_empty());
        store.unfollow(id)?;
        store.save_for_later(&show.series)?;
        store.remove_planned(id)?;
        assert!(store.dashboard(TODAY, TODAY)?.planned.is_empty());
        Ok(())
    }

    #[test]
    fn caught_up_uses_aired_episodes_and_shows_the_next_known_date() -> Result<()> {
        let store = Store::open(":memory:".into())?;
        let mut show = catalog(1);
        show.episodes[0].air_date = Some("2026-11-20".into());
        for (number, date) in [(2, None), (3, Some(TODAY)), (4, Some("2027-06-01"))] {
            show.episodes.push(Episode {
                number,
                air_date: date.map(str::to_owned),
                ..show.episodes[0].clone()
            });
        }
        store.save_catalog(&show, TODAY, true)?;
        assert!(!store.dashboard(TODAY, TODAY)?.following[0].caught_up);
        store.set_watched(&KEY, true, Some(TODAY))?;
        let dashboard = store.dashboard(TODAY, TODAY)?;
        assert!(dashboard.following[0].caught_up);
        assert_eq!(dashboard.following[0].next_premiere.as_deref(), Some(TODAY));
        let next_day = store.dashboard("2026-11-22", "2026-11-22")?;
        assert!(!next_day.following[0].caught_up);
        assert_eq!(
            next_day.following[0].next_premiere.as_deref(),
            Some("2027-06-01")
        );
        store.set_paused(1, true)?;
        let dashboard = store.dashboard(TODAY, TODAY)?;
        assert!(crate::filter_following(
            dashboard.following,
            String::new(),
            crate::FollowingFilter::CaughtUp
        )
        .is_empty());
        Ok(())
    }

    #[test]
    fn version_five_upgrade_keeps_watch_history_and_pins() -> Result<()> {
        let mut conn = Connection::open_in_memory()?;
        conn.execute_batch(SCHEMA_V1)?;
        conn.execute_batch(
            "ALTER TABLE following ADD COLUMN poster_url TEXT;
             ALTER TABLE following ADD COLUMN archived INTEGER NOT NULL DEFAULT 0;
             ALTER TABLE following ADD COLUMN premiere_policy INTEGER NOT NULL DEFAULT 0;
             ALTER TABLE following ADD COLUMN paused INTEGER NOT NULL DEFAULT 0;
             ALTER TABLE following ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0;
             ALTER TABLE watched ADD COLUMN watched_on TEXT;
             INSERT INTO following(id, name, overview, pinned) VALUES (1, 'Series', '', 1);
             INSERT INTO watched(series_id, season, number, watched_on)
             VALUES (1, 1, 1, '2026-11-19'), (1, 1, 2, NULL);",
        )?;
        conn.pragma_update(None, "user_version", 5)?;
        migrate(&mut conn)?;
        let store = Store(Mutex::new(conn));
        let dashboard = store.dashboard(TODAY, TODAY)?;
        assert!(dashboard.planned.is_empty());
        assert!(dashboard.following[0].pinned);
        let history = store.watch_history(None, TODAY, false)?;
        assert_eq!(history.len(), 2);
        assert_eq!(history[0].watched_on.as_deref(), Some("2026-11-19"));
        assert_eq!(history[1].watched_on, None);
        Ok(())
    }

    #[test]
    fn bulk_undo_restores_only_changed_marks_and_their_exact_dates() -> Result<()> {
        let store = Store::open(":memory:".into())?;
        let mut show = catalog(1);
        show.episodes.push(Episode {
            number: 2,
            ..show.episodes[0].clone()
        });
        show.episodes.push(Episode {
            season: 0,
            ..show.episodes[0].clone()
        });
        store.save_catalog(&show, TODAY, true)?;
        store.set_watched(&KEY, true, Some("2026-11-18"))?;
        let special = EpisodeKey { season: 0, ..KEY };
        store.set_watched(&special, true, None)?;

        let original = store.export_backup()?;
        let second = EpisodeKey { number: 2, ..KEY };
        let through = store
            .change_watched_through(&second, Some(TODAY))?
            .ok_or(CoreError::UndoUnavailable)?;
        assert!(store
            .change_watched_through(&second, Some(TODAY))?
            .is_none());
        assert_eq!(through.episodes.len(), 1);
        store.undo_bulk_watch(&through)?;
        assert_eq!(store.export_backup()?, original);
        assert_eq!(
            store.undo_bulk_watch(&through),
            Err(CoreError::UndoUnavailable)
        );

        let clear = store
            .change_watched(1, None, false, None)?
            .ok_or(CoreError::UndoUnavailable)?;
        assert_eq!(clear.episodes.len(), 2);
        assert!(store.watch_history(None, TODAY, false)?.is_empty());
        store.undo_bulk_watch(&clear)?;
        assert_eq!(store.export_backup()?, original);

        let mark_season = store
            .change_watched(1, Some(1), true, Some(TODAY))?
            .ok_or(CoreError::UndoUnavailable)?;
        store.update_watch_date(&second, Some("2026-11-19"))?;
        assert_eq!(
            store.undo_bulk_watch(&mark_season),
            Err(CoreError::UndoUnavailable)
        );
        assert!(store
            .watch_history(None, TODAY, false)?
            .iter()
            .any(|entry| {
                entry.key == second && entry.watched_on.as_deref() == Some("2026-11-19")
            }));

        let clear = store
            .change_watched(1, Some(1), false, None)?
            .ok_or(CoreError::UndoUnavailable)?;
        store.unfollow(1)?;
        store.save_catalog(&show, TODAY, true)?;
        assert_eq!(
            store.undo_bulk_watch(&clear),
            Err(CoreError::UndoUnavailable)
        );
        Ok(())
    }

    #[test]
    fn labels_filter_following_and_queue_and_round_trip_through_backup() -> Result<()> {
        let store = Store::open(":memory:".into())?;
        store.save_catalog(&catalog(1), TODAY, true)?;
        store.save_catalog(&catalog(2), TODAY, true)?;
        store.create_label(" Weekend ")?;
        store.create_label("Together")?;
        assert_eq!(
            store.create_label("WEEKEND"),
            Err(CoreError::DuplicateLabel)
        );
        assert_eq!(store.create_label(" "), Err(CoreError::InvalidLabel));
        let labels = store.dashboard(TODAY, TODAY)?.labels;
        let together = labels[0].id;
        let weekend = labels[1].id;
        assert_eq!(labels[1].name, "Weekend");
        store.set_series_label(1, weekend, true)?;
        store.set_series_label(1, together, true)?;
        store.set_series_label(2, together, true)?;
        store.set_pinned(2, true)?;
        let dashboard = store.dashboard(TODAY, TODAY)?;
        let filtered = crate::filter_following_with_label(
            dashboard.following,
            "series".into(),
            crate::FollowingFilter::Active,
            Some(weekend),
        );
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].label_ids, vec![together, weekend]);
        let queue = store.new_episodes_with_label("2026-11-22", true, true, Some(together))?;
        assert_eq!(queue.len(), 1);
        assert_eq!(queue[0].episode.series_id, 2);
        assert!(store
            .new_episodes_with_label("2026-11-22", true, true, Some(weekend))?
            .is_empty());

        let backup = store.export_backup()?;
        let restored = Store::open(":memory:".into())?;
        restored.import_backup(&backup, false)?;
        assert_eq!(restored.export_backup()?, backup);
        let target = Store::open(":memory:".into())?;
        target.save_catalog(&catalog(3), TODAY, true)?;
        target.create_label("weekend")?;
        let local = target.dashboard(TODAY, TODAY)?.labels[0].id;
        target.set_series_label(3, local, true)?;
        target.import_backup(&backup, true)?;
        let merged = target.dashboard(TODAY, TODAY)?;
        assert_eq!(merged.labels.len(), 2);
        assert!(merged
            .labels
            .iter()
            .any(|label| label.id == local && label.name == "weekend"));
        let queue = target.new_episodes_with_label("2026-11-22", false, false, Some(local))?;
        assert_eq!(
            queue
                .iter()
                .map(|item| item.episode.series_id)
                .collect::<Vec<_>>(),
            vec![1, 3]
        );
        assert_eq!(
            target.rename_label(local, "Together"),
            Err(CoreError::DuplicateLabel)
        );
        target.rename_label(local, "Later")?;
        target.delete_label(local)?;
        let updated = target.dashboard(TODAY, TODAY)?;
        assert_eq!(updated.labels.len(), 1);
        assert!(updated
            .following
            .iter()
            .all(|series| !series.label_ids.contains(&local)));
        Ok(())
    }

    #[test]
    fn pinning_prioritizes_following_and_filters_the_queue() -> Result<()> {
        let store = Store::open(":memory:".into())?;
        store.save_catalog(&catalog(1), TODAY, true)?;
        store.save_catalog(&catalog(2), TODAY, true)?;
        store.set_pinned(2, true)?;
        let dashboard = store.dashboard(TODAY, TODAY)?;
        assert_eq!(dashboard.following[0].series.id, 2);
        assert!(dashboard.following[0].pinned);
        assert!(!dashboard.following[1].pinned);
        let items = store.new_episodes_filtered("2026-11-22", false, true)?;
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].episode.series_id, 2);

        let backup = store.export_backup()?;
        let restored = Store::open(":memory:".into())?;
        restored.import_backup(&backup, false)?;
        assert!(restored.dashboard(TODAY, TODAY)?.following[0].pinned);
        restored.set_pinned(2, false)?;
        restored.import_backup(&backup, true)?;
        assert!(restored
            .new_episodes_filtered("2026-11-22", true, true)?
            .is_empty());
        store.set_paused(2, true)?;
        assert!(store
            .new_episodes_filtered("2026-11-22", true, true)?
            .is_empty());
        Ok(())
    }

    #[test]
    fn calendar_covers_seven_inclusive_days_and_can_hide_paused_shows() -> Result<()> {
        let tracker = crate::Tracker::open(":memory:".into())?;
        let mut show = catalog(1);
        for (number, date) in [(2, "2026-11-27"), (3, "2026-11-28")] {
            show.episodes.push(Episode {
                number,
                air_date: Some(date.into()),
                ..show.episodes[0].clone()
            });
        }
        tracker.store.save_catalog(&show, TODAY, true)?;
        tracker.store.save_catalog(&catalog(2), TODAY, true)?;
        tracker.set_paused(2, true)?;
        let week = tracker.dashboard_with_calendar(TODAY.into(), true, false)?;
        assert_eq!(week.upcoming.len(), 3);
        let visible = tracker.dashboard_with_calendar(TODAY.into(), true, true)?;
        assert_eq!(
            visible
                .upcoming
                .iter()
                .map(|item| item.episode.number)
                .collect::<Vec<_>>(),
            vec![1, 2],
        );
        let wider = tracker.dashboard_with_calendar(TODAY.into(), false, true)?;
        assert_eq!(wider.upcoming.len(), 3);
        assert_eq!(tracker.check_todays_premieres(TODAY.into())?.len(), 2);

        let week_export = tracker.export_calendar(TODAY.into(), None, true)?;
        let week_export = String::from_utf8(week_export).map_err(|_| CoreError::InvalidItem)?;
        assert_eq!(week_export.matches("BEGIN:VEVENT").count(), 2);
        assert!(week_export.contains("DTSTART;VALUE=DATE:20261127"));
        let selected = EpisodeKey { number: 3, ..KEY };
        let single_export = tracker.export_calendar(TODAY.into(), Some(selected), false)?;
        let single_export = String::from_utf8(single_export).map_err(|_| CoreError::InvalidItem)?;
        assert_eq!(single_export.matches("BEGIN:VEVENT").count(), 1);
        assert!(single_export.contains("DTSTART;VALUE=DATE:20261128"));
        Ok(())
    }

    #[test]
    fn statistics_include_undated_marks_only_in_lifetime_counts() -> Result<()> {
        let store = Store::open(":memory:".into())?;
        let mut show = catalog(1);
        for number in 2..=4 {
            show.episodes.push(Episode {
                number,
                ..show.episodes[0].clone()
            });
        }
        store.save_catalog(&show, TODAY, true)?;
        store.save_catalog(&catalog(2), TODAY, true)?;
        for (number, date) in [
            (1, None),
            (2, Some("2026-11-29")),
            (3, Some("2026-11-30")),
            (4, Some("2026-12-01")),
        ] {
            store.set_watched(&EpisodeKey { number, ..KEY }, true, date)?;
        }
        let other_episode = EpisodeKey {
            series_id: 2,
            ..KEY
        };
        store.set_watched(&other_episode, true, Some("2026-12-02"))?;
        let stats = store.watch_statistics(parse_date("2026-12-02")?)?;
        assert_eq!((stats.total, stats.this_month, stats.undated), (5, 2, 1));
        assert_eq!(stats.weeks.len(), 8);
        assert!(stats.weeks[..6].iter().all(|week| week.count == 0));
        assert_eq!(stats.weeks[6].count, 1);
        assert_eq!(stats.weeks[7].starts_on, "2026-11-30");
        assert_eq!(stats.weeks[7].count, 3);
        assert_eq!(stats.top_series[0].series_id, 1);
        assert_eq!(stats.top_series[0].count, 4);
        Ok(())
    }

    #[test]
    fn restore_preview_matches_merge_and_replace_and_checks_stale_counts() -> Result<()> {
        let source = Store::open(":memory:".into())?;
        let target = Store::open(":memory:".into())?;
        let mut shared = catalog(1);
        let second = EpisodeKey { number: 2, ..KEY };
        shared.episodes.push(Episode {
            number: 2,
            ..shared.episodes[0].clone()
        });
        source.save_catalog(&shared, TODAY, true)?;
        target.save_catalog(&shared, TODAY, true)?;
        source.save_catalog(&catalog(2), TODAY, true)?;
        target.save_catalog(&catalog(3), TODAY, true)?;
        source.set_watched(&KEY, true, Some(TODAY))?;
        source.set_watched(&second, true, Some(TODAY))?;
        let incoming_episode = EpisodeKey {
            series_id: 2,
            ..KEY
        };
        source.set_watched(&incoming_episode, true, Some(TODAY))?;
        target.set_watched(&KEY, true, Some("2026-11-19"))?;
        target.set_watched(&second, true, None)?;
        let local_episode = EpisodeKey {
            series_id: 3,
            ..KEY
        };
        target.set_watched(&local_episode, true, None)?;
        let bytes = source.export_backup()?;
        let before = target.export_backup()?;

        let merge = target.preview_backup(&bytes, true)?;
        assert_eq!(
            merge,
            BackupPreview {
                series_added: 1,
                series_replaced: 0,
                series_removed: 0,
                watched_added: 1,
                watched_replaced: 0,
                watched_removed: 0,
                dates_filled: 1,
                date_conflicts: 1,
            }
        );
        let replace = target.preview_backup(&bytes, false)?;
        assert_eq!(
            replace,
            BackupPreview {
                series_added: 1,
                series_replaced: 1,
                series_removed: 1,
                watched_added: 1,
                watched_replaced: 2,
                watched_removed: 1,
                dates_filled: 0,
                date_conflicts: 0,
            }
        );
        assert_eq!(target.export_backup()?, before);

        target.set_watched(&second, false, None)?;
        let refreshed = target
            .import_reviewed_backup(&bytes, true, &merge)?
            .ok_or(CoreError::InvalidBackup)?;
        assert_eq!((refreshed.watched_added, refreshed.dates_filled), (2, 0));
        assert!(target.episodes(2)?.is_empty());
        assert_eq!(
            target.import_reviewed_backup(&bytes, true, &refreshed)?,
            None
        );
        let history = target.watch_history(None, TODAY, false)?;
        assert!(history.iter().any(|entry| {
            entry.key == KEY && entry.watched_on.as_deref() == Some("2026-11-19")
        }));
        let replace = target.preview_backup(&bytes, false)?;
        assert_eq!(
            target.import_reviewed_backup(&bytes, false, &replace)?,
            None
        );
        assert_eq!(target.export_backup()?, bytes);
        Ok(())
    }

    #[test]
    fn queue_sorts_all_eligible_episodes_and_respects_pause() -> Result<()> {
        let store = Store::open(":memory:".into())?;
        let mut first = catalog(1);
        let mut second = catalog(2);
        first.episodes[0].air_date = Some("2026-11-17".into());
        second.episodes[0].air_date = Some("2026-11-19".into());
        for (number, date) in [
            (2, Some("2026-11-18")),
            (3, Some("2026-11-20")),
            (4, Some(TODAY)),
            (5, None),
        ] {
            first.episodes.push(Episode {
                number,
                air_date: date.map(str::to_owned),
                ..first.episodes[0].clone()
            });
        }
        store.save_catalog(&first, TODAY, true)?;
        store.save_catalog(&second, TODAY, true)?;
        store.set_watched(&KEY, true, Some(TODAY))?;

        let keys = |newest_first| -> Result<Vec<(u32, u32)>> {
            Ok(store
                .new_episodes(TODAY, newest_first)?
                .into_iter()
                .map(|item| (item.episode.series_id, item.episode.number))
                .collect())
        };
        assert_eq!(keys(true)?, vec![(1, 3), (2, 1), (1, 2)]);
        assert_eq!(keys(false)?, vec![(1, 2), (2, 1), (1, 3)]);
        assert_eq!(store.continue_watching(TODAY, 3)?.len(), 1);

        store.set_paused(1, true)?;
        assert_eq!(keys(true)?, vec![(2, 1)]);
        assert!(store.continue_watching(TODAY, 3)?.is_empty());
        let following = store.dashboard(TODAY, TODAY)?.following;
        let paused = crate::filter_following(
            following.clone(),
            String::new(),
            crate::FollowingFilter::Paused,
        );
        assert_eq!(paused.len(), 1);
        assert_eq!(paused[0].watched_count, 1);
        let active =
            crate::filter_following(following, String::new(), crate::FollowingFilter::Active);
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].series.id, 2);

        let backup = store.export_backup()?;
        let restored = Store::open(":memory:".into())?;
        restored.import_backup(&backup, false)?;
        assert!(restored.dashboard(TODAY, TODAY)?.following[0].paused);
        store.set_paused(1, false)?;
        store.import_backup(&backup, true)?;
        assert!(!store.dashboard(TODAY, TODAY)?.following[0].paused);
        assert_eq!(keys(true)?, vec![(1, 3), (2, 1), (1, 2)]);
        assert!(store.episodes(1)?[0].watched);
        Ok(())
    }

    #[test]
    fn watch_dates_survive_bulk_marking_correction_and_backup_merge() -> Result<()> {
        let store = Store::open(":memory:".into())?;
        let mut show = catalog(1);
        for (season, number) in [(1, 2), (1, 3), (2, 1), (3, 1)] {
            show.episodes.push(Episode {
                season,
                number,
                ..show.episodes[0].clone()
            });
        }
        store.save_catalog(&show, TODAY, true)?;
        let second = EpisodeKey { number: 2, ..KEY };
        let third = EpisodeKey { number: 3, ..KEY };
        let later_season = EpisodeKey { season: 2, ..KEY };
        let last_season = EpisodeKey { season: 3, ..KEY };
        store.set_watched(&KEY, true, None)?;
        assert!(store.mark_episode_watched(&second, Some("2026-11-14"))?);
        store.mark_watched_through(&third, Some("2026-11-19"))?;
        store.mark_episodes_watched(1, Some(2), Some(TODAY))?;
        store.mark_episodes_watched(1, None, Some(TODAY))?;

        let history = store.watch_history(Some("2026-11-16"), TODAY, false)?;
        assert_eq!(history[0].key, later_season);
        assert_eq!(history[1].key, last_season);
        assert_eq!(history[2].key, third);
        assert_eq!(history.len(), 3);
        let undated = store.watch_history(None, TODAY, true)?;
        assert_eq!(undated.len(), 1);
        assert_eq!(undated[0].key, KEY);
        assert_eq!(store.watch_history(None, TODAY, false)?.len(), 5);

        store.update_watch_date(&KEY, Some("2026-11-18"))?;
        let backup = store.export_backup()?;
        let restored = Store::open(":memory:".into())?;
        restored.import_backup(&backup, false)?;
        assert_eq!(restored.export_backup()?, backup);
        restored.update_watch_date(&KEY, Some("2026-11-17"))?;
        restored.update_watch_date(&second, None)?;
        restored.import_backup(&backup, true)?;
        let history = restored.watch_history(None, TODAY, false)?;
        assert!(history.iter().any(|entry| {
            entry.key == KEY && entry.watched_on.as_deref() == Some("2026-11-17")
        }));
        assert!(history.iter().any(|entry| {
            entry.key == second && entry.watched_on.as_deref() == Some("2026-11-14")
        }));
        restored.set_watched(&third, false, None)?;
        restored.mark_episodes_unwatched(1, Some(2))?;
        assert_eq!(restored.watch_history(None, TODAY, false)?.len(), 3);
        Ok(())
    }

    #[test]
    fn migration_from_v3_keeps_undated_history_and_notification_preferences() -> Result<()> {
        let mut conn = Connection::open_in_memory()?;
        conn.execute_batch(SCHEMA_V1)?;
        conn.execute_batch(
            "ALTER TABLE following ADD COLUMN poster_url TEXT;
             ALTER TABLE following ADD COLUMN archived INTEGER NOT NULL DEFAULT 0;
             ALTER TABLE following ADD COLUMN premiere_policy INTEGER NOT NULL DEFAULT 0;
             INSERT INTO following (id, name, overview, premiere_policy) VALUES (1, 'Example', '', 2);
             INSERT INTO watched(series_id, season, number) VALUES (1, 1, 1);",
        )?;
        conn.pragma_update(None, "user_version", 3)?;
        migrate(&mut conn)?;
        let store = Store(Mutex::new(conn));
        let following = store.dashboard(TODAY, TODAY)?.following;
        assert!(!following[0].paused);
        assert_eq!(following[0].premiere_policy, PremierePolicy::Muted);
        let undated = store.watch_history(None, TODAY, true)?;
        assert_eq!(undated[0].key, KEY);
        assert_eq!(undated[0].watched_on, None);
        Ok(())
    }

    #[test]
    fn migration_is_idempotent_and_rejects_future_versions() -> Result<()> {
        let mut conn = Connection::open_in_memory()?;
        migrate(&mut conn)?;
        migrate(&mut conn)?;
        assert_eq!(read_settings(&conn)?, Settings::default());
        conn.pragma_update(None, "user_version", DB_VERSION + 1)?;
        assert_eq!(migrate(&mut conn), Err(CoreError::DatabaseVersion));
        Ok(())
    }

    #[test]
    fn upgrade_keeps_followed_titles_and_watch_history() -> Result<()> {
        let mut conn = Connection::open_in_memory()?;
        conn.execute_batch(SCHEMA_V1)?;
        conn.pragma_update(None, "user_version", 1)?;
        conn.execute(
            "INSERT INTO following(id, name, overview) VALUES (1, 'Example', '')",
            [],
        )?;
        conn.execute(
            "INSERT INTO watched(series_id, season, number) VALUES (1, 1, 2)",
            [],
        )?;
        migrate(&mut conn)?;
        let store = Store(Mutex::new(conn));
        let dashboard = store.dashboard(TODAY, TODAY)?;
        assert_eq!(dashboard.following[0].series.name, "Example");
        assert!(!dashboard.following[0].archived);
        assert_eq!(store.poster_url(1)?, Some(None));
        assert_eq!(decode_backup(&store.export_backup()?)?.watched.len(), 1);
        Ok(())
    }

    #[test]
    fn marking_every_episode_is_idempotent_and_enables_archiving() -> Result<()> {
        use crate::{filter_following, FollowingFilter};
        let store = Store::open(":memory:".into())?;
        let mut show = catalog(1);
        let mut other_season = show.episodes[0].clone();
        other_season.season = 2;
        other_season.air_date = Some("2026-12-31".into());
        show.episodes.push(other_season);
        store.save_catalog(&show, TODAY, true)?;
        store.save_catalog(&catalog(2), TODAY, true)?;
        assert_eq!(
            store.set_archived(1, true),
            Err(CoreError::IncompleteSeries)
        );
        store.set_watched(&KEY, true, None)?;
        let entries = store.dashboard(TODAY, TODAY)?.following;
        assert_eq!(
            filter_following(entries, "sErIeS 1".into(), FollowingFilter::InProgress).len(),
            1
        );
        store.mark_episodes_watched(1, None, None)?;
        store.mark_episodes_watched(1, None, None)?;
        assert!(store.episodes(1)?.iter().all(|state| state.watched));
        assert!(!store.episodes(2)?[0].watched);
        store.set_archived(1, true)?;
        let entries = store.dashboard(TODAY, TODAY)?.following;
        assert_eq!(
            filter_following(entries.clone(), String::new(), FollowingFilter::Active).len(),
            1
        );
        assert_eq!(
            filter_following(entries, String::new(), FollowingFilter::Archived)[0]
                .series
                .id,
            1
        );
        let target = Store::open(":memory:".into())?;
        target.import_backup(&store.export_backup()?, false)?;
        assert!(target.dashboard(TODAY, TODAY)?.following[0].archived);
        target.set_archived(1, false)?;
        assert!(!target.dashboard(TODAY, TODAY)?.following[0].archived);
        Ok(())
    }

    #[test]
    fn marking_a_season_only_changes_its_episodes_and_supports_specials() -> Result<()> {
        let store = Store::open(":memory:".into())?;
        let mut show = catalog(1);
        let episode = show.episodes[0].clone();
        show.episodes.push(Episode {
            season: 0,
            ..episode.clone()
        });
        show.episodes.push(Episode {
            season: 2,
            ..episode
        });
        store.save_catalog(&show, TODAY, true)?;
        store.save_catalog(&catalog(2), TODAY, true)?;

        store.mark_episodes_watched(1, Some(0), None)?;
        store.mark_episodes_watched(1, Some(0), None)?;
        store.mark_episodes_watched(1, Some(2), None)?;
        store.mark_episodes_watched(1, Some(99), None)?;
        for entry in store.episodes(1)? {
            assert_eq!(entry.watched, matches!(entry.episode.season, 0 | 2));
        }
        assert!(store.episodes(2)?.iter().all(|entry| !entry.watched));
        assert_eq!(decode_backup(&store.export_backup()?)?.watched.len(), 2);
        assert_eq!(
            store.set_archived(1, true),
            Err(CoreError::IncompleteSeries)
        );
        Ok(())
    }

    #[test]
    fn clearing_watch_marks_respects_scope_and_clears_unlisted_episodes() -> Result<()> {
        let store = Store::open(":memory:".into())?;
        let mut show = catalog(1);
        let episode = show.episodes[0].clone();
        show.episodes.push(Episode {
            season: 0,
            ..episode.clone()
        });
        show.episodes.push(Episode {
            season: 2,
            ..episode
        });
        store.save_catalog(&show, TODAY, true)?;
        store.save_catalog(&catalog(2), TODAY, true)?;
        store.mark_episodes_watched(1, None, None)?;
        store.mark_episodes_watched(2, None, None)?;
        store.set_archived(1, true)?;

        show.episodes.retain(|episode| episode.season == 1);
        store.save_catalog(&show, TODAY, false)?;
        assert_eq!(store.watched_seasons(1)?, vec![0, 1, 2]);

        store.mark_episodes_unwatched(1, Some(0))?;
        store.mark_episodes_unwatched(1, Some(0))?;
        assert_eq!(store.watched_seasons(1)?, vec![1, 2]);
        assert!(store.episodes(1)?[0].watched);

        store.mark_episodes_unwatched(1, None)?;
        store.mark_episodes_unwatched(1, None)?;
        assert!(store.watched_seasons(1)?.is_empty());
        assert!(!store.episodes(1)?[0].watched);
        assert!(store.episodes(2)?[0].watched);
        assert!(store.dashboard(TODAY, TODAY)?.following[0].archived);
        let backup = decode_backup(&store.export_backup()?)?;
        assert_eq!(
            backup.watched,
            vec![EpisodeKey {
                series_id: 2,
                ..KEY
            }]
        );
        Ok(())
    }

    #[test]
    fn backfills_only_unknown_posters_and_preserves_them_in_backups() -> Result<()> {
        let store = Store::open(":memory:".into())?;
        let poster = "https://static.tvmaze.com/uploads/images/medium_portrait/1/2.jpg";
        let id = ID_NAMESPACE + 1;
        let mut show = catalog(id);
        show.series.poster_url = Some(poster.into());
        store.save_catalog(&show, TODAY, true)?;
        store.save_poster_if_unknown(id, None)?;
        assert_eq!(store.poster_url(id)?, Some(Some(poster.into())));
        let restored = Store::open(":memory:".into())?;
        restored.import_backup(&store.export_backup()?, false)?;
        assert_eq!(
            restored.dashboard(TODAY, TODAY)?.following[0]
                .series
                .poster_url
                .as_deref(),
            Some(poster)
        );
        Ok(())
    }

    #[test]
    fn continue_watching_uses_first_released_regular_episode_and_advances() -> Result<()> {
        let store = Store::open(":memory:".into())?;
        let mut show = catalog(1);
        let episode = show.episodes[0].clone();
        for (season, number, date) in [
            (0, 1, Some("2026-11-18")),
            (1, 2, Some("2026-11-22")),
            (1, 3, None),
            (1, 4, Some("2026-11-20")),
            (1, 5, Some(TODAY)),
            (2, 1, Some("2026-11-20")),
            (2, 2, Some("2026-12-30")),
        ] {
            show.episodes.push(Episode {
                season,
                number,
                air_date: date.map(str::to_owned),
                ..episode.clone()
            });
        }
        store.save_catalog(&show, TODAY, true)?;
        assert!(store.continue_watching(TODAY, 3)?.is_empty());
        store.set_watched(&KEY, true, None)?;
        let next = store.dashboard(TODAY, TODAY)?.continue_watching;
        assert_eq!(next[0].episode.number, 4);
        let fourth = EpisodeKey { number: 4, ..KEY };
        assert!(store.mark_episode_watched(&fourth, None)?);
        assert!(!store.mark_episode_watched(&fourth, None)?);
        assert_eq!(store.continue_watching(TODAY, 1)?[0].episode.season, 2);
        store.set_watched(&fourth, false, None)?;
        assert_eq!(store.continue_watching(TODAY, 1)?[0].episode.number, 4);

        store.save_catalog(&catalog(2), TODAY, true)?;
        let last = EpisodeKey { season: 2, ..KEY };
        store.mark_watched_through(&last, None)?;
        store.mark_watched_through(&last, None)?;
        assert!(store.episodes(1)?.iter().all(|entry| {
            let episode = &entry.episode;
            entry.watched == (episode.season > 0 && (episode.season, episode.number) <= (2, 1))
        }));
        assert!(!store.episodes(2)?[0].watched);
        assert_eq!(
            store.mark_watched_through(&EpisodeKey { number: 99, ..KEY }, None),
            Err(CoreError::InvalidItem)
        );
        Ok(())
    }

    #[test]
    fn premiere_preferences_filter_notifications_and_survive_backup() -> Result<()> {
        let store = Store::open(":memory:".into())?;
        let mut show = catalog(1);
        let episode = show.episodes[0].clone();
        show.episodes.push(Episode {
            number: 2,
            ..episode.clone()
        });
        show.episodes.push(Episode {
            season: 0,
            ..episode
        });
        store.save_catalog(&show, TODAY, true)?;
        store.set_premiere_policy(1, PremierePolicy::SeasonPremiere)?;
        let premieres = store.premieres(TODAY, TODAY, true)?;
        assert_eq!(premieres.len(), 1);
        assert_eq!(premieres[0].episode.season, 1);
        assert_eq!(premieres[0].episode.number, 1);

        let backup = store.export_backup()?;
        store.set_premiere_policy(1, PremierePolicy::Muted)?;
        store.import_backup(&backup, true)?;
        assert!(store.premieres(TODAY, TODAY, true)?.is_empty());
        assert_eq!(store.premieres(TODAY, TODAY, false)?.len(), 3);
        store.import_backup(&backup, false)?;
        assert_eq!(
            store.dashboard(TODAY, TODAY)?.following[0].premiere_policy,
            PremierePolicy::SeasonPremiere
        );
        Ok(())
    }

    #[test]
    fn premieres_respect_date_watched_and_notification_state() -> Result<()> {
        let store = Store::open(":memory:".into())?;
        store.save_catalog(&catalog(1), TODAY, true)?;
        assert_eq!(store.premieres(TODAY, TODAY, true)?.len(), 1);
        assert!(store
            .premieres("2026-11-22", "2026-11-22", true)?
            .is_empty());
        store.set_watched(&KEY, true, None)?;
        assert!(store.premieres(TODAY, TODAY, true)?.is_empty());
        assert!(store.dashboard(TODAY, TODAY)?.upcoming[0].watched);
        store.set_watched(&KEY, false, None)?;
        store.mark_notified(&KEY, TODAY)?;
        store.mark_notified(&KEY, TODAY)?;
        assert!(store.premieres(TODAY, TODAY, true)?.is_empty());
        assert_eq!(store.premieres(TODAY, TODAY, false)?.len(), 1);
        Ok(())
    }

    #[test]
    fn refresh_preserves_watch_history_when_the_catalog_removes_an_episode() -> Result<()> {
        let store = Store::open(":memory:".into())?;
        let mut data = catalog(1);
        store.save_catalog(&data, TODAY, true)?;
        store.set_watched(&KEY, true, None)?;
        assert!(store.due(TODAY)?.is_empty());
        assert!(store.due("2026-11-22")?.is_empty());
        let episode = data.episodes.remove(0);
        store.save_catalog(&data, TODAY, false)?;
        assert!(store.episodes(1)?.is_empty());
        assert_eq!(store.dashboard(TODAY, TODAY)?.following[0].watched_count, 0);
        data.episodes.push(episode);
        store.save_catalog(&data, TODAY, false)?;
        assert!(store.episodes(1)?[0].watched);
        store.unfollow(1)?;
        store.save_catalog(&data, TODAY, false)?;
        assert!(store.dashboard(TODAY, TODAY)?.following.is_empty());
        Ok(())
    }

    #[test]
    fn relinking_unifies_progress_and_keeps_unmatched_keys_in_backup() -> Result<()> {
        let store = Store::open(":memory:".into())?;
        let mut legacy = catalog(1);
        let mut second = legacy.episodes[0].clone();
        second.number = 2;
        legacy.episodes.push(second);
        store.save_catalog(&legacy, TODAY, true)?;
        store.set_watched(&KEY, true, None)?;
        store.set_watched(&EpisodeKey { number: 2, ..KEY }, true, None)?;
        store.mark_notified(&KEY, TODAY)?;
        assert!(store.due("2026-11-22")?.is_empty());

        let id = ID_NAMESPACE + 1;
        let remote = catalog(id);
        assert_eq!(store.relink(2, &remote, TODAY), Err(CoreError::InvalidItem));
        assert_eq!(store.dashboard(TODAY, TODAY)?.following.len(), 1);
        store.save_catalog(&remote, TODAY, true)?;
        store.relink(1, &remote, TODAY)?;
        let dashboard = store.dashboard(TODAY, TODAY)?;
        assert_eq!(dashboard.following.len(), 1);
        assert_eq!(dashboard.following[0].series.id, id);
        assert_eq!(dashboard.following[0].watched_count, 1);
        assert!(store.episodes(1)?.is_empty());
        assert_eq!(store.due("2026-11-22")?, vec![id]);

        let backup = decode_backup(&store.export_backup()?)?;
        assert_eq!(backup.watched.len(), 2);
        assert!(backup.watched.iter().all(|key| key.series_id == id));
        assert_eq!(backup.catalog_attribution.as_deref(), Some(CREDIT));
        assert_eq!(store.relink(1, &remote, TODAY), Err(CoreError::InvalidItem));
        Ok(())
    }

    #[test]
    fn all_interface_languages_survive_backup_and_restore() -> Result<()> {
        let source = Store::open(":memory:".into())?;
        let target = Store::open(":memory:".into())?;
        for (language, tag) in [
            (Language::En, "en"),
            (Language::Cs, "cs"),
            (Language::Eo, "eo"),
            (Language::Ko, "ko"),
            (Language::Uk, "uk"),
            (Language::Tlh, "tlh"),
        ] {
            source.set_settings(&Settings {
                language,
                ..Settings::default()
            })?;
            let backup = source.export_backup()?;
            let json: serde_json::Value =
                serde_json::from_slice(&backup).map_err(|_| CoreError::InvalidBackup)?;
            assert_eq!(json["settings"]["language"], tag);
            target.import_backup(&backup, false)?;
            assert_eq!(target.settings()?.language, language);
        }
        Ok(())
    }

    #[test]
    fn ratings_survive_refresh_and_restore_without_overwriting_local_scores() -> Result<()> {
        let store = Store::open(":memory:".into())?;
        let mut show = catalog(1);
        show.episodes.push(Episode {
            season: 0,
            ..show.episodes[0].clone()
        });
        store.save_catalog(&show, TODAY, true)?;
        store.save_catalog(&catalog(2), TODAY, true)?;
        for (season, number, value) in [(None, None, 7), (Some(0), None, 8), (Some(1), Some(1), 10)]
        {
            store.set_rating(1, season, number, Some(value))?;
        }
        store.set_rating(2, None, None, Some(9))?;
        for value in [0, 11] {
            assert!(store.set_rating(1, None, None, Some(value)).is_err());
        }
        assert!(store.set_rating(1, None, Some(1), Some(5)).is_err());
        assert!(store.set_rating(1, Some(4), None, Some(5)).is_err());
        store.save_catalog(&show, TODAY, false)?;
        let settings = Settings {
            library_layout: crate::LibraryLayout::Grid,
            today_sections: vec![crate::TodaySection::Tonight, crate::TodaySection::Premieres],
            sort_by_rating: true,
            ..Settings::default()
        };
        store.set_settings(&settings)?;
        let backup = store.export_backup()?;
        store.set_rating(1, None, None, Some(10))?;
        store.import_backup(&backup, true)?;
        assert_eq!(store.ratings(1)?[0].score, 10);
        store.import_backup(&backup, false)?;
        assert_eq!(store.settings()?, settings);
        assert_eq!(store.ratings(1)?.len(), 3);
        assert_eq!(store.dashboard(TODAY, TODAY)?.top_rated[0].count, 9);
        assert_eq!(store.dashboard(TODAY, TODAY)?.following[0].series.id, 2);
        store.set_rating(1, None, None, None)?;
        assert_eq!(store.ratings(1)?.len(), 2);
        let mut corrupt = decode_backup(&backup)?;
        corrupt.ratings[0].score = 11;
        let bytes = serde_json::to_vec(&corrupt).map_err(|_| CoreError::InvalidBackup)?;
        assert_eq!(
            store.import_backup(&bytes, false),
            Err(CoreError::InvalidBackup)
        );
        assert_eq!(store.ratings(1)?.len(), 2);
        Ok(())
    }

    #[test]
    fn today_separates_old_series_and_rotates_new_picks_without_duplicates() -> Result<()> {
        let store = Store::open(":memory:".into())?;
        for id in 1..=4 {
            let mut show = catalog(id);
            show.episodes[0].air_date = Some("2026-09-01".into());
            show.episodes.push(Episode {
                number: 2,
                ..show.episodes[0].clone()
            });
            store.save_catalog(&show, TODAY, true)?;
        }
        store.set_watched(&KEY, true, Some("2026-10-22"))?;
        let recent = EpisodeKey {
            series_id: 2,
            ..KEY
        };
        store.set_watched(&recent, true, Some("2026-10-01"))?;
        store.record_rewatch(&recent, "2026-11-18")?;
        let today = store.dashboard(TODAY, TODAY)?.today;
        assert_eq!(today.rediscover[0].episode.series_id, 1);
        assert_eq!(today.continuing[0].episode.series_id, 2);
        let tomorrow = store.dashboard("2026-11-22", "2026-11-22")?.today;
        assert_ne!(today.tonight, tomorrow.tonight);
        store.set_paused(3, true)?;
        store.set_deferral(
            &EpisodeKey {
                series_id: 4,
                ..KEY
            },
            Some("2026-11-29"),
            TODAY,
        )?;
        store.set_settings(&Settings {
            today_sections: vec![crate::TodaySection::ContinueWatching],
            ..Settings::default()
        })?;
        let simple = store.dashboard(TODAY, TODAY)?.today;
        assert_eq!(simple.continuing.len(), 2);
        assert!(simple.tonight.is_none() && simple.rediscover.is_empty());
        Ok(())
    }

    #[test]
    fn deferral_undo_restores_the_original_date_and_rejects_stale_changes() -> Result<()> {
        let tracker = crate::Tracker::open(":memory:".into())?;
        tracker.store.save_catalog(&catalog(1), TODAY, true)?;
        let undo = tracker.defer_with_undo(KEY, None, TODAY.into())?;
        assert!(tracker.dashboard(TODAY.into())?.today.premieres.is_empty());
        let next = tracker.defer_with_undo(KEY, Some("2026-12-01".into()), TODAY.into())?;
        assert_eq!(
            tracker.undo_deferral(undo.clone()),
            Err(CoreError::UndoUnavailable)
        );
        tracker.undo_deferral(next)?;
        tracker.undo_deferral(undo)?;
        assert_eq!(tracker.dashboard(TODAY.into())?.today.premieres.len(), 1);
        Ok(())
    }

    #[test]
    fn backup_round_trip_merge_replace_and_validation_are_atomic() -> Result<()> {
        let source = Store::open(":memory:".into())?;
        source.save_catalog(&catalog(1), TODAY, true)?;
        source.set_watched(&KEY, true, None)?;
        let settings = Settings {
            language: Language::Cs,
            theme: ThemeSettings {
                mode: ThemeMode::Amoled,
                accent_hex: "#0079A8".into(),
            },
            navigation_order: crate::DEFAULT_NAVIGATION_ORDER.into_iter().rev().collect(),
            notifications_enabled: false,
            spoiler_free: true,
            ..Settings::default()
        };
        source.set_settings(&settings)?;
        let backup = source.export_backup()?;
        let target = Store::open(":memory:".into())?;
        target.save_catalog(&catalog(2), TODAY, true)?;
        target.import_backup(&backup, true)?;
        target.import_backup(&backup, true)?;
        assert_eq!(target.dashboard(TODAY, TODAY)?.following.len(), 2);
        assert_eq!(target.settings()?, Settings::default());
        assert!(target.episodes(1)?[0].watched);
        assert_eq!(
            target.import_backup(br#"{"schema_version":2}"#, false),
            Err(CoreError::BackupVersion)
        );
        assert_eq!(
            target.import_backup(b"{", false),
            Err(CoreError::InvalidBackup)
        );
        assert_eq!(target.dashboard(TODAY, TODAY)?.following.len(), 2);
        target.import_backup(&backup, false)?;
        assert_eq!(target.settings()?, settings);
        assert_eq!(target.export_backup()?, backup);
        Ok(())
    }
}
