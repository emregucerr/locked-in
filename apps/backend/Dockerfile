FROM rust:1.93-bookworm AS build

WORKDIR /work

# Copy the whole workspace (simple + reliable for early-stage projects).
COPY . .

RUN cargo build -p locked-in-backend --release

FROM debian:bookworm-slim AS runtime

RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/*

WORKDIR /app
COPY --from=build /work/target/release/locked-in-api /app/locked-in-api
COPY --from=build /work/target/release/locked-in-worker /app/locked-in-worker

ENV RUST_LOG=info

EXPOSE 8080

