//! `typing-server`: run the Typing Coach server, or manage its account.
//!
//! ```text
//! typing-server user add <name>     create your account (asks for a password)
//! typing-server user passwd <name>  change the password and sign out everywhere
//! typing-server serve               run on http://127.0.0.1:8080
//! ```
//!
//! Settings come from flags, environment variables or a `.env` file in the
//! current folder: `ANTHROPIC_API_KEY` and/or `GEMINI_API_KEY`, `TYPING_COACH_DB`,
//! `TYPING_COACH_ADDR`, `TYPING_COACH_DIST`.

use std::io::BufRead;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use tracing_subscriber::EnvFilter;
use typing_core::api::MIN_PASSWORD_CHARS;
use typing_core::pricing::Provider;
use typing_server::ai::Ai;
use typing_server::auth::{self, MAX_PASSWORD_BYTES};
use typing_server::db::{self, Db};
use typing_server::{claude, gemini, now_ms, web, AppState};

#[derive(Parser)]
#[command(
    name = "typing-server",
    version,
    about = "Typing Coach server: the web app, SQLite storage, sign-in, and the Claude and Gemini calls"
)]
struct Cli {
    /// SQLite database file (created if missing).
    #[arg(
        long,
        global = true,
        env = "TYPING_COACH_DB",
        default_value = "data/typing-coach.db"
    )]
    db: PathBuf,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Run the web server.
    Serve {
        /// Address to listen on. Keep 127.0.0.1 unless a reverse proxy with HTTPS sits in front.
        #[arg(long, env = "TYPING_COACH_ADDR", default_value = "127.0.0.1:8080")]
        addr: SocketAddr,
        /// The web app built by `trunk build --release`.
        #[arg(long, env = "TYPING_COACH_DIST", default_value = "dist")]
        dist: PathBuf,
    },
    /// Manage accounts.
    User {
        #[command(subcommand)]
        action: UserCommand,
    },
}

#[derive(Subcommand)]
enum UserCommand {
    /// Create an account. You are asked for the password twice.
    Add {
        username: String,
        /// Read the password from the first line of standard input instead.
        #[arg(long)]
        password_stdin: bool,
    },
    /// Change an account's password and sign it out on every device.
    Passwd {
        username: String,
        /// Read the password from the first line of standard input instead.
        #[arg(long)]
        password_stdin: bool,
    },
    /// List accounts.
    List,
}

fn main() -> ExitCode {
    // `.env` first, so its values can fill the flags below.
    let _ = dotenvy::dotenv();
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("typing_server=info,warn")),
        )
        .with_target(false)
        .init();
    let cli = Cli::parse();
    let result = match cli.command {
        Command::Serve { addr, dist } => serve(&cli.db, addr, dist),
        Command::User { action } => user_command(&cli.db, action),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn serve(db_path: &std::path::Path, addr: SocketAddr, dist: PathBuf) -> Result<(), String> {
    let db = Db::open(db_path)?;
    let ai = Ai::from_env()?;
    let users = db.with(|c| db::count_users(c)).map_err(|e| e.to_string())?;
    let writers: Vec<&str> = Provider::ALL
        .into_iter()
        .filter(|p| ai.configured(*p))
        .map(|p| p.label())
        .collect();
    if ai.claude.base_url() != claude::DEFAULT_BASE_URL {
        tracing::warn!(
            "Claude calls go to {} (ANTHROPIC_BASE_URL)",
            ai.claude.base_url()
        );
    }
    if ai.gemini.base_url() != gemini::DEFAULT_BASE_URL {
        tracing::warn!(
            "Gemini calls go to {} (GEMINI_BASE_URL)",
            ai.gemini.base_url()
        );
    }
    let state = AppState::new(db, ai, dist.clone());
    let app = typing_server::router(state);

    let runtime = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
    runtime.block_on(async move {
        let listener = tokio::net::TcpListener::bind(addr)
            .await
            .map_err(|e| format!("cannot listen on {addr}: {e}"))?;
        tracing::info!("Typing Coach is running at http://{addr}  (database: {})", db_path.display());
        if users == 0 {
            tracing::warn!("No account yet. Create one with: typing-server user add <name>");
        }
        if writers.is_empty() {
            tracing::warn!(
                "Neither ANTHROPIC_API_KEY nor GEMINI_API_KEY is set, so AI passages are off. \
                 Add one (or both) to .env and restart."
            );
        } else {
            tracing::info!("Passages can be written by: {}", writers.join(" and "));
        }
        if !web::dist_is_built(&dist) {
            tracing::warn!("{} has no index.html. Build the web app with: trunk build --release", dist.display());
        }
        if !addr.ip().is_loopback() {
            tracing::warn!(
                "Listening on {addr}, which other computers can reach. Put an HTTPS reverse proxy in front, \
                 or passwords and session cookies travel unencrypted."
            );
        }
        axum::serve(listener, app)
            .with_graceful_shutdown(shutdown_signal())
            .await
            .map_err(|e| e.to_string())
    })?;
    tracing::info!("stopped");
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            s.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {}
        _ = terminate => {}
    }
}

