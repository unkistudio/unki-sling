//! `unki-sling` command line interface.

use std::io::Read;
use std::path::PathBuf;
use std::process::ExitCode;
use std::str::FromStr;
use std::sync::Arc;

use anyhow::{Context as _, Result, bail};
use clap::{Parser, Subcommand};
use tokio_util::sync::CancellationToken;
use unki_sling_core::check::{self, presets};
use unki_sling_core::config::AppPaths;
use unki_sling_core::config::models::{
    AuthType, CheckSpec, HealthSpec, NewlinePolicy, RunStatus, Server, SourceMode, Target,
};
use unki_sling_core::config::store::Store;
use unki_sling_core::deploy::{EventSink, LogStream, Pipeline, RunOptions, ssh_config_for_server};
use unki_sling_core::secret::SecretManager;
use unki_sling_core::ssh::{SshClient, check_prereqs};
use unki_sling_core::watch::{WatchService, WatchTrigger};

#[derive(Parser, Debug)]
#[command(
    name = "unki-sling",
    version,
    about = "Deploy local files to remote POSIX servers over SSH"
)]
struct Cli {
    #[arg(long, global = true, env = "UNKI_SLING_CONFIG_DIR")]
    config_dir: Option<PathBuf>,
    #[arg(long, global = true, env = "UNKI_SLING_DATA_DIR")]
    data_dir: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Manage servers.
    Server {
        #[command(subcommand)]
        command: ServerCommand,
    },
    /// Manage local projects.
    Project {
        #[command(subcommand)]
        command: ProjectCommand,
    },
    /// Manage deploy targets.
    Target {
        #[command(subcommand)]
        command: TargetCommand,
    },
    /// Plan and run a deploy.
    Deploy(DeployArgs),
    /// Compare the server with the stored manifest.
    Verify { target: String },
    /// List git revisions that can be deployed.
    Revisions { target: String },
    /// Show recent runs.
    Runs {
        #[arg(long)]
        target: Option<String>,
        #[arg(long, default_value_t = 20)]
        limit: u32,
    },
    /// Show or change application settings.
    Settings {
        #[command(subcommand)]
        command: SettingsCommand,
    },
    /// Watch a target and redeploy on save.
    Watch { target: String },
}

#[derive(Subcommand, Debug)]
enum ServerCommand {
    Add(ServerAddArgs),
    List,
    Show {
        server: String,
    },
    Remove {
        server: String,
    },
    /// Connect, print the host key and check remote prerequisites.
    Test {
        server: String,
    },
    /// Pin a host-key fingerprint after verifying the connection.
    Trust {
        server: String,
        fingerprint: String,
    },
}

#[derive(Parser, Debug)]
struct ServerAddArgs {
    #[arg(long)]
    name: String,
    #[arg(long)]
    host: String,
    #[arg(long, default_value_t = 22)]
    port: u16,
    #[arg(long)]
    user: String,
    #[arg(long, default_value = "key_file")]
    auth: String,
    #[arg(long)]
    key_path: Option<String>,
    #[arg(long)]
    sudo: Option<String>,
    /// Read a password or pasted private key from stdin.
    #[arg(long)]
    secret_stdin: bool,
    /// Read an encrypted key passphrase from stdin.
    #[arg(long)]
    passphrase_stdin: bool,
}

#[derive(Subcommand, Debug)]
enum ProjectCommand {
    Add(ProjectAddArgs),
    List,
    Remove { project: String },
}

#[derive(Parser, Debug)]
struct ProjectAddArgs {
    #[arg(long)]
    name: String,
    #[arg(long)]
    path: String,
    #[arg(long, default_value = "auto")]
    mode: String,
    #[arg(long, action = clap::ArgAction::Append)]
    include: Vec<String>,
    #[arg(long, action = clap::ArgAction::Append)]
    exclude: Vec<String>,
    #[arg(long, default_value = "preserve")]
    newline: String,
}

