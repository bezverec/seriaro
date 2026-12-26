# Seriaro

Seriaro is an Android app for tracking TV shows and watched episodes. It gets show and premiere information from the public TVmaze catalog. Your watchlist, viewing history, and settings are stored on your device. The app is licensed under GPL-3.0-or-later.

## What's new in 0.4.0

- **Choose a library view.** In **Following → ⋮ → Library view**, choose cards, a compact list, or a poster grid. Use **Filters** to search and narrow the list. Hold a show to start a bulk selection, or choose **Select series** from the menu.
- **Update episodes quickly.** Swipe right to mark an episode as watched. Swipe left on an available episode to defer it until the weekend. Either change can be undone. You can also use the watch button and **⋮**, including a custom deferral date. Tap an episode in a show to expand its summary. Hold it to open the menu.
- **Personalize Today.** In **Settings → Today sections**, choose what appears and in which order. Empty sections stay hidden. Tonight’s pick uses your own library, and shows you last watched at least 30 days ago can reappear after a break.
- **Rate shows, seasons, and episodes.** Use the corresponding **⋮** menu to set or remove a score from 1 to 10. **Library view** can sort shows by personal rating. **Watch statistics** lists your five highest-rated shows.

## Features introduced in 0.3.0

- **Resume an episode.** Open an unwatched episode, choose **Set position**, and enter the number of minutes you watched. Enter 0 to clear the position. When TVmaze provides a runtime, **Today** and the home screen widget show the time left. A 45-minute episode paused at minute 23 fits a 22-minute evening plan.
- **Skip an episode or a special.** Skipped episodes stay out of the queue, evening plans, and viewing statistics. They count toward finishing a series for archiving. Use **Skipped** in Following to find affected shows, then select **Skipped** in the season selector to see every skipped episode and undo a skip.
- **Catch a returning show.** When TVmaze lists episodes for a new season of an archived show, **Today** offers a one-tap return to your active list. With premiere notifications enabled, unmuted shows can alert you once per new season, even before an air date is known.
- **Look back on the year.** Open **Watch history → Watch statistics** to browse annual viewing time, the daily activity grid, longest streak, top series, and genres. Dated rewatches count. Missing runtimes are reported separately. **Save as PNG** writes the summary to a location you choose. **Share image** asks for confirmation before opening the Android app chooser. Only the image of the annual summary is shared.

## Screenshots

| Today | Episode tracking | Year in review |
| --- | --- | --- |
| <img src="https://github.com/bezverec/seriaro/releases/download/v0.3.0/seriaro-today.png" width="240" alt="A new season in the archive and 22 minutes left in a partially watched episode"> | <img src="https://github.com/bezverec/seriaro/releases/download/v0.3.0/seriaro-episodes.png" width="240" alt="Episode progress and a skipped episode with an undo action"> | <img src="https://github.com/bezverec/seriaro/releases/download/v0.3.0/seriaro-year.png" width="240" alt="Annual viewing calendar, longest streak, top series and genres"> |

These screenshots show version 0.3.0 with fictional shows and sample viewing history.

## Build

Gradle uses Temurin 27 as its build JVM. You can use JDK 21 to launch Gradle and run `sdkmanager`. The build also requires Rust 1.100.0 with the components listed in `rust-toolchain.toml`, plus the Android SDK. Use `sdkmanager` to install the required packages.

```sh
sdkmanager 'platforms;android-37.1' 'build-tools;36.0.0' 'ndk;28.2.13676358' platform-tools
export ANDROID_HOME=/path/to/android-sdk
cargo fmt --manifest-path core-rust/Cargo.toml --check
cargo test --manifest-path core-rust/Cargo.toml --locked
cargo clippy --manifest-path core-rust/Cargo.toml --locked --all-targets --all-features -- -D warnings
./android-app/gradlew :app:assembleDebug
```

The debug APK is written to `android-app/app/build/outputs/apk/debug/app-debug.apk`. Gradle generates the UniFFI Kotlin bindings and builds Rust for `armeabi-v7a`, `arm64-v8a`, and `x86_64`. The `gradlew` script downloads a pinned Gradle distribution and checks its SHA-256 digest. To use an existing Gradle 9.9.2 installation, set `SERIES_GRADLE` to its executable.

