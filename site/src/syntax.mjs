import { createHighlighter } from 'shiki';
import { escape, highlight } from './alunan.mjs';
import './alunan.css';

export { highlight };

// Load grammars once at build time. Keep real newlines for copying commands.
const langs = ['sh', 'rust', 'toml', 'c', 'lean', 'vim', 'ts', 'asm', 'json', 'wasm', 'swift', 'zig'];
const highlighter = await createHighlighter({ langs, themes: ['github-dark', 'github-light'] });
const aliases = { wat: 'wasm', compile_fail: 'rust', shell: 'sh', bash: 'sh', typescript: 'ts' };

export function renderCode(code, language, inline = false) {
  const name = language.toLowerCase().split(',')[0];
  const lang = Object.hasOwn(aliases, name) ? aliases[name] : name;
  // Historical text fences include Alunan declarations and compiler traces.
  if (!langs.includes(lang)) return highlight(code);
  const theme = inline ? 'github-light' : 'github-dark';
  const { tokens } = highlighter.codeToTokens(code, { lang, theme });
  return tokens.map(line => line.map(({ content, color }) =>
    color ? '<span style="color:' + color + '">' + escape(content) + '</span>' : escape(content)
  ).join('')).join('\n');
}

export function codeRules(md) {
  md.options.highlight = (code, lang) => renderCode(code, lang);
  md.renderer.rules.code_block = (tokens, i) =>
    '<pre><code>' + highlight(tokens[i].content) + '</code></pre>\n';
  md.renderer.rules.code_inline = (tokens, i) => {
    const code = tokens[i].content;
    const lang = /^(alunan|cargo|git|rustc|lean|lake|curl|python3) /.test(code) ? 'sh' : 'alu';
    return '<code>' + renderCode(code, lang, true) + '</code>';
  };
}
