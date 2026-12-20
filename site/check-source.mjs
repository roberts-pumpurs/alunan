import { strict as assert } from 'node:assert';
import { readFileSync } from 'node:fs';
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
