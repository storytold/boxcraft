# Hosting BoxCraft Web

`boxcraft-web` is a static WebAssembly browser client that connects only to a remote
`boxcraft-server web` instance. Browsers cannot run local hypervisors or access host disks.

## Option 1: Same-origin via `boxcraft-server web` (recommended)

Unzip `boxcraft-web-<version>.zip` on your virtualization host and pass `--static-dir`:

```sh
boxcraft-server web \
  --listen 127.0.0.1:8698 \
  --token-file ~/.config/boxcraft-web.token \
  --static-dir ./boxcraft-web-<version> \
  --allow-power
```

Open `http://127.0.0.1:8698/` (or put a TLS reverse proxy such as Caddy, nginx, or Tailscale Serve
in front of it). Serving the static files from `boxcraft-server` keeps the UI and `/api/v1/rpc` on
the same origin, so no CORS configuration is required.

## Option 2: Static CDN / separate web host

Upload the contents of `boxcraft-web-<version>/` to any static host (Cloudflare Pages, Netlify,
nginx, Apache) and start `boxcraft-server web` with an explicit `--allow-origin` matching your
site's origin:

```sh
boxcraft-server web \
  --listen 127.0.0.1:8698 \
  --token-file ~/.config/boxcraft-web.token \
  --allow-origin https://boxcraft.example.com
```

You can also prefill the server address via query parameter:
`https://boxcraft.example.com/?server=https%3A%2F%2Fvm-host.example.com`

## Security notes

- The bearer token is never printed on stdout, never passed on the command line, and never stored
  in browser `localStorage`.
- `boxcraft-server web` refuses non-loopback `--listen` addresses unless `--allow-remote-bind` is
  passed explicitly; always terminate TLS in front of any non-loopback listener.
- Power operations (`start`, `pause`, `resume`, `shutdown`) are disabled unless `--allow-power` is
  passed.