## Usage

- Open **Search** to find a TV show and add it to your watchlist. The public TVmaze API requires neither an account nor an API key. Show titles and descriptions come from the catalog. In Settings, you can switch the app language to Czech, English, Esperanto, Korean, Ukrainian, or Klingon. The Klingon interface uses Latin script and ISO date formatting.
- After upgrading from version 0.1.0, open a previously saved show and select **Link to TVmaze**. Choose the matching show and confirm the transfer of your viewing history by season and episode number. You can still import older JSON v1 backups.
- Catalog data comes from TVmaze under CC BY-SA 4.0. The app converts HTML descriptions to plain text. [TVmaze](https://www.tvmaze.com/) · [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/)
- On a show's details screen, you can mark individual episodes, a selected season, or all loaded episodes as watched, including upcoming episodes. You can clear watched marks for an episode, a season, the specials, or the entire show. You can archive a show after watching or skipping each loaded episode and restore it to your active watchlist at any time. Under **Following**, you can combine the status filter with a title search.
- Open **Today** for premieres, deferred episodes that are back in your queue, and shows you can continue. Choose **Time to watch** to plan a run of consecutive episodes. A missing runtime or a deferral stops the plan.
- Pin, pause, or label shows, filter by genre or status, and save frequently used views. Search your library offline by title, episode code, or personal note. Spoiler-free mode hides unwatched episode titles and summaries. Share a TVmaze show link to Seriaro to preview it or save it for later.
- Log rewatches, edit viewing dates, and export your history as CSV. Export individual premieres or the upcoming week from the calendar. Weekly digests and schedule change alerts are optional.
- You can reorder the top bar buttons in **Settings**. The calendar displays dates from TVmaze, and WorkManager checks for premieres about every six hours as Android scheduling allows. You can turn local alerts on or off under **Settings → Premiere notifications**. Android notification permission is also required.
- You can save and open JSON v1 backups through the Android file picker. For WebDAV, enter the full HTTPS URL of the backup file, such as `https://cloud.example/remote.php/dav/files/jan/series.json`, your username, and your password or app password. The server must present a trusted TLS certificate. The app encrypts your password using Android Keystore.
- Merging adds missing shows and episodes, combines watched episodes, and preserves your local settings. Overwriting restores the contents and settings from the backup. JSON v1 backups include offline catalog data, saved positions, skipped episodes, personal ratings, library layout, Today preferences, and the season each show had reached when archived. Merging keeps existing local ratings. Older backups remain readable. When merging, watched marks take precedence over a skip or position, and existing local positions and skips take precedence over imported ones.

## F-Droid build status

Cargo builds Rust dependencies from source using `Cargo.lock`. The Android build uses published AndroidX, Kotlin, and JNA packages from Maven repositories. A separate build is still needed to verify that these dependencies can be built from source and that the release APK is reproducible. The source tree contains no bundled binary libraries or Gradle wrapper JAR.

### F-Droid on GitHub Pages

The F-Droid repository is hosted on GitHub Pages and deployed through GitHub Actions. [Seriaro F-Droid repository](https://bezverec.github.io/seriaro/fdroid/repo)

Place the latest signed APK with application ID `org.seriaro.android` in `keys/repo/` and move previous APKs out of that directory. In the `keys` directory, generate a signed index and package the public files.

```sh
fdroid update
tar --hard-dereference -czf fdroid-pages.tar.gz --transform='s,^repo,fdroid/repo,' repo
```

Attach `fdroid-pages.tar.gz` to a published GitHub release. Run the **Publish F-Droid repository** workflow with that release's tag to deploy the repository to GitHub Pages. Keep the signing keys and password-bearing configuration in your local `keys` directory.

Android treats `org.seriaro.android` as a separate app. To transfer your watchlist, viewing history, and settings, export a JSON backup from the previous app and import it into the new one. Enter your WebDAV credentials again.