fn user_command(db_path: &std::path::Path, action: UserCommand) -> Result<(), String> {
    let db = Db::open(db_path)?;
    match action {
        UserCommand::Add {
            username,
            password_stdin,
        } => {
            if !auth::valid_username(&username) {
                return Err("usernames are 1-64 letters, digits or . _ - @".into());
            }
            if db
                .with(|c| db::find_user(c, &username))
                .map_err(|e| e.to_string())?
                .is_some()
            {
                return Err(format!("an account named {username:?} already exists"));
            }
            let password = read_new_password(password_stdin)?;
            let hash = auth::hash_password(&password)?;
            db.with(|c| db::create_user(c, &username, &hash, now_ms()))?;
            println!("Created the account {username:?} in {}.", db_path.display());
        }
        UserCommand::Passwd {
            username,
            password_stdin,
        } => {
            let user = db
                .with(|c| db::find_user(c, &username))
                .map_err(|e| e.to_string())?
                .ok_or_else(|| format!("there is no account named {username:?}"))?;
            let password = read_new_password(password_stdin)?;
            let hash = auth::hash_password(&password)?;
            let ended = db
                .with(|c| -> rusqlite::Result<usize> {
                    db::set_password(c, user.id, &hash)?;
                    db::delete_user_sessions(c, user.id, None)
                })
                .map_err(|e| e.to_string())?;
            println!(
                "Changed the password for {:?} and signed out {ended} session(s).",
                user.username
            );
        }
        UserCommand::List => {
            let users = db.with(|c| db::list_users(c)).map_err(|e| e.to_string())?;
            if users.is_empty() {
                println!("No accounts yet. Create one with: typing-server user add <name>");
            }
            for (name, _created, sessions) in users {
                println!("{name}  ({sessions} typing sessions)");
            }
        }
    }
    Ok(())
}

fn read_new_password(from_stdin: bool) -> Result<String, String> {
    let password = if from_stdin {
        let mut line = String::new();
        std::io::stdin()
            .lock()
            .read_line(&mut line)
            .map_err(|e| e.to_string())?;
        line.trim_end_matches(['\r', '\n']).to_string()
    } else {
        let first = rpassword::prompt_password("New password: ").map_err(|e| e.to_string())?;
        let second = rpassword::prompt_password("Repeat it: ").map_err(|e| e.to_string())?;
        if first != second {
            return Err("the passwords don't match".into());
        }
        first
    };
    if password.chars().count() < MIN_PASSWORD_CHARS {
        return Err(format!("use at least {MIN_PASSWORD_CHARS} characters"));
    }
    if password.len() > MAX_PASSWORD_BYTES {
        return Err("that password is too long".into());
    }
    Ok(password)
}
