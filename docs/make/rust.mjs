/** What the docs take out of the code of the program, so that nothing has to be typed twice. It stops if the code does not look as expected any more. */
import { readdirSync, readFileSync } from 'node:fs';

export const ROOT = new URL('../../', import.meta.url);
export const read = (p) => readFileSync(new URL(p, ROOT), 'utf8');

/** All places in a file that fit, each as what stands in the brackets. */
export function all(file, what) {
  const found = [...read(file).matchAll(what)].map(([, ...parts]) => parts);
  if (!found.length) throw new Error(`${file}: nothing fits to ${what}`);
  return found;
}

/** The files of a folder and of the folders in it, such as `engine/find.rs`. */
export const files = (dir) => readdirSync(new URL(dir, ROOT), { recursive: true }).map((f) => f.replaceAll('\\', '/')).filter((f) => /\.\w+$/.test(f)).sort();

export const [[version]] = all('Cargo.toml', /^version = "(.+?)"/gm);
export const [[lightpanda]] = all('src/engine.rs', /LIGHTPANDA_VERSION: &str = "(.+?)"/g);

/** `FarDown` is `farDown` here. */
const small = (name) => name[0].toLowerCase() + name.slice(1);
/** The facts about a control, in the order of the program. */
export const facts = all('src/rank.rs', /^pub enum Fact \{\n([\s\S]*?)^\}/gm)[0][0].match(/^ +\w+(?=,$)/gm).map((x) => small(x.trim()));
/** What each fact counts. */
export const weights = Object.fromEntries(all('src/model.rs', /\(Fact::(\w+), (-?[\d.]+)\)/g).map(([name, w]) => [small(name), Number(w)]));

/** What a million tokens cost, read and written. */
export function price(model) {
  const [[read, written]] = all('src/ai.rs', new RegExp(`"${model}"[^\\n]* => \\[([\\d.]+), ([\\d.]+), `, 'g'));
  return { in: Number(read), out: Number(written) };
}
