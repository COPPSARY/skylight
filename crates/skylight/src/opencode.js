// Skylight plugin for OpenCode.
// Skylight writes this file, and removes it when OpenCode is turned off under "AI tools".
// Changes made here are overwritten.
//
// It tells the island on this computer what sessions are doing, through the
// skylight-hook program, and brings back what you answer there. Prompts are
// never passed on.
import { spawn } from "node:child_process";

const HOOK = __HOOK__;
/** Tools whose steps the island tells of. None while that is turned off. */
const STEPS = __STEPS__;
/** How long a question and a reply are waited for, in seconds. */
const ASKS = __ASKS__;
const REPLIES = __REPLIES__;

export const Skylight = async ({ client, directory }) => {
  const sessions = new Map(); // id -> { parent, folder }
  const turns = new Set(); // sessions with a turn under way
  const said = new Map(); // session -> { agent, model, variant } of the last prompt
  const texts = new Map(); // session -> { message, parts } of the newest answer
  const calls = new Map(); // call id -> { session, args }
  const asks = new Map(); // request id -> { session, ticket }
  const desks = new Map(); // session -> ticket that waits for a reply
  const running = new Set(); // hook programs still at work

  /** Helpers inside a session report through the session that started them. */
  const root = (id) => {
    for (let i = 0; i < 8 && sessions.get(id)?.parent; i++) id = sessions.get(id).parent;
    return id;
  };
  const helper = (id) => !!sessions.get(id)?.parent;

  const event = (id, name, more) => ({
    hook_event_name: name,
    session_id: root(id),
    cwd: sessions.get(root(id))?.folder || directory,
    agent_id: helper(id) ? id : undefined,
    ...more,
  });

  /** Runs the hook program. `answer` is what it prints, or null. */
  function start(mode, input, seconds) {
    let child;
    const answer = new Promise((done) => {
      try {
        child = spawn(HOOK, [mode, "3"], { stdio: ["pipe", "pipe", "ignore"], windowsHide: true });
      } catch {
        return done(null);
      }
      let out = "";
      const late = setTimeout(() => child.kill(), seconds * 1000);
      const over = () => {
        clearTimeout(late);
        running.delete(child);
        try {
          done(JSON.parse(out));
        } catch {
          done(null);
        }
      };
      running.add(child);
      child.on("error", over);
      child.on("close", over);
      child.stdout?.on("data", (data) => (out += data));
      child.stdin?.on("error", () => {});
      child.stdin?.end(JSON.stringify(input));
      // None of this may keep OpenCode from closing.
      late.unref?.();
      child.unref();
      child.stdin?.unref?.();
      child.stdout?.unref?.();
    });
    return { child, answer };
  }

  // Messages leave one after the other, so that none overtakes the one before.
  let line = Promise.resolve();
  const tell = (mode, input) => {
    line = line.then(() => start(mode, input, 5).answer).catch(() => {});
  };

  /** Sends a message whose sender stays for an answer. */
  function wait(mode, input, seconds, take) {
    const ticket = {
      gone: false,
      child: null,
      cancel() {
        this.gone = true;
        this.child?.kill();
      },
    };
    line = line
      .then(() => {
        if (ticket.gone) return;
        const { child, answer } = start(mode, input, seconds);
        ticket.child = child;
        answer.then((got) => !ticket.gone && got && take(got)).catch(() => {});
      })
      .catch(() => {});
    return ticket;
  }

  const forget = (id) => {
    desks.get(id)?.cancel();
    desks.delete(id);
  };

  /** Takes back the questions of a session, which closes their cards. */
  const drop = (id) => {
    for (const [request, ask] of asks) {
      if (ask.session !== id) continue;
      ask.ticket.cancel();
      asks.delete(request);
    }
  };

  const asking = (id) => [...asks.values()].some((ask) => root(ask.session) === root(id));

  function begin(id, name) {
    if (helper(id) || turns.has(id)) return;
    turns.add(id);
    forget(id);
    tell("event", event(id, name));
  }

  function question(request, id, tool, input, take) {
    const ticket = wait("ask", event(id, "PermissionRequest", { tool_name: tool, tool_input: input }), ASKS, take);
    asks.set(request, { session: id, ticket });
  }

  /** The user wrote back on the island. It goes to the session as their message. */
  async function reply(id, text) {
    try {
      const sent = await client.session.promptAsync({
        path: { id },
        body: { ...said.get(id), parts: [{ type: "text", text }] },
      });
      if (sent.error) throw sent.error;
    } catch {
      tell("event", event(id, "StopFailure"));
    }
  }

  /** What a permission is about: the call that needs it, and what it says itself. */
  function about(asked) {
    // Of a change to a file, only which file is shown.
    if (asked.permission === "edit") return { patterns: asked.patterns };
    const { diff, ...rest } = asked.metadata ?? {};
    return { ...calls.get(asked.tool?.callID)?.args, ...rest, patterns: asked.patterns };
  }

  function hear({ type, properties: p }) {
    switch (type) {
      case "session.created":
      case "session.updated":
        sessions.set(p.info.id, { parent: p.info.parentID, folder: p.info.directory });
        break;
      case "session.deleted": {
        const id = p.info.id;
        drop(id);
        forget(id);
        turns.delete(id);
        if (!helper(id)) tell("event", event(id, "SessionEnd"));
        sessions.delete(id);
        said.delete(id);
        texts.delete(id);
        break;
      }
      case "session.status":
        // A turn that was not begun by a message, such as a command.
        if (p.status.type === "busy") begin(p.sessionID, "PostToolUse");
        break;
      case "message.updated": {
        const { info } = p;
        // A summary made to save room is no answer to the user.
        if (info.role !== "assistant" || info.summary === true) break;
        if (texts.get(info.sessionID)?.message !== info.id) {
          texts.set(info.sessionID, { message: info.id, parts: new Map() });
        }
        break;
      }
      case "message.part.updated": {
        const { part } = p;
        const text = texts.get(part.sessionID);
        if (part.type === "text" && !part.synthetic && text?.message === part.messageID) text.parts.set(part.id, part.text);
        break;
      }
      case "permission.asked":
        question(p.id, p.sessionID, p.permission, about(p), (got) => {
          if (got.reply) {
            client.postSessionIdPermissionsPermissionId({
              path: { id: p.sessionID, permissionID: p.id },
              body: { response: got.reply },
            });
          }
        });
        break;
      case "question.asked":
        question(p.id, p.sessionID, "question", { questions: p.questions }, (got) => {
          if (got.answers) {
            // The client that plugins get has no call of its own for this.
            client._client.post({
              url: "/question/{requestID}/reply",
              path: { requestID: p.id },
              body: { answers: got.answers },
              headers: { "Content-Type": "application/json" },
            });
          }
        });
        break;
      case "permission.replied":
      case "question.replied":
      case "question.rejected": {
        const ask = asks.get(p.requestID);
        if (!ask) break;
        ask.ticket.cancel();
        asks.delete(p.requestID);
        if (!asking(ask.session)) tell("event", event(root(ask.session), "PostToolUse"));
        break;
      }
      case "session.error": {
        const id = p.sessionID;
        if (!id) break;
        drop(id);
        if (helper(id) || !turns.delete(id)) break;
        tell("event", event(id, p.error?.name === "MessageAbortedError" ? "Interrupt" : "StopFailure"));
        break;
      }
      case "session.idle": {
        const id = p.sessionID;
        drop(id);
        for (const [call, made] of calls) if (made.session === id) calls.delete(call);
        // This comes twice after an error, which already ended the turn.
        if (helper(id) || !turns.delete(id)) break;
        const answer = [...(texts.get(id)?.parts.values() ?? [])].join("\n\n").trim();
        forget(id);
        const stop = event(id, "Stop", { last_assistant_message: answer || undefined });
        const desk = wait("reply", stop, REPLIES, (got) => got.text && reply(id, got.text));
        desks.set(id, Object.assign(desk, { stop }));
        break;
      }
    }
  }

  process.once("exit", () => running.forEach((child) => child.kill()));

  return {
    event: async ({ event }) => {
      // Nothing that goes wrong here may get in the way of OpenCode.
      try {
        hear(event);
      } catch {}
    },
    "chat.message": async ({ sessionID: id }, { message }) => {
      try {
        const { agent, model } = message;
        if (model) {
          const { providerID, modelID, variant } = model;
          said.set(id, { agent, model: { providerID, modelID }, variant });
        }
        if (helper(id)) return;
        turns.delete(id);
        begin(id, "UserPromptSubmit");
      } catch {}
    },
    "tool.execute.before": async ({ tool, sessionID: id, callID }, { args }) => {
      try {
        calls.set(callID, { session: id, args });
        if (helper(id) || !STEPS.includes(tool)) return;
        const { command, filePath, patchText } = args ?? {};
        tell("step", event(id, "PreToolUse", { tool_name: tool, tool_input: { command, filePath, patchText } }));
      } catch {}
    },
    // It closes, or starts over: nothing can be asked or answered any more.
    // `opencode run` closes in the same moment as it finishes, so how each
    // session ended is said again, and waited for.
    dispose: async () => {
      for (const { ticket } of asks.values()) ticket.cancel();
      asks.clear();
      for (const desk of desks.values()) {
        desk.cancel();
        tell("event", desk.stop);
      }
      desks.clear();
      for (const id of turns) tell("event", event(id, "Interrupt"));
      turns.clear();
      // Also keeps OpenCode open until then, but not for long.
      let limit;
      await Promise.race([line, new Promise((done) => (limit = setTimeout(done, 2000)))]);
      clearTimeout(limit);
      running.forEach((child) => child.kill());
    },
  };
};
