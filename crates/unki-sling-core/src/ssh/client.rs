use std::fmt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use russh::ChannelMsg;
use russh::client::{self, Handle};
use russh::keys::{
    HashAlg, PrivateKeyWithHashAlg, PublicKeyOrCertificate, decode_secret_key, load_secret_key,
};
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use crate::error::{Error, Result};

/// Authentication material. Never format this with `{:?}` in logs; the custom
/// `Debug` implementation redacts the secret.
#[derive(Clone)]
pub enum SshAuth {
    Password(String),
    KeyFile {
        path: PathBuf,
        passphrase: Option<String>,
    },
    KeyText {
        key: String,
        passphrase: Option<String>,
    },
    Agent,
}

impl fmt::Debug for SshAuth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Password(_) => f.write_str("Password(***)"),
            Self::KeyFile { path, .. } => f.debug_struct("KeyFile").field("path", path).finish(),
            Self::KeyText { .. } => f.write_str("KeyText(***)"),
            Self::Agent => f.write_str("Agent"),
        }
    }
}

/// Everything needed to open a session.
#[derive(Clone)]
pub struct SshConfig {
    pub host: String,
    pub port: u16,
    pub username: String,
    pub auth: SshAuth,
    /// Pinned SHA-256 fingerprint, e.g. `SHA256:abc...`.
    pub expected_fingerprint: Option<String>,
    pub connect_timeout: Duration,
    pub command_timeout: Duration,
}

impl fmt::Debug for SshConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SshConfig")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("username", &self.username)
            .field("auth", &self.auth)
            .field("expected_fingerprint", &self.expected_fingerprint)
            .finish()
    }
}

impl SshConfig {
    pub fn new(
        host: impl Into<String>,
        port: u16,
        username: impl Into<String>,
        auth: SshAuth,
    ) -> Self {
        Self {
            host: host.into(),
            port,
            username: username.into(),
            auth,
            expected_fingerprint: None,
            connect_timeout: Duration::from_secs(15),
            command_timeout: Duration::from_secs(600),
        }
    }

    pub fn with_fingerprint(mut self, fingerprint: Option<String>) -> Self {
        self.expected_fingerprint = fingerprint;
        self
    }
}

/// Observed server host key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostKeyInfo {
    pub algorithm: String,
    pub fingerprint: String,
}

/// Combined output of a remote command.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommandOutput {
    pub status: u32,
    pub stdout: String,
    pub stderr: String,
}

impl CommandOutput {
    pub fn success(&self) -> bool {
        self.status == 0
    }
}

/// A 32 KiB chunk that cannot be handed to the remote within this window means
/// the upload is stalled (the server stopped draining stdin), not merely slow.
const UPLOAD_STALL_TIMEOUT: Duration = Duration::from_secs(60);

/// Result of checking remote prerequisites.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrereqReport {
    pub ok: bool,
    pub missing: Vec<String>,
    pub details: String,
}

#[derive(Clone)]
struct ClientHandler {
    expected: Option<String>,
    observed: Arc<Mutex<Option<HostKeyInfo>>>,
}

impl client::Handler for ClientHandler {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        key: &PublicKeyOrCertificate,
    ) -> std::result::Result<bool, Self::Error> {
        let public = key.public_key();
        let info = HostKeyInfo {
            algorithm: public.algorithm().as_str().to_owned(),
            fingerprint: public.fingerprint(HashAlg::Sha256).to_string(),
        };
        if let Ok(mut guard) = self.observed.lock() {
            *guard = Some(info.clone());
        }
        Ok(match &self.expected {
            Some(expected) => expected == &info.fingerprint,
            // Trust-on-first-use: the caller must persist the returned
            // fingerprint before any real deploy is allowed.
            None => true,
        })
    }
}

/// An authenticated SSH session.
pub struct SshClient {
    handle: Handle<ClientHandler>,
    host_key: HostKeyInfo,
    command_timeout: Duration,
}

