# Ferron documentation site

This directory contains Ferron's documentation website, built with React,
TypeScript, and Vite. Its pages and navigation are under `src/`; the site
currently includes an introduction and an architecture reference.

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
  headings, sections, notes, and feature grids.
- Remove obsolete template instructions rather than carrying them into new docs.
