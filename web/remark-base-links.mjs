// Prefixes root-relative Markdown links/images with the configured Astro base.
// Starlight handles its own UI links, but authored Markdown links such as
// `/guides/ocr/` are emitted verbatim unless prefixed here.

export default function remarkBaseLinks(options = {}) {
  const base = normalizeBase(options.base ?? '/');
  return (tree) => {
    if (!base) return;
    visit(tree, base);
  };
}

function normalizeBase(base) {
  if (!base || base === '/') return '';
  return `/${base.replace(/^\/+|\/+$/g, '')}`;
}

function visit(node, base) {
  if (!node || typeof node !== 'object') return;
  if ((node.type === 'link' || node.type === 'image' || node.type === 'definition') && typeof node.url === 'string') {
    node.url = prefixUrl(node.url, base);
  }
  if (Array.isArray(node.children)) {
    for (const child of node.children) visit(child, base);
  }
}

function prefixUrl(url, base) {
  if (!url.startsWith('/') || url.startsWith('//')) return url;
  if (url === base || url.startsWith(`${base}/`)) return url;
  if (url === '/') return `${base}/`;
  return `${base}${url}`;
}
