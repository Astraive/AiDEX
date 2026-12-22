# `daemon.*`

The daemon process itself.

Transport, error codes and the other domains are in [README.md](README.md).

| Method | Params | Result |
| --- | --- | --- |
| `daemon.status` | none | `{state: "ready"\|"stopping", pid, contract_version, version, drive_root, uptime_ms}` |
| `daemon.ping` | none | `{pong: true}` |
| `daemon.stop` | none | `{state: "stopping"}`; then every connection is closed and the endpoint removed |
