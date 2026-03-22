# locked-in web (tester)

Minimal Next.js (App Router) app to:
- verify Clerk sign-in works
- proxy authenticated requests to the Rust backend (`/report/log`, job status, `/logs/me`)

## Setup

1) Install deps:

```bash
cd apps/web
npm install
```

2) Create `/Users/ahmetemregucer/Documents/locked-in/apps/web/.env.local` (do not commit) based on `.env.local.example`:
- `NEXT_PUBLIC_CLERK_PUBLISHABLE_KEY=...`
- `CLERK_SECRET_KEY=...`
- `BACKEND_BASE_URL=http://localhost:8080`

3) Start Next dev server:

```bash
cd apps/web
npm run dev
```

## Clerk wiring checklist (App Router)

- Middleware uses `clerkMiddleware()` in `src/proxy.ts`
- Next uses `src/middleware.ts` to load the proxy
- App wrapped in `<ClerkProvider>` in `src/app/layout.tsx`

