use clap::Parser;

#[derive(Debug, Parser)]
#[command(name = "genut", version, about = "Lokales Offline-Lernwerkzeug")]
struct Cli {
    #[arg(long, default_value = "127.0.0.1")]
    host: String,

    #[arg(long, default_value_t = 8000)]
    port: u16,
}

fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let cli = Cli::parse();
    tracing::info!("genut hört auf {}:{}", cli.host, cli.port);
    Ok(())
}
