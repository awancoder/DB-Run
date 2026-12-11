# Third-party notices

DB Run itself is licensed under the MIT license (see `LICENSE`). This release includes or uses the
following components, which remain under their own licenses.

## Included in the program

| Component | License | Notes |
| --- | --- | --- |
| Plus Jakarta Sans (`src/ui/fonts/`) | SIL Open Font License 1.1 | License text: `src/ui/fonts/OFL.txt` |
| Lucide icons | ISC | License text: `src/ui/LICENSE-LUCIDE` |
| PostgreSQL, MariaDB, MongoDB, Redis, Qdrant logos (`src/ui/brand/`) | CC0 (Simple Icons) | Names and logos are trademarks of their owners, used only to label the databases being run. See `src/ui/brand/README.md` |
| GPUI, gpui-component, gpui-kit | Apache-2.0 | https://github.com/longbridge/gpui-kit |

## Rust libraries

The full list is in `Cargo.lock`. Summary of the licenses of the locked dependencies that are
built on Windows (checked from each crate's `Cargo.toml` metadata):

* almost all are `MIT`, `Apache-2.0`, or both;
* a small number are `BSD-2-Clause`, `BSD-3-Clause`, `ISC`, `Zlib`, `0BSD`, `CC0-1.0`,
  `Unlicense`, `Unicode-3.0`, `BSL-1.0`;
* `MPL-2.0` (e.g. `option-ext`, `dwrote`): used unmodified; the source is available on crates.io
  at the version listed in `Cargo.lock`;
* no dependency carries a GPL/AGPL obligation that applies here (a few crates offer GPL/LGPL only
  as one side of an `OR`; DB Run uses the MIT/Apache option).

## Not included, downloaded at the user's request

DB Run does **not** ship database servers. When a user installs a version, the archive is
downloaded directly from its source and its SHA-256 is verified:

| Engine | Source | Engine license |
| --- | --- | --- |
| PostgreSQL | Windows: EnterpriseDB (`get.enterprisedb.com`). Linux and macOS: `github.com/theseus-rs/postgresql-binaries` (community builds of the official source) | PostgreSQL License |
| MariaDB | `archive.mariadb.org` (Windows and Linux x64 only) | GPL-2.0 |
| MongoDB | `fastdl.mongodb.org` (macOS: 7.0 and later) | SSPL-1.0 |
| Redis | `github.com/redis-windows/redis-windows` (community build, not an official Redis release; Windows only) | BSD-3-Clause (6.2 and 7.2); RSALv2/SSPLv1 (7.4); RSALv2/SSPLv1/AGPLv3 (8.0 and later) |
| Qdrant | `github.com/qdrant/qdrant` | Apache-2.0 |

Each engine's license applies to the user who installs it; read it before using the engine in a
commercial product.
