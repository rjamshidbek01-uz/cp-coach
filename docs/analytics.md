# Usage analytics (on by default, opt-out)

CP Coach can send a small set of anonymous usage events to [PostHog](https://posthog.com). This lets the developer measure real adoption (how many installations are used, and how often). It is **on by default**, the user is told so on first launch, and it can be turned off at any time. Every feature works the same when it is off.

## What the user controls

On first launch, if the build has analytics configured, a notice says that **anonymous usage analytics are on**, with **Keep on** and **Turn off**. Closing the notice keeps the default (on) and shows it again at the next launch. An explicit "off" is kept until the user turns analytics back on; it is never reset by restarts or updates.

From the first start, `app_first_open` is queued, and later events are queued as they happen. Until the user answers the notice, nothing is delivered during the first 2 minutes after the first start, so choosing **Turn off** right away means nothing at all is sent.

**Settings → Privacy** offers four controls:

| Control | Effect |
|---|---|
| Enable anonymous usage analytics | Turns analytics back on after they were turned off. `app_first_open` is queued if it was never delivered. |
| Disable analytics | Collection stops immediately, and any unsent events are deleted. |
| What is collected | The exact list of events and properties. It comes from the same code that enforces the allowlist. |
| Delete queued events | Deletes events still waiting to be sent. |

The choice can be changed at any time.

## Identity

| Property | How it works |
|---|---|
| How it is made | A random UUID v4 is generated on first start and stored in `telemetry.db`. It is reused across restarts and updates. |
| What it is not built from | Hardware, user name, IP address or any other personal information. No fingerprinting is used. |
| Use in PostHog | It is the PostHog `distinct_id`. It is never identified, aliased or given person properties. |
| What it represents | **An installation, not a verified person.** One person with two computers counts twice. Reinstalling after deleting the data folder counts as a new installation. |

## Events (the complete list)

Every event carries `app_version` (for example `1.1.0`) and `os` (`windows`, `macos`, `linux` or `other`).

| Event | When | Extra properties |
|---|---|---|
| `app_first_open` | Once per installation, at the first start while analytics are on. Its timestamp is the time the installation was first opened. | — |
| `app_session_started` | The user interacts with the app in the foreground after 30 or more minutes without interaction. | — |
| `training_session_completed` | A training session is marked complete, the first time only. | `session_type` (one of `topic`, `mixed`, `virtual`, `tst_sim`, `cf_prep`, `upsolve`, `revision`), `duration_bucket` |
| `contest_session_completed` | A running contest participation is finished. | `contest_kind` (`live`, `virtual`, `tst_sim`, `past`), `duration_bucket` |
| `app_updated` | First start after the version changed, while analytics are on. | `previous_version` |

`duration_bucket` is one of: `unknown`, `<15m`, `15-30m`, `30-60m`, `1-2h`, `2-3h`, `3-5h`, `5h+`.

The SDK also adds three things:

- `$lib` and `$lib_version`, which name the PostHog library.
- `$geoip_disable: true`, so PostHog does not derive a location from the IP address.
- An event UUID, which PostHog uses to de-duplicate events.

Everything else is removed before sending. That includes the SDK's own `$os` and `$os_version`.

**Never sent:** problem names, IDs or URLs; Codeforces or other handles; code; notes; task titles; AI chats; ratings, results or ranks; the timetable; file paths; page views; session recordings; exception or error details.

### How the allowlist is enforced

The allowlist is checked in Rust, in `src-tauri/core/src/telemetry.rs`, at three points:

1. **Before an event is queued.** `validate()` rejects unknown events, unknown property keys, and values outside their enumerations.
2. **Again before sending.** Each queued event is re-validated.
3. **In the SDK's `before_send` hook.** It drops any event name not on the list and strips unapproved `$` properties.

The SDK is built without error tracking. It is used only for explicit batch capture: it does no autocapture, page views, session replay or feature-flag calls.

## Active sessions

A session is counted only for real use. All of the following must hold:

- A real pointer press, key press or wheel scroll happened. Rendering, timers, data refreshes and React updates do not count.
- The page is visible and focused.
- On the desktop, the Rust shell re-checks the actual window: the main window must be visible, focused and not minimised. Requests from the UI cannot override this.
- The interaction is reported at most once a minute.

The core starts a new `app_session_started` only when the previous real interaction was 30 or more minutes ago. Each condition below therefore contributes nothing:

| Condition | Why it is not counted |
|---|---|
| Starting with Windows (`--minimized`) | No interaction. |
| The tray and the compact tray view | Not the main window. |
| A hidden or unfocused window | Fails the foreground check. |
| Idle time | It never extends a session. |
| Background sync | Not an interaction. |

## Delivery and reliability

| Concern | Behaviour |
|---|---|
| Where state lives | All analytics state (consent, ID, queue) is in `%APPDATA%\com.cpcoach.desktop\telemetry.db`, separate from `coach.db`. It is never in exports or backups. |
| Blocking | Nothing waits on the network. Events are written to the local queue, and a separate background task sends them in batches every 2 minutes through the official PostHog Rust SDK (`posthog` crate). |
| Failures | A failure (offline, 5xx, timeout) is recorded and retried with exponential back-off (2 min up to 6 h). An event is dropped after 10 attempts. |
| Queue limits | At most 500 events are kept. Queued events older than 30 days are discarded. |
| De-duplication | `app_first_open` has a stored UUID and a delivered flag, so it is never queued twice. Re-completing a session does not emit a second event. |
| Startup | If `telemetry.db` cannot be opened, the app starts with analytics unavailable. |

## Configuration (for the developer)

1. Create a PostHog project. In **Project settings**, turn on **Discard client IP data**. The dashboard script below also tries to set this.
2. Copy the **project API key** (`phc_…`). This key is write-only and is designed to be embedded in clients. Never use a personal (`phx_…`) or secret (`phs_…`) key in the app: the app refuses any key that does not start with `phc_`.
3. In the GitHub repository settings:
   - **Secrets → Actions:** add `POSTHOG_PROJECT_KEY` = `phc_…`.
   - **Variables:** optionally add `POSTHOG_HOST`. The release workflow defaults to `https://eu.i.posthog.com` (this project is in the EU region); set it to `https://us.i.posthog.com` for a US project.

   The Windows release workflow passes both to `tauri build`, and they are compiled into the core with `option_env!`.

Builds without a key (local builds, forks) have analytics **unavailable**. They never show the analytics notice and cannot send anything.

## Dashboard

`scripts/posthog-dashboard.mjs` creates a **CP Coach adoption** dashboard. Run it once from your own machine with a personal API key. That key is used only by this script and is never stored in the repository or the app.

```bash
POSTHOG_PERSONAL_API_KEY=phx_... POSTHOG_PROJECT_ID=12345 node scripts/posthog-dashboard.mjs
```

```bash
node scripts/posthog-dashboard.mjs --dry-run
```

The first command creates the dashboard. The second prints the definitions without calling PostHog.

You can also run it from GitHub without installing anything: add the personal key as the repository secret `POSTHOG_PERSONAL_API_KEY`, then run **Actions → PostHog dashboard setup** (`.github/workflows/posthog-dashboard.yml`) with your project ID and region. Delete the secret and the key afterwards.

| Insight | Definition |
|---|---|
| Total first opens | Distinct `distinct_id` with `app_first_open`. |
| DAU / WAU / MAU | Trends on `app_session_started` with unique-user maths: `dau`, `weekly_active` (rolling 7 days) and `monthly_active` (rolling 30 days). Each distinct ID is one installation. |
| New vs returning | Per week, among active installations: *new* if their `app_first_open` is in the same week, otherwise *returning*. |
| First-week activation rate | Among installations first opened at least 7 days ago, the share that completed at least one training session within 7 days of first open. |
| 1-week and 4-week retention | Retention insight: first-time `app_first_open` → `app_session_started`, weekly, 5 intervals. Read weeks 1 and 4. |
| Training sessions per active installation | Per week: `training_session_completed` count ÷ distinct installations with `app_session_started`. |
| Usage by version | Distinct active installations in the last 30 days, by `app_version`. |

**Active installation** always means: sent `app_session_started` in the period.

**What has been verified:** the DAU/WAU/MAU definitions are checked by `a5_dau_wau_mau_from_session_events` in `src-tauri/core/tests/analytics.rs`. That test simulates three installations through the real telemetry code and a mock ingestion server, then computes the metrics from the captured events.

**What has not been verified:** the dashboard queries have not been run against a live PostHog project, and the script was not run against PostHog during development. If PostHog rejects a query, open that insight in the PostHog UI and adjust the HogQL there.

## Troubleshooting

| Symptom | Cause and fix |
|---|---|
| No analytics notice, and Privacy says "not configured in this build" | The build had no valid `phc_` key. Add `POSTHOG_PROJECT_KEY` as a **repository** secret (not an environment secret) and rebuild. |
| The app log (`%LOCALAPPDATA%\com.cpcoach.desktop\logs`) says `analytics: N delivered`, but PostHog shows nothing | PostHog accepts events for any key and silently discards unknown ones. Check that Settings → Privacy → *Sent to* is your project's region, and that the secret is **this** project's key. |
| Events were sent to the wrong region or project before the fix | Those events, including the one-time `app_first_open`, count as delivered. To start fresh, quit the app, delete `%APPDATA%\com.cpcoach.desktop\telemetry.db` (analytics state only), and start the app again. This creates a new installation ID. |
| `analytics: delivery failed, will retry later` | A network or server problem. Events stay queued and are retried with back-off; the app is unaffected. |

## Tests

| Criterion | Test |
|---|---|
| On by default; nothing is sent once turned off (even at first launch) | `a1_on_by_default_and_turning_off_at_first_launch_sends_nothing`, `on_by_default_and_nothing_once_turned_off` |
| An installation keeps its ID across restarts and updates | `a2_installation_id_is_stable_across_restarts`, `version_change_queues_app_updated_only_when_enabled` |
| An active session is counted correctly | `a3_active_session_is_counted_once`, `active_sessions_use_a_30_minute_gap` |
| Background and tray use is not counted | `a4_tray_and_background_use_is_not_counted`, `background_and_tray_time_is_never_counted`, `src/lib/activity.test.ts` |
| DAU, WAU and MAU can be calculated | `a5_dau_wau_mau_from_session_events` |
| Opting out stops future events | `a6_opting_out_stops_future_events`, `opting_out_clears_the_queue_and_stops_events` |
| Outages do not affect the app | `a7_posthog_outage_does_not_affect_the_app` (unreachable host, then HTTP 503 followed by recovery) |
| Event validation | `validation_rejects_anything_outside_the_allowlist`, `only_project_keys_are_accepted` |
| First-open de-duplication | `first_open_is_queued_once`, and the de-duplication check in `a2` |
| Bounded queue | `the_queue_is_bounded` |
| Contests recorded afterwards ("past") count once | `a3_active_session_is_counted_once` |

The `a*` tests use the real command router and the real PostHog SDK against a local mock ingestion server. They assert on what actually goes over the wire.
