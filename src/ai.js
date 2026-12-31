/**
 * Talking to an AI. One small function, `ask`, for every provider:
 *
 *   claude-opus-5-6            Claude through the official SDK, or through the `claude`
 *                              command if you use Claude Code and have no API key
 *   openai:<model>             OpenAI          (OPENAI_API_KEY)
 *   gemini:<model>             Google          (GEMINI_API_KEY)
 *   openrouter:<model>         OpenRouter      (OPENROUTER_API_KEY)
 *   ollama:<model>             a model on your own computer, free
 *   custom:<model>             any OpenAI-style server (PACENOTE_BASE_URL, PACENOTE_API_KEY)
 */
import { spawn } from 'node:child_process';
import { existsSync, mkdirSync, readdirSync } from 'node:fs';
import { homedir } from 'node:os';
import { delimiter, join } from 'node:path';
import { home } from './trail.js';

export const STRONG = process.env.PACENOTE_MODEL || 'claude-opus-5-6';
export const FAST = process.env.PACENOTE_FAST_MODEL || 'claude-haiku-5-5';

/** US dollars per million tokens: in, out, read again from cache. Used to show what a run cost. */
const PRICE = {
  'claude-haiku-5-5': [0.1, 0.5, 0.01], 'claude-sonnet-5-6': [2, 10, 0.1], 'claude-opus-5-6': [4, 20, 0.2], 'claude-opus-5-5': [4, 20, 0.2], 'claude-fable-5-2': [8, 40, 0.2],
};
const SERVERS = {
  openai: ['https://api.openai.com/v1', 'OPENAI_API_KEY'], gemini: ['https://generativelanguage.googleapis.com/v1beta/openai', 'GEMINI_API_KEY'],
  openrouter: ['https://openrouter.ai/api/v1', 'OPENROUTER_API_KEY'], ollama: [`${process.env.OLLAMA_HOST || 'http://127.0.0.1:11434'}/v1`, ''], custom: [process.env.PACENOTE_BASE_URL || '', 'PACENOTE_API_KEY'],
};
/** Long enough for a model on your own computer that has to be loaded first. */
const PATIENCE = 180000;
/** Models that may decline a request; the API then lets another model answer. */
const FALLBACK = /^claude-(opus-5|fable-5|sonnet-5-[56])/;

const which = (name) => (process.env.PATH || '').split(delimiter).map((d) => join(d, name)).find((p) => existsSync(p));
const signedIn = () => {
  if (process.env.ANTHROPIC_API_KEY || process.env.ANTHROPIC_AUTH_TOKEN || process.env.ANTHROPIC_PROFILE) return true;
  try { return readdirSync(join(process.env.XDG_CONFIG_HOME || join(homedir(), '.config'), 'anthropic')).length > 0; } catch { return false; }
};

const parts = (model) => /^(openai|gemini|openrouter|ollama|custom):(.+)$/.exec(model)?.slice(1) || [];

/** Can this AI be asked without any further setup? @param {string} model */
export function usable(model) {
  const [provider] = parts(model);
  if (!provider) return signedIn() || Boolean(which('claude'));
  const [base, key] = SERVERS[provider];
  return Boolean(base) && (provider === 'custom' || !key || Boolean(process.env[key]));
}
/** Can a task be done without any further setup? */
export const hasAI = () => usable(FAST);

/** @typedef {{text: string, json?: any, in: number, out: number, cached: number, cost: number, ms: number, model: string}} Answer */

/**
 * @param {string} model
 * @param {{effort?: string, via?: 'sdk'|'cli', patience?: number}} [o] `patience`: how long one answer may take, in milliseconds
 */
