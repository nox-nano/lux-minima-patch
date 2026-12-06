# The web build (nox and lux over Web MIDI), served by nginx. For Dokploy or
# any Docker host: build from the repository root, serve on port 80, and put
# it behind HTTPS, which browsers require for MIDI and the camera.

# 1. The engine, compiled to WebAssembly.
FROM rust:1-slim AS wasm
RUN rustup target add wasm32-unknown-unknown
WORKDIR /app
# The whole workspace has to be present for cargo to read it; only lux-web is built.
COPY Cargo.toml Cargo.lock ./
COPY crates crates
COPY src-tauri src-tauri
RUN cargo build -p lux-web --release --target wasm32-unknown-unknown --locked

# 2. The page.
FROM oven/bun:1 AS site
WORKDIR /app
COPY package.json bun.lock ./
RUN bun install --frozen-lockfile
COPY index.html tsconfig.json vite.config.ts ./
COPY src src
COPY --from=wasm /app/target/wasm32-unknown-unknown/release/lux_web.wasm src/web/lux_web.wasm
RUN bunx tsc --noEmit && bunx vite build --mode web

# 3. Static files.
FROM nginx:1-alpine
COPY deploy/nginx.conf /etc/nginx/conf.d/default.conf
COPY --from=site /app/dist-web /usr/share/nginx/html
EXPOSE 80
