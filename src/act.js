/**
 * Hands: carries out one command and finds out what really happened.
 *
 * An action that did not arrive is tried in another way. An action that did arrive is never
 * repeated, because the second click on "Pay" would be a second payment.
 */
import { existsSync } from 'node:fs';
import { dateValue } from './dates.js';
import { fileOf, Guard, lead, SURE } from './guard.js';
import { line, rowLabel } from './notes.js';
import { outline } from './outline.js';
import { passages } from './read.js';
import { sign, signs } from './rank.js';
import { seek } from './seek.js';
import { tell } from './say.js';
import { cut } from './text.js';

const FIELD = new Set(['textbox', 'searchbox', 'password', 'spinbutton', 'slider', 'date', 'time', 'datetime', 'month', 'week', 'color']);
const same = (a, b) => String(a).replace(/\s+/g, ' ').trim() === String(b).replace(/\s+/g, ' ').trim();
/** A field may rewrite what was typed: 5550199 becomes 555-0199. */
const alike = (a, b) => { const p = (s) => String(s).toLowerCase().replace(/[^\p{L}\p{N}]/gu, ''); return p(a) === p(b); };

const nameOf = (n) => (n.whose ? `${plainName(n)}" of "${n.whose}` : plainName(n));
const plainName = (n) => cut(n.k === 'text' ? n.t : n.n || n.ph || n.v || (n.guess ? `${n.guess}${/\b(switch|icon|picture|dot|box)$/.test(n.guess) ? '' : ' (picture)'}` : '') || n.u || 'no name', 60);

/** Headings and boxes come and go together with what is in them. That says enough. */
const news = (n) => n.i && n.k !== 'heading' && n.k !== 'box';

/** "Add to cart" says little. Of what? Of the row it stands in. */
function whose(node, snap) {
  const o = outline(snap);
  const at = o.nodes.findIndex((n) => n.i === node.i);
  const item = at < 0 ? -1 : o.info[at].item;
  if (item < 0) return '';
  const label = rowLabel(o, item, at).map((k) => (o.nodes[k].k === 'text' ? o.nodes[k].t : o.nodes[k].n)).filter((t) => t && !(node.n || node.t || '').includes(t) && !t.includes(node.n || node.t || '\0'));
  return cut(label.join(', '), 60);
}

