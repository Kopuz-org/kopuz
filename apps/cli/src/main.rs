use std::io::{self, IsTerminal};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use clap::Parser;
use ctl::Cli;

async fn run(cli: Cli) -> Result<(), Box<dyn std::error::Error>> {
    if let ctl::Command::Completions { shell } = cli.command {
        let path = std::env::args_os().next().unwrap_or_default();
        let bin = Path::new(&path).file_stem().and_then(|name| name.to_str());
        match ctl::write_completions(shell, bin.unwrap_or("kopuzctl"), io::stdout().lock()) {
            Err(error) if error.kind() == io::ErrorKind::BrokenPipe => return Ok(()),
            result => return result.map_err(Into::into),
        }
    }
    let api = match cli.address {
        Some(address) => client::GrpcApi::connect_tcp(address)?,
        None => {
            let socket = cli
                .socket
                .or_else(|| std::env::var_os("KOPUZ_SOCKET").map(PathBuf::from))
                .filter(|socket| !socket.as_os_str().is_empty())
                .or_else(client::default_socket_path)
                .ok_or("no default socket; supply --socket")?;
            client::GrpcApi::new(socket)?
        }
    };
    if let ctl::Command::Watch { position } = cli.command {
        let limit = Duration::from_secs(cli.timeout);
        let out = io::stdout().lock();
        ctl::run_watch(&api, position, limit, out, ctl::stdout_closed).await?;
        return Ok(());
    }
    let secret = match cli.command.secret_input() {
        None => None,
        Some(true) => Some(ctl::read_secret(io::stdin().lock())?),
        Some(false) if io::stdin().is_terminal() => {
            Some(rpassword::prompt_password("Password or token: ")?)
        }
        Some(false) => {
            return Err("use --password-stdin or --secret-stdin when there is no terminal".into());
        }
    };
    let result = tokio::time::timeout(
        Duration::from_secs(cli.timeout),
        ctl::execute(&api, cli.command, secret),
    )
    .await
    .map_err(|_| "daemon request timed out")??;
    match ctl::write_output(io::stdout().lock(), &result, cli.json) {
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        result => result.map_err(Into::into),
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    tracing_subscriber::fmt()
        .with_writer(io::stderr)
        .without_time()
        .with_target(false)
        .with_ansi(io::stderr().is_terminal())
        .init();
    match run(cli).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!("{error}");
            ExitCode::FAILURE
        }
    }
}
