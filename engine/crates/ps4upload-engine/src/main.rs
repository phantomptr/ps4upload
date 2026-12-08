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
    // Started by the app with PS4UPLOAD_PARENT_WATCH=1: exit when the app closes our input, so a
    // crashed app never leaves an engine behind holding the port.
    if std::env::var("PS4UPLOAD_PARENT_WATCH").as_deref() == Ok("1") {
        std::thread::spawn(|| {
            let mut sink = [0u8; 256];
            let mut stdin = std::io::stdin();
            while matches!(std::io::Read::read(&mut stdin, &mut sink), Ok(n) if n > 0) {}
            eprintln!("[ps4upload-engine] the app closed our input: exiting");
            std::process::exit(0);
        });
    }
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
