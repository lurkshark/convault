FROM rust:1.98.0-bookworm@sha256:82150a52ec202c1b14d7817e14516c392bb7f5cfebd88f1ed531cb37ebd39922
RUN apt-get update && apt-get install -y --no-install-recommends python3-venv && rm -rf /var/lib/apt/lists/*
RUN python3 -m venv /opt/m4-tools && /opt/m4-tools/bin/pip install --no-cache-dir uv==0.13.13
ENV PATH=/opt/m4-tools/bin:/usr/local/cargo/bin:/usr/local/bin:/usr/bin:/bin
WORKDIR /src