#[derive(Subcommand, Debug)]
#[allow(clippy::large_enum_variant)]
enum TargetCommand {
    Add(TargetAddArgs),
    List {
        #[arg(long)]
        project: Option<String>,
    },
    Remove {
        target: String,
    },
}

#[derive(Parser, Debug)]
struct TargetAddArgs {
    #[arg(long)]
    name: String,
    #[arg(long)]
    project: String,
    #[arg(long)]
    server: String,
    #[arg(long)]
    remote: String,
    #[arg(long)]
    owner: Option<String>,
    #[arg(long)]
    group: Option<String>,
    #[arg(long, default_value = "755")]
    dir_mode: String,
    #[arg(long, default_value = "644")]
    file_mode: String,
    #[arg(long, default_value = "755")]
    exec_mode: String,
    #[arg(long)]
    apply_permissions: bool,
    /// Preset check: php, node, python, shell or none.
    #[arg(long, action = clap::ArgAction::Append)]
    check: Vec<String>,
    /// Custom check command; runs from the staging directory.
    #[arg(long, action = clap::ArgAction::Append)]
    check_command: Vec<String>,
    #[arg(long, action = clap::ArgAction::Append)]
    post: Vec<String>,
    #[arg(long)]
    watch: bool,
    #[arg(long)]
    protected: bool,
    #[arg(long)]
    health_url: Option<String>,
    #[arg(long)]
    health_status: Option<u16>,
    #[arg(long)]
    health_command: Option<String>,
}

#[derive(Parser, Debug)]
struct DeployArgs {
    target: String,
    #[arg(long)]
    dry_run: bool,
    #[arg(long)]
    force: bool,
    #[arg(long = "ref")]
    git_ref: Option<String>,
    #[arg(long)]
    yes_protected: bool,
}

#[derive(Subcommand, Debug)]
enum SettingsCommand {
    Show,
    Set(SettingsSetArgs),
}

#[derive(Parser, Debug)]
struct SettingsSetArgs {
    #[arg(long)]
    concurrency: Option<u32>,
    #[arg(long)]
    log_retention: Option<u32>,
    #[arg(long)]
    snapshots: Option<String>,
    #[arg(long)]
    snapshot_retention: Option<u32>,
    #[arg(long)]
    remote_stage_base: Option<String>,
    #[arg(long)]
    snapshot_path: Option<String>,
    #[arg(long)]
    autostart: Option<String>,
}

struct CliSink;

impl EventSink for CliSink {
    fn log(&self, _run_id: &str, stream: LogStream, line: &str) {
        match stream {
            LogStream::Info => println!("[info] {line}"),
            LogStream::Stdout => println!("{line}"),
            LogStream::Stderr => eprintln!("{line}"),
        }
    }

    fn state(
        &self,
        _run_id: &str,
        status: unki_sling_core::config::models::RunStatus,
        summary: &unki_sling_core::config::models::RunSummary,
    ) {
        println!(
            "[{}] {} (added {}, changed {}, deleted {}, pruned {}, {} bytes)",
            status.as_str(),
            summary.message,
            summary.added,
            summary.changed,
            summary.deleted,
            summary.pruned,
            summary.bytes
        );
    }
}

struct Context {
    store: Store,
    secrets: Arc<SecretManager>,
    pipeline: Arc<Pipeline>,
}

