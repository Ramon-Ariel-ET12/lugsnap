import { defineConfig } from 'astro/config';
import starlight from '@astrojs/starlight';
import sitemap from '@astrojs/sitemap';
import remarkBaseLinks from './remark-base-links.mjs';

const site = process.env.SITE_URL ?? 'https://ramon-ariel-et12.github.io';
const base = process.env.BASE_PATH ?? '/lugsnap';
const basePrefix = base === '/' ? '' : base.replace(/\/$/, '');

export default defineConfig({
  site,
  base,
  markdown: {
    remarkPlugins: [[remarkBaseLinks, { base: basePrefix }]],
  },
  integrations: [
    starlight({
      title: 'lugsnap',
      description:
        'Native Wayland screenshot capture and fullscreen editor with OCR text selection, annotations, and configurable PNG export.',
      favicon: '/favicon.svg',
      customCss: ['./src/styles/custom.css'],
      social: [
        {
          icon: 'github',
          label: 'GitHub',
          href: 'https://github.com/Ramon-Ariel-ET12/lugsnap',
        },
      ],
      sidebar: [
        {
          label: 'Introduction',
          items: [{ label: 'Overview', link: '/' }],
        },
        {
          label: 'Getting Started',
          items: [
            { label: 'Overview', link: '/getting-started/' },
            { label: 'First screenshot', link: '/getting-started/first-screenshot/' },
            { label: 'Basic editing workflow', link: '/getting-started/basic-editing/' },
            { label: 'Saving and copying', link: '/getting-started/saving-copying/' },
          ],
        },
        {
          label: 'Installation',
          items: [
            { label: 'Overview', link: '/installation/' },
            { label: 'Runtime dependencies', link: '/installation/runtime-dependencies/' },
            { label: 'Arch Linux', link: '/installation/arch-linux/' },
            { label: 'Build from source', link: '/installation/building-from-source/' },
          ],
        },
        {
          label: 'Guides',
          items: [
            { label: 'Overview', link: '/guides/' },
            { label: 'Taking screenshots', link: '/guides/taking-screenshots/' },
            { label: 'Editor and navigation', link: '/guides/editor-and-navigation/' },
            { label: 'Select and rotate', link: '/guides/select-rotate/' },
            { label: 'Crop', link: '/guides/crop/' },
            { label: 'Text', link: '/guides/text/' },
            { label: 'Shapes', link: '/guides/shapes/' },
            { label: 'Blur and pixelate', link: '/guides/blur-pixelate/' },
            { label: 'OCR text selection', link: '/guides/ocr/' },
            { label: 'Copy and export', link: '/guides/copy-export/' },
            { label: 'Keyboard shortcuts', link: '/guides/keyboard-shortcuts/' },
            { label: 'Zoom and pan', link: '/guides/zoom-pan/' },
          ],
        },
        {
          label: 'Configuration',
          items: [{ label: 'Configuration reference', link: '/configuration/' }],
        },
        {
          label: 'Features',
          items: [{ label: 'Implemented features', link: '/features/' }],
        },
        {
          label: 'Releases',
          items: [
            { label: 'Releases', link: '/releases/' },
            { label: 'Changelog', link: '/releases/changelog/' },
          ],
        },
        {
          label: 'Reference',
          items: [
            { label: 'CLI reference', link: '/reference/cli/' },
            { label: 'Keyboard shortcuts', link: '/reference/keyboard-shortcuts/' },
            { label: 'Troubleshooting', link: '/reference/troubleshooting/' },
          ],
        },
      ],
    }),
    sitemap(),
  ],
});
