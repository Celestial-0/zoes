// A small owner client for an isolated real pocketd: its unix socket, the desktop's hello, every frame logged.
import { appendFileSync, writeFileSync } from "node:fs";

export type Frame = Record<string, any>;

export class Owner {
  ws!: WebSocket;
  frames: Frame[] = [];
  waiters: { ok: (f: Frame) => boolean; res: (f: Frame) => void }[] = [];
  n = 0;
  constructor(private sock: string, private log: string, private caps: string[]) {}

  async open(): Promise<Frame> {
    this.ws = new WebSocket(`ws+unix://${this.sock}:/`);
    this.ws.onmessage = (e) => {
      const f = JSON.parse(String(e.data));
      this.frames.push(f);
      appendFileSync(this.log, JSON.stringify({ dir: "recv", ...f }).slice(0, 4000) + "\n");
      this.waiters = this.waiters.filter((w) => (w.ok(f) ? (w.res(f), false) : true));
    };
    await new Promise<void>((res, rej) => { this.ws.onopen = () => res(); this.ws.onerror = () => rej(new Error("ws error")); });
    return this.call({ type: "hello", clientId: "desktop", protocolVersion: 3, caps: this.caps }, "hello");
  }

  send(f: Frame) {
    appendFileSync(this.log, JSON.stringify({ dir: "send", ...f }).slice(0, 4000) + "\n");
    this.ws.send(JSON.stringify(f));
  }

  waitFor(ok: (f: Frame) => boolean, ms = 15000): Promise<Frame> {
    const seen = this.frames.find(ok);
    if (seen) return Promise.resolve(seen);
    return new Promise((res, rej) => {
      const t = setTimeout(() => rej(new Error("timeout waiting for a frame")), ms);
      this.waiters.push({ ok, res: (f) => (clearTimeout(t), res(f)) });
    });
  }

  /** Sends a request with a fresh id and waits for the reply that carries it. */
  call(f: Frame, prefix = "r"): Promise<Frame> {
    const id = `${prefix}${++this.n}`;
    const p = this.waitFor((r) => r.id === id && r !== undefined && (r.type === "ack" || r.type === "error" || r.type === f.type || r.type === "hello.ok"));
    this.send({ ...f, id });
    return p;
  }

  close() { this.ws.close(); }
}

export const results: { step: string; ok: boolean; detail: string }[] = [];
export function check(step: string, ok: boolean, detail: unknown) {
  const d = typeof detail === "string" ? detail : JSON.stringify(detail);
  results.push({ step, ok, detail: d.slice(0, 300) });
  console.log(`${ok ? "PASS" : "FAIL"}  ${step}  ${d.slice(0, 300)}`);
}
export const save = (path: string) => writeFileSync(path, results.map((r) => JSON.stringify(r)).join("\n") + "\n");
