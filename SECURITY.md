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
* **MongoDB and Qdrant run without authentication** (on `127.0.0.1` only). Qdrant supports
  `service.api_key` in its config file; DB Run uses it when set.
* **The MariaDB password is visible on the command line for a few seconds** during first-time
  initialization, because `mariadb-install-db.exe` offers no other way to receive it. Only
  processes of the same user can see it, and those can also read `.dbrun-password`.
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
