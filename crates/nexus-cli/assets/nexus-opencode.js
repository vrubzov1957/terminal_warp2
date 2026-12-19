// Installed by "nexus skill setup".
// Managed by Nexus Terminal; reinstalling or updating the integration overwrites this file.
// Add custom hooks/plugins beside this file instead of editing it.
// NEXUS_INTEGRATION_ID=opencode
// NEXUS_INTEGRATION_VERSION=1

import { spawn } from "node:child_process";
import path from "node:path";

const AGENT = "opencode";
const CHILD_EVENT_STATES = new Map([
  ["permission.asked", "blocked"],
  ["question.asked", "blocked"],
  ["permission.replied", "working"],
  ["question.replied", "working"],
  ["question.rejected", "working"],
]);
const SESSION_STATE_BY_STATUS = new Map([
  ["idle", "idle"],
  ["active", "working"],
  ["busy", "working"],
  ["pending", "working"],
  ["retry", "working"],
  ["running", "working"],
  ["streaming", "working"],
  ["working", "working"],
]);

let state = "idle";
let title = "";
let rootSessionID = "";
const childSessions = new Map();

function nexusBinary() {
  const dir = process.env.NEXUS_BIN_DIR;
  return dir ? path.join(dir, "nexus") : "nexus";
}

function report(nextState, sessionID, nextTitle) {
  if (nextState) state = nextState;
  if (typeof nextTitle === "string" && nextTitle.trim()) title = nextTitle.trim();
  if (!process.env.NEXUS_PANE_KEY) return;
  const args = ["agent", "report", "--state", state, "--agent", AGENT];
  if (title) args.push("--title", title);
  const session = sessionID || rootSessionID;
  if (session) args.push("--session-id", session);
  try {
    const child = spawn(nexusBinary(), args, {
      env: process.env,
      stdio: "ignore",
      windowsHide: true,
    });
    const timer = setTimeout(() => {
      try { child.kill(); } catch {}
    }, 500);
    timer.unref?.();
    child.on("error", () => {});
    child.on("exit", () => clearTimeout(timer));
  } catch {
    // Fail open: status reporting must never break the agent.
  }
}

function sessionIDFromProperties(properties) {
  return typeof properties?.sessionID === "string" && properties.sessionID
    ? properties.sessionID
    : undefined;
}

function stateFromSessionStatus(status) {
  const kind = typeof status === "string" ? status : status?.type;
  return typeof kind === "string" ? SESSION_STATE_BY_STATUS.get(kind.toLowerCase()) : undefined;
}

function ownsLocalLifecycle() {
  const args = process.argv.slice(2);
  const separator = args.indexOf("--");
  if (separator !== -1) args.splice(separator);
  if (args.some((arg) => arg === "--attach" || arg.startsWith("--attach="))) return false;
  return !["serve", "web", "attach"].includes(args[0]);
}

export const NexusAgentStatePlugin = async () => {
  if (!ownsLocalLifecycle() || !process.env.NEXUS_PANE_KEY) {
    return {};
  }

  return {
    "chat.message": async ({ sessionID }) => {
      if (sessionID && childSessions.has(sessionID)) return;
      report("working", sessionID);
    },
    event: async ({ event }) => {
      const type = event?.type;
      const properties = event?.properties ?? {};
      const sessionID = sessionIDFromProperties(properties);
      const info = properties.info;
      if (info?.id && info.parentID) childSessions.set(info.id, info.parentID);
      const infoTitle = typeof info?.title === "string" ? info.title : "";

      if (sessionID && childSessions.has(sessionID)) {
        const next = CHILD_EVENT_STATES.get(type);
        if (next) {
          let root = sessionID;
          while (childSessions.has(root)) root = childSessions.get(root) || root;
          report(next, root);
        }
        return;
      }

      switch (type) {
        case "session.created":
          if (sessionID) rootSessionID = sessionID;
          if (infoTitle) report(null, sessionID, infoTitle);
          break;
        case "session.updated":
          if (infoTitle) report(null, sessionID, infoTitle);
          else report(null, sessionID);
          break;
        case "session.status": {
          const next = stateFromSessionStatus(properties.status);
          report(next || null, sessionID, infoTitle || undefined);
          break;
        }
        case "tool.execute.before":
        case "tool.execute.after":
        case "permission.replied":
        case "question.replied":
        case "question.rejected":
        case "session.compacted":
          report("working", sessionID, infoTitle || undefined);
          break;
        case "permission.asked":
        case "question.asked":
          report("blocked", sessionID);
          break;
        case "session.error":
          report("error", sessionID, properties.error?.message || undefined);
          break;
        case "session.idle":
          report(state === "working" || state === "blocked" ? "done" : "idle", sessionID);
          break;
        case "session.deleted":
          if (sessionID && sessionID === rootSessionID) report("idle", sessionID);
          break;
        default:
          break;
      }
    },
  };
};

// Export the same function in both shapes accepted by OpenCode versions:
// a named/default plugin function and a module object with `id` and `server`.
NexusAgentStatePlugin.id = "nexus.opencode";
NexusAgentStatePlugin.server = NexusAgentStatePlugin;
export const NexusAgentState = NexusAgentStatePlugin;
export default NexusAgentStatePlugin;
