use std::collections::BTreeMap;

use chrono::{Datelike, NaiveDate};
use rusqlite::{params, Connection};

use crate::{parse_date, CoreError, Result};

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct RankedItem {
    pub name: String,
    pub count: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct YearReview {
    pub year: i32,
    pub minutes: u64,
    pub unknown: u32,
    pub total: u32,
    pub longest_streak: u32,
    pub daily_counts: Vec<u32>,
    pub series: Vec<RankedItem>,
    pub genres: Vec<RankedItem>,
}

fn ranking(mut items: Vec<RankedItem>) -> Vec<RankedItem> {
    items.sort_by(|a, b| b.count.cmp(&a.count).then(a.name.cmp(&b.name)));
    items.truncate(5);
    items
}

pub(crate) fn review(conn: &Connection, year: i32) -> Result<YearReview> {
    if !(1..=9999).contains(&year) {
        return Err(CoreError::InvalidDate);
    }
    let end = NaiveDate::from_ymd_opt(year, 12, 31).ok_or(CoreError::InvalidDate)?;
    let mut days = vec![0u32; end.ordinal() as usize];
    let mut series = BTreeMap::new();
    let mut genres = BTreeMap::<String, u32>::new();
    let (mut minutes, mut unknown, mut total) = (0u64, 0u32, 0u32);
    let mut stmt = conn.prepare(
        "WITH events AS (
            SELECT series_id, season, number, watched_on FROM watched
            UNION ALL SELECT series_id, season, number, watched_on FROM rewatches
         )
         SELECT v.watched_on, e.runtime_minutes, f.id, f.name, f.genres
         FROM events v JOIN following f ON f.id = v.series_id
         LEFT JOIN episodes e USING(series_id, season, number)
         WHERE v.watched_on BETWEEN ?1 AND ?2 ORDER BY f.id",
    )?;
    let mut rows = stmt.query(params![format!("{year:04}-01-01"), end.to_string()])?;
    while let Some(row) = rows.next()? {
        let day = parse_date(&row.get::<_, String>(0)?)?;
        days[day.ordinal0() as usize] += 1;
        total += 1;
        match row.get::<_, Option<u32>>(1)? {
            Some(runtime) => minutes += u64::from(runtime),
            None => unknown += 1,
        }
        let id = row.get::<_, u32>(2)?;
        if let std::collections::btree_map::Entry::Vacant(slot) = series.entry(id) {
            let tags: Vec<String> =
                serde_json::from_str(&row.get::<_, String>(4)?).map_err(|_| CoreError::Database)?;
            slot.insert((
                RankedItem {
                    name: row.get(3)?,
                    count: 0,
                },
                tags,
            ));
        }
        if let Some((item, _)) = series.get_mut(&id) {
            item.count += 1;
        }
    }
    let mut shows = Vec::new();
    for (item, tags) in series.into_values() {
        for tag in tags {
            *genres.entry(tag).or_default() += item.count;
        }
        shows.push(item);
    }
    let longest_streak = days
        .split(|&count| count == 0)
        .map(|run| run.len() as u32)
        .max()
        .unwrap_or(0);
    Ok(YearReview {
        year,
        minutes,
        unknown,
        total,
        longest_streak,
        daily_counts: days,
        series: ranking(shows),
        genres: ranking(
            genres
                .into_iter()
                .map(|(name, count)| RankedItem { name, count })
                .collect(),
        ),
    })
}