impl Context {
    fn new(cli: &Cli) -> Result<Self> {
        let discovered = AppPaths::discover()?;
        let paths = match (&cli.config_dir, &cli.data_dir) {
            (None, None) => discovered,
            (config, data) => AppPaths::at(
                config
                    .clone()
                    .unwrap_or_else(|| discovered.config_dir().to_path_buf()),
                data.clone()
                    .unwrap_or_else(|| discovered.data_dir().to_path_buf()),
            )?,
        };
        paths.ensure()?;

        let store = Store::open(paths.database_path())?;
        let secrets = Arc::new(SecretManager::with_default_service(paths.config_dir()));
        if paths.secrets_path().exists()
            && let Ok(passphrase) = std::env::var("UNKI_SLING_VAULT_PASSPHRASE")
        {
            let _ = secrets.unlock_vault(&passphrase);
        }

        let sink: Arc<dyn EventSink> = Arc::new(CliSink);
        let pipeline = Arc::new(Pipeline::new(
            store.clone(),
            Arc::clone(&secrets),
            sink,
            paths.run_logs_dir(),
        ));

        if let Ok(settings) = store.load_settings() {
            let _ = store.prune_runs(settings.log_retention_days);
        }

        Ok(Self {
            store,
            secrets,
            pipeline,
        })
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<()> {
    let cli = Cli::parse();
    let context = Context::new(&cli)?;

    match cli.command {
        Command::Server { command } => server_command(&context, command).await,
        Command::Project { command } => project_command(&context, command),
        Command::Target { command } => target_command(&context, command),
        Command::Deploy(args) => deploy_command(&context, args).await,
        Command::Verify { target } => verify_command(&context, &target).await,
        Command::Revisions { target } => revisions_command(&context, &target),
        Command::Runs { target, limit } => runs_command(&context, target.as_deref(), limit),
        Command::Settings { command } => settings_command(&context, command),
        Command::Watch { target } => watch_command(&context, &target).await,
    }
}

async fn server_command(context: &Context, command: ServerCommand) -> Result<()> {
    match command {
        ServerCommand::Add(args) => {
            let auth_type = AuthType::from_str(&args.auth)
                .with_context(|| format!("unknown auth type {:?}", args.auth))?;
            let mut server = Server::new(&args.name, &args.host, &args.user).prepared();
            server.port = args.port;
            server.auth_type = auth_type;
            server.key_path = args.key_path;
            server.sudo = args.sudo;

            if args.secret_stdin || args.passphrase_stdin {
                let secret = read_stdin_secret()?;
                let reference = SecretManager::generate_ref();
                context.secrets.set(&reference, &secret)?;
                server.secret_ref = Some(reference);
            }
            if auth_type.requires_secret() && server.secret_ref.is_none() {
                bail!("auth type {} requires --secret-stdin", auth_type.as_str());
            }

            context.store.save_server(&server)?;
            println!("saved server {} ({})", server.name, server.id);
            Ok(())
        }
        ServerCommand::List => {
            let servers = context.store.list_servers()?;
            if servers.is_empty() {
                println!("no servers configured");
                return Ok(());
            }
            for server in servers {
                println!(
                    "{}\t{}@{}:{}\t{}\ttrusted={}",
                    server.id,
                    server.username,
                    server.host,
                    server.port,
                    server.auth_type.as_str(),
                    server.host_key_fingerprint.is_some()
                );
            }
            Ok(())
        }
        ServerCommand::Show { server } => {
            let server = context.store.find_server(&server)?;
            println!("id:           {}", server.id);
            println!("name:         {}", server.name);
            println!("host:         {}:{}", server.host, server.port);
            println!("user:         {}", server.username);
            println!("auth:         {}", server.auth_type.as_str());
            println!(
                "key path:     {}",
                server.key_path.as_deref().unwrap_or("-")
            );
            println!("sudo:         {}", server.sudo.as_deref().unwrap_or("-"));
            println!(
                "secret ref:   {}",
                server.secret_ref.as_deref().unwrap_or("-")
            );
            println!(
                "fingerprint:  {}",
                server
                    .host_key_fingerprint
                    .as_deref()
                    .unwrap_or("not trusted")
            );
            Ok(())
        }
        ServerCommand::Remove { server } => {
            let server = context.store.find_server(&server)?;
            context.store.delete_server(&server.id)?;
            if let Some(reference) = server.secret_ref {
                let _ = context.secrets.delete(&reference);
            }
            println!("removed server {}", server.name);
            Ok(())
        }
        ServerCommand::Test { server } => {
            let server = context.store.find_server(&server)?;
            let (config, _secrets) = ssh_config_for_server(&server, &context.secrets)?;
            let client = SshClient::connect(&config).await?;
            let key = client.host_key();
            let fingerprint = key.fingerprint.clone();
            let algorithm = key.algorithm.clone();
            println!("host key: {algorithm} {fingerprint}");
            let prereqs = check_prereqs(&client, &CancellationToken::new()).await?;
            println!("prereqs: ok={} missing={:?}", prereqs.ok, prereqs.missing);
            println!("{}", prereqs.details);
            client.disconnect().await?;
            if server.host_key_fingerprint.is_none() {
                println!(
                    "host key is not trusted yet; run: unki-sling server trust {} {fingerprint}",
                    server.id
                );
            }
            Ok(())
        }
        ServerCommand::Trust {
            server,
            fingerprint,
        } => {
            let server = context.store.find_server(&server)?;
            let (mut config, _secrets) = ssh_config_for_server(&server, &context.secrets)?;
            config.expected_fingerprint = Some(fingerprint.clone());
            let client = SshClient::connect(&config).await?;
            client.disconnect().await?;
            context
                .store
                .set_host_fingerprint(&server.id, &fingerprint)?;
            println!("trusted {} for {}", fingerprint, server.host);
            Ok(())
        }
    }
}

fn project_command(context: &Context, command: ProjectCommand) -> Result<()> {
    match command {
        ProjectCommand::Add(args) => {
            let mut project =
                unki_sling_core::config::models::Project::new(&args.name, &args.path).prepared();
            project.source_mode = SourceMode::from_str(&args.mode)
                .with_context(|| format!("unknown source mode {:?}", args.mode))?;
            project.newline = NewlinePolicy::from_str(&args.newline)
                .with_context(|| format!("unknown newline policy {:?}", args.newline))?;
            project.include = args.include;
            project.exclude = args.exclude;
            context.store.save_project(&project)?;
            println!("saved project {} ({})", project.name, project.id);
            Ok(())
        }
        ProjectCommand::List => {
            let projects = context.store.list_projects()?;
            if projects.is_empty() {
                println!("no projects configured");
                return Ok(());
            }
            for project in projects {
                println!(
                    "{}\t{}\t{}\tmode={} newline={}",
                    project.id,
                    project.name,
                    project.local_path,
                    project.source_mode.as_str(),
                    project.newline.as_str()
                );
            }
            Ok(())
        }
        ProjectCommand::Remove { project } => {
            let project = context.store.find_project(&project)?;
            context.store.delete_project(&project.id)?;
            println!("removed project {}", project.name);
            Ok(())
        }
    }
}

fn target_command(context: &Context, command: TargetCommand) -> Result<()> {
    match command {
        TargetCommand::Add(args) => {
            let project = context.store.find_project(&args.project)?;
            let server = context.store.find_server(&args.server)?;
            let mut target =
                Target::new(&project.id, &server.id, &args.name, &args.remote).prepared();
            target.owner = args.owner;
            target.group_name = args.group;
            target.dir_mode = args.dir_mode;
            target.file_mode = args.file_mode;
            target.exec_mode = args.exec_mode;
            target.apply_permissions = args.apply_permissions;
            target.post_commands = args.post;
            target.watch = args.watch;
            target.protected = args.protected;

            for id in &args.check {
                let preset = check::preset(id).with_context(|| {
                    format!(
                        "unknown check preset {id:?}; known: {:?}",
                        presets().iter().map(|p| p.id).collect::<Vec<_>>()
                    )
                })?;
                if preset.id != "none" {
                    target
                        .checks
                        .push(CheckSpec::new(preset.label, preset.command));
                }
            }
            for command in args.check_command {
                target.checks.push(CheckSpec::new("custom", command));
            }
            if args.health_url.is_some() || args.health_command.is_some() {
                target.health = Some(HealthSpec {
                    http_url: args.health_url,
                    expected_status: args.health_status,
                    remote_command: args.health_command,
                    ..HealthSpec::default()
                });
            }

            context.store.save_target(&target)?;
            println!("saved target {} ({})", target.name, target.id);
            Ok(())
        }
        TargetCommand::List { project } => {
            let project_id = match project {
                Some(project) => Some(context.store.find_project(&project)?.id),
                None => None,
            };
            let targets = context.store.list_targets(project_id.as_deref())?;
            if targets.is_empty() {
                println!("no targets configured");
                return Ok(());
            }
            for target in targets {
                println!(
                    "{}\t{}\t{} -> {}\twatch={} protected={}",
                    target.id,
                    target.name,
                    target.project_id,
                    target.remote_path,
                    target.watch,
                    target.protected
                );
            }
            Ok(())
        }
        TargetCommand::Remove { target } => {
            let target = context.store.find_target(&target)?;
            context.store.delete_target(&target.id)?;
            println!("removed target {}", target.name);
            Ok(())
        }
    }
}

async fn deploy_command(context: &Context, args: DeployArgs) -> Result<()> {
    let target = context.store.find_target(&args.target)?;
    let mode = if args.dry_run {
        unki_sling_core::config::models::RunMode::Dry
    } else {
        unki_sling_core::config::models::RunMode::Apply
    };

    let cancel = CancellationToken::new();
    let shutdown = cancel.clone();
    tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            shutdown.cancel();
        }
    });

    let outcome = context
        .pipeline
        .run(
            &target.id,
            RunOptions {
                mode,
                force: args.force,
                git_ref: args.git_ref,
                allow_protected: args.yes_protected,
            },
            cancel,
        )
        .await?;

    println!("{}", outcome.plan.summary());
    if let Some(drift) = &outcome.drift {
        println!("{}", drift.summary());
    }
    if let Some(health) = &outcome.health {
        println!("{}", health.summary());
    }
    if outcome.run.status != RunStatus::Ok {
        bail!("run finished with status {}", outcome.run.status.as_str());
    }
    if args.dry_run {
        println!("dry run only; no files were uploaded");
    }
    Ok(())
}