const YES = /^(yes|ok|okay|sure|confirm|agree|i agree|i['’]?m sure|continue|proceed|go ahead|ja|bestätigen|weiter|fortfahren|oui|confirmer|continuer|s[iíì]|confirmar|continuar|sim|conferma|continua|bevestigen|doorgaan)(?![\p{L}\d])/iu;
/** "Yes" says little. To what? To the question or the warning right before it, if that is about more than cookies. */
function asks(node, snap) {
  if (!YES.test(node.n || '')) return '';
  const near = [];
  for (let k = snap.nodes.findIndex((n) => n.i === node.i) - 1; k >= 0 && near.length < 6; k--) {
    const n = snap.nodes[k];
    if (n.k !== 'control' && (n.t || n.n)) near.push(n.t || n.n);
    if (n.k === 'box' && n.top) break;
  }
  return near.flatMap((t) => t.split(/(?<=[.!?])\s+/)).filter((t) => (/\?$/.test(t) && Guard.risky(t)) || SURE.test(t)).join(' ');
}

/**
 * @typedef {{ok: boolean, say: string, snap: object, where: object, moved: boolean, fresh: object[], more?: object[], node?: object, print?: object, text?: string, why?: string, blocked?: boolean}} Outcome
 */
export class Hands {
  /** @param {import('./engine.js').Page} page @param {{guard?: import('./guard.js').Guard}} [o] */
  constructor(page, { guard } = {}) { this.page = page; this.guard = guard; }

  async look() {
    const snap = await this.page.index();
    if (!this.guard) return snap;
    // A page can send us on at any time, also while the AI is thinking. What must not be seen is not shown.
    const off = this.guard.address(snap.url);
    if (off) { const t = `This page is not shown, because ${off}.`; Object.assign(snap, { title: '', nodes: [{ k: 'text', p: -1, t }] }, snap.lines && { lines: [`- text: ${t}`] }); }
    this.guard.mask(snap);
    await this.page.call('answers', true, this.guard.held);
    return snap;
  }

  /** Finds what a command points at. Elements that were drawn anew get found again. */
  target(cmd, snap, chance, old) {
    if (cmd.i) {
      const n = snap.nodes.find((x) => x.i === cmd.i);
      if (n) return { n };
      const was = old?.nodes.find((x) => x.i === cmd.i);
      if (was && (was.n || was.t)) { const twins = snap.nodes.filter((x) => x.k === was.k && x.r === was.r && (x.n || x.t) === (was.n || was.t)); if (twins.length === 1) return { n: twins[0] }; }
      return { why: was ? `[${cmd.i}] ${nameOf(was)} is no longer on the page` : `there is no [${cmd.i}] on this page` };
    }
    const hit = seek(snap, cmd.text, { chance });
    return hit ? { n: hit.n, twins: hit.twins } : { why: `the text "${cut(cmd.text, 60)}" is not on this page` };
  }

  /**
   * @param {object} cmd one command from say.js
   * @param {object} snap the page as last read
   * @param {{chance?: Map<number, number>, old?: object}} [o]
   * @returns {Promise<Outcome>}
   */
  async do(cmd, snap, { chance, old } = {}) {
    const { page } = this;
    const from = await page.where();
    const before = signs(snap);
    const calls = page.requests.length ? page.requests[page.requests.length - 1].id : null;
    let node;
    let print;
    let goal;
    const end = async (r = {}) => {
      if (!r.calm) await page.settle();
      const [where, said] = [await page.where(), await page.call('said').catch(() => null) || []];
      const next = r.snap || await this.look();
      const moved = where.url.split('#')[0] !== from.url.split('#')[0] || next.title !== snap.title;
      // What was chosen in a list becomes the name of the box it belongs to. That is news, even if the choice still stands there under the same name.
      const called = new Map(snap.nodes.filter((n) => n.k === 'control').map((n) => [n.i, n.n]));
      const fresh = moved ? [] : next.nodes.filter((n) => news(n) && (!before.has(sign(n)) || (n.k === 'control' && called.has(n.i) && called.get(n.i) !== n.n)));
      // A new row has a tick box of its own, even if it looks like the ones that were there.
      const had = new Set(snap.nodes.map((n) => n.i));
      const o = fresh.length ? outline(next) : null;
      const rows = new Set(fresh.map((n) => o.info[next.nodes.indexOf(n)].item).filter((x) => x >= 0));
      const more = rows.size ? next.nodes.filter((n, at) => n.k === 'control' && !had.has(n.i) && rows.has(o.info[at].item) && !fresh.includes(n)) : [];
      const [here, now] = [new Set(next.nodes.map((n) => n.i)), signs(next)];
      const gone = moved ? [] : snap.nodes.filter((n) => news(n) && !here.has(n.i) && !now.has(sign(n)));
      const shut = moved ? null : snap.nodes.find((n) => n.k === 'box' && n.top && !next.nodes.some((x) => x.k === 'box' && x.top && x.r === n.r && x.n === n.n));
      const at = calls ? page.requests.findIndex((x) => x.id === calls) + 1 : 0;
      const bad = page.requests.slice(at).filter((x) => x.status >= 400).slice(-1)[0];
      return { ok: true, moved, where, said, fresh, more, gone, shut, snap: next, node, print, to: goal, bad, ...r };
    };
    const no = async (why, extra = {}) => ({ ok: false, why, say: `${tell(cmd, node && nameOf(node))}: did not work, ${why}`, snap, where: from, moved: false, fresh: [], node, ...extra });

    const stop = await this.guard?.check(cmd, null, from);
    if (stop) return no(stop, { blocked: true });

    switch (cmd.verb) {
      case 'open':
        try { await page.goto(lead(cmd.value, from.url)); } catch (e) { return no(e.message, { snap: await this.look(), where: await page.where() }); }
        return this.report(cmd, await end({ calm: true }));
      case 'back': case 'forward': await page.history(cmd.verb === 'back' ? -1 : 1); return this.report(cmd, await end({ calm: true }));
      case 'reload': await page.goto(from.url); return this.report(cmd, await end({ calm: true }));
      case 'wait': await page.rest(Math.min(10000, (parseFloat(cmd.value) || 2) * 1000)); return this.report(cmd, await end());
      case 'scroll': { const up = /up|top/i.test(cmd.value || ''); await page.call('mark'); await page.eval((dir) => { const h = innerHeight * 0.85 * dir; window.scrollBy(0, h); window.dispatchEvent(new Event('scroll')); }, /bottom|end/i.test(cmd.value || '') ? 100 : up ? -1 : 1); return this.report(cmd, await end()); }
      case 'press': {
        if (this.guard) {
          const submit = await page.call('pressing', cmd.value).catch(() => '');
          const field = await page.call('active').catch(() => 0);
          const halt = await this.guard.check({ ...cmd, enter: /(^|\+)(enter|return)$/i.test(cmd.value) }, { ...snap.nodes.find((n) => field && n.i === field), submit }, from);
          if (halt) return no(halt, { blocked: true });
        }
        await page.call('mark');
        await page.press(cmd.value);
        return this.report(cmd, await end());
      }
      case 'read': { const text = passages(snap, cmd.value); return { ok: true, say: tell(cmd), text, snap, where: from, moved: false, fresh: [] }; }
      default:
    }

    const t = this.target(cmd, snap, chance, old);
    if (!t.n) return no(t.why);
    node = { ...t.n, whose: whose(t.n, snap), asks: asks(t.n, snap) };
    if (cmd.enter && this.guard) node.submit = await page.call('submitName', node.i).catch(() => '') || '';
    if (node.r === 'link' && this.guard && this.guard.allow !== 'all') node.goes = await page.call('goes', node.i).catch(() => undefined);
    const halt = await this.guard?.check(cmd, node, from);
    if (halt) return no(halt, { blocked: true });
    print = await page.call('fingerprint', node.i).catch(() => null);
    if (print) { print.kind = node.k; if (node.k === 'text') print.text = cut(node.t, 160); }

    let r;
    switch (cmd.verb) {
      case 'click': case 'doubleclick': r = await this.click(node, cmd.verb === 'doubleclick'); break;
      case 'hover': r = await this.hover(node); break;
      case 'type': r = await this.type(node, this.guard ? this.guard.fill(cmd.value) : cmd.value, cmd.enter, snap); break;
      case 'select': r = await this.select(node, cmd.value, snap); break;
      case 'drag': { const to = this.target(cmd.to, snap, chance, old); if (!to.n) return no(to.why); goal = await page.call('fingerprint', to.n.i).catch(() => null); if (goal) goal.kind = to.n.k; r = await this.drag(node, to.n); break; }
      case 'upload': r = await this.upload(node.i, cmd.value); break;
      default: return no(`I do not know how to ${cmd.verb}`);
    }
    if (r.why) { const where = await page.where(); return no(r.why, { snap: await this.look(), where, moved: where.url.split('#')[0] !== from.url.split('#')[0] }); }
    let done = await end(r);
    // The page asked "Delete this for good?" and got a no. Now a person may say yes.
    const held = done.said.find((m) => m.held);
    if (held) {
      const why = await this.guard.may({ what: `answer yes to "${cut(held.text, 100)}"`, why: Guard.why(held.text), url: from.url });
      if (why) return no(`the page asked "${cut(held.text, 120)}"; ${why}`, { snap: done.snap, blocked: true });
      await page.call('answers', true, '');
      await this.click(node, cmd.verb === 'doubleclick');
      done = await end({});
    }
    return this.report(cmd, done, t.twins);
  }

  /** Where to aim. A menu that is only open because the mouse is on it may lie on top. Then the mouse goes away first, as anybody would do. */
  async aim(i) {
    const { page } = this;
    let at = await page.call('point', i);
    if (!at?.aside) return at;
    await page.mouse('mouseMoved', ...at.aside);
    for (let k = 0; k < 10 && at?.covered; k++) { if (k) await new Promise((ok) => setTimeout(ok, 50)); at = await page.call('point', i); }
    return at;
  }

  async click(node, double) {
    const { page } = this;
    if (node.hov) await this.hover({ i: node.hov });
    let at = await this.aim(node.i);
    if (!at || at.gone) return { why: 'it is no longer there' };
    if (at.disabled) return { why: 'it is switched off right now' };
    await page.call('mark', node.i);
    if (at.covered) {
      const why = await this.shut(node, at);
      if (why) return { why };
      await page.call('poke', node.i);
      return {};
    }
    // Under the mouse things can move: a row shows its delete button, and everything else makes room.
    for (let k = 0; k < 3; k++) {
      await page.mouse('mouseMoved', at.x, at.y);
      const now = await page.call('point', node.i).catch(() => null);
      if (!now || now.gone || now.covered || (Math.abs(now.x - at.x) < 2 && Math.abs(now.y - at.y) < 2)) break;
      at = now;
    }
    await page.clickAt(at.x, at.y, { double });
    // If the page is gone or changing, the click clearly arrived.
    const landed = await page.call('landed').catch(() => true);
    if (landed === false) await page.call('poke', node.i).catch(() => {});
    return {};
  }

  /** Something lies on top. A person could not get to it either, unless it is only decoration. */
  async shut(node, at) {
    const o = outline(await this.look());
    const top = o.nodes.find((n) => n.k === 'box' && n.top);
    return top && !o.info[o.nodes.findIndex((n) => n.i === node.i)]?.top ? `${top.n ? `"${cut(top.n, 40)}"` : `"${at.covered}"`} lies on top of it; deal with that first` : '';
  }

  async upload(i, path) {
    if (!existsSync(fileOf(path))) return { why: `there is no file ${path}${/^([\\/~]|[a-z]:)/i.test(path) ? '' : ' in the folder where this program was started'}` };
    try { await this.page.setFiles(i, [fileOf(path)]); return {}; } catch (e) { return { why: e.message }; }
  }

  async hover(node) {
    const { page } = this;
    await page.call('mark');
    for (let k = 0; k < 3; k++) {
      const at = await this.aim(node.i);
      if (!at || at.gone) return { why: 'it is no longer there' };
      if (at.covered) { const why = await this.shut(node, at); if (why) return { why }; break; }
      await page.mouse('mouseMoved', at.x, at.y);
      if (await page.call('pointed', node.i).catch(() => true) !== false) return {};
    }
    await page.call('float', node.i).catch(() => {});
    return {};
  }

  async type(node, text, enter, snap) {
    const { page } = this;
    let { i } = node;
    let now = await page.call('read', i);
    if (!now) return { why: 'it is no longer there' };
    if (now.state?.includes('disabled')) return { why: 'the field is switched off right now' };
    if (now.state?.includes('read-only') && !/date|calendar/i.test(`${node.n} ${node.x}`)) return { why: 'the field cannot be typed into; click it and choose instead' };
    if (now.tag === 'select') return this.select(node, text);
    if (now.type === 'file') return this.upload(i, text);
    if (/^(checkbox|radio)$/.test(now.type)) return { why: 'it is a tick box, click it instead' };
    if (!FIELD.has(now.role) && now.role !== 'combobox') {
      // Many "fields" are buttons that open the real one, or a list to choose from.
      const r = await this.select(node, text, snap, true);
      if (!r.field) return r.why ? { why: `it is a ${now.role || 'plain text'}, not a field. ${r.none ? 'Clicking it opened no field' : `Clicking it showed: ${r.has}`}` } : r;
      i = r.field;
      now = await page.call('read', i);
    }
    if (/^(date|time|datetime|month|week|color|slider)$/.test(now.role)) {
      const want = /^(date|time|datetime|month)$/.test(now.role) ? dateValue(now.role, text) || text : text;
      await page.call('mark');
      const got = await page.call('setValue', i, want);
      if (!got?.value) return { why: `the field did not take "${text}"; it wants ${{ date: 'a date like 2027-06-14', time: 'a time like 15:30', datetime: 'a date and time like 2027-06-14T15:30', month: 'a month like 2027-06', color: 'a color like #ff0000' }[now.role] || 'a number'}` };
    } else {
      await page.call('mark');
      await page.call('focus', i, true);
      if (text) await page.insert(text); else await page.press('Backspace');
      let got = (await page.call('read', i).catch(() => null))?.value;
      if (got !== undefined && !same(got, text) && !alike(got, text)) {
        // Some fields only listen to single keys, some only to their framework.
        if (text.length <= 80 && !got) { await page.call('focus', i, true); await page.typeSlow(text); got = (await page.call('read', i))?.value; }
        if (!alike(got, text) && !alike(got, text.slice(0, got.length || 1))) { await page.call('setValue', i, text); got = (await page.call('read', i))?.value; }
        if (!got && text) return { why: 'the field stayed empty' };
      }
    }
    if (enter) {
      await page.settle({ timeout: 1500 });
      await page.call('mark');
      await page.call('focus', i, false);
      await page.press('Enter');
    }
    return { typed: i };
  }

  /** Chooses from a list. With `typing` somebody took it for a field, and a real field that opens is just as good. */
  async select(node, want, snap, typing) {
    const { page } = this;
    const now = await page.call('read', node.i);
    if (!now) return { why: 'it is no longer there' };
    if (now.tag === 'select') {
      if (now.state?.includes('disabled')) return { why: 'the list is switched off right now' };
      await page.call('mark');
      const r = await page.call('choose', node.i, want);
      return r.error ? { why: `${r.error}. It has: ${(r.options || []).slice(0, 25).join(' | ')}` } : { chose: r.value };
    }
    if (/^(radio|checkbox|option|menuitemradio|tab)$/.test(now.role)) return this.click(node);
    // A home-made list: open it, then click the option that fits.
    snap ||= await this.look();
    let had = new Set(snap.nodes.map((n) => n.i));
    let before = signs(snap);
    const press = async () => { const r = await this.click(node); await page.settle({ timeout: 3000 }); open = await this.look(); return r; };
    let open;
    if (now.state?.includes('open')) open = await this.look(); else {
      const r = await press();
      if (r.why) return r;
      // It was open already, and the click has closed it.
      const left = new Set(open.nodes.map((n) => n.i));
      const shut = snap.nodes.filter((n) => n.i && !left.has(n.i));
      const next = snap.nodes.slice(snap.nodes.findIndex((n) => n.i === node.i) + 1).find((n) => n.i);
      if (seek({ nodes: shut }, want, { role: 'option' }) || (shut.includes(next) && left.has(node.i) && !open.nodes.some((n) => n.i && !had.has(n.i)))) { [had, before] = [left, signs(open)]; await press(); }
    }
    const pick = () => {
      const news = open.nodes.map((n) => Boolean(n.i) && n.k !== 'box' && n.i !== node.i && (!before.has(sign(n)) || /^(option|menuitem|menuitemradio|treeitem|gridcell)$/.test(n.r || '')));
      const [a, b] = [news.indexOf(true), news.lastIndexOf(true)];
      // One of them can look like something that was there before: the choice of last time.
      const isNew = open.nodes.filter((n, k) => news[k] || (a >= 0 && k >= a - 1 && k <= b + 1 && n.i && n.k !== 'box' && n.i !== node.i && !had.has(n.i)));
      const hit = seek({ nodes: isNew }, want, { role: 'option' });
      return { hit, isNew };
    };
    let { hit, isNew } = pick();
    const field = !hit || typing ? await page.call('active') : 0;
    if (typing && field) return { field };
    if (!hit) {
      // Long lists often have a search field of their own.
      if (field) { await page.call('mark'); await page.call('focus', field, true); await page.insert(want); await page.settle({ timeout: 3000 }); open = await this.look(); ({ hit, isNew } = pick()); }
    }
    if (!hit) { const has = isNew.filter((n) => n.k === 'control' || n.t).slice(0, 20).map((n) => nameOf(n)).join(' | '); return { why: has ? `the list opened but has no "${want}". It has: ${has}` : 'no list opened', has, none: !has }; }
    const r = await this.click(hit.n);
    return r.why ? r : { chose: nameOf(hit.n) };
  }

  async drag(a, b) {
    const { page } = this;
    await page.call('mark');
    if (await page.call('carry', a.i, b.i)) return {};
    const from = await page.call('point', a.i);
    const to = await page.call('point', b.i);
    if (!from?.x || !to?.x) return { why: 'one of the two is no longer there' };
    await page.dragTo(from, to);
    return {};
  }

  /** Puts the outcome into one short sentence. */
  report(cmd, r, twins = 0) {
    const bits = [];
    const { node, snap, fresh } = r;
    if (r.chose && !alike(r.chose, cmd.value)) bits.push(`took "${cut(r.chose, 50)}"`);
    for (const m of r.said || []) bits.push(`the page said: "${cut(this.guard ? this.guard.mark(this.guard.hide(m.text)) : m.text, 160)}"${m.kind === 'confirm' ? ` and was answered ${m.answer ? 'yes' : 'no'}` : ''}`);
    if (r.where.wall) bits.push(`the site asks to prove you are human (${r.where.wall})`);
    if (r.moved) bits.push(`now on "${cut(snap.title || r.where.url, 80)}"${r.where.status >= 400 ? `, which is an error page (${r.where.status})` : ''}`);
    else {
      const now = node && snap.nodes.find((n) => n.i === node.i);
      const states = (n) => (n?.s || []).filter((x) => x !== 'focused' && x !== 'required').join(', ');
      if (now && states(now) !== states(node)) bits.push(states(now) ? `it is now ${states(now)}` : `it is no longer ${states(node)}`);
      if (cmd.verb === 'type' && now?.v && !alike(now.v, cmd.value)) bits.push(`the field now says "${cut(now.v, 60)}"`);
      const alerts = fresh.filter((n) => n.k === 'text' && n.p >= 0 && /^(alert|status)$/.test(snap.nodes[n.p]?.r || '')).map((n) => n.t);
      if (alerts.length) bits.push(`message: "${cut(alerts.join(' '), 160)}"`);
      const other = fresh.filter((n) => n.k === 'control' && n.i !== node?.i);
      if (other.length) bits.push(`${other.length === 1 ? 'new' : `${other.length} new things`}: ${other.slice(0, 5).map((n) => line(n, { max: 30 })).join(' · ')}${other.length > 5 ? ' …' : ''}`);
      else if (fresh.some((n) => n.k === 'text') && !alerts.length) bits.push(`new text: "${cut(fresh.filter((n) => n.k === 'text').map((n) => n.t).join(' '), 100)}"`);
      if (r.shut) bits.push(`${r.shut.n ? `"${cut(r.shut.n, 40)}"` : 'the box on top'} is closed`);
      else if (r.gone?.length && !other.length) bits.push(`gone: "${cut(r.gone.map((n) => n.n || n.t || '').filter(Boolean).slice(0, 3).join('", "'), 80)}"${r.gone.length > 3 ? ` and ${r.gone.length - 3} more` : ''}`);
      const quiet = !bits.length && !fresh.length;
      // A click into a field only puts the cursor there, which is all it should do.
      if (quiet && /^(click|doubleclick|press|drag)$/.test(cmd.verb) && !(cmd.verb === 'click' && FIELD.has(node?.r))) { bits.push('nothing on the page changed'); r.idle = true; }
    }
    if (r.bad) bits.push(`the site answered ${r.bad.status} to ${r.bad.method} ${cut(r.bad.url.replace(/^https?:\/\/[^/]+/, ''), 50)}`);
    if (twins > 0 && cmd.text) bits.push(`there are ${twins + 1} things with that text`);
    r.say = `${tell(cmd, node && nameOf(node))}${bits.length ? ` → ${bits.join('; ')}` : ''}`;
    return r;
  }
}
