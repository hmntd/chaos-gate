use clap::Parser;

use chaos_gate::app::build_router;
use chaos_gate::ci_scan::{parse_duration, run_ci_scan};
use chaos_gate::cli::{Cli, Commands, DemoAction, load_initial_config, send_demo_command};
use chaos_gate::slo::spawn_slo_ticker;
use chaos_gate::state::AppState;
use chaos_gate::storage::Storage;

#[tokio::main]
async fn main() {
    let cli = Cli::parse();

    if let Some(Commands::Demo { action }) = cli.command {
        let res = match action {
            DemoAction::Start { url, token } => send_demo_command(&url, "start", token).await,
            DemoAction::Stop { url, token } => send_demo_command(&url, "stop", token).await,
        };
        if let Err(err) = res {
            eprintln!("{err}");
            std::process::exit(1);
        }
        return;
    }

    let scan_duration = cli.ci_scan.as_deref().map(|raw| match parse_duration(raw) {
        Ok(d) => d,
        Err(err) => {
            eprintln!("invalid --ci-scan value: {err}");
            std::process::exit(2);
        }
    });

    let db_path = cli.resolve_db_path();
    let admin_token = cli.resolve_admin_token();
    let storage = Storage::open(&db_path)
        .await
        .expect("failed to open sqlite database");

    let (initial_config, initial_slo) =
        match load_initial_config(cli.config.as_deref(), cli.demo, &storage).await {
            Ok(pair) => pair,
            Err(err) => {
                eprintln!("{err}");
                std::process::exit(1);
            }
        };

    let state = AppState::with_storage(cli.upstream.clone(), initial_config, initial_slo, storage)
        .with_admin_token(admin_token);
    let slo_handle = spawn_slo_ticker(state.clone());

    let listener = tokio::net::TcpListener::bind(cli.listen)
        .await
        .expect("failed to bind listen address");
    let local_addr = listener.local_addr().expect("failed to read local addr");
    let _ = state.listen_addr.set(local_addr);

    if cli.demo {
        state.demo.start(&state, local_addr, true).await;
        println!(
            "chaos-gate [DEMO MODE] listening on http://{} -> mock upstream {} (db: {})",
            local_addr,
            state.current_upstream(),
            db_path
        );
        println!("Open dashboard at http://{}/_chaos", local_addr);
    } else {
        println!(
            "chaos-gate listening on {} -> upstream {} (db: {})",
            local_addr,
            state.current_upstream(),
            db_path
        );
    }
    if state.admin_token.is_some() {
        println!("Admin token auth enabled for /_chaos/api/*");
    }

    let app = build_router(state.clone());

    if let Some(duration) = scan_duration {
        println!(
            "Running headless --ci-scan for {:.1}s...",
            duration.as_secs_f64()
        );
        let server_handle = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let report = run_ci_scan(state.clone(), duration).await;
        state.demo.stop(&state).await;
        slo_handle.abort();
        server_handle.abort();

        if let Err(err) = report.write_files(Some(&cli.report_json), Some(&cli.report_md)) {
            eprintln!("{err}");
            std::process::exit(2);
        }

        println!("{}", report.to_markdown());
        println!(
            "Reports written to {} and {}",
            cli.report_json.display(),
            cli.report_md.display()
        );

        if !report.passed {
            eprintln!(
                "CI scan FAILED: {} SLO trip(s) recorded.",
                report.trips.len()
            );
            std::process::exit(1);
        }
        return;
    }

    axum::serve(listener, app)
        .await
        .expect("server exited with error");
}
