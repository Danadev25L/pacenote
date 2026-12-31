/**
 * The part of the Model Context Protocol that a server with tools needs, over stdin and stdout.
 * It is small on purpose: every program that uses the server starts a copy of it.
 */
import { createInterface } from 'node:readline';

const VERSIONS = ['2025-11-25', '2025-06-18', '2025-03-26', '2024-11-05'];
const wrong = (code, message) => Object.assign(new Error(message), { code });

/** The base of a server. Yours extends it, lists its `tools` and says in `call` what they do. */
export class Protocol {
  #running = new Map(); #waiting = new Map(); #id = 0;

  /**
   * @param {(message: object) => void} send
   * @param {{name: string, title: string, version: string, instructions: string}} about
   */
  constructor(send, about) {
    this.send = send;
    this.about = about;
    /** Each with `name`, `title`, `description`, `inputSchema` and `annotations`. @type {any[]} */
    this.tools = [];
    /** Can the other program show a question to its person? */
    this.canAsk = false;
  }

  /**
   * What a tool does. `say` tells the other program how far it is.
   * @param {string} name @param {any} args @param {{signal: AbortSignal, say: (message: string) => void}} o
   * @returns {Promise<{text: string, bad?: boolean}>} `bad`: it did not work
   */
  async call(name, args, o) { throw new Error(`"${name}" does nothing yet`); }

  /** One message from the other side. */
  async receive(m) {
    if (m.id !== undefined && !m.method) { const w = this.#waiting.get(m.id); this.#waiting.delete(m.id); w?.(m); return; }
    if (m.id === undefined) { if (m.method === 'notifications/cancelled') this.#running.get(m.params?.requestId)?.abort(); return; }
    const ctl = new AbortController();
    this.#running.set(m.id, ctl);
    let reply;
    try { reply = { result: await this.#answer(m, ctl.signal) }; } catch (e) { reply = { error: { code: e.code || -32603, message: e.message } }; }
    this.#running.delete(m.id);
    if (!ctl.signal.aborted) this.send({ jsonrpc: '2.0', id: m.id, ...reply });
  }

  async #answer({ method, params = {} }, signal) {
    switch (method) {
      case 'initialize': {
        const { instructions, ...serverInfo } = this.about;
        this.canAsk = Boolean(params.capabilities?.elicitation);
        return { protocolVersion: VERSIONS.includes(params.protocolVersion) ? params.protocolVersion : VERSIONS[0], capabilities: { tools: {} }, serverInfo, instructions };
      }
      case 'ping': return {};
      case 'tools/list': return { tools: this.tools };
      case 'tools/call': return this.#use(params, signal);
      default: throw wrong(-32601, `unknown method: ${method}`);
    }
  }

  /** An error of a tool is an answer too: the AI on the other side reads it and can do better. */
  async #use({ name, arguments: args = {}, _meta }, signal) {
    const tool = this.tools.find((t) => t.name === name);
    if (!tool) throw wrong(-32602, `unknown tool: ${name}`);
    const missing = (tool.inputSchema.required || []).filter((k) => args[k] === undefined || args[k] === null);
    const token = _meta?.progressToken;
    let n = 0;
    const say = (message) => { if (token !== undefined) this.send({ jsonrpc: '2.0', method: 'notifications/progress', params: { progressToken: token, progress: ++n, message } }); };
    let r;
    try {
      r = missing.length ? { text: `Something is missing: ${missing.map((k) => `\`${k}\` (${tool.inputSchema.properties[k].description})`).join(', ')}`, bad: true } : await this.call(name, args, { signal, say });
    } catch (e) { r = { text: `That did not work: ${e.message}`, bad: true }; }
    return { content: [{ type: 'text', text: r.text }], ...(r.bad ? { isError: true } : {}) };
  }

  /**
   * Shows a question to the person in front of the other program. There is no answer if nobody gives one in time, or if `signal` says stop.
   * @param {string} message @param {object} requestedSchema @param {{signal?: AbortSignal, ms?: number}} [o]
   * @returns {Promise<{action?: string, content?: any} | undefined>}
   */
  async ask(message, requestedSchema, { signal, ms = 600_000 } = {}) {
    if (signal?.aborted) return undefined;
    const id = `ask-${++this.#id}`;
    this.send({ jsonrpc: '2.0', id, method: 'elicitation/create', params: { message, requestedSchema } });
    let stop;
    let clock;
    const { result } = await new Promise((ok) => {
      this.#waiting.set(id, ok);
      // The other program may take the question away again.
      stop = () => { if (this.#waiting.delete(id)) this.send({ jsonrpc: '2.0', method: 'notifications/cancelled', params: { requestId: id, reason: 'no answer in time' } }); ok({}); };
      signal?.addEventListener('abort', stop, { once: true });
      clock = setTimeout(stop, ms).unref();
    });
    clearTimeout(clock);
    signal?.removeEventListener('abort', stop);
    return result;
  }

  /** The other program has hung up. */
  async close() {}
}

/**
 * Connects a server with the program that has started us, until that one hangs up.
 * @param {(send: (message: object) => void) => Protocol} make
 */
export async function talk(make, { input = process.stdin, output = process.stdout } = {}) {
  const send = (m) => output.write(`${JSON.stringify(m)}\n`);
  const no = (code, message) => send({ jsonrpc: '2.0', id: null, error: { code, message } });
  output.on('error', () => {}); // nobody listens any more, so `input` ends too
  const server = make(send);
  const open = new Set();
  for await (const line of createInterface({ input })) {
    if (!line.trim()) continue;
    let m;
    try { m = JSON.parse(line); } catch { no(-32700, 'not JSON'); continue; }
    if (!m || typeof m !== 'object' || Array.isArray(m)) { no(-32600, 'not a message'); continue; }
    const job = server.receive(m).finally(() => open.delete(job));
    open.add(job);
  }
  let clock;
  await Promise.race([Promise.allSettled(open), new Promise((ok) => { clock = setTimeout(ok, 3000); })]);
  clearTimeout(clock);
  await server.close();
}
