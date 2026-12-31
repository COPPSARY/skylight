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

/** Waits for `work`, but no longer than `ms`. */
async function within(work, ms) {
  let limit;
  await Promise.race([work, new Promise((done) => (limit = setTimeout(done, ms)))]);
  clearTimeout(limit);
}

/** What the island is told, the same for every version of OpenCode. */
function island(directory) {
  const sessions = new Map(); // id -> { parent, folder }
  const turns = new Set(); // sessions with a turn under way
  const texts = new Map(); // session -> { message, parts } of the newest answer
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

  /** Something is asked that cannot be shown whole, so it is only told of. OpenCode has the rest. */
  function raise(request, id, tool) {
    tell("event", event(id, "PermissionRequest", { tool_name: tool }));
    asks.set(request, { session: id, ticket: { cancel() {} } });
  }

  /** A question was answered, here or in OpenCode itself. */
  function settle(request) {
    const ask = asks.get(request);
    if (!ask) return;
    ask.ticket.cancel();
    asks.delete(request);
    if (!asking(ask.session)) tell("event", event(root(ask.session), "PostToolUse"));
  }

  /** The turn ended without an answer. */
  function stop(id, name) {
    drop(id);
    if (!helper(id) && turns.delete(id)) tell("event", event(id, name));
  }

  /** The turn ended. `send` takes what the user writes back on the island to the session. */
  function finish(id, send) {
    drop(id);
    // This can come twice after an error, which already ended the turn.
    if (helper(id) || !turns.delete(id)) return;
    const answer = [...(texts.get(id)?.parts.values() ?? [])].join("\n\n").trim();
    forget(id);
    const last = event(id, "Stop", { last_assistant_message: answer || undefined });
    const desk = wait("reply", last, REPLIES, async (got) => {
      if (!got.text) return;
      try {
        await send(got.text);
      } catch {
        tell("event", event(id, "StopFailure"));
      }
    });
    desks.set(id, Object.assign(desk, { last }));
  }

  /** Lets go of a session, without a word. */
  function lose(id) {
    drop(id);
    forget(id);
    turns.delete(id);
    sessions.delete(id);
    texts.delete(id);
  }

  function remove(id) {
    if (!helper(id)) tell("event", event(id, "SessionEnd"));
    lose(id);
  }

  const end = () => running.forEach((child) => child.kill());
  process.once("exit", end);

  /**
   * It closes, or starts over: nothing can be asked or answered any more.
   * `opencode run` closes in the same moment as it finishes, so how each
   * session ended is said again, and waited for.
   */
  async function close() {
    for (const { ticket } of asks.values()) ticket.cancel();
    asks.clear();
    for (const desk of desks.values()) {
      desk.cancel();
      tell("event", desk.last);
    }
    desks.clear();
    for (const id of turns) tell("event", event(id, "Interrupt"));
    turns.clear();
    // Also keeps OpenCode open until then, but not for long.
    await within(line, 2000);
    end();
    process.off("exit", end);
  }

  return { sessions, turns, texts, root, helper, event, tell, begin, question, raise, settle, stop, finish, lose, remove, close };
}

/** OpenCode 1 starts the plugin here. */
async function server({ client, directory }) {
  const { sessions, turns, texts, helper, event, tell, begin, question, settle, stop, finish, remove, close } = island(directory);
  const said = new Map(); // session -> { agent, model, variant } of the last prompt
  const calls = new Map(); // call id -> { session, args }

  async function send(id, text) {
    const sent = await client.session.promptAsync({
      path: { id },
      body: { ...said.get(id), parts: [{ type: "text", text }] },
    });
    if (sent.error) throw sent.error;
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
      case "session.deleted":
        remove(p.info.id);
        said.delete(p.info.id);
        break;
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
      case "question.rejected":
        settle(p.requestID);
        break;
      case "session.error":
        if (p.sessionID) stop(p.sessionID, p.error?.name === "MessageAbortedError" ? "Interrupt" : "StopFailure");
        break;
      case "session.idle": {
        const id = p.sessionID;
        for (const [call, made] of calls) if (made.session === id) calls.delete(call);
        finish(id, (text) => send(id, text));
        break;
      }
    }
  }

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
    dispose: close,
  };
}

/** What OpenCode 2 is asked to tell. The rest, such as each word of an answer, stays there. */
const TOLD = [
  "session.created", "session.deleted", "session.moved", "session.inbox.enqueued", "session.inbox.delivered",
  "session.inbox.cancelled", "session.step.started", "session.text.ended", "session.execution.succeeded",
  "session.execution.failed", "session.execution.interrupted", "permission.asked", "permission.replied",
  "form.created", "form.replied", "form.cancelled",
];

