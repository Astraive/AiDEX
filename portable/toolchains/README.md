# Portable toolchains

Lock files for third-party programs that a bundle can carry. The programs themselves are never committed: the packager downloads them into a cache and accepts only the exact files named here.

## Oh My Pi (`omp.lock.json`)

`omp.lock.json` pins one Oh My Pi release: a standalone executable per platform and the license texts that must travel with it, each by URL, size, and SHA-256.

```sh
cargo run --locked -p aidex-packager -- fetch-runtime --target linux-x64
cargo run --locked -p aidex-packager -- build --target linux-x64 --omp
```

`fetch-runtime` is the only step that needs the network. `build --omp` reads the cache (default `target/runtime-cache/`), checks every file against the lock again, and stops before compiling or writing anything when one is missing or different.

| Field | Meaning |
| --- | --- |
| `schema_version` | `1`. Unknown fields are refused. |
| `component`, `version` | `omp` and the release version. It must equal the `@oh-my-pi/pi-coding-agent` version in the root `package.json`; a test compares them. |
| `assets[]` | One executable per `platform` with `file`, `url` (https only), `size`, and `sha256`. |
| `licenses[]` | One text per `component` with its `version`, `spdx` expression (`NOASSERTION` when the text lists many licenses), `source`, `purl`, and the same four file fields. |

The lock is compiled into the packager, so no option can point a build at other digests. The release publishes its own `SHA256SUMS.txt`, but that file can be replaced together with the files it describes, so it is not consulted. All nine files were downloaded and hashed when the lock was written.

### Choices

- **The glibc build on Linux.** `omp-linux-x64` needs only glibc 2.17 or later. The musl build is not static: it needs a musl loader and `libstdc++` from the host. AiDEX's own binaries stay static musl.
- **`windows-arm64` is locked but not packaged.** AiDEX has no bundle target of that name yet, so only `fetch-runtime` accepts it.
- **At most 256 MiB per file.** `omp-linux-x64` 18.8.7 is 246.1 MiB. A lock with a larger file is refused, because the size decides how much every drive and every update has to carry (see [size and update cost](../packaging/README.md#size-and-update-cost)). Oh My Pi 19.8.9, at 387,324,432 bytes for Linux x64, does not fit.
- **Three license texts.** Oh My Pi's own `LICENSE`, its `THIRD-PARTY-NOTICES.txt`, and the license of Bun 1.4.2, which is linked into the executable but missing from those notices.

### Move to another release

1. Download each asset and text, and compute its size and SHA-256 yourself.
2. Update `omp.lock.json`, and the npm version in `package.json` together with `bun.lock`.
3. Check which Bun the executables contain (`strings omp-linux-x64 | grep '^Bun v'`) and update that license entry.
4. Run `cargo test -p aidex-packager`, then `fetch-runtime --all` to prove that every file matches.
