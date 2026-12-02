//! SSH proof of concept.
//!
//! Exercises the transport that the deploy pipeline relies on:
//!
//! ```text
//! cargo run -p unki-sling-core --example ssh_poc -- \
//!   --host example.org --user deploy --key ~/.ssh/id_ed25519
//! ```
//!
//! Password authentication reads `UNKI_SLING_POC_PASSWORD` so the secret never
//! appears in the process list.

use std::error::Error;
use std::path::PathBuf;
use std::time::Duration;

use clap::Parser;
use flate2::Compression;
use flate2::write::GzEncoder;
use tokio_util::sync::CancellationToken;
use unki_sling_core::ssh::{SshAuth, SshClient, SshConfig, check_prereqs};

#[derive(Parser, Debug)]
#[command(about = "Exercise the Unki Sling SSH transport")]
struct Args {
    #[arg(long)]
    host: String,
    #[arg(long, default_value_t = 22)]
    port: u16,
    #[arg(long)]
    user: String,
    #[arg(long)]
    key: Option<PathBuf>,
    #[arg(long, env = "UNKI_SLING_POC_PASSWORD", hide_env_values = true)]
    password: Option<String>,
    #[arg(long)]
    fingerprint: Option<String>,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let args = Args::parse();
    let auth = match (&args.key, &args.password) {
        (Some(path), _) => SshAuth::KeyFile {
            path: path.clone(),
            passphrase: None,
        },
        (None, Some(password)) => SshAuth::Password(password.clone()),
        (None, None) => {
            return Err("supply --key <path> or UNKI_SLING_POC_PASSWORD".into());
        }
    };

    let config = SshConfig::new(&args.host, args.port, &args.user, auth)
        .with_fingerprint(args.fingerprint.clone());
    let cancel = CancellationToken::new();

    println!(
        "connecting to {}:{} as {}...",
        args.host, args.port, args.user
    );
    let client = SshClient::connect(&config).await?;
    let host_key = client.host_key();
    println!("host key: {} {}", host_key.algorithm, host_key.fingerprint);

    let prereqs = check_prereqs(&client, &cancel).await?;
    println!("prereqs ok={} missing={:?}", prereqs.ok, prereqs.missing);
    println!("{}", prereqs.details);

    let output = client.exec("hostname && id", &cancel).await?;
    println!("--- hostname/id (exit {}) ---", output.status);
    print!("{}", output.stdout);
    eprint!("{}", output.stderr);

    let output = client.exec("sh -lc 'exit 7'", &cancel).await?;
    println!(
        "non-zero command reported exit {} (expected 7)",
        output.status
    );

    let archive = build_archive()?;
    println!("streaming {} byte tar.gz...", archive.len());
    let command = concat!(
        "stage=$(mktemp -d /tmp/unki-sling.XXXXXX) || exit 1; ",
        "tar -xzf - -C \"$stage\" || exit 2; ",
        "printf '%s\\n' \"$stage\"; ",
        "cd \"$stage\" && find . -type f | sort; ",
        "cat \"$stage/poc/hello.txt\"; ",
        "rm -rf \"$stage\""
    );
    let output = client.exec_with_stdin(command, &archive, &cancel).await?;
    println!("--- tar stream (exit {}) ---", output.status);
    print!("{}", output.stdout);
    eprint!("{}", output.stderr);

    println!("testing cancellation (sleep 30, cancelled after 500 ms)...");
    let sleepy = CancellationToken::new();
    let trigger = sleepy.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(500)).await;
        trigger.cancel();
    });
    match client.exec("sleep 30", &sleepy).await {
        Err(err) if err.is_cancelled() => println!("cancellation worked"),
        other => println!("cancellation returned: {other:?}"),
    }

    client.disconnect().await?;
    println!("done");
    Ok(())
}

fn build_archive() -> Result<Vec<u8>, Box<dyn Error>> {
    let mut tar_bytes = Vec::new();
    {
        let encoder = GzEncoder::new(&mut tar_bytes, Compression::default());
        let mut builder = tar::Builder::new(encoder);
        let payload = b"hello from unki-sling\n";

        let mut header = tar::Header::new_gnu();
        header.set_size(payload.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        builder.append_data(&mut header, "poc/hello.txt", &payload[..])?;

        let encoder = builder.into_inner()?;
        encoder.finish()?;
    }
    Ok(tar_bytes)
}
