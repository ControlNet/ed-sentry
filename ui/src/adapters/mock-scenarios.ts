import { mockDashboardSnapshot } from "@/adapters/mock-data"
import type { AppSnapshot } from "@/adapters/types"

export const emptyMockDashboardSnapshot = {
  ...mockDashboardSnapshot,
  session: {
    ...mockDashboardSnapshot.session,
    kills: 0,
    scans: 0,
    last_kill_at: null,
    last_kill_display: null,
    last_scan_at: null,
    last_scan_display: null,
    kill_total_rate_per_hour: {
      value: 0,
      display: "0.0/h",
    },
    kill_recent_rate_per_hour: {
      value: 0,
      display: "0.0/h",
    },
    scan_total_rate_per_hour: {
      value: 0,
      display: "0.0/h",
    },
    scan_recent_rate_per_hour: {
      value: 0,
      display: "0.0/h",
    },
  },
  missions: {
    ...mockDashboardSnapshot.missions,
    active_count: 0,
    completed_count: 0,
    total_count: 0,
    status_label: "0",
    items: [],
  },
  event_feed: [],
} satisfies AppSnapshot

export const longFeedMockDashboardSnapshot = {
  ...mockDashboardSnapshot,
  event_feed: Array.from({ length: 60 }, (_, index) => {
    const eventNumber = index + 1
    const eventLabel = String(eventNumber).padStart(2, "0")
    const timestamp = new Date(Date.UTC(2026, 5, 20, 13, index, 0)).toISOString()
    return {
      id: `mock-long-event-${eventLabel}`,
      source: "notification",
      event_type: "long_feed_fixture",
      level: eventNumber % 10 === 0 ? 2 : 1,
      summary: `Long feed event ${eventLabel}`,
      timestamp,
      timestamp_display: timestamp.slice(11, 19),
    }
  }),
} satisfies AppSnapshot

export const afkChecklistUnknownMockDashboardSnapshot = {
  ...mockDashboardSnapshot,
  afk_checklist: {
    rows: mockDashboardSnapshot.afk_checklist.rows.map((row) =>
      row.id === "hardpoints_deployed"
        ? {
            ...row,
            detail: "Status Flags are unavailable",
            state: "unknown",
            source: "unknown",
          }
        : row,
    ),
  },
} satisfies AppSnapshot

export const privatePathMockDashboardSnapshot = {
  ...mockDashboardSnapshot,
  journal_source: {
    ...mockDashboardSnapshot.journal_source,
    folder: "/home/private-journal-root/Elite Dangerous",
    selected_file: "Journal.private.2036-01-02.log",
  },
} satisfies AppSnapshot

export const serviceStatusesMockDashboardSnapshot = {
  ...mockDashboardSnapshot,
  matrix: {
    ...mockDashboardSnapshot.matrix,
    kind: "running",
    status_label: "Running",
    message: "Matrix relay connected",
    room_id: "#ed-sentry:example.org",
  },
  web: {
    ...mockDashboardSnapshot.web,
    kind: "disabled",
    status_label: "Disabled",
    message: "Web interface disabled by config",
  },
} satisfies AppSnapshot

export const webUrlMockDashboardSnapshot = {
  ...mockDashboardSnapshot,
  web: {
    ...mockDashboardSnapshot.web,
    kind: "running",
    status_label: "Running",
    message: null,
    bind_address: "0.0.0.0:8765",
    url: "http://0.0.0.0:8765",
  },
} satisfies AppSnapshot

export const webLanUrlMockDashboardSnapshot = {
  ...mockDashboardSnapshot,
  web: {
    ...mockDashboardSnapshot.web,
    kind: "running",
    status_label: "Running",
    message: null,
    bind_address: "192.168.50.10:8765",
    url: "http://192.168.50.10:8765",
  },
} satisfies AppSnapshot

export const tunnelRunningMockDashboardSnapshot = {
  ...mockDashboardSnapshot,
  tunnel: {
    ...mockDashboardSnapshot.tunnel,
    kind: "running",
    status_label: "Running",
    session_id: "task-9",
    public_url: "https://task-9.trycloudflare.com/",
  },
} satisfies AppSnapshot

export const tunnelConnectingMockDashboardSnapshot = {
  ...mockDashboardSnapshot,
  tunnel: {
    ...tunnelRunningMockDashboardSnapshot.tunnel,
    kind: "starting",
    status_label: "Connecting",
  },
} satisfies AppSnapshot

export const tunnelConnectionErrorMockDashboardSnapshot = {
  ...mockDashboardSnapshot,
  tunnel: {
    ...tunnelRunningMockDashboardSnapshot.tunnel,
    kind: "error",
    status_label: "Error",
    message:
      'Failed to dial a quic connection error="failed to dial to edge with quic: timeout: no recent network activity"',
  },
} satisfies AppSnapshot

export const tunnelDisabledMockDashboardSnapshot = {
  ...mockDashboardSnapshot,
  tunnel: {
    ...mockDashboardSnapshot.tunnel,
    kind: "disabled",
    status_label: "Disabled",
    message: "Tunnel unavailable",
  },
} satisfies AppSnapshot

export const tunnelRetryableErrorMockDashboardSnapshot = {
  ...mockDashboardSnapshot,
  tunnel: {
    ...mockDashboardSnapshot.tunnel,
    kind: "error",
    status_label: "Error",
    message: "Fixture tunnel process stopped before a URL was assigned",
    retryable_error: true,
  },
} satisfies AppSnapshot

export const tunnelNonRetryableErrorMockDashboardSnapshot = {
  ...mockDashboardSnapshot,
  tunnel: {
    ...mockDashboardSnapshot.tunnel,
    kind: "error",
    status_label: "Error",
    message: "Fixture tunnel provider is unavailable",
    retryable_error: false,
  },
} satisfies AppSnapshot
