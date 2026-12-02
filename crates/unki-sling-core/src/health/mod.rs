//! Post-deploy health checks.

use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use crate::config::models::HealthSpec;
use crate::deploy::paths::validate_remote_root;
use crate::error::Result;
use crate::ssh::{SshClient, shell_quote};

/// Result of running all configured health checks.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealthReport {
    pub ok: bool,
    pub checks: Vec<HealthCheckResult>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealthCheckResult {
    pub name: String,
    pub ok: bool,
    pub detail: String,
}

impl HealthReport {
    pub fn failures(&self) -> impl Iterator<Item = &HealthCheckResult> {
        self.checks.iter().filter(|check| !check.ok)
    }

    pub fn summary(&self) -> String {
        if self.checks.is_empty() {
            return "no health checks".into();
        }
        let failed = self.failures().count();
        if failed == 0 {
            format!("{} health check(s) passed", self.checks.len())
        } else {
            format!("{failed} health check(s) failed")
        }
    }
}

/// Run the health checks defined on a target.
pub async fn run(
    client: Option<&SshClient>,
    spec: &HealthSpec,
    remote_root: &str,
    cancel: &CancellationToken,
) -> Result<HealthReport> {
    let mut report = HealthReport {
        ok: true,
        checks: Vec::new(),
    };

    if let Some(url) = spec
        .http_url
        .as_deref()
        .filter(|url| !url.trim().is_empty())
    {
        let result = check_http(url, spec.expected_status, spec.timeout_secs).await;
        report.ok &= result.ok;
        report.checks.push(result);
    }

    if let Some(command) = spec
        .remote_command
        .as_deref()
        .filter(|command| !command.trim().is_empty())
    {
        let result = match client {
            None => HealthCheckResult {
                name: "remote command".into(),
                ok: false,
                detail: "no SSH session available".into(),
            },
            Some(client) => {
                validate_remote_root(remote_root)?;
                let rendered = command.replace("{remote_path}", &shell_quote(remote_root));
                let full = format!(
                    "cd {} && sh -lc {}",
                    shell_quote(remote_root),
                    shell_quote(&rendered)
                );
                let output = client.exec(&full, cancel).await?;
                HealthCheckResult {
                    name: "remote command".into(),
                    ok: output.status == 0,
                    detail: if output.status == 0 {
                        output.stdout.trim().to_owned()
                    } else {
                        format!(
                            "exit {}: {}",
                            output.status,
                            truncate(output.stderr.trim(), 400)
                        )
                    },
                }
            }
        };
        report.ok &= result.ok;
        report.checks.push(result);
    }

    Ok(report)
}

async fn check_http(url: &str, expected: Option<u16>, timeout_secs: u64) -> HealthCheckResult {
    let client = match reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(timeout_secs.max(1)))
        .build()
    {
        Ok(client) => client,
        Err(err) => {
            return HealthCheckResult {
                name: "http".into(),
                ok: false,
                detail: format!("could not build HTTP client: {err}"),
            };
        }
    };

    match client.get(url).send().await {
        Ok(response) => {
            let status = response.status().as_u16();
            let ok = match expected {
                Some(expected) => status == expected,
                None => (200..400).contains(&status),
            };
            HealthCheckResult {
                name: "http".into(),
                ok,
                detail: format!("{url} returned {status}"),
            }
        }
        Err(err) => HealthCheckResult {
            name: "http".into(),
            ok: false,
            detail: format!("{url}: {err}"),
        },
    }
}

fn truncate(value: &str, limit: usize) -> String {
    if value.len() <= limit {
        value.to_owned()
    } else {
        format!("{}…", &value[..limit])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_spec_passes() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let report = runtime
            .block_on(run(
                None,
                &HealthSpec::default(),
                "/srv/app",
                &CancellationToken::new(),
            ))
            .unwrap();
        assert!(report.ok);
        assert!(report.checks.is_empty());
    }
}
