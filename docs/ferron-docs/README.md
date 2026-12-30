# Ferron documentation site

This directory contains Ferron's documentation website, built with React,
TypeScript, and Vite. Its pages and navigation are under `src/`; the site
includes an introduction, separate guides for Ferron Desktop and Ferron OS, and an architecture reference.
The guides use the current desktop screenshots from `public/screenshots/` and
distinguish current features from planned distribution support.

## Develop

From this directory, install the dependencies and start the local development
server:

```sh
npm ci
npm run dev
```

Vite prints the local URL when the server is ready.

## Validate and preview

```sh
npm run lint
npm run build
npm run preview
```

`npm run build` runs the TypeScript project build before producing the static
site in `dist/`. `npm run preview` serves that built site locally.

## Documentation conventions

- Keep explanations aligned with the current source and supported behavior.
- Describe unfinished work as in development rather than as a stable feature.
- Update navigation in `src/config/navigation.ts` when adding a page.
- Use the shared page components in `src/components/docs/` for consistent
  headings, sections, notes, feature grids, memory cards, and screenshots.
- Keep screenshot alt text descriptive and use `ScreenshotFigure` so public
  image URLs work with the GitHub Pages base path.
- Label process-memory figures as approximate unless a repeatable measurement
  method and runtime conditions are documented.
- Remove obsolete template instructions rather than carrying them into new docs.
