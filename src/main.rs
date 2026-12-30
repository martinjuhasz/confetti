use anyhow::{Context, Result};
use confetti::{AppState, app, config::Config, db, i18n};

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_env("CONFETTI_LOG")
                .unwrap_or_else(|_| "info".into()),
        )
        .init();

    // "confetti healthcheck" asks the running service; for the HEALTHCHECK of the image, which has no shell.
    if std::env::args().nth(1).as_deref() == Some("healthcheck") {
        return healthcheck().await;
    }

    let config = Config::from_env()?;
    if let Ok(code) = std::env::var("CONFETTI_LANG")
        && !code.trim().is_empty()
    {
        let lang = i18n::Lang::parse(&code)
            .with_context(|| format!("CONFETTI_LANG must be en or de, not {code}"))?;
        i18n::set(lang);
    }
    tracing::info!(listen = %config.listen, public_url = %config.public_url, issuer = %config.oidc.issuer, "conf:etti is starting");
    match &config.oidc.group {
        Some(group) => tracing::info!(group, "sign-in is limited to one group"),
        None => tracing::warn!(
            "CONFETTI_OIDC_GROUP is not set: every account of the provider may sign in"
        ),
    }
    let pool = db::open(&config.data_dir).await?;
    config.master_key.verify(&pool).await?;
    let listen = config.listen;
    let state = AppState::new(config, pool)?;

    let listener = tokio::net::TcpListener::bind(listen)
        .await
        .with_context(|| format!("cannot bind {listen}"))?;
    axum::serve(listener, app(state))
        .with_graceful_shutdown(shutdown())
        .await?;
    Ok(())
}

async fn healthcheck() -> Result<()> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listen = std::env::var("CONFETTI_LISTEN").unwrap_or_else(|_| "0.0.0.0:8080".into());
    let port = listen.rsplit(':').next().unwrap_or("8080");
    let mut stream = tokio::net::TcpStream::connect(format!("127.0.0.1:{port}")).await?;
    stream
        .write_all(b"GET /healthz HTTP/1.0\r\nHost: localhost\r\n\r\n")
        .await?;
    let mut response = String::new();
    stream.read_to_string(&mut response).await?;
    anyhow::ensure!(
        response.starts_with("HTTP/1.0 200") || response.starts_with("HTTP/1.1 200"),
        "not healthy"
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
    tracing::info!("conf:etti is shutting down");
}
