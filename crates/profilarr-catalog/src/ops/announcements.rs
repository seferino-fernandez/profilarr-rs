//! Bulletin announcements.

use profilarr_core::ProfilarrClient;
use profilarr_core::models::{AnnouncementDetail, AnnouncementId, AnnouncementSummary};
use serde::Deserialize;

use super::NoParams;
use crate::macros::{cli_shows, mcp_tools, spec};
use crate::{Column, Operation, Spec, View};

/// The columns an announcement summary shows.
const SUMMARY_COLUMNS: [Column; 5] = [
    Column::new("/id", "ID"),
    Column::new("/severity", "Severity"),
    Column::new("/title", "Title"),
    Column::new("/publishedAt", "Published"),
    Column::new("/readAt", "Read At"),
];

/// Lists visible announcement summaries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct List;

impl Operation for List {
    type Params = NoParams;
    type Output = Vec<AnnouncementSummary>;
    const SPEC: Spec = spec! {
        name: "list_announcements",
        title: "List Profilarr announcements",
        about: "List visible announcement summaries.",
        policy: READ,
        view: View::Table(&SUMMARY_COLUMNS),
        cli: ("announcements", "list"),
        mcp: (
            "profilarr_list_announcements",
            "List visible Profilarr bulletin announcements without fetching bodies or marking them read",
        ),
    };

    async fn call(
        client: &ProfilarrClient,
        NoParams {}: NoParams,
    ) -> profilarr_core::Result<Self::Output> {
        client.announcements().list().await
    }
}

/// The announcement to fetch.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "cli", derive(clap::Args))]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct AnnouncementParams {
    /// Announcement identifier returned by the announcement list.
    pub id: AnnouncementId,
}

/// The announcement a get tool shows, and in how much detail.
#[cfg(feature = "mcp")]
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AnnouncementArgs {
    /// Announcement identifier returned by the announcement list.
    pub id: AnnouncementId,
    /// Return the full model instead of the compact view.
    #[serde(default)]
    pub verbose: bool,
}

#[cfg(feature = "mcp")]
impl crate::mcp::Verbose for AnnouncementArgs {
    type Params = AnnouncementParams;

    fn split(self) -> (AnnouncementParams, bool) {
        (AnnouncementParams { id: self.id }, self.verbose)
    }
}

/// Fetches one announcement, marking it read server-side.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Get;

impl Operation for Get {
    type Params = AnnouncementParams;
    type Output = AnnouncementDetail;
    const SPEC: Spec = spec! {
        name: "get_announcement",
        title: "Get Profilarr announcement",
        about: "Fetch one announcement, marking it read server-side.",
        policy: CLOSED_UPDATE,
        view: View::Table(&[
            SUMMARY_COLUMNS[0],
            SUMMARY_COLUMNS[1],
            SUMMARY_COLUMNS[2],
            SUMMARY_COLUMNS[3],
            SUMMARY_COLUMNS[4],
            Column::new("/body", "Body"),
        ]),
        cli: ("announcements", "get"),
        mcp: (
            "profilarr_get_announcement",
            "Get one Profilarr announcement and mark it read server-side",
        ),
    };

    async fn call(
        client: &ProfilarrClient,
        params: AnnouncementParams,
    ) -> profilarr_core::Result<Self::Output> {
        client.announcements().get(&params.id).await
    }
}

mcp_tools!(; lists: List; gets: Get => AnnouncementArgs);

cli_shows!(List, Get);
