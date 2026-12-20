import { strict as assert } from 'node:assert';
import { globSync, readFileSync } from 'node:fs';
import { sources } from './src/alunan.mjs';
import MarkdownIt from 'markdown-it';

const { unescapeAll } = new MarkdownIt().utils;
for (const file of sources) {
  const page = readFileSync('dist/source/' + file + '/index.html', 'utf8');
  const code = page.match(/<pre\b[^>]*>([\s\S]*?)<\/pre>/)[1];
  const text = code.replace(/<[^>]*>/g, '').replace(/&(?:lt|gt|amp);/g, entity => unescapeAll(entity));
  assert.equal(text, readFileSync('../'+file, 'utf8'), file);
}
console.log('Verified rendered text of ' + sources.size + ' Alunan files');

// Check the published HTML, including unlabeled examples and compiler output.
let blocks = 0;
for (const file of globSync('dist/**/index.html')) {
  const page = readFileSync(file, 'utf8');
  if (page.includes('<code')) assert.match(page, /\.alu-effect\s*\{/, file);
  for (const [, lang, body] of page.matchAll(/<pre[^>]*><code(?: class="language-([^"]+)")?[^>]*>([\s\S]*?)<\/code><\/pre>/g)) {
    blocks++;
    const text = body.replace(/<[^>]*>/g, '');
    if (lang && !['alu', 'alunan', 'text', 'dafny'].includes(lang)) {
      assert.match(body, /<span style="color:/, file);
    }
    if (!lang || ['alu', 'alunan', 'text'].includes(lang)) {
      if (/\b(fn|needs|let|Alloc|Stdout)\b|^error:/.test(text)) {
        assert.match(body, /<span class="alu-/, file);
      }
    }
  }
}
assert.ok(blocks > sources.size);
console.log('Checked syntax across ' + blocks + ' code blocks');
