use ps4upload_engine::{port_from_env, send_payload_cli, AppState, USAGE};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("send-payload") => std::process::exit(send_payload_cli(&args[1..])),
        Some("-h" | "--help" | "help") => println!("{USAGE}"),
        Some(other) => {
            eprintln!("unknown command {other}\n{USAGE}");
            std::process::exit(2);
        }
        None => std::process::exit(serve()),
    }
}

fn serve() -> i32 {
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
    rt.block_on(async {
        // Loopback only: the API has no authentication.
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port_from_env()));
        let listener = match tokio::net::TcpListener::bind(addr).await {
            Ok(l) => l,
            Err(e) => {
                eprintln!("[ps4upload-engine] cannot listen on {addr}: {e}");
                return 1;
            }
        };
        eprintln!(
            "[ps4upload-engine] {} listening on http://{addr}",
            ps4upload_engine::VERSION
        );
        let state = AppState::from_env();
        tokio::select! {
            r = ps4upload_engine::serve(listener, state) => match r {
                Ok(()) => 0,
                Err(e) => {
                    eprintln!("[ps4upload-engine] server stopped: {e}");
                    1
                }
            },
            _ = tokio::signal::ctrl_c() => 0,
        }
    })
}