async fn verify_command(context: &Context, target: &str) -> Result<()> {
    let target = context.store.find_target(target)?;
    let (report, run) = context
        .pipeline
        .verify(&target.id, CancellationToken::new())
        .await?;
    println!("{}", report.summary());
    for path in &report.missing {
        println!("missing: {path}");
    }
    for item in &report.modified {
        println!("modified: {}", item.path);
    }
    if !report.ok || run.status != RunStatus::Ok {
        bail!("verification failed");
    }
    Ok(())
}

fn revisions_command(context: &Context, target: &str) -> Result<()> {
    let target = context.store.find_target(target)?;
    let revisions = context.pipeline.revisions(&target.id)?;
    if revisions.is_empty() {
        println!("no revisions found");
        return Ok(());
    }
    for revision in revisions {
        println!(
            "{}\t{}\t{}\t{}",
            revision.sha, revision.short, revision.date, revision.subject
        );
    }
    Ok(())
}

fn runs_command(context: &Context, target: Option<&str>, limit: u32) -> Result<()> {
    let target_id = match target {
        Some(target) => Some(context.store.find_target(target)?.id),
        None => None,
    };
    let runs = context.store.list_runs(target_id.as_deref(), limit, 0)?;
    if runs.is_empty() {
        println!("no runs recorded");
        return Ok(());
    }
    for run in runs {
        println!(
            "{}\t{}\t{}\t{}\t+{} ~{} -{} pruned={}\t{}",
            run.id,
            run.started_at,
            run.kind.as_str(),
            run.status.as_str(),
            run.added,
            run.changed,
            run.deleted,
            run.pruned,
            run.log_path.as_deref().unwrap_or("-")
        );
    }
    Ok(())
}

