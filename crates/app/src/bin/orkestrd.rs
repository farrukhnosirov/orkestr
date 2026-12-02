//! `orkestrd` — the headless Orkestr core (§12) with every built-in module
//! crate (`orkestr_app::start`).
//!
//! ```text
//! orkestrd [--data-dir <path>] [--port <port>] [--log-json] [--background]
//! ```
//!
//! Prints the RPC URL on startup, writes `<data_dir>/core.json` for discovery
//! and shuts down gracefully on Ctrl-C, SIGTERM/SIGHUP (Unix) or console
//! close / logoff / system shutdown (Windows) — see
//! `orkestr_platform::signals`. `--background` (used by the autostart entry)
//! suppresses the console banner. Autostart registered from this process
//! starts `orkestrd --background [--data-dir <path>]`.

#![forbid(unsafe_code)]

use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{bail, Context};
use orkestr_core::{logging, restart, AutostartConfig, CoreConfig};
use orkestr_platform::Paths;

struct Args {
    data_dir: Option<PathBuf>,
    port: u16,
    log_json: bool,
    background: bool,
}

fn usage() -> &'static str {
    "orkestrd — headless Orkestr core\n\nUSAGE:\n  orkestrd [--data-dir <path>] [--port <port>] [--log-json] [--background]\n\n\
     ENV:\n  ORKESTR_HOME   data directory override\n  RUST_LOG       log filter (default: info)\n"
}

fn parse_args() -> anyhow::Result<Option<Args>> {
    let mut args = Args { data_dir: None, port: 0, log_json: false, background: false };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--data-dir" => args.data_dir = Some(it.next().context("--data-dir needs a value")?.into()),
            "--port" => args.port = it.next().context("--port needs a value")?.parse().context("invalid --port")?,
            "--log-json" => args.log_json = true,
            "--background" => args.background = true,
            "-h" | "--help" => {
                print!("{}", usage());
                return Ok(None);
            }
            "-V" | "--version" => {
                println!("orkestrd {}", orkestr_core::VERSION);
                return Ok(None);
            }
            other => bail!("unknown argument `{other}`\n\n{}", usage()),
        }
    }
    Ok(Some(args))
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let Some(args) = parse_args()? else { return Ok(()) };
    logging::init(args.log_json);
    let paths = match &args.data_dir {
        Some(dir) => Paths::from_root(dir),
        None => Paths::resolve().context("cannot resolve the data directory")?,
    };
    // Started by a restart: take over the predecessor's port and token.
    let handoff = std::env::var(restart::HANDOFF_ENV).ok().and_then(|pid| {
        // Not inherited by the processes this core starts (agents, terminals).
        std::env::remove_var(restart::HANDOFF_ENV);
        restart::take_handoff(&paths, &pid)
    });
    let mut autostart_args = vec!["--background".to_owned()];
    if let Some(dir) = &args.data_dir {
        autostart_args.push("--data-dir".into());
        autostart_args.push(dir.display().to_string());
    }
    let port = handoff.as_ref().map_or(args.port, |h| h.port);
    let config = CoreConfig {
        data_dir: args.data_dir.clone(),
        bind_addr: SocketAddr::from((Ipv4Addr::LOCALHOST, port)),
        token: handoff.as_ref().map(|h| h.token.clone()),
        autostart: AutostartConfig {
            id: "dev.orkestr.orkestrd".into(),
            args: autostart_args,
            ..AutostartConfig::default()
        },
        restart_supported: true,
        bind_retry: if handoff.is_some() { Duration::from_secs(15) } else { Duration::ZERO },
        ..CoreConfig::default()
    };
    let core = orkestr_app::start(config).await.context("failed to start orkestr core")?;
    if handoff.is_some() {
        tracing::info!(url = %core.url, "orkestrd restarted");
    }
    if !args.background {
        println!("orkestrd {} listening on {}", orkestr_core::VERSION, core.url);
        println!("discovery: {}", core.data_dir.join("core.json").display());
    }
    let stopped = core.shutdown_token();
    let restart_requested = core.restart_requested();
    let restarting = tokio::select! {
        signal = orkestr_platform::shutdown_signal() => {
            tracing::info!(%signal, "shutdown requested");
            false
        }
        () = stopped.cancelled() => false,
        () = restart_requested.cancelled() => true,
    };
    let (port, token) = (core.addr.port(), core.token.clone());
    core.shutdown().await;
    if restarting {
        restart::write_handoff(&paths, port, &token).context("cannot write the restart handoff")?;
        relaunch(args.background)?;
    }
    Ok(())
}

/// Starts this executable again with the same arguments and environment
/// (plus the handoff marker). Unix: replaces the process image. Windows: the
/// successor shares this process's console; a `--background` core (started
/// without one, e.g. by autostart) gets none, as before.
fn relaunch(background: bool) -> anyhow::Result<()> {
    use orkestr_platform::process::HideConsole;
    let exe = std::env::current_exe().context("cannot locate the orkestrd executable")?;
    // console: visible-by-design — a foreground orkestrd keeps its console window.
    let mut cmd = std::process::Command::new(exe);
    if background {
        cmd.hide_console();
    }
    cmd.args(std::env::args_os().skip(1)).env(restart::HANDOFF_ENV, std::process::id().to_string());
    tracing::info!("restarting orkestrd");
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let err = cmd.exec();
        Err(anyhow::Error::new(err).context("cannot re-execute orkestrd"))
    }
    #[cfg(not(unix))]
    {
        cmd.spawn().context("cannot start the new orkestrd process")?;
        Ok(())
    }
}
