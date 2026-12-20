import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';

export const sources = new Set(execFileSync('git', ['ls-files', '-z', '*.alu'],
  { cwd: '..', encoding: 'utf8' }).split('\0').filter(Boolean));

export function excerpt(file, ranges) {
  const lines = readFileSync('../' + file, 'utf8').split('\n');
  return ranges.map(([first, last]) => lines.slice(first - 1, last).join('\n')).join('\n\n');
}

const words = new Set(('allocator as attempt break comptime const continue copy defer discard effect effects else enum errdefer ' +
  'fn for foreign from grant handle handler if impl implements import in let loop match move mut pub raise raises ' +
  'only return reviewed self without struct trait type use while with').split(' '));
const services = new Set(('needs forbids Alloc Free Reset Stall Abort Panic Raise Suspend Wait Foreign ' +
  'Stdout Stdin Stderr Entropy MonoNow WallNow Output Input Threads ' +
  'FsOpenRead FsRead FsClose FsOpenAppend FsAppend FsList FsInspect ' +
  'NetAccept NetConnect NetClose NetReceive NetSend Resolve Spawn ChildWait SignalSend').split(' '));

// Consume strings and comments before matching names inside them.
const tokens = /(?<keyword>^(?:error|warning|note)(?=:))|(?<comment>\/\/[^\n]*)|(?<literal>b?"(?:\\.|[^"\\\n])*"|b?'(?:\\.|[^'\\\n])*')|(?<number>\b(?:0x[\da-fA-F_]+|[\d_]+)(?:[iu](?:8|16|32|64|size))?\b)|(?<name>[A-Za-z_]\w*)|(?<operator>::|->|=>|\.\.|[?&|!<>=+*/%-])/gm;
export const escape = text => text.replaceAll('&','&amp;').replaceAll('<','&lt;').replaceAll('>','&gt;');

function category(word, rest) {
  if (services.has(word)) return 'effect';
  if (words.has(word)) return 'keyword';
  if (/^(true|false)$/.test(word)) return 'number';
  if (/^[A-Z]|^[iu](8|16|32|64|size)$/.test(word)) return 'type';
  if (/^\s*(?:<\w+>)?\(/.test(rest)) return 'call';
}

export function highlight(code) {
  let html = '', start = 0;
  for (const match of code.matchAll(tokens)) {
    const word = match[0];
    html += escape(code.slice(start, match.index));
    start = match.index + word.length;
    const kind = match.groups.name ? category(word, code.slice(start))
      : Object.keys(match.groups).find(key => match.groups[key]);
    html += kind ? '<span class="alu-' + kind + '">' + escape(word) + '</span>' : word;
  }
  return html + escape(code.slice(start));
}

// Keep historical decisions intact. Show a short, current definition only
// when the document names the function and links its source.
export function referencedFunction(markdown, files) {
  const names = new Set(Array.from(markdown.matchAll(/`(?:fn )?([a-z]\w+)(?:\(|`)/g), m => m[1]));
  names.delete('main');
  if (!names.size) return;
  for (const file of files) {
    const lines = readFileSync('../'+file, 'utf8').split('\n');
    for (const [i, line] of lines.entries()) {
      const match = line.match(/^(?:pub )?fn (\w+)/);
      if (!match || !names.has(match[1])) continue;
      const body = [];
      for (const next of lines.slice(i, i+10)) {
        body.push(next);
        if (next === '}' || (body.length === 1 && next.endsWith('}'))) {
          return { file, line: i+1, code: body.join('\n') };
        }
      }
    }
  }
}