fn settings_command(context: &Context, command: SettingsCommand) -> Result<()> {
    match command {
        SettingsCommand::Show => {
            let settings = context.store.load_settings()?;
            println!("{}", serde_json::to_string_pretty(&settings)?);
            Ok(())
        }
        SettingsCommand::Set(args) => {
            let mut settings = context.store.load_settings()?;
            if let Some(value) = args.concurrency {
                settings.max_concurrent_runs = value.max(1);
            }
            if let Some(value) = args.log_retention {
                settings.log_retention_days = value;
            }
            if let Some(value) = args.snapshots {
                settings.snapshots_enabled = parse_bool(&value)?;
            }
            if let Some(value) = args.snapshot_retention {
                settings.snapshot_retention = value.max(1);
            }
            if let Some(value) = args.remote_stage_base {
                settings.remote_stage_base = value;
            }
            if let Some(value) = args.snapshot_path {
                settings.snapshot_path = value;
            }
            if let Some(value) = args.autostart {
                settings.autostart = parse_bool(&value)?;
            }
            context.store.save_settings(&settings)?;
            println!("{}", serde_json::to_string_pretty(&settings)?);
            Ok(())
        }
    }
}

struct CliWatchTrigger {
    pipeline: Arc<Pipeline>,
    handle: tokio::runtime::Handle,
    name: String,
}

