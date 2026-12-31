/**
 * How likely is it that this control is the one needed next?
 *
 * Every control gets a list of plain facts (does its name appear in the goal, is it new
 * since the last look, is it a field in the main form ...). A small model, trained on
 * recorded tasks from real websites, turns the facts into a chance. No AI call, no network.
 */
import { outline, textBelow } from './outline.js';
import { close, groups, keys, words } from './words.js';

const FIELD = new Set(['textbox', 'searchbox', 'password', 'spinbutton', 'slider', 'date', 'time', 'datetime', 'month', 'week', 'color', 'file']);
const PICK = new Set(['combobox', 'listbox']);
const TICK = new Set(['checkbox', 'radio', 'switch', 'menuitemcheckbox', 'menuitemradio']);
const OPT = new Set(['option', 'menuitem', 'treeitem', 'gridcell']);
const GO = new Set(['search', 'apply', 'submit', 'done', 'continue', 'next', 'update', 'ok', 'find', 'send', 'confirm', 'save', 'book', 'reserve', 'checkout', 'buy', 'go', 'view', 'result', 'add', 'select', 'start', 'show']);
const ROLE_WORDS = { button: 'button', link: 'link', field: 'field', input: 'field', box: 'field', textbox: 'field', dropdown: 'pick', select: 'pick', menu: 'opt', option: 'opt', checkbox: 'tick', radio: 'tick', filter: 'tick', tab: 'tab', date: 'field' };

export const FACTS = ['nameInGoal', 'goalInName', 'phrase', 'aroundInGoal', 'hintInGoal', 'optionInGoal', 'valueInGoal', 'nameInLook', 'lookInName', 'aroundInLook', 'hintInLook', 'lookRole',
  'typed', 'field', 'pick', 'button', 'link', 'tick', 'opt', 'tab', 'clickable', 'text', 'heading', 'onTop', 'behindTop', 'form', 'search', 'main', 'nav', 'banner', 'aside', 'footer',
  'order', 'firstScreen', 'farDown', 'short', 'long', 'noName', 'twins', 'disabled', 'hover', 'filled', 'done', 'go', 'goAfterField', 'used', 'nearLast', 'afterLast', 'sameBox', 'fresh', 'freshOpt', 'freshAfterField', 'inItem', 'nested', 'home',
  'number', 'nextField', 'emptyField', 'crowd', 'menuCrowd', 'known', 'bias'];

const kind = (n) => (n.k === 'text' ? 'text' : n.k === 'heading' ? 'heading' : FIELD.has(n.r) ? 'field' : PICK.has(n.r) ? 'pick' : TICK.has(n.r) ? 'tick' : OPT.has(n.r) ? 'opt' : n.r === 'tab' ? 'tab' : n.r === 'link' ? 'link' : n.r === 'button' ? 'button' : 'clickable');
const label = (n) => (n.k === 'text' ? n.t : n.n || n.guess || n.ph || '');

/** A bag of words that can say how well another text is covered by it. */
class Bag {
  constructor(text, weight) {
    this.list = [...new Set(keys(text))];
    this.set = new Set(this.list);
    this.means = new Set(this.list.flatMap(groups));
    this.weight = weight;
    this.seen = new Map();
  }
  /** 0..1: does this bag contain the word, or one that means the same? */
  has(w) {
    let s = this.seen.get(w);
    if (s !== undefined) return s;
    s = this.set.has(w) ? 1 : 0;
    if (!s) for (const x of this.list) { const c = close(w, x); if (c > s) s = c * 0.9; }
    if (s < 0.6 && groups(w).some((g) => this.means.has(g))) s = 0.6;
    this.seen.set(w, s);
    return s;
  }
  /** Share of the other text that this bag explains, rare words counting more. */
  covers(list) {
    let sum = 0;
    let all = 0;
    for (const w of list) { const k = this.weight(w); all += k; sum += k * this.has(w); }
    return all ? sum / all : 0;
  }
}

/**
 * The facts about every control, text and heading of a page.
 * @param {object} snap what the page reader returned
 * @param {{goal?: string, look?: string, history?: {role?: string, name?: string, i?: number, value?: string, kind?: string}[], before?: Set<string>, known?: Record<string, number>}} ask
 */
