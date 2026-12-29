use anyhow::{Context, Result};
use mopo::{AppState, app, config::Config, db};

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_env("MOPO_LOG")
                .unwrap_or_else(|_| "info".into()),
        )
        .init();

    // "mopo healthcheck" fragt den laufenden Dienst ab; für den HEALTHCHECK im Image, das keine Shell hat.
    if std::env::args().nth(1).as_deref() == Some("healthcheck") {
        return healthcheck().await;
    }

    let config = Config::from_env()?;
    tracing::info!(listen = %config.listen, public_url = %config.public_url, issuer = %config.oidc.issuer, "Mopo startet");
    let pool = db::open(&config.data_dir).await?;
    config.master_key.verify(&pool).await?;
    let listen = config.listen;
    let state = AppState::new(config, pool)?;

    let listener = tokio::net::TcpListener::bind(listen)
        .await
        .with_context(|| format!("{listen} belegen"))?;
    axum::serve(listener, app(state))
        .with_graceful_shutdown(shutdown())
        .await?;
    Ok(())
}

async fn healthcheck() -> Result<()> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listen = std::env::var("MOPO_LISTEN").unwrap_or_else(|_| "0.0.0.0:8080".into());
    let port = listen.rsplit(':').next().unwrap_or("8080");
    let mut stream = tokio::net::TcpStream::connect(format!("127.0.0.1:{port}")).await?;
    stream
        .write_all(b"GET /healthz HTTP/1.0\r\nHost: localhost\r\n\r\n")
        .await?;
    let mut response = String::new();
    stream.read_to_string(&mut response).await?;
    anyhow::ensure!(
        response.starts_with("HTTP/1.0 200") || response.starts_with("HTTP/1.1 200"),
        "nicht gesund"
    );
    Ok(())
}

async fn shutdown() {
    let ctrl_c = async { tokio::signal::ctrl_c().await.ok() };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut s) => s.recv().await,
            Err(_) => std::future::pending().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<Option<()>>();
    tokio::select! { _ = ctrl_c => {}, _ = terminate => {} }
    tracing::info!("Mopo beendet sich");
}
