//! The CLI-only argument types.

use std::time::Duration;

use profilarr_core::JobWaitOptions;

use crate::cli::WaitFlags;

fn flags(wait: bool, poll_interval: Option<u64>, timeout: Option<u64>) -> WaitFlags {
    WaitFlags {
        wait,
        poll_interval,
        timeout,
    }
}

#[test]
#[expect(
    clippy::assertions_on_result_states,
    reason = "these cases assert rejection without depending on error details"
)]
fn wait_options_inherit_each_unset_default() {
    let defaults = JobWaitOptions::default();
    for poll in [None, Some(7)] {
        for timeout in [None, Some(19)] {
            let options = flags(true, poll, timeout).options().unwrap().unwrap();
            assert_eq!(
                options.poll_interval(),
                poll.map_or(defaults.poll_interval(), Duration::from_secs)
            );
            assert_eq!(
                options.timeout(),
                timeout.map_or(defaults.timeout(), Duration::from_secs)
            );
        }
    }
    assert!(flags(true, Some(0), None).options().is_err());
    assert!(flags(true, None, Some(0)).options().is_err());
}

#[test]
fn without_wait_there_are_no_options() {
    assert_eq!(flags(false, Some(7), Some(19)).options().unwrap(), None);
}

#[test]
fn only_an_unhealthy_report_fails_the_health_check() {
    use profilarr_core::models::{HealthCheckResponse, HealthStatus};

    use crate::cli::{CliOperation, Report};
    use crate::ops::NoParams;
    use crate::ops::system::Health;

    for (status, expected) in [
        (HealthStatus::Healthy, Report::Show),
        (HealthStatus::Degraded, Report::Show),
        (
            HealthStatus::Unhealthy,
            Report::Failed("Profilarr reports status unhealthy"),
        ),
    ] {
        let report = HealthCheckResponse {
            status,
            ..HealthCheckResponse::default()
        };
        assert_eq!(Health::report(&NoParams {}, &report).unwrap(), expected);
    }
}

#[test]
#[expect(
    clippy::assertions_on_result_states,
    reason = "these cases assert acceptance or rejection without depending on error details"
)]
fn an_upload_is_checked_by_its_file_name_alone() {
    use crate::cli::CliOperation;
    use crate::ops::backups::{Upload, UploadParams};

    let check = |path: &str| Upload::check(&UploadParams { path: path.into() });
    assert!(check("/nowhere/backup-1.tar.gz").is_ok());
    assert!(check("/nowhere/archive.zip").is_err());
}

#[test]
fn settings_update_passes_its_arguments_through() {
    use profilarr_core::models::BackupSchedule;

    use crate::cli::CliOperation;
    use crate::ops::backups::{UpdateSettings, UpdateSettingsParams};

    let args = UpdateSettingsParams {
        schedule: Some(BackupSchedule::Weekly),
        retention_days: Some(30),
        enabled: Some(false),
    };
    assert_eq!(UpdateSettings::params(&args), args);
}
