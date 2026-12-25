//! The CLI-only argument types.

use std::assert_matches;

use profilarr_core::Error;

use super::operations::assert_unset_values_inherit;
use crate::Operation;
use crate::cli::{CliOperation, Report, WaitFlags};
use crate::ops::NoParams;

fn flags(wait: bool, poll_interval: Option<u64>, timeout: Option<u64>) -> WaitFlags {
    WaitFlags {
        wait,
        poll_interval,
        timeout,
    }
}

#[test]
fn wait_options_inherit_each_unset_default() {
    assert_unset_values_inherit(|poll_interval, timeout| {
        let options = flags(true, poll_interval, timeout).options();
        options.unwrap().unwrap()
    });
}

#[test]
fn wait_options_reject_zero() {
    assert_matches!(
        flags(true, Some(0), None).options(),
        Err(Error::InvalidInput {
            field: "poll_interval",
            ..
        })
    );
    assert_matches!(
        flags(true, None, Some(0)).options(),
        Err(Error::InvalidInput {
            field: "timeout",
            ..
        })
    );
}

#[test]
fn without_wait_there_are_no_options() {
    assert_eq!(flags(false, Some(7), Some(19)).options().unwrap(), None);
}

#[test]
fn only_an_unhealthy_report_fails_the_health_check() {
    use profilarr_core::models::{HealthCheckResponse, HealthStatus};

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
fn an_upload_is_checked_by_its_file_name_alone() {
    use crate::ops::backups::{Upload, UploadParams};

    let check = |path: &str| Upload::check(&UploadParams { path: path.into() });
    check("/nowhere/backup-1.tar.gz").unwrap();
    assert_matches!(
        check("/nowhere/archive.zip"),
        Err(Error::InvalidInput { field: "path", .. })
    );
}

#[test]
fn settings_update_passes_its_arguments_through() {
    use profilarr_core::models::BackupSchedule;

    use crate::ops::backups::{UpdateSettings, UpdateSettingsParams};

    let args = UpdateSettingsParams {
        schedule: Some(BackupSchedule::Weekly),
        retention_days: Some(30),
        enabled: Some(false),
    };
    assert_eq!(UpdateSettings::params(&args), args);
}
