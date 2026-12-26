# Poker Admin UI

Local React client for the Admin BFF WebSocket service.

## Run locally

1. Start the BFF from `admin-bff/` as documented in its README. Configure `ADMIN_BOT_REGISTRY` there to enable game creation.
2. From this directory, install dependencies and start Vite:

   ```sh
   npm install
   npm run dev
   ```

The UI connects to `ws://<current-hostname>:8080/ws`. When Vite is opened on a different host or port, set `VITE_ADMIN_WS` to the BFF WebSocket URL before starting the dev server, for example `VITE_ADMIN_WS=ws://127.0.0.1:8080/ws npm run dev`.

## Build

```sh
npm run build
npm run preview
```

The static build expects an Admin BFF at the same host on port 8080 unless `VITE_ADMIN_WS` is set at build time. Keep the BFF bound to localhost; this UI does not add authentication.
