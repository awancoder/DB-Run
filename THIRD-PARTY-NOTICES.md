# Third-party notices

DB Run itself is licensed under the MIT license (see `LICENSE`). This release includes or uses the
following components, which remain under their own licenses.

## Included in the program

| Component | License | Notes |
| --- | --- | --- |
| Plus Jakarta Sans (`src/ui/fonts/`) | SIL Open Font License 1.1 | License text: `src/ui/fonts/OFL.txt` |
| Lucide icons | ISC | License text: `src/ui/LICENSE-LUCIDE` |
| PostgreSQL, MariaDB, MySQL, MongoDB, Redis, Qdrant, Elasticsearch, ClickHouse, H2, InfluxDB, Meilisearch, NATS, Neo4j, SurrealDB, VictoriaMetrics logos (`src/ui/brand/`) | CC0 (Simple Icons) | Names and logos are trademarks of their owners, used only to label the databases being run. See `src/ui/brand/README.md` |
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
| ClickHouse | `github.com/ClickHouse/ClickHouse` (Linux and macOS only) | Apache-2.0 |
| Dolt | `github.com/dolthub/dolt` | Apache-2.0 |
| DragonflyDB | `github.com/dragonflydb/dragonfly` (Linux only) | BSL-1.1 |
| H2 | `github.com/h2database/h2database` (jar; runs on the Temurin runtime below) | MPL-2.0 or EPL-1.0 |
| HSQLDB | `repo1.maven.org` (jar; runs on the Temurin runtime below) | BSD-3-Clause |
| InfluxDB OSS 2.x | `dl.influxdata.com` (Windows 2.7.11, Linux 2.10.3) | MIT |
| Meilisearch | `github.com/meilisearch/meilisearch` | MIT |
| NATS Server | `github.com/nats-io/nats-server` | Apache-2.0 |
| Neo4j Community | `dist.neo4j.org` (runs on the Temurin runtime below) | GPL-3.0 |
| rqlite | `github.com/rqlite/rqlite` (Windows and Linux only) | MIT |
| SurrealDB | `github.com/surrealdb/surrealdb` | BSL-1.1 |
| Typesense | `dl.typesense.org` (Linux and macOS only) | GPL-3.0 |
| VictoriaMetrics | `github.com/VictoriaMetrics/VictoriaMetrics` | Apache-2.0 |
| Weaviate | `github.com/weaviate/weaviate` (Linux and macOS only) | BSD-3-Clause |
| Eclipse Temurin 21 JRE (for H2, HSQLDB, Neo4j) | `github.com/adoptium/temurin21-binaries` | GPL-2.0 with Classpath Exception |
| MySQL | `cdn.mysql.com` (official MySQL Community Server; Windows and macOS Apple Silicon only) | GPL-2.0 (with the FOSS License Exception) |
| MongoDB | `fastdl.mongodb.org` (macOS: 7.0 and later) | SSPL-1.0 |
| Redis | `github.com/redis-windows/redis-windows` (community build, not an official Redis release; Windows only) | BSD-3-Clause (6.2 and 7.2); RSALv2/SSPLv1 (7.4); RSALv2/SSPLv1/AGPLv3 (8.0 and later) |
| Qdrant | `github.com/qdrant/qdrant` | Apache-2.0 |
| Elasticsearch | `artifacts.elastic.co` (official packages; macOS Intel not offered) | Elastic License 2.0, SSPL-1.0, or AGPL-3.0 (your choice) |

Each engine's license applies to the user who installs it; read it before using the engine in a
commercial product.
