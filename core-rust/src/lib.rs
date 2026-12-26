mod backup_state;
mod discovery;
mod exports;
mod http;
mod labels;
mod personal;
mod planning;
mod progress;
mod ratings;
pub use ratings::Rating;
mod wrapped;
pub use progress::SeasonReturn;
pub use wrapped::{RankedItem, YearReview};
mod saved_views;
mod store;
mod tvmaze;
mod webdav;

use std::path::PathBuf;
use std::sync::Arc;

use chrono::{Datelike, Days, NaiveDate};
use serde::{Deserialize, Serialize};

uniffi::setup_scaffolding!();

type Result<T> = std::result::Result<T, CoreError>;

#[derive(Debug, thiserror::Error, uniffi::Error, PartialEq, Eq)]
pub enum CoreError {
    #[error("The local database is unavailable")]
    Database,
    #[error("This database version is unsupported")]
    DatabaseVersion,
    #[error("Invalid series or episode")]
    InvalidItem,
    #[error("Only fully watched series can be archived")]
    IncompleteSeries,
    #[error("Date must be in YYYY-MM-DD format")]
    InvalidDate,
    #[error("The accent must contain six hexadecimal digits")]
    InvalidAccent,
    #[error("The backup is invalid")]
    InvalidBackup,
    #[error("The backup version is unsupported")]
    BackupVersion,
    #[error("The server rejected the credentials")]
    Unauthorized,
    #[error("The server is temporarily unavailable")]
    Network,
    #[error("The server response was unsuccessful")]
    Remote,
    #[error("Enter an HTTPS URL for the WebDAV backup file")]
    InvalidWebDavUrl,
    #[error("Request exceeded the supported data size")]
    FileTooLarge,
    #[error("The watch history changed after this action")]
    UndoUnavailable,
    #[error("A label name must contain 1 to 50 characters")]
    InvalidLabel,
    #[error("A label with this name already exists")]
    DuplicateLabel,
    #[error("A saved view name must contain 1 to 50 characters")]
    InvalidViewName,
    #[error("A saved view with this name already exists")]
    DuplicateSavedView,
    #[error("A note must contain no more than 2000 characters")]
    InvalidNote,
}

impl From<rusqlite::Error> for CoreError {
    fn from(_: rusqlite::Error) -> Self {
        Self::Database
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, uniffi::Enum)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    System,
    Light,
    Dark,
    Amoled,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, uniffi::Enum)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    #[default]
    En,
    Cs,
    Eo,
    Ko,
    Uk,
    Tlh,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, uniffi::Record)]
pub struct ThemeSettings {
    pub mode: ThemeMode,
    pub accent_hex: String,
}

impl Default for ThemeSettings {
    fn default() -> Self {
        Self {
            mode: ThemeMode::System,
            accent_hex: "#F97316".into(),
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, uniffi::Enum)]
#[serde(rename_all = "snake_case")]
pub enum NavigationTab {
    Calendar,
    Search,
    Following,
    Settings,
}

const DEFAULT_NAVIGATION_ORDER: [NavigationTab; 4] = [
    NavigationTab::Calendar,
    NavigationTab::Search,
    NavigationTab::Following,
    NavigationTab::Settings,
];

fn default_navigation_order() -> Vec<NavigationTab> {
    DEFAULT_NAVIGATION_ORDER.to_vec()
}

const fn notifications_enabled_by_default() -> bool {
    true
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, uniffi::Enum)]
#[serde(rename_all = "snake_case")]
pub enum LibraryLayout {
    #[default]
    Cards,
    Compact,
    Grid,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash, uniffi::Enum)]
#[serde(rename_all = "snake_case")]
pub enum TodaySection {
    ContinueWatching,
    Premieres,
    Tonight,
    Rediscover,
    SeasonReturns,
    Returned,
}

fn default_sections() -> Vec<TodaySection> {
    use TodaySection::*;
    vec![
        ContinueWatching,
        Premieres,
        Tonight,
        Rediscover,
        SeasonReturns,
        Returned,
    ]
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, uniffi::Record)]
pub struct Settings {
    #[serde(default)]
    pub library_layout: LibraryLayout,
    #[serde(default)]
    pub sort_by_rating: bool,
    #[serde(default = "default_sections")]
    pub today_sections: Vec<TodaySection>,
    pub theme: ThemeSettings,
    pub language: Language,
    #[serde(default = "default_navigation_order")]
    pub navigation_order: Vec<NavigationTab>,
    #[serde(default = "notifications_enabled_by_default")]
    pub notifications_enabled: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub spoiler_free: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub premiere_change_notifications: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub weekly_premiere_digest: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub backup_reminders: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub start_on_today: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            library_layout: LibraryLayout::default(),
            sort_by_rating: false,
            today_sections: default_sections(),
            theme: ThemeSettings::default(),
            language: Language::default(),
            navigation_order: default_navigation_order(),
            notifications_enabled: notifications_enabled_by_default(),
            spoiler_free: false,
            premiere_change_notifications: false,
            weekly_premiere_digest: false,
            backup_reminders: false,
            start_on_today: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, uniffi::Enum)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum SeriesStatus {
    #[default]
    Unknown = 0,
    Running = 1,
    Ended = 2,
    ToBeDetermined = 3,
    InDevelopment = 4,
}

