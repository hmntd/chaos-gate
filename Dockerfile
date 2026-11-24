# Stage 1: Build Vue 3 + TypeScript UI
FROM node:22-alpine AS ui-builder
WORKDIR /app/ui
COPY ui/package*.json ./
RUN npm ci
COPY ui/ ./
RUN npm run build

# Stage 2: Build Rust binary with embedded UI
FROM rust:bookworm AS rust-builder
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY src ./src
COPY --from=ui-builder /app/ui/dist ./ui/dist
RUN cargo build --release

# Stage 3: Minimal runtime image
FROM debian:bookworm-slim
WORKDIR /app
COPY --from=rust-builder /app/target/release/chaos-gate /usr/local/bin/chaos-gate
EXPOSE 3000
ENTRYPOINT ["chaos-gate"]
CMD ["--upstream", "http://upstream:80", "--listen", "0.0.0.0:3000"]
