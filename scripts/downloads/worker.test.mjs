import assert from "node:assert/strict";
import test from "node:test";
import worker from "./worker.mjs";

test("a missing release file redirects to the matching GitHub asset", async (t) => {
  t.mock.method(globalThis, "fetch", async () => new Response(null, { status: 404 }));
  for (const [method, path] of [["GET", "v0.1.99/Zoes-linux-amd64.tar.gz"], ["HEAD", "v1.2.3-beta.1/appcast.xml"]]) {
    const response = await worker.fetch(new Request(`https://dl.zoes.dev/${path}?check=1`, { method }));
    assert.equal(response.status, 302);
    assert.equal(response.headers.get("Location"), `https://github.com/mingo023/zoes/releases/download/${path}`);
  }
});

test("range requests, errors and unrelated paths pass through unchanged", async (t) => {
  const path = "/v0.1.99/Zoes.dmg";
  for (const [status, url, method] of [
    [206, path, "GET"],
    [403, path, "GET"],
    [404, path, "POST"],
    [404, "/latest/Zoes.dmg", "GET"],
    [404, "/v1.2/invalid", "GET"],
    [404, "/v1.2.3/sub/file", "GET"],
  ]) {
    const request = new Request(`https://dl.zoes.dev${url}`, { method, headers: { Range: "bytes=0-3" } });
    const response = new Response(null, { status });
    const origin = t.mock.method(globalThis, "fetch", async () => response);
    assert.equal(await worker.fetch(request), response);
    assert.equal(origin.mock.calls[0].arguments[0], request);
    origin.mock.restore();
  }
});
