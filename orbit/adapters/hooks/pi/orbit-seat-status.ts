// managed by orbit — Pi seat runtime status reporter
// Installed by `orbit install`; removed cleanly by `orbit uninstall`.
import { spawn } from "node:child_process";

const ORBIT_BIN = __ORBIT_BIN_JSON__;
const REPORT_TIMEOUT_MS = 1500;

function orbitReport(payload: Record<string, unknown>): void {
  try {
    const child = spawn(
      ORBIT_BIN,
      ["hook", "report", "--harness", "pi", "--pid", String(process.pid)],
      { stdio: ["pipe", "ignore", "ignore"], windowsHide: true },
    );
    const timer = setTimeout(() => {
      try {
        child.kill("SIGKILL");
      } catch {
        // ignore
      }
    }, REPORT_TIMEOUT_MS);
    if (typeof (timer as any).unref === "function") (timer as any).unref();
    child.on("error", () => {
      try {
        clearTimeout(timer);
      } catch {
        // ignore
      }
    });
    child.on("close", () => {
      try {
        clearTimeout(timer);
      } catch {
        // ignore
      }
    });
    if (child.stdin) {
      child.stdin.on("error", () => {});
      child.stdin.end(JSON.stringify(payload));
    }
  } catch {
    // Never fail the Pi session.
  }
}

export default function orbitSeatStatusExtension(pi: any): void {
  try {
    if (!pi || typeof pi.on !== "function") return;
    let pendingIdle: any = null;
    const hasUi = (ctx: any): boolean => !!(ctx && ctx.hasUI === true);

    pi.on("session_start", async (_event: any, ctx: any) => {
      if (!hasUi(ctx)) return;
      orbitReport({ hook_event_name: "SessionStart" });
    });

    pi.on("agent_start", async (_event: any, ctx: any) => {
      if (!hasUi(ctx)) return;
      if (pendingIdle) {
        clearTimeout(pendingIdle);
        pendingIdle = null;
      }
      orbitReport({ hook_event_name: "agent_start" });
    });

    pi.on("agent_end", async (event: any, ctx: any) => {
      if (!hasUi(ctx)) return;
      // Hold Working while Pi is about to auto-retry a retryable error.
      const retryable =
        event?.retryable === true ||
        event?.error?.retryable === true ||
        event?.reason?.retryable === true;
      if (retryable) return;
      if (pendingIdle) clearTimeout(pendingIdle);
      pendingIdle = setTimeout(() => {
        pendingIdle = null;
        orbitReport({ hook_event_name: "agent_end" });
      }, 250);
    });

    pi.on("session_before_compact", async (_event: any, ctx: any) => {
      if (!hasUi(ctx)) return;
      orbitReport({ hook_event_name: "session_before_compact" });
    });

    pi.on("session_shutdown", async (event: any, ctx: any) => {
      if (!hasUi(ctx)) return;
      // Only a clean `quit` counts as a session exit; reloads keep the seat live.
      if (event?.reason !== "quit") return;
      orbitReport({ hook_event_name: "session_shutdown" });
    });
  } catch {
    // Never fail the Pi session.
  }
}
