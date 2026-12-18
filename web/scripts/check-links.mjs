import { readFile, readdir, stat } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const webRoot = path.resolve(scriptDir, '..');
const distRoot = path.join(webRoot, 'dist');
const base = (process.env.BASE_PATH ?? '/lugsnap').replace(/\/$/, '') || '';

async function walk(dir) {
  const entries = await readdir(dir, { withFileTypes: true });
  const files = [];
  for (const entry of entries) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) files.push(...(await walk(full)));
    else files.push(full);
  }
  return files;
}

async function exists(file) {
  try {
    await stat(file);
    return true;
  } catch {
    return false;
  }
}

let files;
try {
  files = await walk(distRoot);
} catch (error) {
  console.error(`Cannot read build output ${distRoot}: ${error.message}`);
  process.exit(1);
}

const htmlFiles = files.filter((file) => file.endsWith('.html'));
const broken = [];
let checked = 0;

for (const file of htmlFiles) {
  const html = await readFile(file, 'utf8');
  const sourceRel = path.relative(distRoot, file);
  const hrefs = [...html.matchAll(/(?:href|src)=["']([^"']+)["']/g)].map((match) => match[1]);
  const ids = new Set([...html.matchAll(/\sid=["']([^"']+)["']/g)].map((match) => match[1]));
  for (const raw of hrefs) {
    if (!raw || raw.startsWith('#') || raw.startsWith('mailto:') || raw.startsWith('tel:')) continue;
    if (/^[a-z][a-z0-9+.-]*:/i.test(raw)) continue;
    let value = raw;
    if (value.startsWith('/') && base && value !== base && !value.startsWith(base + '/')) {
      broken.push(`${sourceRel}: root-relative link missing base ${base}: ${raw}`);
      continue;
    }
    if (value.startsWith(base + '/')) value = value.slice(base.length);
    else if (value === base) value = '/';
    if (!value.startsWith('/')) {
      const resolved = path.posix.normalize(path.posix.join(path.posix.dirname(sourceRel.replaceAll('\\', '/')), value));
      value = '/' + resolved.replace(/^\.?\//, '');
    }
    const [pathPart, anchor] = value.split('#');
    let cleanPath = pathPart.split('?')[0];
    try {
      cleanPath = decodeURIComponent(cleanPath);
    } catch {
      // keep raw path
    }
    if (cleanPath.endsWith('/')) cleanPath += 'index.html';
    else if (!path.posix.extname(cleanPath)) cleanPath += '/index.html';
    const target = path.join(distRoot, cleanPath.replace(/^\/+/, ''));
    checked += 1;
    if (!(await exists(target))) {
      broken.push(`${sourceRel}: missing ${raw} -> ${cleanPath}`);
      continue;
    }
    if (anchor && cleanPath.endsWith('.html')) {
      const targetHtml = target === file ? html : await readFile(target, 'utf8');
      const targetIds = target === file
        ? ids
        : new Set([...targetHtml.matchAll(/\sid=["']([^"']+)["']/g)].map((match) => match[1]));
      let decoded = anchor;
      try {
        decoded = decodeURIComponent(anchor);
      } catch {
        // keep raw anchor
      }
      if (!targetIds.has(anchor) && !targetIds.has(decoded)) {
        broken.push(`${sourceRel}: missing anchor ${raw}`);
      }
    }
  }
}

if (broken.length > 0) {
  console.error(`Broken internal links/assets (${broken.length}):`);
  for (const line of broken.slice(0, 100)) console.error(`  ${line}`);
  process.exit(1);
}
console.log(`Checked ${checked} internal links/assets across ${htmlFiles.length} HTML files: 0 broken.`);