impl SeriesStatus {
    fn is_unknown(&self) -> bool {
        *self == Self::Unknown
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, uniffi::Record)]
pub struct Series {
    pub id: u32,
    pub name: String,
    pub overview: String,
    pub first_air_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub poster_url: Option<String>,
    #[serde(default, skip_serializing_if = "SeriesStatus::is_unknown")]
    pub status: SeriesStatus,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub genres: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, uniffi::Record)]
pub struct Episode {
    pub series_id: u32,
    pub season: u32,
    pub number: u32,
    pub name: String,
    pub overview: String,
    pub air_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime_minutes: Option<u32>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, uniffi::Record)]
pub struct EpisodeState {
    pub episode: Episode,
    pub position_minutes: Option<u32>,
    pub skipped: bool,
    pub watched: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct SeriesProgress {
    pub series: Series,
    pub rating: Option<u32>,
    pub watched_count: u32,
    pub skipped_count: u32,
    pub started: bool,
    pub episode_count: u32,
    pub archived: bool,
    pub paused: bool,
    pub pinned: bool,
    pub caught_up: bool,
    pub next_premiere: Option<String>,
    pub label_ids: Vec<u32>,
    pub premiere_policy: PremierePolicy,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, uniffi::Enum)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum PremierePolicy {
    #[default]
    EveryEpisode = 0,
    SeasonPremiere = 1,
    Muted = 2,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct NextEpisode {
    pub series_name: String,
    pub episode: Episode,
    pub deferred_until: Option<String>,
    pub remaining_minutes: Option<u32>,
    pub position_minutes: Option<u32>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, uniffi::Enum)]
#[serde(rename_all = "snake_case")]
pub enum FollowingFilter {
    Active,
    InProgress,
    Completed,
    Archived,
    All,
    Paused,
    CaughtUp,
    Skipped,
}

#[uniffi::export]
pub fn filter_following(
    entries: Vec<SeriesProgress>,
    query: String,
    filter: FollowingFilter,
) -> Vec<SeriesProgress> {
    filter_following_with_label(entries, query, filter, None)
}

#[uniffi::export]
pub fn filter_following_with_label(
    entries: Vec<SeriesProgress>,
    query: String,
    filter: FollowingFilter,
    label_id: Option<u32>,
) -> Vec<SeriesProgress> {
    filter_following_catalog(entries, query, filter, label_id, None, None)
}

#[uniffi::export]
pub fn filter_following_catalog(
    entries: Vec<SeriesProgress>,
    query: String,
    filter: FollowingFilter,
    label_id: Option<u32>,
    status: Option<SeriesStatus>,
    genre: Option<String>,
) -> Vec<SeriesProgress> {
    let query = query.trim().to_lowercase();
    entries
        .into_iter()
        .filter(|entry| {
            let complete = entry.episode_count > 0
                && entry.watched_count + entry.skipped_count == entry.episode_count;
            let active = !entry.archived && !entry.paused;
            let matches_filter = match filter {
                FollowingFilter::Active => active,
                FollowingFilter::InProgress => active && entry.started && !complete,
                FollowingFilter::Completed => active && complete,
                FollowingFilter::Archived => entry.archived,
                FollowingFilter::Paused => !entry.archived && entry.paused,
                FollowingFilter::CaughtUp => active && entry.caught_up,
                FollowingFilter::Skipped => entry.skipped_count > 0,
                FollowingFilter::All => true,
            };
            matches_filter
                && (query.is_empty() || entry.series.name.to_lowercase().contains(&query))
                && label_id.is_none_or(|id| entry.label_ids.contains(&id))
                && status.is_none_or(|status| entry.series.status == status)
                && genre
                    .as_ref()
                    .is_none_or(|genre| entry.series.genres.contains(genre))
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ViewingPlan {
    pub series_name: String,
    pub episodes: Vec<Episode>,
    pub total_minutes: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ViewingOptions {
    pub choices: Vec<NextEpisode>,
    pub plans: Vec<ViewingPlan>,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct Premiere {
    pub series_name: String,
    pub position_minutes: Option<u32>,
    pub remaining_minutes: Option<u32>,
    pub episode: Episode,
    pub watched: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct PremiereChange {
    pub id: u64,
    pub key: EpisodeKey,
    pub series_name: String,
    pub old_date: Option<String>,
    pub new_date: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct BackupStatus {
    pub last_saved_on: Option<String>,
    pub changed: bool,
    pub reminder_due: bool,
}

#[derive(uniffi::Record)]
pub struct BackupExport {
    pub data: Vec<u8>,
    pub revision: u64,
}

#[derive(Clone, Copy, uniffi::Enum)]
pub enum LibraryAction {
    AssignLabel { label_id: u32 },
    Pause,
    Archive,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct TodayOverview {
    pub date: String,
    pub tonight: Option<NextEpisode>,
    pub rediscover: Vec<NextEpisode>,
    pub continuing: Vec<NextEpisode>,
    pub premieres: Vec<Premiere>,
    pub returned: Vec<NextEpisode>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, uniffi::Enum)]
#[serde(rename_all = "snake_case")]
pub enum ViewOptions {
    Following {
        query: String,
        filter: FollowingFilter,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        status: Option<SeriesStatus>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        genre: Option<String>,
    },
    Queue {
        newest_first: bool,
        pinned_only: bool,
        deferred: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct SavedView {
    pub id: u32,
    pub name: String,
    pub label_id: Option<u32>,
    pub options: ViewOptions,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, uniffi::Record)]
pub struct PersonalNote {
    pub series_id: u32,
    pub episode: Option<EpisodeKey>,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct Dashboard {
    pub today: TodayOverview,
    pub season_returns: Vec<SeasonReturn>,
    pub saved_views: Vec<SavedView>,
    pub settings: Settings,
    pub following: Vec<SeriesProgress>,
    pub top_rated: Vec<RankedItem>,
    pub planned: Vec<Series>,
    pub upcoming: Vec<Premiere>,
    pub premiere_changes: Vec<PremiereChange>,
    pub backup_status: BackupStatus,
    pub continue_watching: Vec<NextEpisode>,
    pub labels: Vec<SeriesLabel>,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct SeriesLabel {
    pub id: u32,
    pub name: String,
}

#[derive(uniffi::Object)]
pub struct DeferralUndo {
    key: EpisodeKey,
    until: String,
    previous: Option<String>,
}

#[derive(uniffi::Object)]
pub struct BulkWatchUndo {
    series_id: u32,
    revision: Vec<u8>,
    marked: bool,
    episodes: Vec<(u32, u32, Option<String>)>,
    progress: Vec<progress::Bookmark>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Hash, uniffi::Record)]
pub struct EpisodeKey {
    pub series_id: u32,
    pub season: u32,
    pub number: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum WatchHistoryFilter {
    ThisWeek,
    All,
    Undated,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct WatchHistoryEntry {
    pub key: EpisodeKey,
    pub series_name: String,
    pub episode_name: String,
    pub watched_on: Option<String>,
    pub rewatch_id: Option<String>,
    pub runtime_minutes: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct LibraryMatch {
    pub series_id: u32,
    pub series_name: String,
    pub archived: bool,
    pub planned: bool,
    pub episode: Option<EpisodeKey>,
    pub episode_name: Option<String>,
    pub note: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum HistoryPeriod {
    Month,
    Year,
    Custom { start: String, end: String },
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct PeriodHistory {
    pub start: String,
    pub end: String,
    pub first_viewings: u32,
    pub repeat_viewings: u32,
    pub known_minutes: u64,
    pub unknown_durations: u32,
    pub entries: Vec<WatchHistoryEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct WatchStatistics {
    pub total: u32,
    pub this_month: u32,
    pub undated: u32,
    pub weeks: Vec<WatchWeek>,
    pub top_series: Vec<WatchedSeriesCount>,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct WatchWeek {
    pub starts_on: String,
    pub count: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct WatchedSeriesCount {
    pub series_id: u32,
    pub series_name: String,
    pub count: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct BackupPreview {
    pub series_added: u32,
    pub series_replaced: u32,
    pub series_removed: u32,
    pub watched_added: u32,
    pub watched_replaced: u32,
    pub watched_removed: u32,
    pub dates_filled: u32,
    pub date_conflicts: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Catalog {
    series: Series,
    episodes: Vec<Episode>,
    #[serde(default, skip_serializing_if = "is_false")]
    archived: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
}

impl Series {
    fn validate(&self) -> Result<()> {
        if self.id == 0
            || self.name.trim().is_empty()
            || !valid_air_date(&self.first_air_date)
            || self.genres.len() > 32
            || self.genres.iter().any(|genre| !valid_genre(genre))
        {
            return Err(CoreError::InvalidItem);
        }
        Ok(())
    }
}

impl Catalog {
    fn validate(&self) -> Result<()> {
        self.series.validate()?;
        let mut seen = std::collections::HashSet::new();
        let valid_episodes = self.episodes.iter().all(|episode| {
            episode.series_id == self.series.id
                && episode.number > 0
                && valid_air_date(&episode.air_date)
                && episode.runtime_minutes.is_none_or(valid_runtime)
                && seen.insert((episode.season, episode.number))
        });
        if valid_episodes {
            Ok(())
        } else {
            Err(CoreError::InvalidItem)
        }
    }
}

#[derive(uniffi::Object)]
pub struct Tracker {
    store: store::Store,
    catalog: tvmaze::Client,
}

#[uniffi::export]
impl Tracker {
    #[uniffi::constructor]
    pub fn open(database_path: String) -> Result<Self> {
        Ok(Self {
            store: store::Store::open(PathBuf::from(database_path))?,
            catalog: tvmaze::Client::new()?,
        })
    }

    pub fn dashboard(&self, today: String) -> Result<Dashboard> {
        let date = parse_date(&today)?;
        let end = date
            .checked_add_days(Days::new(90))
            .ok_or(CoreError::InvalidDate)?;
        self.store.dashboard(&today, &end.to_string())
    }

    pub fn dashboard_with_calendar(
        &self,
        today: String,
        week_only: bool,
        hide_paused: bool,
    ) -> Result<Dashboard> {
        let start = parse_date(&today)?;
        let end = start
            .checked_add_days(Days::new(if week_only { 6 } else { 89 }))
            .ok_or(CoreError::InvalidDate)?;
        self.store
            .dashboard_with_calendar(&today, &end.to_string(), hide_paused)
    }

    pub fn settings(&self) -> Result<Settings> {
        self.store.settings()
    }

    pub fn set_settings(&self, settings: Settings) -> Result<()> {
        self.store.set_settings(&validated_settings(settings)?)
    }

    pub fn search(&self, query: String) -> Result<Vec<Series>> {
        self.catalog.search(query.trim())
    }

    pub fn shared_series(&self, text: String) -> Result<Series> {
        let id = tvmaze::shared_show_id(&text).ok_or(CoreError::InvalidItem)?;
        self.catalog.show(id)
    }

    pub fn follow(&self, id: u32, today: String) -> Result<()> {
        parse_date(&today)?;
        let catalog = self.catalog.catalog(id)?;
        self.store.save_catalog(&catalog, &today, true)
    }

    pub fn save_for_later(&self, series: Series) -> Result<()> {
        if !tvmaze::is_tvmaze(series.id) {
            return Err(CoreError::InvalidItem);
        }
        series.validate()?;
        self.store.save_for_later(&series)
    }

    pub fn remove_planned(&self, id: u32) -> Result<()> {
        self.store.remove_planned(id)
    }

    pub fn relink(&self, legacy_id: u32, tvmaze_id: u32, today: String) -> Result<()> {
        parse_date(&today)?;
        if legacy_id == 0 || legacy_id >= tvmaze::ID_NAMESPACE {
            return Err(CoreError::InvalidItem);
        }
        let catalog = self.catalog.catalog(tvmaze_id)?;
        self.store.relink(legacy_id, &catalog, &today)
    }

    pub fn unfollow(&self, id: u32) -> Result<()> {
        self.store.unfollow(id)
    }

    pub fn episodes(&self, id: u32) -> Result<Vec<EpisodeState>> {
        self.store.episodes(id)
    }

    pub fn ratings(&self, id: u32) -> Result<Vec<Rating>> {
        self.store.ratings(id)
    }

    pub fn set_rating(
        &self,
        id: u32,
        season: Option<u32>,
        number: Option<u32>,
        score: Option<u32>,
    ) -> Result<()> {
        self.store.set_rating(id, season, number, score)
    }

    pub fn set_episode_position(&self, key: EpisodeKey, minutes: u32) -> Result<()> {
        self.store
            .set_bookmark(&key, (minutes > 0).then_some(minutes))
    }

    pub fn set_skipped(&self, key: EpisodeKey, skipped: bool) -> Result<()> {
        self.store.set_bookmark(&key, skipped.then_some(0))
    }

    pub fn year_review(&self, year: i32) -> Result<YearReview> {
        self.store.year_review(year)
    }

    pub fn pending_season_returns(&self) -> Result<Vec<SeasonReturn>> {
        self.store.pending_season_returns()
    }

    pub fn acknowledge_season_return(&self, id: u32, season: u32) -> Result<()> {
        self.store.acknowledge_season_return(id, season)
    }

    pub fn set_watched(&self, key: EpisodeKey, watched: bool) -> Result<()> {
        self.store.set_watched(&key, watched, None)
    }

    pub fn set_watched_on(&self, key: EpisodeKey, watched: bool, today: String) -> Result<()> {
        parse_date(&today)?;
        self.store.set_watched(&key, watched, Some(&today))
    }

    pub fn continue_watching(&self, today: String, limit: u32) -> Result<Vec<NextEpisode>> {
        parse_date(&today)?;
        self.store.continue_watching(&today, limit)
    }

    pub fn new_episodes(&self, today: String, newest_first: bool) -> Result<Vec<NextEpisode>> {
        parse_date(&today)?;
        self.store.new_episodes(&today, newest_first)
    }

    pub fn new_episodes_filtered(
        &self,
        today: String,
        newest_first: bool,
        pinned_only: bool,
    ) -> Result<Vec<NextEpisode>> {
        parse_date(&today)?;
        self.store
            .new_episodes_filtered(&today, newest_first, pinned_only)
    }

    pub fn new_episodes_with_label(
        &self,
        today: String,
        newest_first: bool,
        pinned_only: bool,
        label_id: Option<u32>,
    ) -> Result<Vec<NextEpisode>> {
        parse_date(&today)?;
        self.store
            .new_episodes_with_label(&today, newest_first, pinned_only, label_id)
    }

    pub fn deferred_episodes(
        &self,
        today: String,
        newest_first: bool,
        pinned_only: bool,
        label_id: Option<u32>,
    ) -> Result<Vec<NextEpisode>> {
        parse_date(&today)?;
        self.store
            .queue(&today, newest_first, pinned_only, label_id, true)
    }

    pub fn defer_with_undo(
        &self,
        key: EpisodeKey,
        until: Option<String>,
        today: String,
    ) -> Result<Arc<DeferralUndo>> {
        parse_date(&today)?;
        let until = match until {
            Some(date) => {
                parse_date(&date)?;
                date
            }
            None => planning::next_weekend(&today)?,
        };
        self.store.defer_with_undo(key, until, &today).map(Arc::new)
    }

    pub fn undo_deferral(&self, undo: Arc<DeferralUndo>) -> Result<()> {
        self.store.undo_deferral(&undo)
    }

    pub fn defer_episode(&self, key: EpisodeKey, until: String, today: String) -> Result<()> {
        parse_date(&today)?;
        parse_date(&until)?;
        self.store.set_deferral(&key, Some(&until), &today)
    }

    pub fn defer_to_weekend(&self, key: EpisodeKey, today: String) -> Result<()> {
        let until = planning::next_weekend(&today)?;
        self.defer_episode(key, until, today)
    }

    pub fn resume_episode(&self, key: EpisodeKey, today: String) -> Result<()> {
        parse_date(&today)?;
        self.store.set_deferral(&key, None, &today)
    }

    pub fn watch_history(
        &self,
        today: String,
        filter: WatchHistoryFilter,
    ) -> Result<Vec<WatchHistoryEntry>> {
        let date = parse_date(&today)?;
        let week = match filter {
            WatchHistoryFilter::ThisWeek => Some(
                date.checked_sub_days(Days::new(u64::from(date.weekday().num_days_from_monday())))
                    .ok_or(CoreError::InvalidDate)?
                    .to_string(),
            ),
            WatchHistoryFilter::All | WatchHistoryFilter::Undated => None,
        };
        self.store.watch_history(
            week.as_deref(),
            &today,
            filter == WatchHistoryFilter::Undated,
        )
    }

    pub fn search_library(&self, query: String, spoiler_free: bool) -> Result<Vec<LibraryMatch>> {
        self.store.search_library(&query, spoiler_free)
    }

    pub fn episodes_within(&self, today: String, minutes: u32) -> Result<Vec<NextEpisode>> {
        parse_date(&today)?;
        if !valid_runtime(minutes) {
            return Err(CoreError::InvalidItem);
        }
        self.store.episodes_within(&today, minutes)
    }

    pub fn viewing_options(&self, today: String, minutes: u32) -> Result<ViewingOptions> {
        parse_date(&today)?;
        if !valid_runtime(minutes) {
            return Err(CoreError::InvalidItem);
        }
        self.store.viewing_options(&today, minutes)
    }

    pub fn history_for_period(
        &self,
        today: String,
        period: HistoryPeriod,
    ) -> Result<PeriodHistory> {
        let today = parse_date(&today)?;
        let (start, end) = match period {
            HistoryPeriod::Month => (today.with_day(1).ok_or(CoreError::InvalidDate)?, today),
            HistoryPeriod::Year => (today.with_ordinal(1).ok_or(CoreError::InvalidDate)?, today),
            HistoryPeriod::Custom { start, end } => (parse_date(&start)?, parse_date(&end)?),
        };
        if start > end || end > today {
            return Err(CoreError::InvalidDate);
        }
        let start = start.to_string();
        let end = end.to_string();
        let entries = self.store.watch_history(Some(&start), &end, false)?;
        Ok(PeriodHistory {
            start,
            end,
            first_viewings: entries
                .iter()
                .filter(|entry| entry.rewatch_id.is_none())
                .count() as u32,
            repeat_viewings: entries
                .iter()
                .filter(|entry| entry.rewatch_id.is_some())
                .count() as u32,
            known_minutes: entries
                .iter()
                .filter_map(|entry| entry.runtime_minutes.map(u64::from))
                .sum(),
            unknown_durations: entries
                .iter()
                .filter(|entry| entry.runtime_minutes.is_none())
                .count() as u32,
            entries,
        })
    }

    pub fn record_rewatch(&self, key: EpisodeKey, today: String) -> Result<String> {
        parse_date(&today)?;
        self.store.record_rewatch(&key, &today)
    }

    pub fn update_rewatch_date(
        &self,
        id: String,
        date: Option<String>,
        today: String,
    ) -> Result<()> {
        validate_watch_date(date.as_deref(), &today)?;
        self.store.update_rewatch(&id, date.as_deref())
    }

    pub fn remove_rewatch(&self, id: String) -> Result<()> {
        self.store.remove_rewatch(&id)
    }

    pub fn series_notes(&self, series_id: u32) -> Result<Vec<PersonalNote>> {
        self.store.series_notes(series_id)
    }

    pub fn set_note(&self, note: PersonalNote) -> Result<()> {
        self.store.set_note(&note)
    }

    pub fn save_view(&self, name: String, label: Option<u32>, options: ViewOptions) -> Result<()> {
        self.store.save_view(&name, label, &options)
    }

    pub fn remove_view(&self, id: u32) -> Result<()> {
        self.store.remove_view(id)
    }

    pub fn watch_statistics(&self, today: String) -> Result<WatchStatistics> {
        self.store.watch_statistics(parse_date(&today)?)
    }

    pub fn update_watch_date(
        &self,
        key: EpisodeKey,
        date: Option<String>,
        today: String,
    ) -> Result<()> {
        validate_watch_date(date.as_deref(), &today)?;
        self.store.update_watch_date(&key, date.as_deref())
    }

    pub fn watch_with_undo(
        &self,
        key: EpisodeKey,
        today: String,
    ) -> Result<Option<Arc<BulkWatchUndo>>> {
        parse_date(&today)?;
        Ok(self.store.watch_with_undo(&key, &today)?.map(Arc::new))
    }

    pub fn mark_episode_watched(&self, key: EpisodeKey) -> Result<bool> {
        self.store.mark_episode_watched(&key, None)
    }

    pub fn mark_episode_watched_on(&self, key: EpisodeKey, today: String) -> Result<bool> {
        parse_date(&today)?;
        self.store.mark_episode_watched(&key, Some(&today))
    }

    pub fn mark_watched_through(&self, key: EpisodeKey) -> Result<()> {
        self.store.mark_watched_through(&key, None)
    }

    pub fn mark_watched_through_on(&self, key: EpisodeKey, today: String) -> Result<()> {
        parse_date(&today)?;
        self.store.mark_watched_through(&key, Some(&today))
    }

    pub fn mark_watched_through_with_undo(
        &self,
        key: EpisodeKey,
        today: String,
    ) -> Result<Option<Arc<BulkWatchUndo>>> {
        parse_date(&today)?;
        self.store
            .change_watched_through(&key, Some(&today))
            .map(|undo| undo.map(Arc::new))
    }

    pub fn set_episodes_watched_with_undo(
        &self,
        id: u32,
        season: Option<u32>,
        watched: bool,
        today: String,
    ) -> Result<Option<Arc<BulkWatchUndo>>> {
        parse_date(&today)?;
        self.store
            .change_watched(id, season, watched, Some(&today))
            .map(|undo| undo.map(Arc::new))
    }

    pub fn undo_bulk_watch(&self, undo: Arc<BulkWatchUndo>) -> Result<()> {
        self.store.undo_bulk_watch(&undo)
    }

    pub fn create_label(&self, name: String) -> Result<()> {
        self.store.create_label(&name)
    }

    pub fn rename_label(&self, id: u32, name: String) -> Result<()> {
        self.store.rename_label(id, &name)
    }

    pub fn delete_label(&self, id: u32) -> Result<()> {
        self.store.delete_label(id)
    }

    pub fn set_series_label(&self, series_id: u32, label_id: u32, assigned: bool) -> Result<()> {
        self.store.set_series_label(series_id, label_id, assigned)
    }

    pub fn apply_library_action(&self, series_ids: Vec<u32>, action: LibraryAction) -> Result<()> {
        self.store.apply_library_action(&series_ids, action)
    }

    pub fn set_premiere_policy(&self, id: u32, policy: PremierePolicy) -> Result<()> {
        self.store.set_premiere_policy(id, policy)
    }

    pub fn set_archived(&self, id: u32, archived: bool) -> Result<()> {
        self.store.set_archived(id, archived)
    }

    pub fn set_paused(&self, id: u32, paused: bool) -> Result<()> {
        self.store.set_paused(id, paused)
    }

    pub fn set_pinned(&self, id: u32, pinned: bool) -> Result<()> {
        self.store.set_pinned(id, pinned)
    }

    pub fn mark_all_watched(&self, id: u32) -> Result<()> {
        self.store.mark_episodes_watched(id, None, None)
    }

    pub fn mark_season_watched(&self, id: u32, season: u32) -> Result<()> {
        self.store.mark_episodes_watched(id, Some(season), None)
    }

    pub fn set_episodes_watched(&self, id: u32, season: Option<u32>, watched: bool) -> Result<()> {
        if watched {
            self.store.mark_episodes_watched(id, season, None)
        } else {
            self.store.mark_episodes_unwatched(id, season)
        }
    }

    pub fn set_episodes_watched_on(
        &self,
        id: u32,
        season: Option<u32>,
        watched: bool,
        today: String,
    ) -> Result<()> {
        parse_date(&today)?;
        if watched {
            self.store.mark_episodes_watched(id, season, Some(&today))
        } else {
            self.store.mark_episodes_unwatched(id, season)
        }
    }

    pub fn watched_seasons(&self, id: u32) -> Result<Vec<u32>> {
        self.store.watched_seasons(id)
    }

    pub fn poster_for_series(&self, id: u32, url: Option<String>) -> Result<Option<Vec<u8>>> {
        if !tvmaze::is_tvmaze(id) {
            return Ok(None);
        }
        let url = match url {
            Some(url) => Some(url),
            None => match self.store.poster_url(id)? {
                Some(Some(url)) => tvmaze::clean_poster_url(&url),
                Some(None) => {
                    let url = self.catalog.lookup_poster(id)?;
                    self.store.save_poster_if_unknown(id, url.as_deref())?;
                    url
                }
                None => None,
            },
        };
        url.map(|url| self.catalog.poster(&url)).transpose()
    }

    pub fn refresh(&self, id: u32, today: String) -> Result<()> {
        parse_date(&today)?;
        self.refresh_catalog(id, &today)
    }

    pub fn refresh_due(&self, today: String) -> Result<()> {
        parse_date(&today)?;
        self.refresh_series(&today, self.store.due(&today)?)
    }

    pub fn refresh_calendar(&self, today: String) -> Result<()> {
        parse_date(&today)?;
        self.refresh_series(&today, self.store.refreshable(None)?)
    }

    fn refresh_series(&self, today: &str, ids: Vec<u32>) -> Result<()> {
        let mut first_error = None;
        for id in ids {
            if let Err(error) = self.refresh_catalog(id, today) {
                if matches!(error, CoreError::Network) {
                    return Err(error);
                }
                first_error.get_or_insert(error);
            }
        }
        match first_error {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    pub fn check_todays_premieres(&self, today: String) -> Result<Vec<Premiere>> {
        parse_date(&today)?;
        self.store.premieres(&today, &today, true)
    }

    pub fn weekly_premieres(&self, today: String) -> Result<Vec<Premiere>> {
        let end = parse_date(&today)?
            .checked_add_days(Days::new(6))
            .ok_or(CoreError::InvalidDate)?;
        self.store.weekly_premieres(&today, &end.to_string())
    }

    pub fn pending_premiere_changes(&self, today: String) -> Result<Vec<PremiereChange>> {
        parse_date(&today)?;
        self.store.pending_premiere_changes(&today)
    }

    pub fn mark_premiere_change_notified(&self, id: u64) -> Result<()> {
        self.store.mark_premiere_change_notified(id)
    }

    pub fn mark_notified(&self, key: EpisodeKey, today: String) -> Result<()> {
        parse_date(&today)?;
        self.store.mark_notified(&key, &today)
    }

    pub fn export_calendar(
        &self,
        today: String,
        episode: Option<EpisodeKey>,
        hide_paused: bool,
    ) -> Result<Vec<u8>> {
        let start = parse_date(&today)?;
        let entries = if let Some(key) = episode {
            vec![self.store.premiere_by_key(&key)?]
        } else {
            let end = start
                .checked_add_days(Days::new(6))
                .ok_or(CoreError::InvalidDate)?;
            self.store
                .calendar_premieres(&today, &end.to_string(), hide_paused)?
        };
        exports::calendar(&entries)
    }

    pub fn export_watch_history_csv(&self, today: String) -> Result<Vec<u8>> {
        let entries = self.watch_history(today, WatchHistoryFilter::All)?;
        Ok(exports::watch_history(&entries))
    }

    pub fn export_backup(&self) -> Result<Vec<u8>> {
        self.store.export_backup()
    }

    pub fn prepare_backup(&self) -> Result<BackupExport> {
        self.store.prepare_backup()
    }

    pub fn record_backup_saved(&self, revision: u64, today: String) -> Result<()> {
        parse_date(&today)?;
        self.store.record_backup_saved(revision, &today)
    }

    pub fn backup_status(&self, today: String) -> Result<BackupStatus> {
        parse_date(&today)?;
        self.store.backup_status(&today)
    }

    pub fn record_backup_reminder(&self, today: String) -> Result<()> {
        parse_date(&today)?;
        self.store.record_backup_reminder(&today)
    }

    pub fn import_backup(&self, data: Vec<u8>, merge: bool) -> Result<()> {
        self.store.import_backup(&data, merge)
    }

    pub fn preview_backup(&self, data: Vec<u8>, merge: bool) -> Result<BackupPreview> {
        self.store.preview_backup(&data, merge)
    }

    pub fn import_reviewed_backup(
        &self,
        data: Vec<u8>,
        merge: bool,
        reviewed: BackupPreview,
    ) -> Result<Option<BackupPreview>> {
        self.store.import_reviewed_backup(&data, merge, &reviewed)
    }

    pub fn fetch_webdav_backup(
        &self,
        url: String,
        username: String,
        password: String,
    ) -> Result<Vec<u8>> {
        webdav::download(&url, &username, &password)
    }

    pub fn upload_webdav(&self, url: String, username: String, password: String) -> Result<()> {
        webdav::upload(&url, &username, &password, self.export_backup()?)
    }

    pub fn save_webdav_backup(
        &self,
        url: String,
        username: String,
        password: String,
        today: String,
    ) -> Result<()> {
        parse_date(&today)?;
        let backup = self.prepare_backup()?;
        webdav::upload(&url, &username, &password, backup.data)?;
        self.record_backup_saved(backup.revision, today)
    }

    pub fn download_webdav(
        &self,
        url: String,
        username: String,
        password: String,
        merge: bool,
    ) -> Result<()> {
        let data = self.fetch_webdav_backup(url, username, password)?;
        self.import_backup(data, merge)
    }
}

impl Tracker {
    fn refresh_catalog(&self, id: u32, today: &str) -> Result<()> {
        let catalog = self.catalog.catalog(id)?;
        self.store.save_catalog(&catalog, today, false)
    }
}

fn parse_date(value: &str) -> Result<NaiveDate> {
    let date = NaiveDate::parse_from_str(value, "%Y-%m-%d").map_err(|_| CoreError::InvalidDate)?;
    if date.to_string() == value && value.len() == 10 && !value.starts_with("0000") {
        Ok(date)
    } else {
        Err(CoreError::InvalidDate)
    }
}

fn validate_watch_date(date: Option<&str>, today: &str) -> Result<()> {
    let today = parse_date(today)?;
    if let Some(value) = date {
        if parse_date(value)? > today {
            return Err(CoreError::InvalidDate);
        }
    }
    Ok(())
}

fn valid_runtime(minutes: u32) -> bool {
    (1..=1440).contains(&minutes)
}

fn valid_genre(genre: &str) -> bool {
    genre == genre.trim()
        && !genre.is_empty()
        && genre.chars().count() <= 50
        && !genre.chars().any(char::is_control)
}

fn valid_air_date(date: &Option<String>) -> bool {
    date.as_deref().is_none_or(|date| parse_date(date).is_ok())
}

fn clean_air_date(date: Option<String>) -> Option<String> {
    date.filter(|date| parse_date(date).is_ok())
}

#[uniffi::export]
pub fn normalize_accent(value: String) -> Result<String> {
    let value = value.trim();
    let digits = value.strip_prefix('#').unwrap_or(value);
    if digits.len() == 6 && digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Ok(format!("#{}", digits.to_ascii_uppercase()))
    } else {
        Err(CoreError::InvalidAccent)
    }
}

fn validated_settings(mut settings: Settings) -> Result<Settings> {
    settings.theme.accent_hex = normalize_accent(settings.theme.accent_hex)?;
    let mut sections = std::collections::HashSet::new();
    settings
        .today_sections
        .retain(|item| sections.insert(*item));
    if settings.today_sections.is_empty() {
        settings.today_sections = default_sections();
    }
    if settings.navigation_order.len() != DEFAULT_NAVIGATION_ORDER.len()
        || !DEFAULT_NAVIGATION_ORDER
            .iter()
            .all(|tab| settings.navigation_order.contains(tab))
    {
        settings.navigation_order = default_navigation_order();
    }
    Ok(settings)
}

#[uniffi::export]
pub fn accent_uses_dark_text(value: String) -> Result<bool> {
    let hex = normalize_accent(value)?;
    let rgb = u32::from_str_radix(&hex[1..], 16).map_err(|_| CoreError::InvalidAccent)?;
    let linear = |shift: u32| {
        let srgb = f64::from((rgb >> shift) & 255) / 255.0;
        if srgb <= 0.04045 {
            srgb / 12.92
        } else {
            ((srgb + 0.055) / 1.055).powf(2.4)
        }
    };
    let luminance = 0.2126 * linear(16) + 0.7152 * linear(8) + 0.0722 * linear(0);
    Ok((luminance + 0.05) / 0.05 >= 1.05 / (luminance + 0.05))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn older_settings_keep_the_existing_navigation_and_notification_defaults() -> Result<()> {
        let stored = r##"{"theme":{"mode":"dark","accent_hex":"#708090"},"language":"cs"}"##;
        let settings: Settings = serde_json::from_str(stored).map_err(|_| CoreError::Database)?;
        assert_eq!(settings.theme.mode, ThemeMode::Dark);
        assert_eq!(settings.language, Language::Cs);
        assert_eq!(settings.navigation_order, DEFAULT_NAVIGATION_ORDER);
        assert!(settings.notifications_enabled);
        Ok(())
    }

    #[test]
    fn validates_navigation_order_without_changing_the_notification_preference() -> Result<()> {
        let mut settings = Settings {
            navigation_order: vec![NavigationTab::Search; 4],
            notifications_enabled: false,
            ..Settings::default()
        };
        assert_eq!(
            validated_settings(settings.clone())?.navigation_order,
            DEFAULT_NAVIGATION_ORDER
        );
        settings.navigation_order = DEFAULT_NAVIGATION_ORDER.into_iter().rev().collect();
        assert_eq!(validated_settings(settings.clone())?, settings);
        Ok(())
    }

    #[test]
    fn validates_accent_and_chooses_maximum_contrast() -> Result<()> {
        assert_eq!(normalize_accent("  f97316 ".into())?, "#F97316");
        assert_eq!(
            normalize_accent("#123".into()),
            Err(CoreError::InvalidAccent)
        );
        assert_eq!(
            normalize_accent("#00XX00".into()),
            Err(CoreError::InvalidAccent)
        );
        assert!(accent_uses_dark_text("#F97316".into())?);
        assert!(accent_uses_dark_text("#FFFFFF".into())?);
        assert!(!accent_uses_dark_text("#000000".into())?);
        assert!(accent_uses_dark_text("#777777".into())?);
        assert!(!accent_uses_dark_text("#757575".into())?);
        Ok(())
    }

    #[test]
    fn validates_canonical_dates_and_leap_days() {
        assert!(parse_date("2024-02-29").is_ok());
        assert!(parse_date("2025-02-29").is_err());
        assert!(parse_date("2026-2-01").is_err());
        assert!(parse_date("0000-01-01").is_err());
    }
}