impl SshClient {
    /// Connect and authenticate, verifying the pinned host key if supplied.
    pub async fn connect(config: &SshConfig) -> Result<Self> {
        let observed = Arc::new(Mutex::new(None));
        let handler = ClientHandler {
            expected: config.expected_fingerprint.clone(),
            observed: Arc::clone(&observed),
        };

        let ssh_config = Arc::new(client::Config {
            inactivity_timeout: Some(Duration::from_secs(60)),
            ..Default::default()
        });

        let connect = client::connect(ssh_config, (config.host.as_str(), config.port), handler);

        let mut handle = match tokio::time::timeout(config.connect_timeout, connect).await {
            Err(_) => {
                return Err(Error::Ssh(format!(
                    "timed out connecting to {}:{}",
                    config.host, config.port
                )));
            }
            Ok(Err(err)) => {
                let observed = observed.lock().ok().and_then(|guard| guard.clone());
                if let (Some(expected), Some(info)) = (&config.expected_fingerprint, &observed)
                    && expected != &info.fingerprint
                {
                    return Err(Error::HostKey(format!(
                        "host key for {} changed: expected {expected}, got {} ({})",
                        config.host, info.fingerprint, info.algorithm
                    )));
                }
                return Err(Error::Ssh(format!(
                    "could not connect to {}:{}: {err}",
                    config.host, config.port
                )));
            }
            Ok(Ok(handle)) => handle,
        };

        let host_key = observed
            .lock()
            .ok()
            .and_then(|guard| guard.clone())
            .unwrap_or(HostKeyInfo {
                algorithm: "unknown".into(),
                fingerprint: "unknown".into(),
            });

        if let Some(expected) = &config.expected_fingerprint
            && expected != &host_key.fingerprint
        {
            let _ = handle
                .disconnect(
                    russh::Disconnect::HostNotAllowedToConnect,
                    "host key mismatch",
                    "en",
                )
                .await;
            return Err(Error::HostKey(format!(
                "host key for {} changed: expected {expected}, got {} ({})",
                config.host, host_key.fingerprint, host_key.algorithm
            )));
        }

        authenticate(&mut handle, config).await?;

        Ok(Self {
            handle,
            host_key,
            command_timeout: config.command_timeout,
        })
    }

    pub fn host_key(&self) -> &HostKeyInfo {
        &self.host_key
    }

    /// Run a command, capturing stdout and stderr.
    pub async fn exec(&self, command: &str, cancel: &CancellationToken) -> Result<CommandOutput> {
        let mut channel = self.handle.channel_open_session().await?;
        channel.exec(true, command).await?;
        self.collect(&mut channel, cancel).await
    }

    /// Run a command and stream `input` to its stdin.
    pub async fn exec_with_stdin(
        &self,
        command: &str,
        input: &[u8],
        cancel: &CancellationToken,
    ) -> Result<CommandOutput> {
        let mut channel = self.handle.channel_open_session().await?;
        channel.exec(true, command).await?;

        for chunk in input.chunks(32 * 1024) {
            if cancel.is_cancelled() {
                self.abort().await;
                return Err(Error::Cancelled);
            }
            channel
                .data(chunk)
                .await
                .map_err(|_| Error::Ssh("could not write to remote stdin".into()))?;
        }
        channel
            .eof()
            .await
            .map_err(|_| Error::Ssh("could not close remote stdin".into()))?;

        self.collect(&mut channel, cancel).await
    }

    /// Run a command and stream a reader to its stdin without buffering the
    /// whole payload in memory.
    pub async fn exec_with_reader(
        &self,
        command: &str,
        reader: impl std::io::Read,
        cancel: &CancellationToken,
    ) -> Result<CommandOutput> {
        self.exec_with_reader_progress(command, reader, cancel, |_| {})
            .await
    }

