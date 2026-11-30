# `_rust_teld` — System Telemetry Daemon

## What this is for

`_rust_teld` is a small Linux service for reading basic, whole-system telemetry. It currently provides:

- CPU time counters (cumulative, so usage is worked out from the difference between two readings)
- Memory usage

Other local programs can ask for these through a Unix socket with a single `snapshot` query. The daemon runs in the background and starts automatically with the system once enabled.

## Where it lives in the system

After setup, the files are installed in these locations:

| What | Location |
| --- | --- |
| Daemon program | `/usr/local/bin/_rust_teld` |
| systemd service definition | `/etc/systemd/system/_rust_teld.service` |
| Runtime socket | `/run/telemetry/telemetry.sock` |

The socket is temporary runtime data. systemd creates `/run/telemetry` when the service starts and keeps it across restarts (`RuntimeDirectoryPreserve=restart`), so clients holding a mount of the directory keep working. The service runs as the dedicated `telemetry` user and group, not as root.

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

For example, request a snapshot over the socket:

```sh
printf '{"query":"snapshot"}\n' | sudo -u telemetry nc -U /run/telemetry/telemetry.sock
```

The response is one line of JSON with cumulative CPU tick counters (`user_ticks`, `system_ticks`, `idle_ticks`) and memory usage. To get CPU usage, take two snapshots and divide each counter's difference by the total difference. If the `nc` command is not installed, add it with `sudo apt install netcat-openbsd`.

## How to update

Pulling and building do not affect the running service; only the install step replaces it. Run these from the repository directory:

```sh
git status                        # should be clean
git pull
cargo test                        # all tests should pass
cargo build --release

sudo cp -a /usr/local/bin/_rust_teld /usr/local/bin/_rust_teld.prev    # rollback copy
sudo systemctl stop _rust_teld.service
sudo install -o root -g root -m 0755 target/release/_rust_teld /usr/local/bin/_rust_teld
sudo install -o root -g root -m 0644 _rust_teld.service /etc/systemd/system/_rust_teld.service
sudo systemctl daemon-reload
sudo systemctl start _rust_teld.service
```

Then verify:

```sh
sudo systemctl status _rust_teld.service --no-pager
journalctl -u _rust_teld -n 10 --no-pager
printf '{"query":"snapshot"}\n' | sudo -u telemetry nc -U /run/telemetry/telemetry.sock
```

To confirm the runtime directory survives a restart, the marker file must still exist afterwards:

```sh
sudo -u telemetry touch /run/telemetry/marker
sudo systemctl restart _rust_teld.service
ls /run/telemetry/marker && sudo -u telemetry rm /run/telemetry/marker
```

To roll back:

```sh
sudo systemctl stop _rust_teld.service
sudo mv /usr/local/bin/_rust_teld.prev /usr/local/bin/_rust_teld
sudo systemctl start _rust_teld.service
```

The older `cpu` and `memory` queries were removed; any script still using them will receive `{"error":"invalid request"}` and must switch to `snapshot`.
