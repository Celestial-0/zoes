import assert from "node:assert/strict";
import { test } from "node:test";
import { Either, Schema } from "effect";
import { ServerMessage } from "../dist/index.js";

// pocketd sends a bot's automation with the bot it runs as and who turned it on; an unknown field fails decoding.
test("an automation run as a bot decodes with its bot and who turned it on", () => {
  const raw = {
    type: "automations",
    runs: [],
    automations: [{
      id: "a1", name: "Nightly", prompt: "p", provider: "claude", folder: "/r",
      schedule: { kind: "interval", everyMin: 60 }, enabled: true,
      botId: "bot_pm", createdByBot: "bot_lead", enabledBy: "owner", enabledAt: 1764000000000,
    }],
  };
  const decoded = Schema.decodeUnknownEither(ServerMessage)(raw, { onExcessProperty: "error" });
  assert.ok(Either.isRight(decoded), Either.isLeft(decoded) ? String(decoded.left) : "");
  assert.equal(decoded.right.automations[0].botId, "bot_pm");
  assert.equal(decoded.right.automations[0].enabledAt, 1764000000000);
});