/** OpenCode 2 starts the plugin here, once for each folder it works in. */
async function setup(ctx) {
  const { sessions, turns, texts, root, helper, event, tell, begin, question, raise, settle, stop, finish, lose, remove, close } =
    island(ctx.location.directory);
  const calls = new Map(); // call id -> { session, message, tool, input, inner }, while it runs
  const prompts = new Map(); // id of a message the user sent -> its session, until it is taken up
  const busy = new Set(); // helpers at work
  const held = new Set(); // sessions that are done, but whose helpers are not
  const over = new AbortController();

  /** Finds out whose helper a session is, when it was there before this plugin. */
  async function know(id) {
    for (let i = 0; i < 8 && id && !sessions.has(id); i++) {
      const info = await ctx.session.get({ sessionID: id }).catch(() => null);
      sessions.set(id, { parent: info?.parentID, folder: info?.location?.directory });
      id = info?.parentID;
    }
  }

  // Events and calls are looked at one after the other, and OpenCode waits for none of it.
  let line = Promise.resolve();
  const next = (work) => {
    line = line.then(work).catch(() => {});
  };

  /**
   * What a permission is about, or null if that cannot be told for certain.
   * The user has to see all of what they allow.
   */
  function about({ action, resources, metadata, source }) {
    // Of a change to a file, only which file is shown.
    if (action === "edit") return { patterns: resources };
    if (action === "opencode_api") return { patterns: [...resources, metadata?.input?.body].filter(Boolean) };
    const { files, method, ...rest } = metadata ?? {};
    if (method && method !== "GET") return { patterns: resources.map((url) => `${method} ${url}`) };
    let input = calls.get(source?.id)?.input;
    if (calls.get(source?.id)?.tool === "execute" && action !== "execute") {
      // A program asks for one of the tools it runs, and OpenCode does not say which.
      const made = [...calls.values()].filter(
        (call) =>
          call.inner &&
          call.message === source.messageID &&
          call.tool === action &&
          (action !== "shell" || resources.every((part) => String(call.input?.command).includes(part))),
      );
      input = new Set(made.map((call) => JSON.stringify(call.input))).size === 1 ? made[0].input : undefined;
    }
    if (!input && (action === "shell" || resources.every((part) => part === "*"))) return null;
    return { ...input, ...rest, patterns: resources };
  }

  const end = (id) => {
    held.delete(id);
    finish(id, (text) => ctx.session.prompt({ sessionID: id, text }));
  };

  /**
   * A helper is done. That wakes the session that waits for it, which then
   * ends by itself. If it does not, it is said to be done after all.
   */
  function free(id) {
    const from = root(id);
    if (!busy.delete(id) || !held.has(from) || [...busy].some((other) => root(other) === from)) return;
    setTimeout(() => next(() => held.has(from) && end(from)), 3000).unref?.();
  }

  async function hear({ type, data: d }) {
    const id = d.sessionID ?? d.form?.sessionID;
    if (type === "session.created") sessions.set(id, { parent: d.parentID, folder: d.location.directory });
    else if (type !== "session.deleted") await know(id);
    if (/^session\.(deleted|moved|execution)/.test(type)) {
      for (const [call, made] of calls) if (made.session === id) calls.delete(call);
      held.delete(id);
      free(id);
    }
    switch (type) {
      case "session.deleted":
        remove(id);
        break;
      case "session.moved":
        // From here on the plugin of the other folder tells of it.
        if (d.location.directory !== ctx.location.directory) lose(id);
        break;
      case "session.inbox.enqueued":
        if (d.item.type === "user") prompts.set(d.inboxID, id);
        if (helper(id)) busy.add(id);
        break;
      case "session.inbox.cancelled":
        prompts.delete(d.inboxID);
        break;
      case "session.inbox.delivered":
        if (!prompts.delete(d.inboxID) || helper(id)) break;
        turns.delete(id);
        begin(id, "UserPromptSubmit");
        break;
      case "session.step.started":
        texts.set(id, { message: d.assistantMessageID, parts: new Map() });
        held.delete(id);
        // A turn that was not begun by a message, such as when a helper is done.
        begin(id, "PostToolUse");
        break;
      case "session.text.ended": {
        const text = texts.get(id);
        if (text?.message === d.assistantMessageID) text.parts.set(d.ordinal, d.text);
        break;
      }
      case "permission.asked": {
        const what = about(d);
        if (!what) {
          raise(d.id, id, d.action);
          break;
        }
        question(d.id, id, d.action, what, (got) => {
          if (got.reply) return ctx.permission.reply({ sessionID: id, requestID: d.id, decision: got.reply });
        });
        break;
      }
      case "form.created": {
        const { id: form, fields, metadata } = d.form;
        // Others are for programs that want to know something, such as a sign-in.
        if (metadata?.kind !== "question") break;
        const questions = fields.map((field) => ({
          question: field.description,
          header: field.title,
          multiple: field.type === "multiselect",
          options: field.options ?? [],
        }));
        question(form, id, "question", { questions }, (got) => {
          if (!got.answers) return;
          const given = fields.map(({ key, type }, i) => [key, type === "multiselect" ? got.answers[i] : got.answers[i].join(", ")]);
          return ctx.session.form.reply({ sessionID: id, formID: form, answer: Object.fromEntries(given) });
        });
        break;
      }
      case "permission.replied":
        settle(d.requestID);
        break;
      case "form.replied":
      case "form.cancelled":
        settle(d.id);
        break;
      case "session.execution.succeeded":
        // Helpers go on in the background, and may still ask something. To be done would take that off the island.
        if ([...busy].some((other) => other !== id && root(other) === id)) held.add(id);
        else end(id);
        break;
      case "session.execution.failed":
        stop(id, "StopFailure");
        break;
      case "session.execution.interrupted":
        stop(id, "Interrupt");
        break;
    }
  }

  await ctx.tool.hook("execute.before", ({ tool, codemode, sessionID: id, messageID: message, id: call, input }) => {
    next(async () => {
      calls.set(call, { session: id, message, tool, input, inner: codemode });
      await know(id);
      if (helper(id) || !STEPS.includes(tool)) return;
      const { command, path: filePath, patchText } = input ?? {};
      tell("step", event(id, "PreToolUse", { tool_name: tool, tool_input: { command, filePath, patchText } }));
    });
  });
  await ctx.tool.hook("execute.after", ({ id: call }) => {
    next(() => calls.delete(call));
  });

  (async () => {
    for await (const event of ctx.event.subscribe({ types: TOLD, signal: over.signal })) next(() => hear(event));
  })().catch(() => {});

  return async () => {
    await within(line, 500);
    over.abort();
    held.forEach(end);
    await close();
  };
}

// Each version takes the part it knows. The first one also takes this form.
export default { id: "skylight", server, setup };
