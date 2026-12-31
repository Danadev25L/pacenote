/**
 * Connects a tool with the AI programs on this computer, so that nobody has to look for their settings.
 * A program that has a command for this gets called. The others keep a JSON file, and one entry goes in there:
 * the rest of that file stays as it is, to the last space.
 */
import { spawnSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, readFileSync, realpathSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { basename, delimiter, dirname, join } from 'node:path';
import { isDeepStrictEqual, stripVTControlCharacters } from 'node:util';

/** @typedef {{ command: string, args: string[] }} Start how a program starts the tool */
/** @typedef {{ id: string, title: string, state: 'connected' | 'already connected' | 'removed' | 'not connected' | 'by hand' | 'failed' | 'planned', why?: string, copy?: string }} Result */

/**
 * One row per program, as its official docs had it in December 2026.
 * bin, add, remove: its own command. spots: where its files have the entry, a new one goes to the first.
 * signs: it is installed if one of these is there. shape: what the entry looks like, if not just command and args.
 */
function programs({ name, env, home, config, data, windows }) {
  const servers = (...file) => ({ file: join(...file), path: ['mcpServers', name] });
  const words = (s) => [s.command, ...s.args];
  const codex = env.CODEX_HOME || join(home, '.codex');
  // Windsurf has been called Devin Desktop since June 2026, with a new file. An old Windsurf only knows the old one.
  const devin = join(windows ? data : config, 'devin');
  const renamed = existsSync(devin) || existsSync(join(data, 'Devin'));
  return [
    { id: 'claude', title: 'Claude Code', bin: 'claude', signs: [join(home, '.claude')], spots: [servers(env.CLAUDE_CONFIG_DIR || home, '.claude.json')],
      add: (s) => ['mcp', 'add', '--scope', 'user', name, '--', ...words(s)], remove: ['mcp', 'remove', '--scope', 'user', name] },
    { id: 'codex', title: 'Codex', bin: 'codex', signs: [codex], toml: join(codex, 'config.toml'),
      add: (s) => ['mcp', 'add', name, '--', ...words(s)], remove: ['mcp', 'remove', name] },
    { id: 'gemini', title: 'Gemini CLI', bin: 'gemini', spots: [servers(env.GEMINI_CLI_HOME || home, '.gemini', 'settings.json')],
      add: (s) => ['mcp', 'add', '--scope', 'user', name, s.command, '--', ...s.args], remove: ['mcp', 'remove', '--scope', 'user', name] },
    // Version 1 does not know --global, because it always means it. Version 2 has a new place for the entry and still reads the old one. Neither can take it out.
    { id: 'opencode', title: 'opencode', bin: 'opencode', shape: (s) => ({ type: 'local', command: words(s) }),
      spots: ['opencode.jsonc', 'opencode.json'].flatMap((f) => [['mcp', name], ['mcp', 'servers', name]].map((path) => ({ file: join(config, 'opencode', f), path }))),
      add: (s, version) => ['mcp', 'add', name, ...(Number.parseInt(version(), 10) > 1 ? ['--global'] : []), '--', ...words(s)] },
    { id: 'cursor', title: 'Cursor', signs: [join(data, 'Cursor'), join(home, '.cursor')], spots: [servers(home, '.cursor', 'mcp.json')], shape: (s) => ({ type: 'stdio', ...s }) },
    // Not `code --add-mcp`: that is for the old kind of chat, which ends in February 2027. Copilot reads this file.
    { id: 'vscode', title: 'VS Code', signs: [join(data, 'Code'), join(data, 'Code - Insiders')], spots: [servers(env.COPILOT_HOME || join(home, '.copilot'), 'mcp-config.json')], shape: (s) => ({ type: 'stdio', ...s, tools: ['*'] }) },
    { id: 'windsurf', title: renamed ? 'Devin Desktop (Windsurf)' : 'Windsurf', signs: [devin, join(data, 'Devin'), join(data, 'Windsurf'), join(home, '.codeium', 'windsurf')],
      spots: [...(renamed ? [servers(devin, 'mcp_config.json')] : []), servers(home, '.codeium', 'windsurf', 'mcp_config.json')] },
    { id: 'claude-desktop', title: 'Claude Desktop', signs: [join(data, 'Claude')], spots: [servers(data, 'Claude', 'claude_desktop_config.json')] },
    { id: 't3', title: 'T3 Code', signs: [join(home, '.t3')] },
  ];
}

/** This computer. The tests hand in others. */
function computer({ platform = process.platform, env = process.env, home = homedir() }) {
  const windows = platform === 'win32';
  const config = env.XDG_CONFIG_HOME || join(home, '.config');
  const data = windows ? env.APPDATA || join(home, 'AppData', 'Roaming') : platform === 'darwin' ? join(home, 'Library', 'Application Support') : config;
  return { windows, env, home, config, data };
}

/** @returns {Start} With full paths if possible: a program started from the dock does not know the PATH of the terminal. */
function starter({ name, bin, args = ['mcp'], npx }, { windows }) {
  // What npx has fetched is cleaned up some day, and so is the node_modules of a project. A global one has no package.json next to it.
  const parent = /^(.*)[\\/]node_modules[\\/]/.exec(bin)?.[1];
  if (npx || /[\\/]_npx[\\/]/.test(bin) || !existsSync(bin) || (parent && existsSync(join(parent, 'package.json')))) {
    return windows ? { command: 'cmd', args: ['/c', 'npx', '-y', name, ...args] } : { command: 'npx', args: ['-y', name, ...args] };
  }
  // Homebrew deletes the folder of a version when the next one comes. Its folder `opt` always leads to the one in use.
  const lasting = process.execPath.replace(/\/Cellar\/([^/]+)\/[^/]+\//, '/opt/$1/');
  return { command: existsSync(lasting) ? lasting : process.execPath, args: [bin, ...args] };
}

/** Where a command is. Some installers use a folder that is not on the PATH. */
function which(bin, { env, home, windows }) {
  const folders = [...(env.PATH || '').split(delimiter).filter(Boolean), join(home, '.local', 'bin'), join(home, '.claude', 'local'), join(home, '.opencode', 'bin')];
  return folders.flatMap((d) => (windows ? ['.exe', '.cmd'] : ['']).map((end) => join(d, bin + end))).find((f) => existsSync(f));
}

/** Runs the command of a program and gives back what it prints. On Windows most of them are .cmd files, which only cmd can start. */
function run(file, args, { env, home }) {
  // In the home folder, because some of them change something in the project they are started in.
  const how = { cwd: home, env, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'], timeout: 60000, windowsHide: true };
  const r = /\.cmd$/i.test(file)
    ? spawnSync(env.ComSpec || 'cmd.exe', ['/d', '/s', '/c', `"${[file, ...args].map((w) => `"${w}"`).join(' ')}"`], { ...how, windowsVerbatimArguments: true })
    : spawnSync(file, args, how);
  if (r.status !== 0) throw new Error(r.error?.message || stripVTControlCharacters(r.stderr || r.stdout || `exit code ${r.status}`).replace(/\s+/g, ' ').trim().slice(0, 300));
  return r.stdout;
}

const read = (file) => (existsSync(file) ? readFileSync(file, 'utf8') : '');
const at = (value, path) => path.reduce((v, k) => v?.[k], value);
const STRING = '"[^"\\\\]*(?:\\\\.[^"\\\\]*)*"';

/** The entry in a settings file. This only looks, so comments and commas too many do not matter. */
function entry({ file, path }) {
  const text = read(file);
  try { return at(JSON.parse(text), path); } catch { /* then without those */ }
  const without = (t, what) => t.replace(new RegExp(`(${STRING})|${what}`, 'g'), '$1');
  try { return at(JSON.parse(without(without(text, '//.*|/\\*[^]*?\\*/'), ',(?=\\s*[}\\]])')), path); } catch { return undefined; }
}

const TOKEN = new RegExp(`\\s*(${STRING}|[{}[\\],:]|[^\\s{}[\\],:"]+)`, 'y');
/** Where each value stands in a JSON text. JSON.parse has been over it before, so no mistakes are expected here. */
function map(text) {
  let i = 0;
  const next = () => { TOKEN.lastIndex = i; const [, word] = TOKEN.exec(text); i = TOKEN.lastIndex; return { word, from: i - word.length }; };
  const value = ({ word, from }) => {
    const inside = [];
    if (word === '{' || word === '[') for (let t = next(); t.word !== '}' && t.word !== ']'; t = next()) {
      if (t.word === ',') continue;
      if (word === '[') value(t);
      else { next(); inside.push({ key: JSON.parse(t.word), begin: t.from, ...value(next()) }); }
    }
    return { from, to: i, inside };
  };
  return value(next());
}

/** A JSON text with `value` at `path`, or without what stands there. Nothing else is touched, not even a space. */
function put(text, path, value) {
  const step = /\n([ \t]+)\S/.exec(text)?.[1] || '  ';
  const nl = text.includes('\r\n') ? '\r\n' : '\n';
  const margin = (i) => /^[ \t]*/.exec(text.slice(text.lastIndexOf('\n', i - 1) + 1))[0];
  const json = (v, edge) => JSON.stringify(v, null, step).replaceAll('\n', nl + edge);
  let [node, up, i] = [map(text), null, 0];
  for (let next; i < path.length && (next = node.inside.findLast((m) => m.key === path[i])); i++) [up, node] = [node, next];
  if (value === undefined) {
    if (i < path.length) return text;
    const n = up.inside.indexOf(node);
    const [from, to] = n ? [up.inside[n - 1].to, node.to] : up.inside[1] ? [node.begin, up.inside[1].begin] : [up.from + 1, up.to - 1];
    return text.slice(0, from) + text.slice(to);
  }
  if (i === path.length) return text.slice(0, node.from) + json(value, margin(node.begin)) + text.slice(node.to);
  const last = node.inside.at(-1);
  const [key, ...deeper] = path.slice(i);
  const all = deeper.reduceRight((v, k) => ({ [k]: v }), value);
  // An object on one line gets it on the same line.
  if (last && !text.slice(node.from, node.to).includes('\n')) return `${text.slice(0, last.to)}, ${JSON.stringify(key)}: ${JSON.stringify(all)}${text.slice(last.to)}`;
  const edge = last ? margin(last.begin) : margin(node.from) + step;
  const line = `${nl}${edge}${JSON.stringify(key)}: ${json(all, edge)}`;
  return last ? `${text.slice(0, last.to)},${line}${text.slice(last.to)}` : `${text.slice(0, node.from + 1)}${line}${nl}${margin(node.from)}${text.slice(node.to - 1)}`;
}

/** The new text of a settings file, or undefined if it is not plain JSON or not built as expected. */
export function edit(text, path, value) {
  try {
    const old = text.trim() ? text : '{}\n';
    const want = JSON.parse(old);
    const room = path.slice(0, -1).reduce((v, k) => (v[k] ??= {}), want);
    if (value === undefined) delete room[path.at(-1)]; else room[path.at(-1)] = value;
    const now = put(old, path, value);
    // These are other people's settings, so two ways to the same result have to agree.
    return isDeepStrictEqual(JSON.parse(now), want) ? now : undefined;
  } catch { return undefined; }
}

/** Writes in one go: whoever reads the file at that moment sees all of the old one or all of the new one. @returns {string} the copy of the old one */
function write(file, text) {
  const real = existsSync(file) ? realpathSync(file) : file; // a link stays a link
  const copy = existsSync(real) ? `${real}.${new Date().toLocaleString('sv').replace(/\D/g, '-')}.bak` : ''; // Swedish dates sort well
  const half = `${real}.${process.pid}.tmp`;
  mkdirSync(dirname(real), { recursive: true });
  try {
    if (copy) for (const to of [copy, half]) copyFileSync(real, to); // the second one only for its permissions
    writeFileSync(half, text);
    renameSync(half, real);
  } finally { rmSync(half, { force: true }); }
  return copy;
}

const PATIENCE = 'tool_timeout_sec = 600';
/** Codex stops a tool after a minute. A whole task can take longer, and `codex mcp add` has no option for that. */
function patient(file, name, check) {
  const text = read(file);
  const head = new RegExp(`^[ \\t]*\\[mcp_servers\\.${name}\\][ \\t]*\\r?\\n`, 'm').exec(text);
  const end = head && head.index + head[0].length;
  if (!head || /^[ \t]*tool_timeout_sec\b/m.test(text.slice(end).split(/^[ \t]*\[/m)[0])) return;
  writeFileSync(file, `${text.slice(0, end)}${PATIENCE}\n${text.slice(end)}`);
  // These are the settings of somebody else, so they have to be readable for Codex afterwards.
  try { check(); } catch { writeFileSync(file, text); }
}

/** What has to happen for one program: `how` is for the person, `go` does it. */
function plan(p, c) {
  const { name, start, remove, short } = c;
  const { spots = [], shape = (s) => s } = p;
  const spot = spots.find(entry) || spots[0];
  const asked = () => (p.file ? JSON.parse(run(p.file, ['mcp', 'get', name, '--json'], c)).transport : {});
  const now = p.toml ? (new RegExp(`^\\s*\\[mcp_servers\\.${name}\\]`, 'm').test(read(p.toml)) ? asked() : undefined) : spot && entry(spot);
  const hand = (why) => ({ ...p, spot, state: 'by hand', why });
  if (p.id === 't3') return hand('it has no command for this');
  if (remove ? !now : now && isDeepStrictEqual([now.command, now.args || []].flat(), [start.command, ...start.args])) return { ...p, state: remove ? 'not connected' : 'already connected' };
  if (remove ? p.remove : p.add) {
    if (!p.file) return hand(`the command ${p.bin} was not found`);
    if (!remove && Object.keys(now?.env || now?.environment || {}).length) return hand('there is an entry with settings of yours in it, and a new one would lose them');
    // Claude Code does not replace an entry, the others do.
    const calls = remove ? [p.remove] : [...(now && p.id === 'claude' ? [p.remove] : []), p.add(start, () => run(p.file, ['--version'], c))];
    return { ...p, spot, state: 'planned', how: `runs ${calls.map((l) => c.line([p.bin, ...l])).join(' and ')}`, go: () => { for (const l of calls) run(p.file, l, c); if (p.toml && !remove) patient(p.toml, name, asked); } };
  }
  const text = () => edit(read(spot.file), spot.path, remove ? undefined : { ...shape(start), ...now, ...start });
  if (text() === undefined) return hand(`${short(spot.file)} has comments or a mistake in it`);
  return { ...p, spot, state: 'planned', how: `${remove ? 'takes it out of' : 'writes it into'} ${short(spot.file)}`, go: () => write(spot.file, text() ?? (() => { throw new Error(`${short(spot.file)} has just changed`); })()) };
}

/** What a person has to do if this command does not do it. */
function byHand(p, { name, start, remove, short }) {
  const { shape = (s) => s, spot = p.spots?.[0] } = p;
  if (p.id === 't3') return remove ? `  Delete ${name} in its settings, if you have added it there.` : `  Add an MCP server in its settings. Name: ${name}. Command: ${start.command}. Arguments: ${start.args.join(' ')}`;
  const file = short(p.toml || spot.file);
  if (remove) return `  Delete ${p.toml ? `[mcp_servers.${name}]` : `"${name}"`} in ${file}`;
  const text = p.toml ? `[mcp_servers.${name}]\ncommand = ${JSON.stringify(start.command)}\nargs = ${JSON.stringify(start.args)}\n${PATIENCE}` : JSON.stringify(spot.path.reduceRight((v, k) => ({ [k]: v }), shape(start)), null, 2);
  return `  Put this into ${file}:\n${text.replace(/^/gm, '    ')}`;
}

/**
 * Connects a tool with the AI programs on this computer, or takes it out again.
 * @param {{
 *   name: string, title?: string, bin: string, args?: string[], example?: string,
 *   only?: string[], remove?: boolean, print?: boolean, yes?: boolean, npx?: boolean,
 *   say?: (text: string) => void, ask?: (question: string) => Promise<string>,
 *   platform?: string, home?: string, env?: Record<string, string | undefined>,
 * }} o name: of the entry, and of the package on npm. bin: the file that starts the tool, args: what makes it an MCP server.
 *   example: a sentence to try. only: some of the programs, by their short names. print: only shows what to do by hand. npx: starts it with npx in any case.
 *   Without `ask` and without `yes` it only tells what it would do.
 * @returns {Promise<{ ok: boolean, programs: Result[] }>}
 */
export async function connect(o) {
  const { name, title = name, only = [], remove = false, say = (t) => process.stderr.write(`${t}\n`) } = o;
  const here = computer(o);
  const c = {
    ...here, name, remove, start: starter(o, here),
    short: (f) => (f.startsWith(here.home) ? `~${f.slice(here.home.length)}` : f),
    line: (words) => words.map((w) => (/^[\w@+=:,./-]+$/.test(w) ? w : here.windows ? `"${w}"` : `'${w.replaceAll("'", "'\\''")}'`)).join(' '),
  };
  const start = c.line([c.start.command, ...c.start.args]);
  const table = programs(c);
  const odd = only.find((id) => !table.some((p) => p.id === id));
  if (odd) throw new Error(`"${odd}" is not one of the programs. They are: ${table.map((p) => p.id).join(', ')}`);
  const chosen = table.filter((p) => !only.length || only.includes(p.id)).map((p) => ({ ...p, file: p.bin && which(p.bin, c) }));
  if (o.print) {
    for (const p of chosen) {
      const call = remove ? p.remove : p.add?.(c.start, () => (p.file ? run(p.file, ['--version'], c) : ''));
      const more = p.toml && !remove ? `\n  Then put this line below [mcp_servers.${name}] in ${c.short(p.toml)}, because Codex stops a tool after a minute:\n    ${PATIENCE}` : '';
      say(`${p.title}\n${call ? `  ${c.line([p.bin, ...call])}${more}` : byHand(p, c)}\n`);
    }
    return { ok: true, programs: [] };
  }

  const found = chosen.filter((p) => p.file || p.signs?.some((f) => existsSync(f))).map((p) => { try { return plan(p, c); } catch (e) { return { ...p, state: 'failed', why: e.message }; } });
  const missing = chosen.filter((p) => p.id !== 't3' && !found.some((f) => f.id === p.id));
  const width = Math.max(...found.map((p) => p.title.length));
  const tell = (p, text) => say(`  ${p.title.padEnd(width)}  ${text}`);
  const names = (list) => new Intl.ListFormat('en-GB').format(list.map((p) => p.title));
  const result = (ok) => ({ ok, programs: found.map(({ id, title: t, state, why, copy }) => ({ id, title: t, state, why, copy })) });
  if (found.length) say(`Found on this computer${remove ? '' : `. They will start ${title} with: ${start}`}`);
  for (const p of found) tell(p, p.how || (p.why ? `${p.state}, because ${p.why}` : `is ${p.state}`));
  if (missing.length) say(`Not found: ${names(missing)}`);

  const planned = found.filter((p) => p.state === 'planned');
  if (planned.length && !o.yes) {
    const answer = o.ask ? await o.ask(`${remove ? 'Take it out' : 'Connect them'}? [Y/n] `) : 'no';
    if (!/^\s*(y(es)?)?\s*$/i.test(answer)) { say(`Nothing was changed.${o.ask ? '' : ' Add --yes to do it.'}`); return result(true); }
  }
  for (const p of planned) {
    try { p.copy = p.go() || undefined; p.state = remove ? 'removed' : 'connected'; } catch (e) { p.state = 'failed'; p.why = e.message; }
    tell(p, p.why ? `did not work: ${p.why}` : `${p.state}${p.copy ? `. A copy of the old file is next to it: ${basename(p.copy)}` : ''}`);
  }
  for (const p of [...found.filter((f) => f.state === 'by hand' || f.state === 'failed'), ...(only.length ? missing : [])]) say(`\n${p.title}, by hand:\n${byHand(p, c)}`);

  const fresh = planned.filter((p) => p.state !== 'failed');
  const joined = found.filter((p) => p.state === 'connected' || p.state === 'already connected');
  const again = fresh.length ? ` Close ${fresh.length === 1 ? 'it' : 'them'} completely and start again.` : '';
  if (remove) say(fresh.length ? `\n${title} is no longer in ${names(fresh)}.${again}` : '\nThere is nothing to take out.');
  else if (joined.length) say(`\nConnected with ${title}: ${names(joined)}.${again}${o.example ? `\nThen ask your AI: "${o.example}"` : ''}`);
  else if (!only.length) say(`\nAny other program that can use MCP servers starts ${title} with: ${start}`);
  return result(found.length > 0 && found.every((p) => p.state !== 'failed'));
}