export function facts(snap, ask = {}, o = outline(snap)) {
  const { nodes, info } = o;
  const picks = [];
  nodes.forEach((n, at) => { if (n.k === 'control' || (n.k === 'text' && n.i) || (n.k === 'heading' && n.i)) picks.push(at); });

  // Words that stand on every second button say little; rare ones say a lot.
  const names = picks.map((at) => keys(label(nodes[at])));
  const df = new Map();
  names.forEach((l) => { for (const w of new Set(l)) df.set(w, (df.get(w) || 0) + 1); });
  const N = picks.length || 1;
  const weight = (w) => Math.log(1 + N / (df.get(w) || 0.7)) * (/^\d+$/.test(w) ? 0.8 : 1);
  const goal = new Bag(ask.goal || '', weight);
  const look = new Bag(ask.look || '', weight);
  const goalText = ` ${words(ask.goal || '').join(' ')} `;
  const wanted = new Set(words(ask.look || '').map((w) => ROLE_WORDS[w]).filter(Boolean));

  const same = new Map();
  for (const at of picks) { const k = `${nodes[at].r}|${label(nodes[at])}`; same.set(k, (same.get(k) || 0) + 1); }

  // What did we do last, and where was it?
  const history = ask.history || [];
  const last = history[history.length - 1];
  const lastAt = last ? picks.find((at) => nodes[at].i === last.i && last.i) ?? picks.find((at) => nodes[at].r === last.role && label(nodes[at]) === last.name && last.name) ?? -1 : -1;
  const lastWasField = last ? /type|select/i.test(last.kind || '') || FIELD.has(last.role) || PICK.has(last.role) : false;
  const usedNames = new Set(history.map((h) => `${h.role}|${h.name}`));
  const typed = last?.value ? new Bag(last.value, weight) : null;

  // What is new since the last look? If nearly everything is new, it is simply another page.
  const before = ask.before;
  let fresh = null;
  if (before?.size) { const f = picks.filter((at) => !before.has(sign(nodes[at]))); if (f.length < picks.length * 0.6) fresh = new Set(f); }
  const anyTop = picks.some((at) => info[at].top);

  const crowd = new Map();
  for (const at of picks) { const r = info[at].region; crowd.set(r, (crowd.get(r) || 0) + 1); }

  const around = new Map();
  const aroundOf = (at) => {
    const { item, section, region, inside } = info[at];
    const box = item >= 0 ? item : inside >= 0 ? inside : -1;
    const key = `${box}|${section}|${region}`;
    if (!around.has(key)) around.set(key, keys(`${box >= 0 ? (nodes[box].k === 'control' ? label(nodes[box]) : textBelow(o, box, 240)) : ''} ${section >= 0 ? nodes[section].n : ''} ${region >= 0 ? nodes[region].n || '' : ''}`));
    return around.get(key);
  };

  const rows = picks.map((at, j) => {
    const n = nodes[at];
    const me = info[at];
    const name = names[j];
    const k = kind(n);
    const f = Object.create(null);
    const text = label(n);
    const plain = ` ${words(text).join(' ')} `;
    const nameWords = name.length ? name : [];
    const extra = keys(`${n.ph || ''} ${n.d || ''}`);
    const all = extra.length ? [...nameWords, ...extra] : nameWords;
    const bag = new Bag(`${text} ${n.ph || ''}`, weight);
    f.nameInGoal = goal.covers(all.slice(0, 14));
    f.goalInName = Math.sqrt(bag.covers(goal.list));
    f.phrase = nameWords.length >= 2 && plain.length > 6 && goalText.includes(plain) ? 1 : 0;
    const near = aroundOf(at);
    f.aroundInGoal = near.length ? Math.sqrt(new Bag(near.join(' '), weight).covers(goal.list)) : 0;
    const hints = n.x ? keys(n.x).filter((w) => w.length > 2).slice(0, 12) : [];
    const url = n.u ? keys(n.u.replace(/^https?:\/\/[^/]+/, ''), true).slice(0, 12) : [];
    f.hintInGoal = goal.covers([...hints, ...url]);
    f.optionInGoal = n.o ? Math.max(0, ...n.o.map((x) => { const l = keys(x); return l.length && l.length < 5 ? goal.covers(l) : 0; })) : 0;
    f.valueInGoal = n.v ? goal.covers(keys(n.v).slice(0, 8)) : 0;
    if (look.list.length) {
      f.nameInLook = look.covers(all.slice(0, 14));
      f.lookInName = bag.covers(look.list);
      f.aroundInLook = near.length ? new Bag(near.join(' '), weight).covers(look.list) : 0;
      f.hintInLook = look.covers([...hints, ...url]);
      f.lookRole = wanted.has(k) ? 1 : 0;
    }
    f.typed = typed ? Math.max(typed.covers(name.slice(0, 6)) * 0.7, bag.covers(typed.list)) : 0;
    f[k] = 1;
    const region = me.region >= 0 ? nodes[me.region].r : '';
    f.onTop = me.top ? 1 : 0;
    f.behindTop = anyTop && !me.top ? 1 : 0;
    f.form = region === 'form' ? 1 : 0; f.search = region === 'search' || n.r === 'searchbox' ? 1 : 0; f.main = region === 'main' || region === 'region' ? 1 : 0; f.nav = region === 'navigation' ? 1 : 0;
    f.banner = region === 'banner' ? 1 : 0; f.aside = region === 'complementary' ? 1 : 0; f.footer = region === 'contentinfo' ? 1 : 0;
    const y = n.b ? n.b[1] : n.y ?? 0;
    f.order = Math.log1p(j) / Math.log1p(N);
    f.firstScreen = y < 800 ? 1 : 0;
    f.farDown = Math.min(1, Math.max(0, y - 800) / 4000);
    f.short = name.length > 0 && name.length <= 3 ? 1 : 0;
    f.long = Math.min(1, Math.max(0, name.length - 8) / 20);
    f.noName = n.k === 'control' && !n.n ? 1 : 0;
    f.twins = Math.log(same.get(`${n.r}|${text}`) || 1) / 3;
    const s = n.s || [];
    f.disabled = s.includes('disabled') ? 1 : 0;
    f.hover = n.hov ? 1 : 0;
    f.filled = n.v && (k === 'field') ? 1 : 0;
    f.done = s.includes('checked') || s.includes('selected') || s.includes('current') || s.includes('on') ? 1 : 0;
    const go = (k === 'button' || k === 'link' || k === 'clickable') && name.length <= 4 && name.some((w) => GO.has(w)) ? 1 : 0;
    f.go = go;
    f.goAfterField = go && lastWasField ? 1 : 0;
    f.used = usedNames.has(`${n.r}|${text}`) ? 1 : 0;
    if (lastAt >= 0 && at !== lastAt) {
      const d = j - picks.indexOf(lastAt);
      f.nearLast = Math.exp(-Math.abs(d) / 6);
      f.afterLast = d > 0 && d < 25 ? 1 - d / 25 : 0;
      f.sameBox = me.region === info[lastAt].region && me.region >= 0 && nodes[me.region].r !== 'main' ? 1 : 0;
      f.nextField = d > 0 && d <= 4 && (k === 'field' || k === 'pick') ? 1 : 0;
    }
    f.fresh = fresh?.has(at) ? 1 : 0;
    f.freshOpt = f.fresh && (k === 'opt' || me.item >= 0) ? 1 : 0;
    f.freshAfterField = f.fresh && lastWasField ? 1 : 0;
    f.inItem = me.item >= 0 ? 1 : 0;
    f.nested = me.inside >= 0 ? 1 : 0;
    f.home = n.u === '/' || /^(home|logo)$/i.test(text) ? 1 : 0;
    f.number = /^\d{1,4}$/.test(text.trim()) ? 1 : 0;
    f.emptyField = (k === 'field') && !n.v ? 1 : 0;
    f.crowd = Math.max(0, Math.log(crowd.get(me.region) / 20)) / 4;
    f.menuCrowd = f.nav || f.banner ? f.crowd : 0;
    // Was this one useful here before, for any task?
    f.known = ask.known?.[`${n.r}|${n.n || n.guess || ''}`] ? 1 : 0;
    f.bias = 1;
    return { at, f };
  });
  return { rows, outline: o };
}

/** How a control is recognised again after the page has changed. */
export const sign = (n) => `${n.k === 'control' ? n.r : n.k}|${label(n)}|${n.v || ''}|${(n.s || []).filter((x) => x !== 'focused').join()}`;
export const signs = (snap) => new Set(snap.nodes.filter((n) => n.i).map(sign));

/** Turns facts into chances that add up to 1. */
export function chances(rows, model) {
  const s = rows.map((r) => score(r.f, model));
  const top = Math.max(...s, -1e9);
  const e = s.map((x) => Math.exp(x - top));
  const all = e.reduce((a, b) => a + b, 0) || 1;
  return e.map((x) => x / all);
}

export function score(f, model) {
  if (model.hidden) {
    // One small hidden layer.
    let sum = 0;
    for (const h of model.hidden) { let z = h.b; for (const k in f) if (f[k]) z += (h.w[k] || 0) * f[k]; sum += h.out * Math.tanh(z); }
    for (const k in f) if (f[k]) sum += (model.w[k] || 0) * f[k];
    return sum;
  }
  let sum = 0;
  for (const k in f) if (f[k]) sum += (model.w[k] || 0) * f[k];
  return sum;
}
