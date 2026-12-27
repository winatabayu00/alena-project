//! `alenad`: one per user. Owns the database, policy and event log.

use alena_application::App;
use std::sync::Arc;
use std::time::Duration;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .init();
    let dir = alena_ipc::data_dir();
    std::fs::create_dir_all(&dir)?;
    // Held for the whole process lifetime: a second daemon exits here.
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("alenad.lock"))?;
    if lock.try_lock().is_err() {
        tracing::info!("another alenad already owns this data directory");
        return Ok(());
    }
    let app = Arc::new(App::open(dir).await?);
    app.recover().await?;
    let background = app.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(3600));
        loop {
            tick.tick().await;
            if let Err(e) = background.maintain().await {
                tracing::warn!(error = %e, "maintenance failed");
            }
        }
    });
    app.set_factory(Arc::new(alena_runtime_extra::Adapters {
        fallback: Box::new(alena_runtime_herdr::HerdrFactory::default()),
    }));
    app.set_provider(Arc::new(alena_assistant::Models::default()));
    let mut claude = alena_assistant::ClaudeCli::default();
    let mut chat = alena_assistant::ClaudeChat::default();
    // UI tests stand in a script for Claude; a release build cannot be redirected this way.
    if cfg!(debug_assertions) {
        claude.program = std::env::var_os("ALENA_CLAUDE_PATH").map(Into::into);
        chat.program = claude.program.clone();
    }
    app.set_brainstormer(Arc::new(claude));
    // The worker sits beside the daemon, in a build folder and in the bundle alike.
    let worker_path = std::env::current_exe()?.with_file_name("alena-voice-worker");
    app.set_voice_engine(Arc::new(alena_voice::Engine::new(
        &app.data_dir,
        worker_path,
    )));
    app.set_chat_engine(Arc::new(chat));
    let worker = app.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_millis(500));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            if let Err(e) = worker.tick().await {
                tracing::warn!(error = %e, "worker tick failed");
            }
        }
    });
    tokio::spawn(alena_ipc::phone::serve(app.clone()));
    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    tokio::select! {
        r = alena_ipc::serve(app.clone()) => r?,
        _ = tokio::signal::ctrl_c() => {}
        _ = term.recv() => {}
    }
    let _ = std::fs::remove_file(alena_ipc::socket_path(&app.data_dir));
    Ok(())
}
