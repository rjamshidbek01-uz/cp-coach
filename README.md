# CP Coach

A personal competitive programming coach for **Windows 10/11**. It plans training around your timetable, collects real problems and contests from public sources, tracks attempts honestly (independent vs. assisted), gives AI hints one level at a time, and reports progress from your own data.

It is built for one user preparing for the **Uzbekistan IOI TST 2 (February 2027)**, with Codeforces Expert (1600) as a secondary goal. All of these defaults can be changed in Settings.

- Runs in the system tray: reminders, background sync and a compact "today" view.
- Your training data stays on your machine (SQLite in `%APPDATA%\com.cpcoach.desktop`). It works offline, except for sync and AI. The only exception is **anonymous usage analytics**, which send a few usage events to PostHog. They are on by default and can be turned off with one click; see [Privacy and analytics](#privacy-and-analytics).
- No fake data. Problems and contests come from the platforms or from your own imports, and manually entered contests are always marked *unverified*.

---

## Screenshots

![Dashboard](docs/screenshots/dashboard.png)

| | |
|---|---|
| ![Training plan](docs/screenshots/plan.png) **Training plan** built around your timetable | ![Recommended problems](docs/screenshots/problems.png) **Recommended problems** with the reason for each pick |
| ![Contest calendar](docs/screenshots/contests.png) **Contest calendar** from Codeforces, AtCoder and DMOJ | ![Contest history](docs/screenshots/contest-analysis.png) **Contest history** and post-contest analysis |
| ![Sessions](docs/screenshots/sessions.png) **Sessions** with honest independent / assisted tracking | ![Analytics](docs/screenshots/analytics.png) **Analytics** of your own progress |
| ![Weaknesses](docs/screenshots/weaknesses.png) **Weaknesses & reports** | ![Knowledge graph](docs/screenshots/graph.png) **Knowledge graph** of topics |
| ![Notebook](docs/screenshots/notebook.png) **Notebook** with spaced-repetition recall | ![Timetable](docs/screenshots/timetable.png) **Timetable** of school and fixed commitments |
| ![Focus mode](docs/screenshots/focus.png) **Focus mode** work/break timer | ![Sources & sync](docs/screenshots/sources.png) **Sources & sync** status per platform |
| ![First-launch notice](docs/screenshots/analytics-notice.png) **First-launch analytics notice** (Keep on / Turn off) | ![Privacy settings](docs/screenshots/settings-privacy.png) **Privacy settings** |

*The problems and contests shown were synced from the real platforms. The training history (sessions, attempts, notes, timetable) is a demo profile created for these screenshots.*

---

## Install (Windows)

1. Download **`CP Coach_<version>_x64-setup.exe`** from the latest successful **Windows release** workflow run (Actions → *Windows release* → artifact `cp-coach-windows-installers`), or from a GitHub Release.
   An `.msi` is included too, for managed or per-machine installs.
2. Run the installer. The `.exe` installs for the current user and needs no administrator rights.
   If the Microsoft Edge WebView2 runtime is missing, the installer downloads it. Windows 11 and up-to-date Windows 10 already have it.
3. Start **CP Coach** from the Start menu.

The installers are not code-signed yet, so Windows SmartScreen may show *"Windows protected your PC"*. Click **More info → Run anyway**.

**Uninstalling** (Settings → Apps) removes the program but keeps your data folder. Delete `%APPDATA%\com.cpcoach.desktop` to remove the data as well.

### Groq API key (optional, for AI features)

Use **either** of these:

- **Settings → AI → Save key.** The key is stored in the Windows Credential Manager (target `cp-coach`).
- **The `GROQ_API_KEY` environment variable.** This is read when the stored key is absent.

The key is never written to the database, exports, logs, the UI or source control. Everything except the AI coach works without it.

---

## Privacy and analytics

**What stays on your computer:**

- Problems, attempts and submissions.
- Handles, code, notes and task titles.
- AI chats, ratings and contest results.
- The timetable, settings and API keys.

None of this is sent to the developer. Network traffic goes only to the problem sources you sync, to Groq (when you use the AI coach), and to PostHog unless you turn analytics off.

**Analytics are on by default, and you can turn them off.** On first launch CP Coach shows a notice that anonymous usage analytics are on, with **Keep on** and **Turn off**. Turning them off deletes anything not yet sent, nothing more is sent, and the choice is kept across restarts and updates. Every feature works the same either way. While analytics are on, only these events are sent:

| Event | Contents |
|---|---|
| `app_first_open` | Sent once per installation. |
| `app_session_started` | Real foreground use after 30 or more minutes without interaction. Tray use and idle time are not counted. |
| `training_session_completed` | Session type and a duration range, such as `1-2h`. |
| `contest_session_completed` | Contest kind and a duration range. |
| `app_updated` | The previous version. |

Each event also carries the app version and the OS name. Location lookup from your IP address is disabled.

**The identifier is a random ID for this installation.** It is created on your computer and is not derived from your name, account, hardware or network address. It identifies an *installation*, not a verified person.

**To disable analytics:** go to **Settings → Privacy → Disable analytics**. This stops collection immediately and deletes any events not yet sent. *Delete queued events* clears the queue at any time, and *What is collected* lists every event.

Analytics state is kept in `telemetry.db`, separately from your data, so it is never part of exports or backups. If PostHog is unreachable, events wait in a small local queue (at most 500 events, kept for 30 days) and the app is unaffected.

**Where events go:** PostHog Cloud **EU** (`https://eu.i.posthog.com`). Settings → Privacy shows the exact destination and your installation ID.

Full details, the dashboard definitions and the developer setup are in [docs/analytics.md](docs/analytics.md).

### For the maintainer: setup and reading the numbers

1. **Configure the build.** Add the PostHog **project** key (`phc_…`) as the repository secret `POSTHOG_PROJECT_KEY`. It must be a *repository* secret, not an environment secret. Builds go to the EU host by default; to use another host, set the repository variable `POSTHOG_HOST`. Builds without the secret have analytics unavailable, never show the analytics notice and cannot send anything.
2. **Create the dashboard once.** Add a personal key (`phx_…`, scopes Dashboard, Insight and Project: write) as the repository secret `POSTHOG_PERSONAL_API_KEY`. Then run **Actions → PostHog dashboard setup** with your project ID. Delete that secret and the key afterwards. The app never uses the personal key.
3. **Read the numbers.** On the *CP Coach adoption* dashboard, **Total first opens** is the number of installations, and **DAU / WAU / MAU** count active installations. People and groups lists each installation.

These are **installations**, not verified people. Installations that turned analytics off are not counted, so the real number of users is the same or higher. To leave out your own installation, copy its ID from Settings → Privacy and exclude it with PostHog's *Filter out internal and test users*.

---

## What it does

| Section | What it does |
|---|---|
| **Dashboard** | Today's plan, TST countdown, rating, streak, recall due, next recommended problem (with the reason), weekly progress, top weakness, TQI and source health. |
| **Training Plan** | Week view built from your timetable's free time; tasks with **completion evidence**; missed sessions get **replanning suggestions** (reschedule to the day with the most spare capacity, return to the pool, or drop) instead of being dumped on tomorrow. |
| **Problems** | Search across ~22k synced problems with platform, rating, topic and status filters. Recommendations come with an explanation and a target band, and are not just the easiest unsolved problems. Import by URL, CSV or JSON. |
| **Sessions** | Seven types: topic ladder, mixed (topics hidden), virtual contest, **TST simulation** (4–5 h, subtask scoring, timeline, analysis), CF preparation, upsolving and revision. |
| **Contests** | Calendar in UTC+5 (dates only from the platforms; manual entries are unverified). Live contest tracker with a timeline of open, switch, submit and abandon events. Post-contest analysis separates **live** from **estimated** events. |
| **Analytics** | Ability estimate, focused time per day, per-topic confidence with 95% intervals, transparent **Training Quality Index**, and per-platform difficulty calibration. |
| **Weaknesses & Reports** | Evidence-backed weaknesses, each with its sample size. Weekly reports flag samples that are too small instead of drawing conclusions from them. |
| **Notebook & Recall** | Observation notebook, mistake notebook (8 failure categories), and **active recall** with SM-2 spaced repetition. You answer from memory before the answer is revealed. |
| **Knowledge Graph** | Topic prerequisites, prerequisite-gap detection from your evidence or self-assessment, and AI-suggested edges that stay labelled *suggestion* until you approve them. |
| **Timetable** | Weekly grid of school, lessons and commitments, with CSV import/export and daily availability. |
| **AI Coach** | Tutor chat and failure diagnosis. Each problem has a strict **hint ladder** (levels 1–4, never code), a separate solution-review mode behind a confirmation, and post-solve code review. |
| **Focus** | Work/break timer. **Only work intervals count**; app uptime and sleep do not. |
| **Sources & Sync** | Per-source status, a capability matrix, sync history, intervals and the optional CLIST credentials. A failing source never blocks the others. |
| **Settings** | Profile and goals, planning, notifications (quiet hours, rate limit), AI, TQI weights, app behaviour (tray, autostart), privacy (usage analytics on/off), and data (export, backup, restore). |
| **Tray** | Left-click: compact today view. Menu: open, today, focus, sync now, quit. Closing the window keeps the app in the tray. |

### Honesty rules built into the data model

- **Assistance is escalated by evidence.** A solve after an AI hint, an editorial reveal or a viewed solution is recorded as assisted, even if you tick "independent".
- **"Judge-verified" means a judge verdict.** It is only set from synced submissions, never from a manual confirmation.
- **Editorial protection.** Revealing an editorial needs an explicit confirmation and is recorded.
- **Statements and editorials are never downloaded**, and problems open on their original site. No source is scraped past its public pages or APIs. Rate limits, `ETag` and `Last-Modified` caching and back-off are used everywhere.

---

## Sources

| Source | Access | Provides |
|---|---|---|
| Codeforces | Official API | Problems, ratings, tags, contests, your submissions and rating |
| AtCoder | kenkoooo dataset + public contests page | Problems, difficulty models, upcoming contests, submissions |
| CSES | Public problem-set page | Problems by section |
| USACO | Public results pages | Problems by division |
| DMOJ | Official API v2 | Problems, contests, submissions |
| oj.uz | Public list pages (paged, incremental) | Olympiad problems |
| RoboContest (Uzbekistan) | Public pages | Tasks and contests |
| CodeChef, Kattis, Timus | Public list endpoints / pages | Problems (and contests for CodeChef) |
| CLIST | API (optional username + key) | Contests from smaller judges |
| SPOJ, Electicode, Polygon | Manual / URL import only | — |

See **Sources & Sync → Capability matrix** in the app for the exact per-source capabilities.

---

## Development

Requirements: Node 22+, Rust stable, and on Windows the MSVC build tools plus WebView2.

```bash
npm ci
npm run tauri dev
```

The UI can also run in an ordinary browser against the same Rust core, through a small local bridge. This is used for UI testing.

```bash
cargo run --manifest-path src-tauri/Cargo.toml -p coach-core --bin coach-devserver -- --port 1421 --data ./devdata
```

```bash
npm run dev
```

The second command serves the UI at http://localhost:1420.

### Project layout

```
src/                     React + TypeScript + Tailwind UI (pages/, components/, lib/)
src-tauri/src/lib.rs     Desktop shell: tray, windows, notifications, autostart, background loop
src-tauri/core/          All application logic (no Tauri dependency)
  src/api.rs             Single command router used by the app and the dev bridge
  src/db.rs              SQLite schema + numbered migrations (backup taken before upgrading)
  src/sources/           One adapter per platform
  src/sync.rs            Sync manager: dedupe, back-off, per-source isolation, run log
  src/ai.rs              Groq client, hint ladder, tutor, review, coach
  src/analytics.rs       Topic stats, weaknesses, TQI, weekly reports
  src/telemetry.rs       PostHog usage analytics (on/off choice, allowlist, queue, sessions)
  tests/acceptance.rs    Acceptance tests 1–10
  tests/analytics.rs     Analytics acceptance tests (mock PostHog server)
scripts/posthog-dashboard.mjs        Creates the PostHog adoption dashboard (run by the maintainer)
docs/analytics.md                    Analytics: events, privacy rules, dashboard definitions, tests
.github/workflows/windows-release.yml   Tests, builds and verifies the Windows installers
.github/workflows/posthog-dashboard.yml Manual workflow that runs the dashboard script
scripts/verify-windows-install.ps1   Installs, launches and uninstalls a built installer
```

Data model: `settings`, `problems`, `problem_progress`, `attempt_log`, `submissions`, `contests`, `contest_participation`, `contest_problems`, `contest_events`, `timetable_entries`, `training_sessions`, `tasks`, `focus_sessions`, `focus_intervals`, `mistakes`, `observations`, `review_items`, `recall_attempts`, `topics`, `topic_edges`, `topic_self_assessment`, `ai_threads`, `ai_messages`, `editorial_access`, `weekly_reports`, `weakness_history`, `rating_history`, `sync_state`, `sync_runs`, `http_cache`, `notification_log`.

Analytics state (consent, installation ID, unsent queue) is in a separate `telemetry.db`, so it is excluded from exports and backups.

Before applying a migration, the app copies the database to `coach.pre-vN.bak`. The last 10 daily backups are kept in `%APPDATA%\com.cpcoach.desktop\backups`.

### Tests

Run each suite separately.

Rust unit tests, acceptance tests 1–10 and the analytics acceptance tests:

```bash
cargo test --manifest-path src-tauri/Cargo.toml -p coach-core
```

Frontend unit tests:

```bash
npm test
```

TypeScript type check:

```bash
npx tsc -b
```

The acceptance tests in `src-tauri/core/tests/acceptance.rs` go through the same command router as the UI. They use an on-disk database and a local mock server instead of real judges.

| # | Acceptance criterion | Test |
|---|---|---|
| 1 | URL import creates a record (verified title, honest fallback when offline, 404 refused, no duplicates) | `t01_url_import_creates_a_problem_record` |
| 2 | Sync imports without duplicates (also merges URL-imported problems) | `t02_sync_imports_without_duplicates` |
| 3 | A failing source does not break the others | `t03_a_failing_source_does_not_break_the_others` |
| 4 | An observation is scheduled and reviewed | `t04_observation_is_scheduled_and_reviewed` |
| 5 | Timeline events drive contest analysis (live vs. estimated) | `t05_timeline_events_are_used_in_analysis` |
| 6 | The graph finds a missing prerequisite | `t06_graph_finds_a_missing_prerequisite` |
| 7 | Focus time is independent of uptime | `t07_focus_time_is_independent_of_uptime` |
| 8 | An assisted solve is not counted as independent | `t08_assisted_solve_is_not_independent` |
| 9 | Reports use real data and flag insufficient samples | `t09_reports_use_real_data_and_flag_small_samples` |
| 10 | Data survives restarts and updates | `t10_data_survives_restart_and_update` |

The analytics criteria (on by default, nothing after turning off, stable ID, session counting, tray not counted, DAU/WAU/MAU, opt-out, outage tolerance) are covered by `src-tauri/core/tests/analytics.rs`. See [docs/analytics.md](docs/analytics.md#tests).

---

## Building the Windows release

Windows is the release platform. Linux builds are used only for internal testing of the core.

The **`.github/workflows/windows-release.yml`** workflow runs on `windows-latest`, on every push to `main`, on pull requests, on `v*` tags and on demand. It runs three jobs:

1. **build**
   1. Type-checks the frontend and runs the frontend unit tests.
      The build step reads the optional `POSTHOG_PROJECT_KEY` secret and the `POSTHOG_HOST` variable (default `https://eu.i.posthog.com`). Without the secret, the installers have analytics unavailable.
   2. Runs the Rust unit and acceptance tests **on Windows**.
   3. Builds the **NSIS `.exe`** and **MSI** installers for `x86_64-pc-windows-msvc`.
   4. Uploads them, with SHA-256 checksums, as the artifact `cp-coach-windows-installers`.
2. **verify**, once for NSIS and once for MSI, each on a fresh runner. It runs `scripts/verify-windows-install.ps1`, which:
   1. Installs silently.
   2. Launches the app and checks that it is still running after 25 s.
   3. Checks that it created `%APPDATA%\com.cpcoach.desktop\coach.db`.
   4. Checks that a second launch does not create a second instance.
   5. Uninstalls and checks that the program files are gone.

   Logs, a screenshot and the created database are uploaded as `verify-logs-*`.
3. **release** (only on `v*` tags): attaches the verified installers to the GitHub Release.

To build locally on Windows:

```bash
npm ci
```

```bash
npx tauri build --target x86_64-pc-windows-msvc --bundles nsis,msi
```

The installers are written to `src-tauri/target/x86_64-pc-windows-msvc/release/bundle/{nsis,msi}/`.
