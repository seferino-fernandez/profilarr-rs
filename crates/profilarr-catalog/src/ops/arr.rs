//! Connected Radarr and Sonarr inventory.

use profilarr_core::ProfilarrClient;
use profilarr_core::models::ArrInstance;

use super::NoParams;
use crate::macros::{cli_shows, mcp_tools, spec};
use crate::{Column, Operation, Spec, View};

/// Lists connected Radarr and Sonarr instances.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct List;

impl Operation for List {
    type Params = NoParams;
    type Output = Vec<ArrInstance>;
    const SPEC: Spec = spec! {
        name: "list_arr_instances",
        title: "List connected Arr instances",
        about: "List connected Radarr and Sonarr instances.",
        policy: READ,
        view: View::Table(&[
            Column::new("/id", "ID"),
            Column::new("/name", "Name"),
            Column::new("/type", "Type"),
            Column::new("/detected_api", "Detected API"),
            Column::new("/url", "URL"),
            Column::new("/enabled", "Enabled"),
            Column::new("/library_refresh_interval", "Refresh Minutes"),
        ]),
        cli: ("arr-instances", "list"),
        mcp: (
            "profilarr_list_arr_instances",
            "List connected Radarr and Sonarr instances with secrets removed",
        ),
    };

    async fn call(
        client: &ProfilarrClient,
        NoParams {}: NoParams,
    ) -> profilarr_core::Result<Self::Output> {
        client.arr().list().await
    }
}

mcp_tools!(; lists: List);

cli_shows!(List);
