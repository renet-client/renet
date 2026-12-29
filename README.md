# ReNet: DDRaceNetwork client in Rust

A 1:1 Rust rewrite of the [DDRaceNetwork](https://github.com/ddnet/ddnet) client, initially ported with Claude Opus 5.5 and manually refined (the build system, Android port, and the differences listed in [docs/diff.md](docs/diff.md) were implemented by hand).

> **Intended audience:** ReNet is **not** meant for end-user gameplay directly. It is a developer-oriented base for building custom DDNet-compatible clients in Rust that developers can distribute to players.

## Upstream Tracking

This repository follows the `master` branch of [ddnet/ddnet](https://github.com/ddnet/ddnet) 1-to-1.

- **Latest implemented commit:** `81a2cb13` (*Also register list chat command as console command*, Dec 18, 2026)

## Documentation

- [docs/build.md](docs/build.md) — Prerequisites, host/Android dev builds (`scripts/dev.py`), release packaging (`scripts/release.py`), signing, and environment variables.
- [docs/map.md](docs/map.md) — Repository layout, Cargo crate roles, and dependency overview.
- [docs/resources.md](docs/resources.md) — Inventory of upstream files fetched into `build/ddnet-resources/` versus repository-owned assets, shaders, Kotlin/Java Android sources, and YAML translations.
- [docs/diff.md](docs/diff.md) — Intentional user-facing differences from the official DDNet client.

## Issues & Pull Requests

- **Issues:** Open an issue here only for bugs caused by ReNet's own implementation. Check whether the bug also exists in upstream DDNet first, if it does, report it to [ddnet/ddnet](https://github.com/ddnet/ddnet/issues) instead.
- **Pull requests:** Open PRs for bug fixes, or for useful, self-contained features that you already submitted to upstream DDNet and had rejected (avoid broad or global changes that diverge from 1:1 parity).

## Community

- **Discord:** [Join the ReNet Discord server](https://discord.gg/NcYVANTs8P)

## License

- **ReNet:** [MIT License](LICENSE) (`Copyright (c) 2026 shareui`).
- **DDRaceNetwork / DDRace / Teeworlds:** zlib license (upstream code and embedded server — see [LICENSE](LICENSE)).
- **Game assets:** Upstream `data/` content (excluding fonts, skins, languages, and external assets with their own licenses, such as SIL OFL 1.1 for bundled fonts) is licensed under [CC BY-SA 3.0](https://creativecommons.org/licenses/by-sa/3.0/): see [LICENSE](LICENSE) for full notices.
