#!/usr/bin/env node
/**
 * Creates the "CP Coach adoption" dashboard in your PostHog project.
 *
 * Run it yourself, once, from your own machine. It needs a *personal* API key,
 * which must never be committed, put in CI for the app build, or shipped in
 * the app. The app itself only ever uses the write-only project key (phc_…).
 *
 *   POSTHOG_PERSONAL_API_KEY=phx_... POSTHOG_PROJECT_ID=12345 node scripts/posthog-dashboard.mjs
 *
 * Optional:
 *   POSTHOG_APP_HOST   https://us.posthog.com (default) or https://eu.posthog.com
 *   --dry-run          print the dashboard definition and exit (no key needed)
 *
 * Personal key scopes needed: dashboard:write, insight:write, project:write
 * (the last one only to turn on "Discard client IP data").
 *
 * Definitions (also in docs/analytics.md):
 * - An installation = one distinct_id (a random per-installation UUID).
 * - Active installation = sent app_session_started in the period.
 */

const ACTIVE = "app_session_started";

const trend = (name, math, extra = {}) => ({
  name,
  query: {
    kind: "InsightVizNode",
    source: {
      kind: "TrendsQuery",
      series: [{ kind: "EventsNode", event: ACTIVE, name: ACTIVE, math }],
      interval: "day",
      dateRange: { date_from: "-90d" },
      ...extra,
    },
  },
});

const hogql = (name, query, display = "ActionsTable") => ({
  name,
  query: { kind: "DataVisualizationNode", source: { kind: "HogQLQuery", query }, display },
});

export const INSIGHTS = [
  hogql(
    "Total first opens (installations)",
    `SELECT count(DISTINCT distinct_id) AS installations
FROM events
WHERE event = 'app_first_open'`,
    "BoldNumber",
  ),
  trend("Daily active installations (DAU)", "dau"),
  trend("Weekly active installations (WAU, rolling 7 days)", "weekly_active"),
  trend("Monthly active installations (MAU, rolling 30 days)", "monthly_active"),
  hogql(
    "New vs returning active installations per week",
    `SELECT toStartOfWeek(s.timestamp) AS week,
  count(DISTINCT if(f.first_open IS NOT NULL AND toStartOfWeek(f.first_open) = toStartOfWeek(s.timestamp), s.distinct_id, NULL)) AS new_installations,
  count(DISTINCT if(f.first_open IS NULL OR toStartOfWeek(f.first_open) < toStartOfWeek(s.timestamp), s.distinct_id, NULL)) AS returning_installations
FROM events s
LEFT JOIN (
  SELECT distinct_id, min(timestamp) AS first_open FROM events WHERE event = 'app_first_open' GROUP BY distinct_id
) f ON s.distinct_id = f.distinct_id
WHERE s.event = '${ACTIVE}' AND s.timestamp >= now() - INTERVAL 12 WEEK
GROUP BY week
ORDER BY week`,
  ),
  hogql(
    "First-week activation rate (≥1 training session within 7 days of first open)",
    `SELECT count() AS installations_older_than_7_days,
  countIf(first_training > toDateTime(0) AND first_training <= first_open + INTERVAL 7 DAY) AS activated,
  round(100 * activated / greatest(installations_older_than_7_days, 1), 1) AS activation_rate_pct
FROM (
  SELECT distinct_id,
    minIf(timestamp, event = 'app_first_open') AS first_open,
    minIf(timestamp, event = 'training_session_completed') AS first_training
  FROM events
  WHERE event IN ('app_first_open', 'training_session_completed')
  GROUP BY distinct_id
)
WHERE first_open > toDateTime(0) AND first_open <= now() - INTERVAL 7 DAY`,
    "BoldNumber",
  ),
  {
    name: "Retention: first open → active (weeks 1 and 4)",
    query: {
      kind: "InsightVizNode",
      source: {
        kind: "RetentionQuery",
        dateRange: { date_from: "-12w" },
        retentionFilter: {
          period: "Week",
          totalIntervals: 5,
          retentionType: "retention_first_time",
          targetEntity: { id: "app_first_open", name: "app_first_open", type: "events" },
          returningEntity: { id: ACTIVE, name: ACTIVE, type: "events" },
        },
      },
    },
  },
  hogql(
    "Completed training sessions per active installation (weekly)",
    `SELECT toStartOfWeek(timestamp) AS week,
  countIf(event = 'training_session_completed') AS training_sessions,
  uniqIf(distinct_id, event = '${ACTIVE}') AS active_installations,
  round(training_sessions / greatest(active_installations, 1), 2) AS sessions_per_active_installation
FROM events
WHERE event IN ('training_session_completed', '${ACTIVE}') AND timestamp >= now() - INTERVAL 12 WEEK
GROUP BY week
ORDER BY week`,
  ),
  hogql(
    "Active installations by app version (last 30 days)",
    `SELECT properties.app_version AS app_version, count(DISTINCT distinct_id) AS active_installations
FROM events
WHERE event = '${ACTIVE}' AND timestamp >= now() - INTERVAL 30 DAY
GROUP BY app_version
ORDER BY active_installations DESC`,
  ),
];

async function main() {
  if (process.argv.includes("--dry-run")) {
    console.log(JSON.stringify(INSIGHTS, null, 2));
    return;
  }
  const key = process.env.POSTHOG_PERSONAL_API_KEY;
  const project = process.env.POSTHOG_PROJECT_ID;
  const host = (process.env.POSTHOG_APP_HOST || "https://us.posthog.com").replace(/\/$/, "");
  if (!key || !project) {
    console.error("Set POSTHOG_PERSONAL_API_KEY and POSTHOG_PROJECT_ID (or use --dry-run).");
    process.exit(1);
  }
  const api = async (method, path, body) => {
    const r = await fetch(`${host}/api/projects/${project}${path}`, {
      method,
      headers: { Authorization: `Bearer ${key}`, "Content-Type": "application/json" },
      body: body ? JSON.stringify(body) : undefined,
    });
    const text = await r.text();
    if (!r.ok) throw new Error(`${method} ${path}: HTTP ${r.status} ${text.slice(0, 300)}`);
    return text ? JSON.parse(text) : {};
  };

  // Do not store client IP addresses for this project.
  try {
    await api("PATCH", "/", { anonymize_ips: true });
    console.log("Project setting: Discard client IP data = on");
  } catch (e) {
    console.warn(`Could not turn on "Discard client IP data" (do it in Project settings): ${e.message}`);
  }

  const dash = await api("POST", "/dashboards/", {
    name: "CP Coach adoption",
    description: "Opt-in usage analytics. Unit = installation (random per-install ID), not a verified person. Active = app_session_started.",
  });
  for (const ins of INSIGHTS) {
    await api("POST", "/insights/", { ...ins, dashboards: [dash.id] });
    console.log(`+ ${ins.name}`);
  }
  console.log(`Dashboard: ${host}/project/${project}/dashboard/${dash.id}`);
}

main().catch((e) => {
  console.error(e.message);
  process.exit(1);
});
