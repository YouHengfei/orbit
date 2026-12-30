// managed by orbit — OpenCode seat runtime status plugin
// Installed by `orbit install`; removed cleanly by `orbit uninstall`.
const { spawn } = require("node:child_process");

const ORBIT_BIN = __ORBIT_BIN_JSON__;
const REPORT_TIMEOUT_MS = 1500;
const childSessions = new Set();

function orbitReport(payload) {
  try {
    const child = spawn(
      ORBIT_BIN,
      ["hook", "report", "--harness", "opencode", "--pid", String(process.pid)],
      { stdio: ["pipe", "ignore", "ignore"], windowsHide: true },
    );
    const timer = setTimeout(() => {
      try {
        child.kill("SIGKILL");
      } catch {
        // ignore
      }
    }, REPORT_TIMEOUT_MS);
    if (typeof timer.unref === "function") timer.unref();
    child.on("error", () => clearTimeout(timer));
    child.on("close", () => clearTimeout(timer));
    if (child.stdin) {
      child.stdin.on("error", () => {});
      child.stdin.end(JSON.stringify(payload));
    }
  } catch {
    // Never fail OpenCode.
  }
}

function sessionInfo(input) {
  if (!input || typeof input !== "object") return {};
  const props = input.properties || input.event?.properties || {};
  return props.info || props.session || props;
}

function sessionIdOf(input) {
  const info = sessionInfo(input);
  return info.id || info.sessionID || info.sessionId || input?.sessionID || input?.sessionId || null;
}

function isChildSession(input) {
  const info = sessionInfo(input);
  const id = sessionIdOf(input);
  if (id && childSessions.has(id)) return true;
  if (info.parentID || info.parentId) {
    if (id) childSessions.add(id);
    return true;
  }
  return false;
}

function handle(name, event) {
  try {
    switch (name) {
      case "chat.message":
        orbitReport({ hook_event_name: "UserPromptSubmit" });
        break;
      case "session.status": {
        if (isChildSession(event)) break;
        const raw = event?.properties?.status || event?.status || {};
        const status = typeof raw === "string" ? raw : raw.type || "idle";
        orbitReport({ hook_event_name: status === "idle" ? "idle" : "working" });
        break;
      }
      case "session.idle":
        if (isChildSession(event)) break;
        orbitReport({ hook_event_name: "Stop" });
        break;
      case "session.compacted":
        if (isChildSession(event)) break;
        orbitReport({ hook_event_name: "session.compacted" });
        break;
      case "permission.asked":
      case "question.asked":
        // Subagent permission/question prompts still report blocked for the seat.
        orbitReport({ hook_event_name: "PermissionRequest" });
        break;
      case "permission.replied":
      case "question.replied":
      case "question.rejected":
        orbitReport({ hook_event_name: "working" });
        break;
      default:
        break;
    }
  } catch {
    // Never fail OpenCode.
  }
}

async function orbitSeatStatus() {
  const names = [
    "chat.message",
    "session.status",
    "session.idle",
    "session.compacted",
    "permission.asked",
    "permission.replied",
    "question.asked",
    "question.replied",
    "question.rejected",
  ];
  const hooks = {
    event: async ({ event }) => {
      if (event && typeof event.type === "string") handle(event.type, event);
    },
  };
  for (const name of names) {
    hooks[name] = async (input) => handle(name, input);
  }
  return hooks;
}

module.exports = orbitSeatStatus;
module.exports.default = orbitSeatStatus;
