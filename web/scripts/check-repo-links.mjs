import { readdir, readFile, stat } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const webRoot = path.resolve(scriptDir, '..');
const repoRoot = path.resolve(webRoot, '..');

async function walk(dir, predicate) {
  const entries = await readdir(dir, { withFileTypes: true });
  const files = [];
  for (const entry of entries) {
    if (entry.name === 'node_modules' || entry.name === 'dist' || entry.name === '.astro' || entry.name === '.git') continue;
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) files.push(...(await walk(full, predicate)));
    else if (predicate(full)) files.push(full);
  }
  return files;
}

const markdownFiles = [
  path.join(repoRoot, 'README.md'),
  path.join(repoRoot, 'CHANGELOG.md'),
  ...(await walk(path.join(repoRoot, 'docs'), (file) => file.endsWith('.md'))),
  ...(await walk(path.join(webRoot, 'src/content/docs'), (file) => file.endsWith('.md') || file.endsWith('.mdx'))),
];

const broken = [];
let checked = 0;
for (const file of markdownFiles) {
  const text = await readFile(file, 'utf8');
  for (const match of text.matchAll(/\[[^\]]+\]\(([^)\s]+)(?:\s+"[^"]*")?\)/g)) {
    const raw = match[1];
    if (!raw || raw.startsWith('#') || raw.startsWith('/') || /^[a-z][a-z0-9+.-]*:/i.test(raw)) continue;
    checked += 1;
    const target = raw.split('#')[0].split('?')[0];
    let decoded = target;
    try {
      decoded = decodeURIComponent(target);
    } catch {
      // keep raw target
    }
    const resolved = path.resolve(path.dirname(file), decoded);
    const exists = await stat(resolved).then(() => true, () => false);
    if (!exists) broken.push(`${path.relative(repoRoot, file)}: missing ${raw}`);
  }
}

if (broken.length > 0) {
  console.error(`Broken relative Markdown links (${broken.length}):`);
  for (const line of broken.slice(0, 100)) console.error(`  ${line}`);
  process.exit(1);
}
console.log(`Checked ${checked} relative Markdown links across ${markdownFiles.length} files: 0 broken.`);