impl WatchTrigger for CliWatchTrigger {
    fn trigger(&self, target_id: &str, paths: &[PathBuf]) {
        let pipeline = Arc::clone(&self.pipeline);
        let handle = self.handle.clone();
        let id = target_id.to_owned();
        let name = self.name.clone();
        let count = paths.len();
        handle.spawn(async move {
            for _ in 0..2400 {
                if !pipeline.jobs().is_target_busy(&id) {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            }
            if pipeline.jobs().is_target_busy(&id) {
                println!("[{name}] watch skipped: target is still busy");
                return;
            }
            println!("[{name}] {count} change(s), deploying...");
            let run_id = uuid::Uuid::new_v4().to_string();
            match pipeline
                .run_with_id(
                    &run_id,
                    &id,
                    RunOptions {
                        mode: unki_sling_core::config::models::RunMode::Apply,
                        force: false,
                        git_ref: None,
                        allow_protected: false,
                    },
                    CancellationToken::new(),
                )
                .await
            {
                Ok(outcome) => println!("[{name}] {}", outcome.plan.summary()),
                Err(error) => eprintln!("[{name}] deploy failed: {error}"),
            }
        });
    }
}

async fn watch_command(context: &Context, target: &str) -> Result<()> {
    let target = context.store.find_target(target)?;
    if target.protected {
        bail!("protected targets cannot be watched; deploy them manually");
    }
    let project = context.store.get_project(&target.project_id)?;
    let trigger = Arc::new(CliWatchTrigger {
        pipeline: Arc::clone(&context.pipeline),
        handle: tokio::runtime::Handle::current(),
        name: target.name.clone(),
    });
    let service = WatchService::new(trigger)?;
    service.enable(&target, &project)?;
    println!(
        "watching {} -> {}; press Ctrl-C to stop",
        project.local_path, target.remote_path
    );
    tokio::signal::ctrl_c().await?;
    service.shutdown();
    Ok(())
}

fn parse_bool(value: &str) -> Result<bool> {
    match value.to_ascii_lowercase().as_str() {
        "1" | "true" | "on" | "yes" => Ok(true),
        "0" | "false" | "off" | "no" => Ok(false),
        other => bail!("expected on/off, got {other:?}"),
    }
}

fn read_stdin_secret() -> Result<String> {
    let mut buffer = String::new();
    std::io::stdin()
        .read_to_string(&mut buffer)
        .context("could not read secret from stdin")?;
    while buffer.ends_with('\n') || buffer.ends_with('\r') {
        buffer.pop();
    }
    if buffer.is_empty() {
        bail!("no secret provided on stdin");
    }
    Ok(buffer)
}
