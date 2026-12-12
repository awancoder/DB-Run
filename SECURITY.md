# Security

## Threat model

DB Run is a **local, single-user tool**. All database servers and the MCP server listen only on
`127.0.0.1`. Other programs run by the same user on that computer are trusted, just like they are
with any file in the user's profile.

## What is protected

* **MCP server** (off by default): loopback only, a 256-bit bearer token is required, `Host` and
  `Origin` must be loopback (against DNS rebinding), and requests are limited in size and time.
  The write permission and the management permission are separate and both off by default.
  Read-only mode uses a text check **and** a read-only transaction on the server.
* **Engine downloads**: HTTPS only. The SHA-256 of every archive is pinned in the catalog and
  verified before extraction. Extraction rejects path traversal, symbolic links, Windows device
  names, and archives that exceed the size limit.
* **PostgreSQL, MariaDB, and Redis** use a random password per installation.

## Known limitations

* **Credentials are stored as plain text** in the user profile: the MCP token in `config.toml`,
  and database passwords in `.dbrun-password` inside the data folder (which is included in backup
  files). Protect your Windows profile and treat backups as secrets.
* **MongoDB, Qdrant, and Elasticsearch run without authentication** (on `127.0.0.1` only;
  Elasticsearch has its security features turned off in its config file). Qdrant supports
  `service.api_key` in its config file; DB Run uses it when set.
* **The MariaDB password is visible on the command line for a few seconds** during first-time
  initialization, because `mariadb-install-db.exe` offers no other way to receive it. Only
  processes of the same user can see it, and those can also read `.dbrun-password`.
* **Several newer engines run without authentication** (ClickHouse, Dolt, H2, HSQLDB,
  NATS, rqlite, VictoriaMetrics, and InfluxDB until you finish its setup). They only
  listen on `127.0.0.1`. The ones that have a secret (SurrealDB, DragonflyDB, Typesense, Meilisearch, Weaviate) receive
  it through environment variables, not the command line; Neo4j's initial password is on the
  command line of its one-time setup step. Weaviate cannot bind its gRPC (50051) and cluster
  ports (7946/7947/8300/8301) to `127.0.0.1` only, so it requires a random API key (REST and
  gRPC) instead of anonymous access; port 7947 (cluster data) stays open on all interfaces. The secret is stored in `.dbrun-password` like the others.
* **Browsers can reach local HTTP databases.** Any web page you open can send requests to
  `127.0.0.1`. VictoriaMetrics runs with CORS disabled, Meilisearch and Weaviate require a key, and
  the keyless engines (ClickHouse, rqlite, InfluxDB before setup, Elasticsearch, Qdrant) rely on
  browsers blocking cross-origin reads; simple cross-origin writes may still get through.
* Telemetry is turned off where the engine offers a switch (Dolt, Dragonfly, ClickHouse crash
  reports, InfluxDB, Meilisearch, Weaviate).
* **The MySQL password is written to a temporary file for a few seconds** during first-time
  initialization (`--init-file`, so it is not on the command line). The file is created in the
  user's temporary folder (private to the user on a default setup) and deleted afterwards.
* PostgreSQL runs with the `postgres` user (a superuser) so DB Run can manage databases. The MCP
  read-only deny list blocks common administration functions, but the layer to rely on is the
  server-side read-only transaction.
* The "Allow management" permission gives an AI agent full control over the engines (including
  writing server config files). Enable it only for agents you trust.
* Official release binaries are signed only when the release notes say so; otherwise Windows
  SmartScreen will warn. Compare the SHA-256 on the release page before running.
* Redis is installed from the community `redis-windows` build, not from Redis Ltd (there is no
  official Windows build).

## Reporting a vulnerability

Send reports privately through *GitHub Security Advisories* on this repository (the **Security**
tab, then **Report a vulnerability**), not through public issues. Include the DB Run version,
steps to reproduce, and the impact.