    /// Same as [`Self::exec_with_reader`], reporting the number of bytes sent
    /// after every successfully written chunk.
    ///
    /// Each write is bounded by [`UPLOAD_STALL_TIMEOUT`] and races the
    /// cancellation token. Without this a remote that stops draining stdin
    /// blocks the run forever inside `channel.data`, which also makes the run
    /// impossible to cancel.
    pub async fn exec_with_reader_progress(
        &self,
        command: &str,
        mut reader: impl std::io::Read,
        cancel: &CancellationToken,
        mut progress: impl FnMut(u64),
    ) -> Result<CommandOutput> {
        let mut channel = self.handle.channel_open_session().await?;
        channel.exec(true, command).await?;
        let mut buffer = vec![0u8; 32 * 1024];
        let mut sent = 0u64;
        loop {
            if cancel.is_cancelled() {
                self.abort().await;
                return Err(Error::Cancelled);
            }
            let read = reader
                .read(&mut buffer)
                .map_err(|e| Error::Ssh(format!("could not read upload stream: {e}")))?;
            if read == 0 {
                break;
            }
            let write = tokio::select! {
                biased;
                _ = cancel.cancelled() => None,
                result = tokio::time::timeout(UPLOAD_STALL_TIMEOUT, channel.data(&buffer[..read])) => Some(result),
            };
            match write {
                None => {
                    self.abort().await;
                    return Err(Error::Cancelled);
                }
                Some(Ok(Ok(()))) => {}
                Some(Ok(Err(_))) => {
                    self.abort().await;
                    return Err(Error::Ssh("could not write to remote stdin".into()));
                }
                Some(Err(_)) => {
                    self.abort().await;
                    return Err(Error::Ssh(format!(
                        "upload stalled after {sent} bytes: the server stopped accepting data for {}s",
                        UPLOAD_STALL_TIMEOUT.as_secs()
                    )));
                }
            }
            sent += read as u64;
            progress(sent);
        }
        channel
            .eof()
            .await
            .map_err(|_| Error::Ssh("could not close remote stdin".into()))?;
        self.collect(&mut channel, cancel).await
    }

    /// Close the connection after an abort. Errors are ignored because the
    /// caller is already unwinding.
    async fn abort(&self) {
        let _ = self
            .handle
            .disconnect(russh::Disconnect::ByApplication, "cancelled", "en")
            .await;
    }

    async fn collect(
        &self,
        channel: &mut russh::Channel<client::Msg>,
        cancel: &CancellationToken,
    ) -> Result<CommandOutput> {
        let deadline = tokio::time::Instant::now() + self.command_timeout;
        let mut output = CommandOutput::default();
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        let mut status = None;

        loop {
            tokio::select! {
                _ = cancel.cancelled() => {
                    self.abort().await;
                    return Err(Error::Cancelled);
                }
                _ = tokio::time::sleep_until(deadline) => {
                    let _ = self.handle
                        .disconnect(russh::Disconnect::ByApplication, "timeout", "en")
                        .await;
                    return Err(Error::Ssh("remote command timed out".into()));
                }
                message = channel.wait() => {
                    match message {
                        Some(ChannelMsg::Data { data }) => stdout.extend_from_slice(&data),
                        Some(ChannelMsg::ExtendedData { data, ext: 1 }) => {
                            stderr.extend_from_slice(&data);
                        }
                        Some(ChannelMsg::ExitStatus { exit_status }) => status = Some(exit_status),
                        // The exit status can arrive after EOF; keep draining
                        // until the channel closes.
                        Some(ChannelMsg::Eof) => {}
                        None => break,
                        _ => {}
                    }
                }
            }
        }

        output.status = status.unwrap_or(1);
        output.stdout = String::from_utf8_lossy(&stdout).into_owned();
        output.stderr = String::from_utf8_lossy(&stderr).into_owned();
        Ok(output)
    }

    /// Execute a command and turn a non-zero status into an error.
    pub async fn exec_checked(
        &self,
        command: &str,
        cancel: &CancellationToken,
    ) -> Result<CommandOutput> {
        let output = self.exec(command, cancel).await?;
        if output.status != 0 {
            return Err(Error::RemoteCommand {
                command: command.to_owned(),
                status: output.status,
                stdout: output.stdout,
                stderr: output.stderr,
            });
        }
        Ok(output)
    }

    pub async fn disconnect(self) -> Result<()> {
        self.handle
            .disconnect(russh::Disconnect::ByApplication, "done", "en")
            .await
            .map_err(|e| Error::Ssh(e.to_string()))
    }
}