export function makeAI(model, o = {}) {
  const [provider, name] = parts(model);
  const ask = provider ? openAIStyle(provider, name) : (o.via || (signedIn() ? 'sdk' : which('claude') ? 'cli' : 'sdk')) === 'sdk' ? claudeSDK(model) : claudeCLI(model);
  const total = { calls: 0, in: 0, out: 0, cached: 0, cost: 0, ms: 0 };
  return {
    model,
    total,
    /**
     * @param {{system: string, text: string, images?: Buffer[], schema?: object, effort?: string, max?: number, signal?: AbortSignal}} q
     * @returns {Promise<Answer>}
     */
    async ask(q) {
      let last;
      let late = 0;
      for (let i = 0; i < 4; i++) {
        const t = performance.now();
        const clock = AbortSignal.timeout(o.patience || PATIENCE);
        try {
          const a = { ...(await ask({ max: 4000, ...q, effort: q.effort || o.effort || 'low', signal: q.signal ? AbortSignal.any([q.signal, clock]) : clock })), model };
          a.ms = Math.round(performance.now() - t);
          a.cost ??= price(name || model, a);
          if (q.schema) a.json = readJSON(a.text);
          total.calls++;
          for (const k of ['in', 'out', 'cached', 'cost', 'ms']) total[k] += a[k] || 0;
          return a;
        } catch (e) {
          last = clock.aborted ? new Error(`${model} did not answer within ${Math.round((o.patience || PATIENCE) / 1000)} seconds`) : e;
          if (e.final || q.signal?.aborted || (clock.aborted && ++late > 1)) throw last;
          await new Promise((ok) => setTimeout(ok, 800 * 2 ** i + Math.random() * 400));
        }
      }
      throw last;
    },
  };
}

/** What an answer costs in US dollars, by the price list. Putting tokens into the cache costs a quarter more. @param {string} model @param {{in: number, out: number, cached?: number, wrote?: number}} a */
export function price(model, a) { const p = PRICE[model]; return p ? ((a.in - (a.cached || 0) + (a.wrote || 0) / 4) * p[0] + (a.cached || 0) * p[2] + a.out * p[1]) / 1e6 : 0; }

export function readJSON(text) {
  const s = String(text).replace(/^[\s\S]*?```(?:json)?\s*\n|\n```[\s\S]*$/g, '').trim();
  const from = Math.min(...['{', '['].map((c) => { const i = s.indexOf(c); return i < 0 ? Infinity : i; }));
  const to = Math.max(s.lastIndexOf('}'), s.lastIndexOf(']'));
  if (from === Infinity || to < from) throw new Error('the AI did not answer with JSON');
  return JSON.parse(s.slice(from, to + 1));
}

const fatal = (message) => Object.assign(new Error(message), { final: true });
const HELP = 'No AI is set up. Sign in with `ant auth login`, or set ANTHROPIC_API_KEY, or install Claude Code, or pass --model ollama:<name> for a local model.';

// ------------------------------------------------------------- Claude, official SDK

function claudeSDK(model) {
  let client = null;
  return async (q) => {
    const { default: Anthropic } = await import('@anthropic-ai/sdk').catch(() => { throw fatal('The Claude SDK is missing. Run: npm install @anthropic-ai/sdk'); });
    client ??= new Anthropic({ maxRetries: 3 });
    const content = [...(q.images || []).map((b) => ({ type: 'image', source: { type: 'base64', media_type: 'image/png', data: b.toString('base64') } })), { type: 'text', text: q.text }];
    const body = {
      model, max_tokens: q.max,
      // The instructions never change during a run, so they are paid for once.
      system: [{ type: 'text', text: q.system, cache_control: { type: 'ephemeral' } }],
      messages: [{ role: 'user', content }],
      output_config: { effort: q.effort, ...(q.schema ? { format: { type: 'json_schema', schema: q.schema } } : {}) },
    };
    let m;
    try {
      m = FALLBACK.test(model)
        ? await client.beta.messages.stream({ ...body, betas: ['server-side-fallback-2026-07-01'], fallbacks: 'default' }, { signal: q.signal }).finalMessage()
        : await client.messages.stream(body, { signal: q.signal }).finalMessage();
    } catch (e) {
      if (e instanceof Anthropic.AuthenticationError || /api ?key|auth/i.test(e.message || '')) throw fatal(HELP);
      if (e instanceof Anthropic.BadRequestError || e instanceof Anthropic.NotFoundError || e instanceof Anthropic.PermissionDeniedError) throw fatal(e.message);
      throw e;
    }
    if (m.stop_reason === 'refusal') throw fatal(`The AI declined: ${m.stop_details?.explanation || 'no reason given'}`);
    if (m.stop_reason === 'schema_enforcement_failed' || (q.schema && m.stop_reason === 'max_tokens')) throw new Error(`no usable answer (${m.stop_reason})`);
    const u = m.usage;
    const [cached, wrote] = [u.cache_read_input_tokens || 0, u.cache_creation_input_tokens || 0];
    return { text: m.content.filter((b) => b.type === 'text').map((b) => b.text).join(''), in: u.input_tokens + cached + wrote, out: u.output_tokens, cached, wrote };
  };
}

// --------------------------------------- Claude, through the command of Claude Code

