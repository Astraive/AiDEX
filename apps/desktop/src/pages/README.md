# Desktop pages

Screens are implemented as feature modules under `../features/` and registered by route in `../app/registry.tsx`; routes, tabs, and screen identity live in `../lib/routes.ts`. This folder keeps the original page-boundary notes for reference.

Screens read live data from AiDEX Core (see `../features/README.md`). A feature without a backend has no screen or control until it works.