async fn authenticate(handle: &mut Handle<ClientHandler>, config: &SshConfig) -> Result<()> {
    let result = match &config.auth {
        SshAuth::Password(password) => handle
            .authenticate_password(config.username.clone(), password.clone())
            .await
            .map_err(|e| Error::Ssh(format!("password authentication failed: {e}")))?,
        SshAuth::KeyFile { path, passphrase } => {
            let key = load_secret_key(path, passphrase.as_deref())
                .map_err(|e| Error::Ssh(format!("could not load key {}: {e}", path.display())))?;
            let hash_alg = handle
                .best_supported_rsa_hash()
                .await
                .map_err(|e| Error::Ssh(format!("could not negotiate RSA hash: {e}")))?
                .flatten();
            handle
                .authenticate_publickey(
                    config.username.clone(),
                    PrivateKeyWithHashAlg::new(Arc::new(key), hash_alg),
                )
                .await
                .map_err(|e| Error::Ssh(format!("key authentication failed: {e}")))?
        }
        SshAuth::KeyText { key, passphrase } => {
            let key = decode_secret_key(key, passphrase.as_deref())
                .map_err(|e| Error::Ssh(format!("could not parse pasted key: {e}")))?;
            let hash_alg = handle
                .best_supported_rsa_hash()
                .await
                .map_err(|e| Error::Ssh(format!("could not negotiate RSA hash: {e}")))?
                .flatten();
            handle
                .authenticate_publickey(
                    config.username.clone(),
                    PrivateKeyWithHashAlg::new(Arc::new(key), hash_alg),
                )
                .await
                .map_err(|e| Error::Ssh(format!("key authentication failed: {e}")))?
        }
        SshAuth::Agent => {
            return Err(Error::Ssh(
                "SSH agent authentication is not enabled in this build; use a key file or password"
                    .into(),
            ));
        }
    };

    if result.success() {
        Ok(())
    } else {
        Err(Error::AuthFailed {
            user: config.username.clone(),
            host: config.host.clone(),
        })
    }
}

/// Check that the remote side has the tools the deploy pipeline needs.
pub async fn check_prereqs(client: &SshClient, cancel: &CancellationToken) -> Result<PrereqReport> {
    let command = concat!(
        "missing=\"\"; ",
        "for c in sh tar gzip mktemp sha256sum; do ",
        "command -v \"$c\" >/dev/null 2>&1 || missing=\"$missing $c\"; ",
        "done; ",
        "printf 'uname=%s\\n' \"$(uname -s 2>/dev/null)\"; ",
        "printf 'uid=%s\\n' \"$(id -u 2>/dev/null)\"; ",
        "printf 'missing=%s\\n' \"$missing\""
    );
    let output = client.exec(command, cancel).await?;
    let mut report = PrereqReport {
        ok: output.status == 0,
        missing: Vec::new(),
        details: output.stdout.trim().to_owned(),
    };
    for line in output.stdout.lines() {
        if let Some(rest) = line.strip_prefix("missing=") {
            report.missing = rest.split_whitespace().map(str::to_owned).collect();
        }
    }
    report.ok = output.status == 0 && report.missing.is_empty();
    Ok(report)
}

/// Single-quote a value for POSIX shells.
pub fn shell_quote(value: &str) -> String {
    if value.is_empty() {
        return "''".into();
    }
    if value
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "/._-:@%+=,.".contains(c))
    {
        return value.to_owned();
    }
    format!("'{}'", value.replace('\'', "'\\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_simple_and_hostile_values() {
        assert_eq!(shell_quote("simple"), "simple");
        assert_eq!(shell_quote("/var/www/html"), "/var/www/html");
        assert_eq!(shell_quote("a b"), "'a b'");
        assert_eq!(shell_quote("a'b"), "'a'\\''b'");
        assert_eq!(shell_quote(""), "''");
    }

    #[test]
    fn auth_debug_redacts_secrets() {
        let auth = SshAuth::Password("hunter2".into());
        assert!(!format!("{auth:?}").contains("hunter2"));
        let auth = SshAuth::KeyText {
            key: "PRIVATE".into(),
            passphrase: Some("hunter2".into()),
        };
        let rendered = format!("{auth:?}");
        assert!(!rendered.contains("PRIVATE"));
        assert!(!rendered.contains("hunter2"));
    }
}
