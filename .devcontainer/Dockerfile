FROM mcr.microsoft.com/devcontainers/rust:1-trixie

USER root
RUN apt-get update \
    && apt-get install -y --no-install-recommends python3 python3-venv \
    && rm -rf /var/lib/apt/lists/*

USER vscode
