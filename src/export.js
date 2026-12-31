/** Turns a learned route into a plain Playwright script, so that a way found by an AI can become a normal test. */
const ROLE = new Set(['button', 'link', 'textbox', 'searchbox', 'spinbutton', 'combobox', 'listbox', 'checkbox', 'radio', 'switch', 'tab', 'menuitem', 'menuitemcheckbox', 'menuitemradio', 'option', 'slider', 'treeitem', 'gridcell']);
const HELP = {
  iso: "const iso = (text) => new Date(`${text} UTC`).toISOString().slice(0, 10);",
  us: "const us = (text) => iso(text).replace(/(\\d+)-(\\d+)-(\\d+)/, '$2/$3/$1');",
  uk: "const uk = (text) => iso(text).replace(/(\\d+)-(\\d+)-(\\d+)/, '$3/$2/$1');",
  eu: "const eu = (text) => iso(text).replace(/(\\d+)-(\\d+)-(\\d+)/, '$3.$2.$1');",
  short: "const short = (text) => us(text).replace(/\\b0/g, '');",
  dash: "const dash = (text) => text.replace(/\\s+/g, '-');",
  low: "const low = (text) => text.toLowerCase().replace(/\\s+/g, '-');",
  under: "const under = (text) => text.replace(/\\s+/g, '_');",
  plus: "const plus = (text) => encodeURIComponent(text).replace(/%20/g, '+');",
  url: 'const url = encodeURIComponent;',
};
const NEEDS = { us: ['iso'], uk: ['iso'], eu: ['iso'], short: ['iso', 'us'] };

/**
 * @param {object} route from trails.site(...).routes
 * @param {string} origin such as https://shop.example
 * @returns {string} the source of a function that takes a Playwright page
 */
export function asPlaywright(route, origin) {
  const help = new Set();
  const slot = (k, form) => { if (!form) return `input.${k}`; for (const h of [...(NEEDS[form] || []), form]) help.add(h); return `${form}(input.${k})`; };
  /** A text with slots as JavaScript: 'plain', input.city or `${input.guests} guests`. */
  const text = (s, force) => {
    const parts = String(s ?? '').split(/(?<!\{)\{(\w+?)(?::(\w+))?\}(?!\})/);
    if (parts.length === 1) { const secret = /^\{\{(\w+)\}\}$/.exec(s); return secret ? `process.env.${secret[1].toUpperCase()}` : JSON.stringify(String(s ?? '')); }
    if (parts.length === 4 && !parts[0] && !parts[3]) return slot(parts[1], force || parts[2]);
    let out = '`';
    for (let i = 0; i < parts.length; i += 3) { out += parts[i].replace(/[`\\]|\$(?=\{)/g, '\\$&'); if (i + 1 < parts.length) out += `\${${slot(parts[i + 1], force || parts[i + 2])}}`; }
    return `${out}\``;
  };
  /** Playwright looks into web components by itself, but it has to be told about every frame. */
  const inside = (css = '') => {
    let at = 'page';
    let rest = [];
    css.split(' >>> ').forEach((part, i, all) => {
      rest.push(part);
      if (i < all.length - 1 && /(^|> )iframe[^>]*$/.test(part)) { at += `.frameLocator(${JSON.stringify(rest.join(' >> '))})`; rest = []; }
    });
    return { at, way: rest.join(' >> ') };
  };
  const find = (p) => {
    const { at, way } = inside(p.css);
    const rowSlot = /\{(\w+)\}/.exec(p.row || '');
    // The right button among many: the one in the row that names what is meant.
    const from = rowSlot ? `${at}.locator('li, tr, article, [role=listitem], [role=row]').filter({ hasText: input.${rowSlot[1]} }).last()` : at;
    const name = p.name || p.text;
    if (!name) {
      if (!rowSlot) return `${from}.locator(${JSON.stringify(way)})`;
      const steps = way.split(/ >>? /);
      return `${from}.locator(${JSON.stringify(steps.slice(steps.findLastIndex((x) => /^(li|tr|article)\b/.test(x)) + 1 || -1).join(' > '))}).first()`;
    }
    if (p.kind === 'text') return `${from}.getByText(${text(name)}).first()`;
    if (ROLE.has(p.role)) return `${from}.getByRole('${p.role}', { name: ${text(name)}${/\{/.test(name) ? '' : ', exact: true'} }).first()`;
    if (/^(password|date|time|datetime|month|week|color|file)$/.test(p.role)) return `${from}.getByLabel(${text(name)}).first()`;
    return `${from}.getByText(${text(name)}, { exact: true }).first()`;
  };
  const line = (s) => {
    const at = s.print && find(s.print);
    const enter = s.enter ? `\n  await ${at}.press('Enter');` : '';
    switch (s.verb) {
      case 'open': return `await page.goto(${text(s.value)});`;
      case 'back': return 'await page.goBack();';
      case 'press': return `await page.keyboard.press(${text(s.value)});`;
      case 'type': return s.print.role === 'file' ? `await ${at}.setInputFiles(${text(s.value)});` : `await ${at}.fill(${/^(date|datetime|month)$/.test(s.print.role) && /\{/.test(s.value) ? text(s.value, 'iso') : text(s.value)});${enter}`;
      case 'select': return s.print.role === 'combobox' || s.print.role === 'listbox' ? `await ${at}.selectOption({ label: ${text(s.value)} });` : `await ${at}.click();`;
      case 'upload': return `await ${at}.setInputFiles(${text(s.value)});`;
      case 'drag': return `await ${at}.dragTo(${find(s.to)});`;
      case 'hover': return `await ${at}.hover();`;
      case 'doubleclick': return `await ${at}.dblclick();`;
      case 'click': if (s.state && /^(checkbox|radio|switch)$/.test(s.print.role)) return `await ${at}.${s.state === 'on' ? 'check' : 'uncheck'}();`; return `await ${at}.click(${s.maybe ? '{ timeout: 3000 }).catch(() => {}' : ''});`;
      default: return `// ${s.verb} ${s.value || ''}`;
    }
  };
  const words = route.goal.replace(/\{\w+\}/g, ' ').match(/[a-z]+/gi)?.slice(0, 4) || ['task'];
  const name = words.map((w, i) => (i ? w[0].toUpperCase() + w.slice(1).toLowerCase() : w.toLowerCase())).join('');
  const body = route.steps.map((s) => `${s.choose || s.part ? `  // This was a choice for that day: ${JSON.stringify(s.print?.name || s.value || '')}\n` : ''}  ${line(s)}`);
  const end = route.steps.length && !/#/.test(route.end.path) ? [`  await page.waitForURL((at) => at.pathname === ${/\{/.test(route.end.path) ? `new URL(${text(route.end.path)}, at).pathname` : JSON.stringify(route.end.path)});`] : [];
  const inputs = Object.entries(route.inputs).map(([k, v]) => `${k}: ${JSON.stringify(v)}`).join(', ');
  const start = `  await page.goto(${text(origin + route.start)});`;
  return `// ${route.goal.replace(/\s+/g, ' ')}\n// Learned by Pacenote on ${route.learned}. Works with any Playwright page.\n${[...help].map((h) => `${HELP[h]}\n`).join('')}\nexport async function ${name}(page${inputs ? `, input = { ${inputs} }` : ''}) {\n${[start, ...body, ...end].join('\n')}\n}\n`;
}
