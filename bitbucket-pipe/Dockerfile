# Bitbucket Pipe for mcpgrader. Build from this directory:
#   docker build --build-arg MCPGRADER_VERSION=0.4.11 -t mcpgrader-pipe bitbucket-pipe
FROM node:22.24.0-bookworm-slim

ARG MCPGRADER_VERSION
ARG TARGETARCH

RUN apt-get update \
    && apt-get install -y --no-install-recommends python3 ca-certificates curl jq git \
    && rm -rf /var/lib/apt/lists/*

COPY --from=ghcr.io/astral-sh/uv:0.13.15 /uv /uvx /usr/local/bin/

# Download the release asset and its checksum, verify, install. A mismatch fails the build.
RUN set -eu; \
    [ -n "${MCPGRADER_VERSION:-}" ] || { echo "MCPGRADER_VERSION build arg is required (for example 0.4.11)" >&2; exit 1; }; \
    case "${TARGETARCH:-}" in \
      amd64) target=x86_64-unknown-linux-gnu ;; \
      arm64) target=aarch64-unknown-linux-gnu ;; \
      *) echo "unsupported TARGETARCH: ${TARGETARCH:-unset}" >&2; exit 1 ;; \
    esac; \
    asset="mcpgrader-${target}.tar.gz"; \
    base="https://github.com/mcpgrader/mcpgrader/releases/download/v${MCPGRADER_VERSION}"; \
    dl="$(mktemp -d)"; \
    cd "$dl"; \
    curl -fsSL --retry 3 --retry-all-errors --connect-timeout 20 --max-time 300 -O "$base/$asset" -O "$base/$asset.sha256"; \
    sha256sum -c "$asset.sha256"; \
    tar -xzf "$asset"; \
    install -m 0755 "mcpgrader-${target}/mcpgrader" /usr/local/bin/mcpgrader; \
    cd /; rm -rf "$dl"; \
    mcpgrader --version

LABEL org.opencontainers.image.title="mcpgrader-pipe" \
      org.opencontainers.image.description="Bitbucket Pipe that grades an MCP server A to F with mcpgrader" \
      org.opencontainers.image.source="https://github.com/mcpgrader/mcpgrader" \
      org.opencontainers.image.licenses="MIT OR Apache-2.0" \
      org.opencontainers.image.version="${MCPGRADER_VERSION}"

COPY pipe.sh /pipe.sh
RUN chmod +x /pipe.sh

ENTRYPOINT ["/pipe.sh"]
