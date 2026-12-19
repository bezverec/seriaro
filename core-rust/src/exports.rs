use std::time::SystemTime;

use chrono::{DateTime, Utc};

use crate::{parse_date, CoreError, Premiere, Result, WatchHistoryEntry};

pub(crate) fn calendar(entries: &[Premiere]) -> Result<Vec<u8>> {
    let now = DateTime::<Utc>::from(SystemTime::now());
    let stamp = now.format("%Y%m%dT%H%M%SZ").to_string();
    let mut output = String::from(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Seriaro//Episode calendar//EN\r\n",
    );
    for entry in entries {
        let episode = &entry.episode;
        let date = episode.air_date.as_deref().ok_or(CoreError::InvalidDate)?;
        let date = parse_date(date)?.format("%Y%m%d");
        let (series, season, number) = (episode.series_id, episode.season, episode.number);
        let title = calendar_text(&entry.series_name);
        output.push_str("BEGIN:VEVENT\r\n");
        calendar_line(
            &mut output,
            &format!("UID:seriaro-{series}-{season}-{number}@bezverec.github.io"),
        );
        calendar_line(&mut output, &format!("DTSTAMP:{stamp}"));
        calendar_line(&mut output, &format!("DTSTART;VALUE=DATE:{date}"));
        calendar_line(
            &mut output,
            &format!("SUMMARY:{title} - S{season:02}E{number:02}"),
        );
        output.push_str("END:VEVENT\r\n");
    }
    output.push_str("END:VCALENDAR\r\n");
    Ok(output.into_bytes())
}

fn calendar_text(value: &str) -> String {
    let value = value.replace("\r\n", "\n").replace('\r', "\n");
    let mut escaped = String::new();
    for ch in value.chars() {
        match ch {
            '\n' => escaped.push_str("\\n"),
            '\\' | ';' | ',' => {
                escaped.push('\\');
                escaped.push(ch);
            }
            ch if ch.is_control() => escaped.push(' '),
            ch => escaped.push(ch),
        }
    }
    escaped
}

fn calendar_line(output: &mut String, value: &str) {
    let mut width = 0;
    for ch in value.chars() {
        if width + ch.len_utf8() > 75 {
            output.push_str("\r\n ");
            width = 1;
        }
        output.push(ch);
        width += ch.len_utf8();
    }
    output.push_str("\r\n");
}

pub(crate) fn watch_history(entries: &[WatchHistoryEntry]) -> Vec<u8> {
    let mut output = String::from("series,season,episode,episode_title,watched_on\r\n");
    for entry in entries {
        csv_text(&mut output, &entry.series_name);
        output.push_str(&format!(",{},{},", entry.key.season, entry.key.number));
        csv_text(&mut output, &entry.episode_name);
        output.push(',');
        output.push_str(entry.watched_on.as_deref().unwrap_or_default());
        output.push_str("\r\n");
    }
    output.into_bytes()
}

fn csv_text(output: &mut String, value: &str) {
    let first = value.trim_start().chars().next();
    output.push('"');
    // Keep catalog and imported titles as text when opened in a spreadsheet.
    if value.starts_with(['\t', '\r', '\n'])
        || matches!(
            first,
            Some('=' | '+' | '-' | '@' | '＝' | '＋' | '－' | '＠')
        )
    {
        output.push('\'');
    }
    for ch in value.chars() {
        if ch == '"' {
            output.push('"');
        }
        output.push(ch);
    }
    output.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Episode, EpisodeKey};

    #[test]
    fn calendar_escapes_text_and_folds_utf8_without_episode_titles() -> Result<()> {
        let entry = Premiere {
            position_minutes: None,
            remaining_minutes: None,
            series_name: format!("{};\n ,\\", "Ž".repeat(46)),
            episode: Episode {
                series_id: 8,
                season: 2,
                number: 12,
                name: "Episode title".into(),
                overview: String::new(),
                air_date: Some("2026-12-05".into()),
                runtime_minutes: None,
            },
            watched: false,
        };
        let text = String::from_utf8(calendar(&[entry])?).map_err(|_| CoreError::InvalidItem)?;
        assert!(text.split("\r\n").all(|line| line.len() <= 75));
        let unfolded = text.replace("\r\n ", "");
        assert!(unfolded.contains("UID:seriaro-8-2-12@bezverec.github.io\r\n"));
        assert!(unfolded.contains("DTSTART;VALUE=DATE:20261205\r\n"));
        assert!(unfolded.contains("\\;\\n \\,\\\\ - S02E12\r\n"));
        assert!(!unfolded.contains("Episode title"));
        Ok(())
    }

    #[test]
    fn csv_preserves_undated_rows_and_quotes_untrusted_titles() -> Result<()> {
        let entry = WatchHistoryEntry {
            key: EpisodeKey {
                series_id: 8,
                season: 1,
                number: 2,
            },
            series_name: " =SUM(1,2)".into(),
            episode_name: "Tři,\"čtyři\"\r\npět".into(),
            watched_on: None,
            rewatch_id: None,
            runtime_minutes: None,
        };
        let text =
            String::from_utf8(watch_history(&[entry])).map_err(|_| CoreError::InvalidItem)?;
        assert_eq!(
            text,
            "series,season,episode,episode_title,watched_on\r\n\"' =SUM(1,2)\",1,2,\"Tři,\"\"čtyři\"\"\r\npět\",\r\n"
        );
        Ok(())
    }
}
