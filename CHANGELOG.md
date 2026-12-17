# Changelog

All notable changes to this package are documented here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow [Semantic Versioning](https://semver.org/).

## Unreleased

## 0.4.0 — 2026-12-17

- Requires laravel-rust 0.4 (no code changes; thanks @MElkmeshi, #1). Applications on laravel-rust 0.3 stay on the previous release.
- Attributes of type `laravel::str::Ulid` are now logged in lowercase in `properties` (`attributes`, `old`), as laravel-rust 0.4 displays and serializes ULIDs in lowercase. Entries logged before keep their uppercase values; no migration is needed, since `subject_id` and `causer_id` are integer keys. If your application searches `properties` for a ULID, compare case-insensitively or lowercase the old entries.
- Dependencies updated (`cargo update`): tokio 1.54.2, indexmap 2.15.0, rand 0.10.5, rustls 0.23.49 and others.

## 0.3.0 — 2026-12-09

- Requires laravel-rust 0.3 (unified database API without sqlx; CSRF token mismatches answer `403`). The package's migrations now take `laravel::db::Transaction`, so applications on laravel-rust 0.2 stay on the previous release.

## 0.2.0 — 2026-12-04

- Requires laravel-rust 0.2. Its `laravel::db::migrations!` macro is now declared at module level (`laravel::db::migrations!(fn migrations = "...");`), so applications on laravel-rust 0.1 stay on the previous release.

## 0.1.0 — 2026-12-02

First release.