/** A folder with nothing in it: the command looks through the folder it is started in, and no files or instructions from there should leak into the question. */
const nowhere = () => { const empty = join(home(), 'empty'); mkdirSync(empty, { recursive: true, mode: 0o700 }); return empty; };

/** Left alone, the command puts every question into a cache, which doubles its price although nobody asks it again, and at times it asks a second question to find a title. */
const PLAIN = { DISABLE_PROMPT_CACHING: '1', CLAUDE_CODE_DISABLE_TERMINAL_TITLE: '1' };

function claudeCLI(model) {
  const bin = which('claude');
  return (q) => new Promise((ok, no) => {
    if (!bin) { no(fatal(HELP)); return; }
    const pictures = q.images?.length;
    const args = ['-p', '--model', model, '--effort', q.effort, '--tools', '', '--strict-mcp-config', '--setting-sources', '', '--no-session-persistence', '--disable-slash-commands', '--system-prompt', q.system,
      '--output-format', pictures ? 'stream-json' : 'json', ...(pictures ? ['--input-format', 'stream-json', '--verbose'] : []), ...(q.schema ? ['--json-schema', JSON.stringify(q.schema)] : [])];
    const child = spawn(bin, args, { cwd: nowhere(), env: { ...PLAIN, ...process.env }, stdio: ['pipe', 'pipe', 'pipe'], signal: q.signal });
    let out = '';
    let err = '';
    child.stdout.on('data', (d) => { out += d; });
    child.stderr.on('data', (d) => { err += d; });
    child.on('error', no);
    child.on('close', (code) => {
      try {
        const r = pictures ? out.trim().split('\n').map((l) => JSON.parse(l)).find((x) => x.type === 'result') : JSON.parse(out);
        if (!r || r.is_error) { const why = String(r?.result || err || `claude ended with code ${code}`).slice(0, 300); throw /log ?in|auth|credit|usage limit|can't help with|usage policy/i.test(why) ? fatal(why) : new Error(why); }
        const u = r.usage || {};
        const cached = u.cache_read_input_tokens || 0;
        ok({ text: r.structured_output ? JSON.stringify(r.structured_output) : r.result, in: (u.input_tokens || 0) + cached + (u.cache_creation_input_tokens || 0), out: u.output_tokens || 0, cached, cost: r.total_cost_usd });
      } catch (e) { no(e.final ? e : new Error(`claude: ${e.message.slice(0, 200)} ${err.slice(0, 200)}`)); }
    });
    child.stdin.on('error', () => {});
    child.stdin.end(pictures ? `${JSON.stringify({ type: 'user', message: { role: 'user', content: [...q.images.map((b) => ({ type: 'image', source: { type: 'base64', media_type: 'image/png', data: b.toString('base64') } })), { type: 'text', text: q.text }] } })}\n` : q.text);
  });
}

// ------------------------------------------ everyone else: the OpenAI style of server

function openAIStyle(provider, model) {
  const [base, env] = SERVERS[provider];
  return async (q) => {
    if (!base) throw fatal('Set PACENOTE_BASE_URL to the address of your server.');
    const key = env ? process.env[env] : '';
    if (env && !key && provider !== 'custom') throw fatal(`Set ${env} to use ${provider}.`);
    const user = q.images?.length ? [...q.images.map((b) => ({ type: 'image_url', image_url: { url: `data:image/png;base64,${b.toString('base64')}` } })), { type: 'text', text: q.text }] : q.text;
    const res = await fetch(`${base}/chat/completions`, {
      method: 'POST', signal: q.signal, headers: { 'content-type': 'application/json', ...(key ? { authorization: `Bearer ${key}` } : {}) },
      body: JSON.stringify({ model, messages: [{ role: 'system', content: q.system }, { role: 'user', content: user }], ...(q.schema ? { response_format: { type: 'json_schema', json_schema: { name: 'answer', schema: q.schema } } } : {}) }),
    });
    const body = await res.json().catch(() => ({}));
    if (!res.ok) { const why = `${provider}: ${body.error?.message || res.status}`; throw res.status < 500 && res.status !== 429 && res.status !== 408 ? fatal(why) : new Error(why); }
    const text = (body.choices?.[0]?.message?.content || '').replace(/^<think>[\s\S]*?<\/think>\s*/, '');
    return { text, in: body.usage?.prompt_tokens || 0, out: body.usage?.completion_tokens || 0, cached: body.usage?.prompt_tokens_details?.cached_tokens || 0 };
  };
}
