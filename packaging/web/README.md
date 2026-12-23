# Hosting BoxCraft Web

`boxcraft-web` is a static WebAssembly browser client that connects only to a remote
`boxcraft-server web` instance. Browsers cannot run local hypervisors or access host disks.

## Option 1: Same-origin via `boxcraft-server web` (recommended)

Unzip `boxcraft-web-<version>.zip` on your virtualization host and pass `--static-dir` (keeping
`--token-file` outside `--static-dir`):

```sh
mkdir -p ~/.config
boxcraft-server web \
  --listen 127.0.0.1:8698 \
  --token-file ~/.config/boxcraft-web.token \
  --static-dir ./boxcraft-web-<version> \
  --allow-power
```

- **Local loopback (`http://127.0.0.1:8698/`):** Serving static files directly on loopback keeps the
  UI and `/api/v1/rpc` on the same origin without CORS configuration.
- **Behind a TLS reverse proxy (Caddy, nginx, Tailscale Serve) at `https://vm-host.example.com`:**
  Keep `--listen 127.0.0.1:8698`, configure the proxy to rewrite the upstream `Host` header to
  `127.0.0.1:8698`, and pass `--allow-origin https://vm-host.example.com` so the browser's `Origin`
  header is accepted on `/api/v1/rpc`.

## Option 2: Static CDN / separate web host

Upload the contents of `boxcraft-web-<version>/` to any HTTPS static host (Cloudflare Pages,
Netlify, nginx, Apache) and start `boxcraft-server web` with an explicit `--allow-origin` matching
your site's origin:

```sh
mkdir -p ~/.config
boxcraft-server web \
  --listen 127.0.0.1:8698 \
  --token-file ~/.config/boxcraft-web.token \
  --allow-origin https://boxcraft.example.com
```

Enter your server's `https://` URL and bearer token directly in the BoxCraft Web form.

## Security notes

- The bearer token is never printed on stdout, never passed on the command line, never stored in
  browser `localStorage`, and cleared from memory on Disconnect.
- `boxcraft-web` requires `https://` for any non-loopback server URL; plain `http://` is permitted
  only for loopback (`127.0.0.1`, `::1`, `localhost`).
- `boxcraft-server web` refuses to place `--token-file` inside `--static-dir`, and enforces private
  (`0600`) file permissions on Unix. On Windows, place `--token-file` inside an ACL-restricted,
  user-private directory.
- `boxcraft-server web` refuses non-loopback `--listen` addresses unless `--allow-remote-bind` is
  passed explicitly; always terminate TLS in front of any non-loopback listener.
- Power operations (`start`, `pause`, `resume`, `shutdown`) are disabled unless `--allow-power` is
  passed.
