import { mockDashboardSnapshot } from "@/adapters/mock-data"
import {
  afkChecklistUnknownMockDashboardSnapshot,
  emptyMockDashboardSnapshot,
  longFeedMockDashboardSnapshot,
  privatePathMockDashboardSnapshot,
  serviceStatusesMockDashboardSnapshot,
  tunnelConnectingMockDashboardSnapshot,
  tunnelConnectionErrorMockDashboardSnapshot,
  tunnelDisabledMockDashboardSnapshot,
  tunnelNonRetryableErrorMockDashboardSnapshot,
  tunnelRetryableErrorMockDashboardSnapshot,
  tunnelRunningMockDashboardSnapshot,
  webLanUrlMockDashboardSnapshot,
  webUrlMockDashboardSnapshot,
} from "@/adapters/mock-scenarios"
import {
  type AppSnapshot,
  type DashboardAdapter,
  DashboardAdapterError,
  type EditableConfigUpdate,
} from "@/adapters/types"
import { loadMockConfigView, saveMockConfigView } from "./mock-config"
import { mockLoadTunnelStatus, mockLoginTunnel, mockStartTunnel } from "./mock-tunnel"

const mockScenarioValues = [
  "default",
  "afk_checklist_unknown",
  "empty",
  "error",
  "loading",
  "long_feed",
  "live_rates",
  "live_feed",
  "private_path",
  "service_statuses",
  "tunnel_auth_required",
  "tunnel_connecting",
  "tunnel_connection_error",
  "tunnel_disabled",
  "tunnel_non_retryable_error",
  "tunnel_retryable_error",
  "tunnel_running",
  "tunnel_start",
  "web_lan_url",
  "web_url",
  "degraded_connection",
] as const

type MockScenario = (typeof mockScenarioValues)[number]

export const mockDashboardAdapter: DashboardAdapter = {
  mode: "mock",
  label: "Mock live",
  async loadSnapshot() {
    const scenario = readMockScenario()
    switch (scenario) {
      case "afk_checklist_unknown":
        return afkChecklistUnknownMockDashboardSnapshot
      case "empty":
        return emptyMockDashboardSnapshot
      case "error":
        throw new DashboardAdapterError("mock", "Test fixture dashboard load failed")
      case "loading":
        return new Promise(() => undefined)
      case "long_feed":
        return longFeedMockDashboardSnapshot
      case "live_rates":
        return liveRatesMockDashboardSnapshot()
      case "live_feed":
        return liveFeedMockDashboardSnapshot()
      case "private_path":
        return privatePathMockDashboardSnapshot
      case "service_statuses":
        return serviceStatusesMockDashboardSnapshot
      case "tunnel_auth_required":
      case "tunnel_start":
        return mockDashboardSnapshot
      case "tunnel_connecting":
        return tunnelConnectingMockDashboardSnapshot
      case "tunnel_connection_error":
        return tunnelConnectionErrorMockDashboardSnapshot
      case "tunnel_disabled":
        return tunnelDisabledMockDashboardSnapshot
      case "tunnel_non_retryable_error":
        return tunnelNonRetryableErrorMockDashboardSnapshot
      case "tunnel_retryable_error":
        return tunnelRetryableErrorMockDashboardSnapshot
      case "tunnel_running":
        return tunnelRunningMockDashboardSnapshot
      case "web_lan_url":
        return webLanUrlMockDashboardSnapshot
      case "web_url":
        return webUrlMockDashboardSnapshot
      case "degraded_connection":
      case "default":
        return mockDashboardSnapshot
      default:
        return assertNever(scenario)
    }
  },
  async loadConfig() {
    return loadMockConfigView(readMockScenario())
  },
  async saveConfig(update: EditableConfigUpdate) {
    return saveMockConfigView(update)
  },
  async loadTunnelStatus() {
    return mockLoadTunnelStatus(readMockScenario())
  },
  async startTunnel() {
    return mockStartTunnel()
  },
  async loginTunnel(password: string) {
    return mockLoginTunnel(password)
  },
  subscribe(onEvent) {
    if (readMockScenario() === "degraded_connection") {
      let active = true
      setTimeout(() => {
        if (!active) {
          return
        }
        onEvent({
          type: "connection",
          connection: {
            status: "degraded",
            label: "Mock degraded",
            detail: "Simulated live transport degradation",
            checkedAtDisplay: mockDashboardSnapshot.generated_at_display,
          },
        })
      }, 0)
      return () => {
        active = false
      }
    }

    onEvent({
      type: "connection",
      connection: {
        status: "connected",
        label: "Mock live",
        detail: "Using sanitized fixture-like dashboard data",
        checkedAtDisplay: mockDashboardSnapshot.generated_at_display,
      },
    })

    return () => undefined
  },
}

let liveRatesLoadCount = 0

function liveRatesMockDashboardSnapshot() {
  liveRatesLoadCount += 1
  const killRate = liveRatesLoadCount === 1 ? 25.7 : 25.1
  const scanRate = liveRatesLoadCount === 1 ? 8.6 : 8.4
  return {
    ...mockDashboardSnapshot,
    generated_at_display: `2026-06-20T14:18:0${Math.min(liveRatesLoadCount, 9)}Z`,
    session: {
      ...mockDashboardSnapshot.session,
      kill_total_rate_per_hour: {
        value: killRate,
        display: `${killRate.toFixed(1)}/h`,
      },
      scan_total_rate_per_hour: {
        value: scanRate,
        display: `${scanRate.toFixed(1)}/h`,
      },
    },
  }
}

let liveFeedLoadCount = 0

/** First load: the default snapshot. Later loads: one new kill has arrived. */
function liveFeedMockDashboardSnapshot(): AppSnapshot {
  liveFeedLoadCount += 1
  if (liveFeedLoadCount === 1) {
    return mockDashboardSnapshot
  }
  const timestamp = "2026-06-20T14:18:02Z"
  const session = mockDashboardSnapshot.session
  return {
    ...mockDashboardSnapshot,
    generated_at: timestamp,
    session: {
      ...session,
      kills: session.kills + 1,
      last_kill_at: timestamp,
      last_kill_display: timestamp,
    },
    event_feed: [
      {
        id: "mock-event-live-kill",
        source: "notification",
        event_type: "kill",
        level: 1,
        summary: "Bounty voucher recorded; counters updated",
        timestamp,
        timestamp_display: "14:18:02",
      },
      ...mockDashboardSnapshot.event_feed,
    ],
  }
}

function readMockScenario(): MockScenario {
  if (typeof globalThis.location === "undefined") {
    return "default"
  }
  const queryValue = new URL(globalThis.location.href).searchParams.get("mock_state")
  if (queryValue === null) {
    return "default"
  }
  for (const scenario of mockScenarioValues) {
    if (queryValue === scenario) {
      return scenario
    }
  }
  return "default"
}

function assertNever(value: never): never {
  throw new Error(`Unhandled mock dashboard scenario: ${String(value)}`)
}
