import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { chmodSync, existsSync, lstatSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, statSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { after, test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { connect } from '../src/index.js';
import { edit } from '../src/setup.js';

const BIN = fileURLToPath(new URL('../bin/pacenote.js', import.meta.url));
const NPX = { command: 'npx', args: ['-y', 'pacenote', 'mcp'] };
const top = realpathSync(mkdtempSync(join(tmpdir(), 'pacenote-setup-')));
after(() => rmSync(top, { recursive: true, force: true }));

/** Made-up commands. They write down how they were called and keep their entries like the real ones: tried with claude 2.1.356, codex 0.179.0, gemini 0.59.0 and opencode 1.18.31. */
const FAKE = `#!${process.execPath}
const fs = require('node:fs');
const { basename, dirname, join } = require('node:path');
const me = basename(process.argv[1]);
const args = process.argv.slice(2);
fs.appendFileSync(process.env.CALLS, [me, ...args].join(' ') + '\\n');
const end = (text, code) => { (code ? process.stderr : process.stdout).write(text + '\\n'); process.exit(code || 0); };
if (process.env.BROKEN === me) end('Error: the settings are\\n  not readable', 1);
if (args[0] === '--version') end(process.env.OPENCODE || '1.18.31');
const second = me === 'opencode' && process.env.OPENCODE;
if (args.includes('--global') && !second) end('opencode mcp add [name]', 1);
const file = join(process.env.HOME, { claude: '.claude.json', codex: '.codex/config.toml', gemini: '.gemini/settings.json', opencode: '.config/opencode/opencode.jsonc' }[me]);
const old = fs.existsSync(file) ? fs.readFileSync(file, 'utf8') : '';
const what = args[1];
const [name, command, ...more] = args.slice(2).join('\\n').replace(/^--scope\\nuser\\n/, '').split('\\n').filter((a) => a !== '--' && a !== '--global' && a !== '--json');
const save = (text) => { fs.mkdirSync(dirname(file), { recursive: true }); fs.writeFileSync(file, text); };
if (me === 'codex') {
  if (what === 'get') { const [, c, a] = /command = (.*)\\nargs = (.*)/.exec(old); end(JSON.stringify({ name, transport: { type: 'stdio', command: JSON.parse(c), args: JSON.parse(a), env: null } })); }
  save(what === 'add' ? '[mcp_servers.' + name + ']\\ncommand = ' + JSON.stringify(command) + '\\nargs = ' + JSON.stringify(more) + '\\n' : '');
  end('done');
}
const all = JSON.parse(old || '{}');
const list = me === 'opencode' ? second ? ((all.mcp ??= {}).servers ??= {}) : (all.mcp ??= {}) : (all.mcpServers ??= {});
if (me === 'claude' && what === 'add' && list[name]) end('MCP server ' + name + ' already exists in user config', 1);
if (what === 'add') list[name] = me === 'opencode' ? { type: 'local', command: [command, ...more] } : { command, args: more }; else delete list[name];
save(JSON.stringify(all, null, 2));
end('done');
`;

let nr = 0;
/** A computer of its own: a home folder, some commands, some settings. */
function machine({ platform = 'darwin', commands = [], files = {}, folders = [], env = {} } = {}) {
  const root = join(top, String(nr += 1));
  const home = join(root, 'home dir');
  const bin = join(root, 'bin');
  const calls = join(root, 'calls.txt');
  for (const d of [home, bin, ...folders.map((f) => join(home, f))]) mkdirSync(d, { recursive: true });
  for (const c of commands) writeFileSync(join(bin, c), FAKE, { mode: 0o755 });
  for (const [f, text] of Object.entries(files)) { mkdirSync(dirname(join(home, f)), { recursive: true }); writeFileSync(join(home, f), text); }
  writeFileSync(calls, '');
  const m = {
    home, bin, env: { PATH: bin, HOME: home, CALLS: calls, ...env }, said: '',
    calls: () => readFileSync(calls, 'utf8').trim().split('\n').filter(Boolean),
    read: (f) => readFileSync(join(home, f), 'utf8'), json: (f) => JSON.parse(m.read(f)),
    /** Every file with its text, to see that nothing has changed. */
    all: () => Object.fromEntries(readdirSync(home, { recursive: true, withFileTypes: true }).filter((f) => f.isFile()).map((f) => [join(f.parentPath, f.name), readFileSync(join(f.parentPath, f.name), 'utf8')])),
    setup: async (o = {}) => {
      m.said = '';
      const r = await connect({ name: 'pacenote', title: 'Pacenote', bin: join(top, 'nowhere', 'pacenote.js'), yes: true, platform, home, env: m.env, say: (t) => { m.said += `${t}\n`; }, ...o });
      return { ...r, states: Object.fromEntries(r.programs.map((p) => [p.id, p.state])) };
    },
  };
  return m;
}
const COMMANDS = ['claude', 'codex', 'gemini', 'opencode'];
const DATA = { darwin: 'Library/Application Support', linux: '.config', win32: 'AppData/Roaming' };

for (const platform of ['darwin', 'linux']) {
  test(`connects every program, once, and takes it out again (${platform})`, async () => {
    const data = DATA[platform];
    const desktop = `${data}/Claude/claude_desktop_config.json`;
    const others = '{\n    "mcpServers": {\n        "files": { "command": "npx", "args": ["-y", "files"] }\n    },\n    "size": 1.0\n}\n';
    const m = machine({ platform, commands: COMMANDS, folders: [`${data}/Code`, `${data}/Windsurf`, '.t3'], files: { '.cursor/mcp.json': others, [desktop]: '{}' } });
    const one = await m.setup({ example: 'use pacenote' });
    assert.equal(one.ok, true);
    assert.deepEqual(one.states, { claude: 'connected', codex: 'connected', gemini: 'connected', opencode: 'connected', cursor: 'connected', vscode: 'connected', windsurf: 'connected', 'claude-desktop': 'connected', t3: 'by hand' });
    assert.deepEqual(m.calls(), [
      'opencode --version',
      'claude mcp add --scope user pacenote -- npx -y pacenote mcp',
      'codex mcp add pacenote -- npx -y pacenote mcp', 'codex mcp get pacenote --json', // looks whether Codex can still read its settings
      'gemini mcp add --scope user pacenote npx -- -y pacenote mcp', 'opencode mcp add pacenote -- npx -y pacenote mcp',
    ]);
    assert.deepEqual(m.json('.cursor/mcp.json').mcpServers.pacenote, { type: 'stdio', ...NPX });
    assert.ok(m.read('.cursor/mcp.json').startsWith(others.slice(0, others.indexOf(' }\n') + 2)), 'the other server stays as it was written');
    assert.deepEqual(m.json('.copilot/mcp-config.json'), { mcpServers: { pacenote: { type: 'stdio', ...NPX, tools: ['*'] } } });
    assert.deepEqual(m.json('.codeium/windsurf/mcp_config.json'), { mcpServers: { pacenote: NPX } });
    assert.deepEqual(m.json(desktop), { mcpServers: { pacenote: NPX } });
    assert.equal(m.read('.codex/config.toml'), '[mcp_servers.pacenote]\ntool_timeout_sec = 600\ncommand = "npx"\nargs = ["-y","pacenote","mcp"]\n', 'one minute is too short for a whole task');
    const copy = one.programs.find((p) => p.id === 'cursor').copy;
    assert.equal(dirname(copy), join(m.home, '.cursor'));
    assert.equal(readFileSync(copy, 'utf8'), others);
    assert.match(m.said, /Connected with Pacenote: Claude Code, Codex, .* and Claude Desktop\. Close them completely and start again\.\nThen ask your AI: "use pacenote"/);
    assert.match(m.said, /T3 Code, by hand:\n.*Name: pacenote\. Command: npx\. Arguments: -y pacenote mcp/);

    const before = m.all();
    const two = await m.setup();
    assert.deepEqual(Object.values(two.states), [...Array(8).fill('already connected'), 'by hand']);
    assert.match(m.said, /Cursor +is already connected/);
    assert.deepEqual(m.all(), before);
    assert.deepEqual(m.calls().slice(6), ['codex mcp get pacenote --json']);

    const three = await m.setup({ remove: true });
    assert.deepEqual(Object.values(three.states), [...Array(8).fill('removed'), 'by hand']);
    assert.equal(m.read('.cursor/mcp.json'), others);
    assert.deepEqual(m.json(desktop), { mcpServers: {} });
    assert.deepEqual([m.json('.claude.json').mcpServers, m.read('.codex/config.toml'), m.json('.config/opencode/opencode.jsonc').mcp], [{}, '', {}]);
    assert.deepEqual(Object.values((await m.setup({ remove: true })).states), [...Array(8).fill('not connected'), 'by hand']);
    assert.ok(!Object.keys(m.all()).some((f) => f.endsWith('.tmp')));
  });
}

test('Windows: other folders, npx through cmd, and commands that are .cmd files', async () => {
  const m = machine({ platform: 'win32', folders: [`${DATA.win32}/Claude`, `${DATA.win32}/Devin`, `${DATA.win32}/Code`] });
  // On Windows cmd.exe does this part. Here a script stands in for it and shows what it gets.
  writeFileSync(join(m.bin, 'cmd.exe'), `#!${process.execPath}\nrequire('node:fs').appendFileSync(process.env.CALLS, process.argv.slice(2).join(' ') + '\\n');\n`, { mode: 0o755 });
  for (const f of ['claude', 'claude.cmd', 'gemini.cmd']) writeFileSync(join(m.bin, f), '');
  Object.assign(m.env, { APPDATA: join(m.home, DATA.win32), ComSpec: join(m.bin, 'cmd.exe') });
  const r = await m.setup();
  assert.deepEqual(r.states, { claude: 'connected', gemini: 'connected', vscode: 'connected', windsurf: 'connected', 'claude-desktop': 'connected' });
  assert.deepEqual(m.calls(), [
    `/d /s /c ""${join(m.bin, 'claude.cmd')}" "mcp" "add" "--scope" "user" "pacenote" "--" "cmd" "/c" "npx" "-y" "pacenote" "mcp""`,
    `/d /s /c ""${join(m.bin, 'gemini.cmd')}" "mcp" "add" "--scope" "user" "pacenote" "cmd" "--" "/c" "npx" "-y" "pacenote" "mcp""`,
  ]);
  const start = { command: 'cmd', args: ['/c', 'npx', '-y', 'pacenote', 'mcp'] };
  assert.deepEqual(m.json(`${DATA.win32}/Claude/claude_desktop_config.json`).mcpServers.pacenote, start);
  assert.deepEqual(m.json(`${DATA.win32}/devin/mcp_config.json`).mcpServers.pacenote, start);
});

test('which command is written down', async () => {
  const start = async (bin, o = {}) => {
    const m = machine({ folders: ['Library/Application Support/Claude'] });
    await m.setup({ ...(bin ? { bin } : {}), ...o });
    return m.json('Library/Application Support/Claude/claude_desktop_config.json').mcpServers.pacenote;
  };
  const inside = (...d) => { const f = join(top, ...d, 'node_modules', 'pacenote', 'bin', 'pacenote.js'); mkdirSync(dirname(f), { recursive: true }); writeFileSync(f, ''); return f; };
  assert.deepEqual(await start(inside('.npm', '_npx', 'a56377016be1d3ec')), NPX, 'out of the npx cache');
  assert.deepEqual(await start(), NPX, 'not found');
  assert.deepEqual(await start(BIN, { npx: true }), NPX, '--npx');
  const project = inside('project');
  writeFileSync(join(top, 'project', 'package.json'), '{}');
  assert.deepEqual(await start(project), NPX, 'inside a project');
  for (const bin of [BIN, inside('global', 'lib')]) {
    const { command, args } = await start(bin);
    assert.deepEqual(args, [bin, 'mcp']);
    assert.equal(realpathSync(command), realpathSync(process.execPath));
    assert.doesNotMatch(command, /Cellar/, 'not a folder that goes away with the next version');
  }
  assert.deepEqual((await start(BIN, { platform: 'darwin', args: ['mcp', '--yes'] })).args, [BIN, 'mcp', '--yes']);
});

test('comments, mistakes and odd files: nothing is written, the lines are shown', async () => {
  const f = '.cursor/mcp.json';
  for (const text of ['{\n  // mine\n  "mcpServers": {}\n}\n', '{ "mcpServers": {}, }', '{ "mcpServers": ', '[]', '{ "mcpServers": [] }', '{ "mcpServers": "x" }', 'null']) {
    const m = machine({ files: { [f]: text } });
    const before = m.all();
    const r = await m.setup();
    assert.deepEqual(r.states, { cursor: 'by hand' }, text);
    assert.deepEqual(m.all(), before, text);
    assert.match(m.said, /~\/\.cursor\/mcp\.json has comments or a mistake in it/);
    assert.match(m.said, /Put this into ~\/\.cursor\/mcp\.json:\n +\{\n +"mcpServers": \{\n +"pacenote": \{/);
  }
  // Somebody has pasted it by then.
  const m = machine({ files: { [f]: `{\n  // see "https://example.com" /* not a comment */\n  "mcpServers": { "pacenote": ${JSON.stringify(NPX)}, /* one */ },\n}` } });
  assert.deepEqual((await m.setup()).states, { cursor: 'already connected' });
  assert.deepEqual((await m.setup({ remove: true })).states, { cursor: 'by hand' });
  assert.match(m.said, /Delete "pacenote" in ~\/\.cursor\/mcp\.json/);
});

test('asks once, and does nothing without a yes', async () => {
  const m = machine({ commands: ['claude'], folders: ['.cursor'] });
  const before = m.all();
  assert.deepEqual((await m.setup({ yes: false })).states, { claude: 'planned', cursor: 'planned' });
  assert.match(m.said, /runs claude mcp add --scope user pacenote -- npx -y pacenote mcp\n[^]*writes it into ~\/\.cursor\/mcp\.json\n[^]*Nothing was changed\. Add --yes to do it\./);
  const asked = [];
  await m.setup({ yes: false, ask: async (q) => { asked.push(q); return 'n'; } });
  assert.match(m.said, /Nothing was changed\.\n$/);
  assert.deepEqual([m.all(), m.calls(), asked], [before, [], ['Connect them? [Y/n] ']]);
  assert.deepEqual((await m.setup({ yes: false, ask: async () => '' })).states, { claude: 'connected', cursor: 'connected' });
  await m.setup({ yes: false, ask: async () => assert.fail('there is nothing to ask about') });
});

test('an older entry gets the new command and keeps the settings of its owner', async () => {
  const old = (more) => JSON.stringify({ mcpServers: { pacenote: { command: '/old/node', args: ['/old/pacenote.js', 'mcp'], ...more } } }, null, 2);
  const m = machine({ commands: ['claude'], files: { '.claude.json': old({ env: {} }), '.cursor/mcp.json': old({ env: { KEY: 'secret' } }) } });
  assert.deepEqual((await m.setup()).states, { claude: 'connected', cursor: 'connected' });
  assert.deepEqual(m.calls(), ['claude mcp remove --scope user pacenote', 'claude mcp add --scope user pacenote -- npx -y pacenote mcp']);
  assert.deepEqual(m.json('.cursor/mcp.json').mcpServers.pacenote, { type: 'stdio', ...NPX, env: { KEY: 'secret' } });
  const k = machine({ commands: ['claude'], files: { '.claude.json': old({ env: { KEY: 'secret' } }) } });
  assert.deepEqual((await k.setup()).states, { claude: 'by hand' });
  assert.deepEqual([k.calls(), /secret/.test(k.said)], [[], false]);
});

test('one that fails does not stop the others', async () => {
  const m = machine({ commands: ['claude', 'codex'], folders: ['.cursor'], env: { BROKEN: 'claude' } });
  const r = await m.setup();
  assert.deepEqual([r.ok, r.states], [false, { claude: 'failed', codex: 'connected', cursor: 'connected' }]);
  assert.match(m.said, /Claude Code +did not work: Error: the settings are not readable\n[^]*Claude Code, by hand:\n[^]*Connected with Pacenote: Codex and Cursor\./);
});

test('Codex gets more time for a task, but only if it can still read its settings then', async () => {
  const other = 'model = "x"\n\n[mcp_servers.other]\ncommand = "a"\ntool_timeout_sec = 5\n';
  const own = '[mcp_servers.pacenote]\ncommand = "npx"\nargs = ["-y","pacenote","mcp"]\n';
  const m = machine({ commands: ['codex'], files: { '.codex/config.toml': other } });
  // The made-up Codex keeps nothing of the old file, so this one is written the way the real one leaves it.
  writeFileSync(join(m.bin, 'codex'), FAKE.replace("save(what === 'add' ? ", "save(what === 'add' ? old + "));
  await m.setup();
  assert.equal(m.read('.codex/config.toml'), `${other}${own.replace(']\n', ']\ntool_timeout_sec = 600\n')}`);
  const k = machine({ commands: ['codex'] });
  writeFileSync(join(k.bin, 'codex'), FAKE.replace("if (what === 'get') {", "if (what === 'get' && old.includes('tool_timeout_sec')) end('cannot read it', 1); if (what === 'get') {"));
  assert.deepEqual((await k.setup()).states, { codex: 'connected' });
  assert.equal(k.read('.codex/config.toml'), own, 'back to what Codex had written');
});

test('only the named programs, also if they are not there', async () => {
  const m = machine({ commands: ['claude', 'codex'], folders: ['.cursor'] });
  assert.deepEqual((await m.setup({ only: ['codex'] })).states, { codex: 'connected' });
  const r = await m.setup({ only: ['windsurf'] });
  assert.deepEqual([r.ok, r.programs], [false, []]);
  assert.match(m.said, /Not found: Windsurf\n\nWindsurf, by hand:\n +Put this into ~\/\.codeium\/windsurf\/mcp_config\.json/);
  await assert.rejects(m.setup({ only: ['netscape'] }), /"netscape" is not one of the programs\. They are: claude, codex/);
});

test('settings without their command: Codex as an app only', async () => {
  const m = machine({ files: { '.codex/config.toml': 'model = "x"\n# [mcp_servers.pacenote]\n' } });
  assert.deepEqual((await m.setup()).states, { codex: 'by hand' });
  assert.match(m.said, /the command codex was not found\n[^]*Put this into ~\/\.codex\/config\.toml:\n +\[mcp_servers\.pacenote\]\n +command = "npx"\n +args = \["-y","pacenote","mcp"\]\n +tool_timeout_sec = 600\n/);
  assert.deepEqual((await m.setup({ remove: true })).states, { codex: 'not connected' });
});

test('new names: opencode 2 and Devin Desktop', async () => {
  const m = machine({ commands: ['opencode'], folders: ['Library/Application Support/Devin', '.codeium/windsurf'], env: { OPENCODE: '2.0.4' } });
  await m.setup();
  assert.deepEqual(m.calls(), ['opencode --version', 'opencode mcp add pacenote --global -- npx -y pacenote mcp']);
  assert.deepEqual(m.json('.config/devin/mcp_config.json').mcpServers.pacenote, NPX);
  assert.ok(!existsSync(join(m.home, '.codeium/windsurf/mcp_config.json')));
  assert.match(m.said, /Devin Desktop \(Windsurf\) +connected/);
  assert.deepEqual(Object.values((await m.setup()).states), ['already connected', 'already connected']);
  assert.deepEqual(Object.values((await m.setup({ remove: true })).states), ['removed', 'removed']);
  assert.deepEqual(m.json('.config/opencode/opencode.jsonc'), { mcp: { servers: {} } });
});

test('links and permissions of a settings file stay', async () => {
  const m = machine({ files: { 'dotfiles/mcp.json': '{}\n' }, folders: ['.cursor'] });
  chmodSync(join(m.home, 'dotfiles/mcp.json'), 0o600);
  symlinkSync(join(m.home, 'dotfiles/mcp.json'), join(m.home, '.cursor/mcp.json'));
  const r = await m.setup();
  assert.ok(lstatSync(join(m.home, '.cursor/mcp.json')).isSymbolicLink());
  assert.deepEqual(m.json('dotfiles/mcp.json').mcpServers.pacenote.args, NPX.args);
  for (const f of [join(m.home, 'dotfiles/mcp.json'), r.programs[0].copy]) assert.equal(statSync(f).mode & 0o777, 0o600);
});

test('one entry changes in a text, everything else stays to the last space', () => {
  const path = ['mcpServers', 'new'];
  const value = { command: 'npx', args: ['a "b" \\ {'] };
  /** How much of `a` is left at the beginning and at the end of `b`. */
  const kept = (a, b) => { let i = 0; let j = 0; while (i < a.length && a[i] === b[i]) i++; while (j < a.length - i && a.at(-1 - j) === b.at(-1 - j)) j++; return i + j; };
  assert.equal(edit('{\r\n\t"a": 1\r\n}', path, value), '{\r\n\t"a": 1,\r\n\t"mcpServers": {\r\n\t\t"new": {\r\n\t\t\t"command": "npx",\r\n\t\t\t"args": [\r\n\t\t\t\t"a \\"b\\" \\\\ {"\r\n\t\t\t]\r\n\t\t}\r\n\t}\r\n}');
  assert.equal(edit('{"mcpServers":{"old":{"command":"x"}}}', path, { command: 'y' }), '{"mcpServers":{"old":{"command":"x"}, "new": {"command":"y"}}}');
  assert.equal(edit('', path, { command: 'y' }), '{\n  "mcpServers": {\n    "new": {\n      "command": "y"\n    }\n  }\n}\n');
  // Many made-up files, always the same ones.
  let seed = 7;
  const dice = (n) => { seed = (seed * 48271) % 2147483647; return seed % n; };
  const odd = ['x', 'a "quoted" one', '{ [ , : ] }', 'back\\slash', 'new\nline', '// no comment', 'ünï', ''];
  const thing = (deep) => [() => dice(1000) / 8, () => odd[dice(odd.length)], () => [true, false, null][dice(3)], () => Array.from({ length: dice(4) }, () => thing(deep - 1)), () => Object.fromEntries(Array.from({ length: dice(4) }, (_, i) => [`${odd[dice(odd.length)]}${i}`, thing(deep - 1)]))][deep ? dice(5) : dice(3)]();
  for (let i = 0; i < 400; i++) {
    const servers = { one: thing(2), ...(dice(2) ? { new: { command: 'old', args: [] } } : {}), ...(dice(2) ? { 'two "2"': thing(3) } : {}) };
    const data = { before: thing(3), ...(dice(4) ? { mcpServers: servers } : {}), ...(dice(2) ? { after: thing(3) } : {}) };
    const text = JSON.stringify(data, null, [0, 2, 4, '\t'][dice(4)]).replaceAll('\n', dice(2) ? '\n' : '\r\n') + ['', '\n'][dice(2)];
    const now = edit(text, path, value);
    assert.deepEqual(JSON.parse(now), { ...data, mcpServers: { ...data.mcpServers, new: value } });
    if (!data.mcpServers?.new) assert.equal(kept(text, now), text.length, text);
    if (data.mcpServers && !data.mcpServers.new) assert.equal(edit(now, path), text);
  }
});

test('the command line: setup, --print and wrong names', () => {
  const m = machine({ commands: ['codex'], folders: ['.cursor'] });
  const pacenote = (...args) => spawnSync(process.execPath, [BIN, 'setup', ...args], { env: m.env, encoding: 'utf8' });
  const before = m.all();
  const [look, print, odd] = [pacenote(), pacenote('--print', '--npx', 'codex', 'claude-desktop'), pacenote('netscape')];
  assert.deepEqual([look.status, print.status, odd.status], [0, 0, 2], look.stderr);
  assert.match(look.stderr, /Codex +runs codex mcp add pacenote -- [^]*Nothing was changed\. Add --yes to do it\./);
  assert.match(print.stdout, /^Codex\n {2}codex mcp add pacenote -- npx -y pacenote mcp\n {2}Then put this line below \[mcp_servers\.pacenote\] in ~\/\.codex\/config\.toml, [^\n]*\n {4}tool_timeout_sec = 600\n\nClaude Desktop\n/);
  assert.match(odd.stderr, /"netscape" is not one of the programs/);
  assert.deepEqual([m.all(), m.calls()], [before, []]);
  assert.equal(pacenote('--yes').status, 0);
  assert.deepEqual(m.json('.cursor/mcp.json').mcpServers.pacenote.args, [BIN, 'mcp']);
  assert.equal(pacenote('--remove', '--yes', 'cursor').status, 0);
  assert.deepEqual([m.json('.cursor/mcp.json'), m.calls().length], [{ mcpServers: {} }, 2]);
});
