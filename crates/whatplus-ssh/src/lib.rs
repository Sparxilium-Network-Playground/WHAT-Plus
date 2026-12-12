//! SSH 共用程式碼。
//!
//! - [`keys`]：公鑰／私鑰的掃描、解析、指紋與產生（只支援 Ed25519）。
//! - [`allow`]：IP 白名單（CIDR）。
//! - [`client`]：來源端與管理客戶端連到伺服器的用戶端（host key TOFU）。
//! - [`ws`]：SSH over WebSocket（給經由反向代理／Cloudflare Tunnel 的來源端）。

pub mod allow;
pub mod client;
pub mod keys;
pub mod ws;

pub use russh::keys::{PrivateKey, PublicKey};
