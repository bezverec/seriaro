use rusqlite::{Connection, Row};

use crate::{EpisodeKey, LibraryMatch, Result};

const MAX_RESULTS: usize = 100;

pub(crate) fn search(
    conn: &Connection,
    query: &str,
    spoiler_free: bool,
) -> Result<Vec<LibraryMatch>> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return Ok(Vec::new());
    }
    let code = episode_code(&query);
    let mut results = Vec::new();

    let mut shows = conn.prepare(
        "SELECT f.id, f.name, f.archived, 0, n.body
         FROM following f LEFT JOIN personal_notes n ON n.series_id = f.id AND n.season = 0 AND n.number = 0
         UNION ALL SELECT id, name, 0, 1, NULL FROM planned_series
         ORDER BY 2 COLLATE NOCASE, 1",
    )?;
    let mut rows = shows.query([])?;
    while results.len() < MAX_RESULTS {
        let Some(row) = rows.next()? else { break };
        let mut hit = series_match(row)?;
        hit.note = matched_note(row.get(4)?, &query);
        if contains(&hit.series_name, &query) || hit.note.is_some() {
            results.push(hit);
        }
    }

    let mut episodes = conn.prepare(
        "WITH known AS (
             SELECT series_id, season, number FROM episodes
             UNION SELECT series_id, season, number FROM personal_notes WHERE number > 0
         )
         SELECT f.id, f.name, f.archived, 0, k.season, k.number, e.name, n.body, w.series_id IS NOT NULL
         FROM known k JOIN following f ON f.id = k.series_id
         LEFT JOIN episodes e USING (series_id, season, number)
         LEFT JOIN personal_notes n USING (series_id, season, number)
         LEFT JOIN watched w USING (series_id, season, number)
         ORDER BY f.name COLLATE NOCASE, f.id, k.season, k.number",
    )?;
    let mut rows = episodes.query([])?;
    while results.len() < MAX_RESULTS {
        let Some(row) = rows.next()? else { break };
        let mut hit = series_match(row)?;
        let season = row.get(4)?;
        let number = row.get(5)?;
        if !spoiler_free || row.get::<_, bool>(8)? {
            hit.episode_name = row
                .get::<_, Option<String>>(6)?
                .filter(|name| !name.is_empty());
            hit.note = matched_note(row.get(7)?, &query);
        }
        if code == Some((season, number))
            || hit
                .episode_name
                .as_deref()
                .is_some_and(|title| contains(title, &query))
            || hit.note.is_some()
        {
            hit.episode = Some(EpisodeKey {
                series_id: hit.series_id,
                season,
                number,
            });
            results.push(hit);
        }
    }
    Ok(results)
}

fn series_match(row: &Row<'_>) -> rusqlite::Result<LibraryMatch> {
    Ok(LibraryMatch {
        series_id: row.get(0)?,
        series_name: row.get(1)?,
        archived: row.get(2)?,
        planned: row.get(3)?,
        episode: None,
        episode_name: None,
        note: None,
    })
}

fn contains(value: &str, query: &str) -> bool {
    value.to_lowercase().contains(query)
}

fn matched_note(note: Option<String>, query: &str) -> Option<String> {
    note.filter(|note| contains(note, query))
}

fn episode_code(query: &str) -> Option<(u32, u32)> {
    let (season, number) = query.strip_prefix('s')?.split_once('e')?;
    let season = season.trim().parse().ok()?;
    let number = number.trim().parse().ok()?;
    Some((season, number))
}
