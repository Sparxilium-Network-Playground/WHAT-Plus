//! 伺服器位址與 host key 驗證（TOFU）。

use anyhow::Result;
use whatplus_proto::Role;
use whatplus_ssh::client::{ConnectError, Connection};
use whatplus_ssh::keys;
use whatplus_term::Term;

use super::{Ctx, working};
use crate::config::AgentConfig;
use crate::upload;

const TITLE: &str = "Server";

pub fn address(term: &mut Term, ctx: &Ctx) -> Result<()> {
    let mut cfg = ctx.config()?;
    let help = [
        "On your network: the server's address, e.g. 192.168.1.10 (direct SSH).",
        "Over the internet: the public hostname of the server's Cloudflare Tunnel,",
        "e.g. whatplus.example.com, or a wss:// URL of another reverse proxy.",
    ];
    let Some(host) = term.prompt(TITLE, &help, "Host", &cfg.server_host)? else {
        return Ok(());
    };
    let help = [
        "Cloudflare Access service token (Zero Trust > Access > Service Auth).",
        "Leave empty for a direct connection on your network.",
    ];
    let Some(client_id) = term.prompt(TITLE, &help, "Client ID", &cfg.access_client_id)? else {
        return Ok(());
    };
    let mut secret = String::new();
    if !client_id.is_empty() {
        let keep = !cfg.access_client_secret.is_empty() && client_id == cfg.access_client_id;
        let help: &[&str] = if keep {
            &["Leave empty to keep the saved secret."]
        } else {
            &["The secret is shown only once in Cloudflare when the token is created."]
        };
        let Some(entered) = term.prompt_secret(TITLE, help, "Client Secret")? else {
            return Ok(());
        };
        secret = if entered.is_empty() && keep {
            cfg.access_client_secret.clone()
        } else {
            entered
        };
        if secret.is_empty() {
            term.message(TITLE, "The client secret is required with a client ID.")?;
            return Ok(());
        }
    }

    let mut next = AgentConfig {
        server_host: host,
        access_client_id: client_id,
        access_client_secret: secret,
        ..cfg.clone()
    };
    if next.uses_tunnel() {
        if let Err(e) = whatplus_ssh::ws::normalize_url(&next.server_host) {
            term.message(TITLE, &format!("Invalid address: {e}"))?;
            return Ok(());
        }
    } else {
        let Some(port) = term.prompt(TITLE, &[], "Port", &cfg.server_port.to_string())? else {
            return Ok(());
        };
        let Ok(port) = port.parse::<u16>() else {
            term.message(TITLE, "Port must be a number between 1 and 65535.")?;
            return Ok(());
        };
        next.server_port = port;
    }
    if next.server_host != cfg.server_host
        || next.server_port != cfg.server_port
        || next.uses_tunnel() != cfg.uses_tunnel()
    {
        // 換了伺服器就必須重新確認指紋。
        next.server_fingerprint = None;
    }
    ctx.save(&next)?;
    cfg = next;
    if cfg.server_fingerprint.is_none() && !cfg.server_host.is_empty() {
        term.message(
            TITLE,
            "Saved. Next, choose \"Verify server and test login\".",
        )?;
    }
    Ok(())
}

pub fn verify(term: &mut Term, ctx: &Ctx) -> Result<()> {
    let mut cfg = ctx.config()?;
    if cfg.server_host.is_empty() {
        term.message(TITLE, "Set the server address first.")?;
        return Ok(());
    }
    let key = upload::load_key(&cfg)?;
    let public_line = keys::to_line(key.public_key());

    working(term, TITLE, "Connecting")?;
    let mut result = ctx.rt.block_on(Connection::connect(upload::options(
        &cfg,
        key.clone(),
        cfg.server_fingerprint.clone(),
    )?));

    if let Err(ConnectError::UnknownHost { fingerprint }) = &result {
        let text = format!(
            "First connection to {}.\n\nServer fingerprint:\n  {fingerprint}\n\n\
             Compare it with the fingerprint shown in the server admin TUI main menu.\n\
             Only continue if they are identical.",
            cfg.target()
        );
        if !term.confirm(TITLE, &text)? {
            return Ok(());
        }
        cfg.server_fingerprint = Some(fingerprint.clone());
        ctx.save(&cfg)?;
        working(term, TITLE, "Logging in")?;
        result = ctx.rt.block_on(Connection::connect(upload::options(
            &cfg,
            key,
            cfg.server_fingerprint.clone(),
        )?));
    }

    let text = match result {
        Ok(conn) => {
            let role = conn.role;
            let name = conn.name.clone();
            ctx.rt.block_on(conn.close());
            if role == Role::Agent {
                format!("OK. Logged in as \"{name}\". Uploads start automatically.")
            } else {
                format!(
                    "This key is registered as an ADMIN key (\"{name}\").\nUse a separate key with the agent role for this machine."
                )
            }
        }
        Err(ConnectError::AuthRejected) => format!(
            "The server rejected this key.\n\nAsk the administrator to add it as an agent key (client app > Machines,\n\
             or the server admin TUI > Import keys). Public key:\n\n{public_line}\n\n\
             Admin keys cannot log in through a tunnel or reverse proxy."
        ),
        Err(ConnectError::HostKeyChanged { expected, actual }) => format!(
            "WARNING: the server fingerprint changed.\n  saved:  {expected}\n  now:    {actual}\n\n\
             If the server was reinstalled, change the server address to reset the saved\n\
             fingerprint and verify again. Otherwise someone may be intercepting the connection."
        ),
        Err(e) => format!("Connection failed: {e}"),
    };
    term.message(TITLE, &text)
}
