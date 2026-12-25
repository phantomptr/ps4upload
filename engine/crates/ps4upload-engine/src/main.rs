use ps4upload_engine::{net, port_from_env, run_mcp_bridge, send_payload_cli, AppState, USAGE};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("send-payload") => std::process::exit(send_payload_cli(&args[1..])),
        // Bridges an MCP client's stdio to the running engine, and runs no engine of its own.
        Some("mcp") => std::process::exit(run_mcp_bridge(args[1..].to_vec())),
        Some("--healthcheck") => {
            let (cfg, _) = net::NetConfig::from_env();
            std::process::exit(net::healthcheck(port_from_env(), &cfg.base))
        }
        Some("-h" | "--help" | "help") => println!("{USAGE}"),
        Some(other) => {
            eprintln!("unknown command {other}\n{USAGE}");
            std::process::exit(2);
        }
        None => std::process::exit(serve()),
    }
}

fn serve() -> i32 {
    ps4upload_engine::crash_reports::install();
    ps4upload_engine::logs::record_panics();
    let rt = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("runtime: {e}");
            return 1;
        }
    };
    // Started by the app with PS4UPLOAD_PARENT_WATCH=1: exit when the app closes our input, so a
    // crashed app never leaves an engine behind holding the port.
    if std::env::var("PS4UPLOAD_PARENT_WATCH").as_deref() == Ok("1") {
        let handle = rt.handle().clone();
        std::thread::spawn(move || {
            let mut sink = [0u8; 256];
            let mut stdin = std::io::stdin();
            while matches!(std::io::Read::read(&mut stdin, &mut sink), Ok(n) if n > 0) {}
            // Whatever goes wrong from here, the engine ends: the app that could stop it is gone.
            std::thread::spawn(|| {
                std::thread::sleep(std::time::Duration::from_secs(10));
                std::process::exit(0);
            });
            // Not eprintln!, which panics when the app that read it is gone.
            let _ = std::io::Write::write_all(
                &mut std::io::stderr(),
                b"[ps4upload-engine] the app closed our input: exiting\n",
            );
            // Closing the app with a room open: its port on the router is closed first (the app
            // waits two seconds for this exit; what does not make it is closed at the next start).
            handle.block_on(ps4upload_engine::stopping());
            std::process::exit(0);
        });
    }
    rt.block_on(async {
        // Every interface unless PS4UPLOAD_BIND says otherwise; net::guard keeps the API to this
        // computer (it has no password).
        let addr = match net::bind_addr(
            std::env::var(net::BIND_ENV).ok().as_deref(),
            port_from_env(),
        ) {
            Ok(a) => a,
            Err(e) => {
                eprintln!("[ps4upload-engine] {e}");
                return 2;
            }
        };
        let (mut cfg, mut warnings) = net::NetConfig::from_env();
        match ps4upload_engine::webui::WebUi::from_env() {
            Ok(ui) => cfg.webui = ui.map(std::sync::Arc::new),
            Err(w) => warnings.push(w),
        }
        for w in &warnings {
            eprintln!("[ps4upload-engine] WARNING: {w}");
        }
        if !cfg.allow.is_empty() {
            eprintln!(
                "[ps4upload-engine] WARNING: {} lets {} use this engine, which has no password \
                 (it can install, delete and read files on your PS4). Only on a network you trust; \
                 never open it to the internet.",
                net::ALLOW_IP_ENV,
                cfg.allow
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        } else if !addr.ip().is_loopback() {
            eprintln!(
                "[ps4upload-engine] on the network, other devices reach only the pages for friends, \
                 phones and PS4Upload Play; {} lets one use the engine.",
                net::ALLOW_IP_ENV
            );
        }
        let listener = match net::listen(addr).await {
            Ok(l) => l,
            Err(e) => {
                eprintln!("[ps4upload-engine] cannot listen on {addr}: {e}");
                return 1;
            }
        };
        eprintln!(
            "[ps4upload-engine] {} listening on http://{addr}{}",
            ps4upload_engine::VERSION,
            cfg.base
        );
        let state = AppState::from_env();
        tokio::select! {
            r = ps4upload_engine::serve_with(listener, state, cfg) => match r {
                Ok(()) => 0,
                Err(e) => {
                    eprintln!("[ps4upload-engine] server stopped: {e}");
                    1
                }
            },
            // (The ports open on the router are closed before the engine goes: the server's own
            // last lines never ran here, so a room open at Ctrl-C or `docker stop` left its port
            // on the router.)
            _ = tokio::signal::ctrl_c() => {
                ps4upload_engine::stopping().await;
                0
            }
            _ = terminated() => {
                ps4upload_engine::stopping().await;
                0
            }
        }
    })
}

/// SIGTERM (`docker stop`): a process with no handler that runs as a container's first process
/// ignores it, and is killed only after Docker's wait.
async fn terminated() {
    #[cfg(unix)]
    if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
        s.recv().await;
        return;
    }
    std::future::pending::<()>().await
}
