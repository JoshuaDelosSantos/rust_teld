# `_rust_teld` — System Telemetry Daemon

## What this is for

`_rust_teld` is a small Linux service for reading basic, whole-system telemetry. It currently provides:

- CPU usage
- Memory usage

Other local programs can ask for these metrics through a Unix socket. The daemon runs in the background and starts automatically with the system once enabled.

## Where it lives in the system

After setup, the files are installed in these locations:

| What | Location |
| --- | --- |
| Daemon program | `/usr/local/bin/_rust_teld` |
| systemd service definition | `/etc/systemd/system/_rust_teld.service` |
| Runtime socket | `/run/telemetry/telemetry.sock` |

The socket is temporary runtime data; systemd recreates its `/run/telemetry` directory when the service starts. The service runs as the dedicated `telemetry` user and group, not as root.

## How to download

Install Git and a current stable Rust toolchain with Cargo on the Linux machine, then clone the repository:

```sh
git clone https://github.com/JoshuaDelosSantos/rust_teld.git
cd rust_teld
```

Build the binaries in your os
```sh
cargo build --release
```

## How to setup

Create the service account and group once. Skip this step if they already exist:

```sh
sudo groupadd --system telemetry
sudo useradd --system --no-create-home --shell /usr/sbin/nologin --gid telemetry telemetry
```

Build and install the daemon and its systemd service:

```sh
cargo build --release
sudo install -o root -g root -m 0755 target/release/_rust_teld /usr/local/bin/_rust_teld
sudo install -o root -g root -m 0644 _rust_teld.service /etc/systemd/system/_rust_teld.service
sudo systemctl daemon-reload
sudo systemctl enable --now _rust_teld.service
```

Check that it is running:

```sh
sudo systemctl status _rust_teld.service --no-pager
```

For example, query memory over the socket:

```sh
printf '{"query":"memory"}\n' | sudo -u telemetry nc -U /run/telemetry/telemetry.sock
```

The response is JSON. Change `"memory"` to `"cpu"` to request CPU usage. If the `nc` command is not installed, add it with `sudo apt install netcat-openbsd`.
