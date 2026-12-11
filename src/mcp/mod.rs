//! Server MCP (Model Context Protocol) bawaan DB Run.
//!
//! Agen AI seperti Claude Code, Cursor, atau VS Code menyambung lewat HTTP ke `127.0.0.1` dan
//! memakai klien data bawaan (jelajah objek, baca baris, konsol) pada database yang berjalan di
//! DB Run. Mati secara bawaan, wajib token, dan hanya baca sampai pengguna mengizinkan tulis.

mod admin;
pub mod guide;
mod http;
mod ops;
mod protocol;
mod shared;
mod tools;

pub use http::{ENDPOINT, McpServer};
