import assert from "node:assert/strict";
import { test } from "node:test";
import { Either, Schema } from "effect";
import * as protocol from "../dist/index.js";

const decode = (schema, raw) => Schema.decodeUnknownEither(schema)(raw, { onExcessProperty: "error" });

test("the task inbox cap is pocketd's string", () => {
  assert.equal(protocol.CAP_BOT_TASKS, "bot.tasks.v1");
});

test("a task row needs a known group and leaves its settle time, agent and branch out when it has none", () => {
  const row = { taskId: "t1", title: "Retry uploads", group: "todo", createdAt: 1, preview: "" };
  const list = { type: "bot.tasks.list", id: "r", botId: "b", counts: { needs: 0, working: 0, todo: 1, done: 0, failed: 0, stopped: 0 }, rows: [row] };
  assert.ok(Either.isRight(decode(protocol.ServerMessage, list)));
  assert.ok(Either.isLeft(decode(protocol.ServerMessage, { ...list, rows: [{ ...row, group: "queued" }] })));
});

test("a comment carries the id the client made for it", () => {
  const comment = { type: "bot.task.comment", id: "r", botId: "b", taskId: "t1", text: "Ship it" };
  assert.ok(Either.isLeft(decode(protocol.ClientMessage, comment)));
  assert.ok(Either.isRight(decode(protocol.ClientMessage, { ...comment, commentId: "c1" })));
});
