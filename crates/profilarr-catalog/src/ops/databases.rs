//! Linked configuration databases.

use profilarr_core::models::{
    ConflictStrategy, CreateDatabaseInput, DatabaseId, DatabaseInstance, SyncTriggerResponse,
    UpdateDatabaseInput,
};
use profilarr_core::{ProfilarrClient, SecretString};
use serde::{Deserialize, Serialize};

use super::NoParams;
use crate::macros::{cli_shows, mcp_tools, spec};
use crate::{Column, Operation, Spec, View};

/// The columns a linked database shows.
const DATABASE: View = View::Table(&[
    Column::new("/id", "ID"),
    Column::new("/name", "Name"),
    Column::new("/repository_url", "Repository"),
    Column::new("/enabled", "Enabled"),
    Column::new("/sync_strategy", "Sync Minutes"),
    Column::new("/auto_pull", "Auto Pull"),
    Column::new("/is_private", "Private"),
    Column::new("/hasPat", "Has PAT"),
]);

/// Lists linked configuration databases.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct List;

impl Operation for List {
    type Params = NoParams;
    type Output = Vec<DatabaseInstance>;
    const SPEC: Spec = spec! {
        name: "list_databases",
        title: "List linked databases",
        about: "List linked configuration databases.",
        policy: READ,
        view: DATABASE,
        cli: ("databases", "list"),
        mcp: (
            "profilarr_list_databases",
            "List linked Profilarr configuration databases with credentials removed",
        ),
    };

    async fn call(
        client: &ProfilarrClient,
        NoParams {}: NoParams,
    ) -> profilarr_core::Result<Self::Output> {
        client.databases().list().await
    }
}

/// The linked database an operation targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "cli", derive(clap::Args))]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct DatabaseParams {
    /// Positive database identifier returned by the database list.
    pub id: DatabaseId,
}

/// The linked database a get tool shows, and in how much detail.
#[cfg(feature = "mcp")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DatabaseArgs {
    /// Positive database identifier returned by the database list.
    pub id: DatabaseId,
    /// Return the full model instead of the compact view.
    #[serde(default)]
    pub verbose: bool,
}

#[cfg(feature = "mcp")]
impl crate::mcp::Verbose for DatabaseArgs {
    type Params = DatabaseParams;

    fn split(self) -> (DatabaseParams, bool) {
        (DatabaseParams { id: self.id }, self.verbose)
    }
}

/// Shows one linked configuration database.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Get;

impl Operation for Get {
    type Params = DatabaseParams;
    type Output = DatabaseInstance;
    const SPEC: Spec = spec! {
        name: "get_database",
        title: "Get linked database",
        about: "Show one linked configuration database.",
        policy: READ,
        view: DATABASE,
        cli: ("databases", "get"),
        mcp: (
            "profilarr_get_database",
            "Get one linked Profilarr configuration database by positive id",
        ),
    };

    async fn call(
        client: &ProfilarrClient,
        params: DatabaseParams,
    ) -> profilarr_core::Result<Self::Output> {
        client.databases().get(params.id).await
    }
}

/// The `--help` text of `databases create --pat`.
#[cfg(feature = "cli")]
const CREATE_PAT_HELP: &str = "GitHub personal access token; needs a Git author name and email\n\nA token on the command line shows in process listings such as `ps`.";

/// The `--help` text of `databases update --pat`.
#[cfg(feature = "cli")]
const UPDATE_PAT_HELP: &str = "Replacement GitHub personal access token; needs a Git author name or email in the same update\n\nA token on the command line shows in process listings such as `ps`.";

/// The repository to link, and how to synchronize it.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "cli", derive(clap::Args))]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct CreateDatabaseParams {
    /// Unique display name.
    #[cfg_attr(feature = "cli", arg(long))]
    pub name: String,
    /// Git repository URL.
    #[cfg_attr(feature = "cli", arg(long))]
    pub repository_url: String,
    /// Branch to clone; omit to use the remote default, or `v2` for
    /// Dictionarry-Hub/database.
    #[cfg_attr(feature = "cli", arg(long))]
    pub branch: Option<String>,
    /// GitHub personal access token; needs a Git author name and email.
    #[cfg_attr(feature = "cli", arg(long = "pat", long_help = CREATE_PAT_HELP, value_parser = clap::builder::TypedValueParser::map(clap::builder::StringValueParser::new(), SecretString::from)))]
    #[cfg_attr(feature = "mcp", schemars(with = "Option<String>"))]
    pub personal_access_token: Option<SecretString>,
    /// Git author name, required with a personal access token.
    #[cfg_attr(feature = "cli", arg(long))]
    pub git_user_name: Option<String>,
    /// Git author email, required with a personal access token.
    #[cfg_attr(feature = "cli", arg(long))]
    pub git_user_email: Option<String>,
    /// Auto-sync interval in minutes; defaults to zero, manual only.
    #[cfg_attr(feature = "cli", arg(long, value_parser = clap::value_parser!(i64).range(0..)))]
    #[cfg_attr(feature = "mcp", schemars(range(min = 0)))]
    pub sync_strategy: Option<i64>,
    /// Pull repository updates automatically.
    #[cfg_attr(feature = "cli", arg(long))]
    #[serde(default)]
    pub auto_pull: bool,
    /// Force writes into local user operations; needs a personal access token.
    #[cfg_attr(feature = "cli", arg(long))]
    #[serde(default)]
    pub local_ops_enabled: bool,
    /// Conflict policy; omit for the server default. With a personal access
    /// token, an explicit policy requires local operations to be enabled.
    #[cfg_attr(feature = "cli", arg(long, value_enum))]
    pub conflict_strategy: Option<ConflictStrategy>,
}

impl From<CreateDatabaseParams> for CreateDatabaseInput {
    fn from(params: CreateDatabaseParams) -> Self {
        let mut input = Self::new(params.name, params.repository_url);
        input.branch = params.branch;
        input.personal_access_token = params.personal_access_token;
        input.git_user_name = params.git_user_name;
        input.git_user_email = params.git_user_email;
        if let Some(sync_strategy) = params.sync_strategy {
            input.sync_strategy = sync_strategy;
        }
        input.auto_pull = params.auto_pull;
        input.local_ops_enabled = params.local_ops_enabled;
        input.conflict_strategy = params.conflict_strategy;
        input
    }
}

/// Links and synchronously clones a configuration database.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Create;

impl Operation for Create {
    type Params = CreateDatabaseParams;
    type Output = DatabaseInstance;
    const SPEC: Spec = spec! {
        name: "create_database",
        title: "Create linked database",
        about: "Link and synchronously clone a configuration database.",
        long_about: "Link and synchronously clone a configuration database. Profilarr clones the remote repository before answering, under the transfer timeout; if the answer is lost, list databases before retrying.",
        policy: EXTERNAL_CREATE,
        view: DATABASE,
        cli: ("databases", "create"),
        mcp: (
            "profilarr_create_database",
            "Link and synchronously clone a Profilarr configuration database",
        ),
    };

    async fn call(
        client: &ProfilarrClient,
        params: CreateDatabaseParams,
    ) -> profilarr_core::Result<Self::Output> {
        client.databases().create(&params.into()).await
    }
}

/// The linked database to change, and the settings to replace.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "cli", derive(clap::Args))]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct UpdateDatabaseParams {
    /// Positive database identifier returned by the database list.
    pub id: DatabaseId,
    /// Replacement display name.
    #[cfg_attr(feature = "cli", arg(long))]
    pub name: Option<String>,
    /// Replacement GitHub personal access token; needs a Git author name or
    /// email in the same update.
    #[cfg_attr(feature = "cli", arg(long = "pat", long_help = UPDATE_PAT_HELP, value_parser = clap::builder::TypedValueParser::map(clap::builder::StringValueParser::new(), SecretString::from)))]
    #[cfg_attr(feature = "mcp", schemars(with = "Option<String>"))]
    pub personal_access_token: Option<SecretString>,
    /// Replacement Git author name.
    #[cfg_attr(feature = "cli", arg(long))]
    pub git_user_name: Option<String>,
    /// Replacement Git author email.
    #[cfg_attr(feature = "cli", arg(long))]
    pub git_user_email: Option<String>,
    /// Replacement auto-sync interval in minutes.
    #[cfg_attr(feature = "cli", arg(long, value_parser = clap::value_parser!(i64).range(0..)))]
    #[cfg_attr(feature = "mcp", schemars(range(min = 0)))]
    pub sync_strategy: Option<i64>,
    /// Replacement automatic-pull state.
    #[cfg_attr(feature = "cli", arg(long))]
    pub auto_pull: Option<bool>,
    /// Replacement local-operations state; enabling it needs a personal access
    /// token in the same update.
    #[cfg_attr(feature = "cli", arg(long))]
    pub local_ops_enabled: Option<bool>,
    /// Replacement conflict policy; with a personal access token it also needs
    /// local operations enabled in the same update.
    #[cfg_attr(feature = "cli", arg(long, value_enum))]
    pub conflict_strategy: Option<ConflictStrategy>,
}

impl From<UpdateDatabaseParams> for UpdateDatabaseInput {
    fn from(params: UpdateDatabaseParams) -> Self {
        Self {
            name: params.name,
            personal_access_token: params.personal_access_token,
            git_user_name: params.git_user_name,
            git_user_email: params.git_user_email,
            sync_strategy: params.sync_strategy,
            auto_pull: params.auto_pull,
            local_ops_enabled: params.local_ops_enabled,
            conflict_strategy: params.conflict_strategy,
        }
    }
}

/// Partially updates one linked configuration database.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Update;

impl Operation for Update {
    type Params = UpdateDatabaseParams;
    type Output = DatabaseInstance;
    const SPEC: Spec = spec! {
        name: "update_database",
        title: "Update linked database",
        about: "Partially update one linked configuration database.",
        policy: CLOSED_UPDATE,
        view: DATABASE,
        cli: ("databases", "update"),
        mcp: (
            "profilarr_update_database",
            "Partially update one linked Profilarr configuration database",
        ),
    };

    fn check(params: &UpdateDatabaseParams) -> profilarr_core::Result<()> {
        UpdateDatabaseInput::from(params.clone()).validate()
    }

    async fn call(
        client: &ProfilarrClient,
        params: UpdateDatabaseParams,
    ) -> profilarr_core::Result<Self::Output> {
        client.databases().update(params.id, &params.into()).await
    }
}

/// The database a delete unlinked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
pub struct DeletedDatabase {
    /// The unlinked database's identifier.
    pub id: DatabaseId,
    /// Always `true`: a failed delete is an error, not this output.
    pub deleted: bool,
}

/// Permanently unlinks one configuration database.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Delete;

impl Operation for Delete {
    type Params = DatabaseParams;
    type Output = DeletedDatabase;
    const SPEC: Spec = spec! {
        name: "delete_database",
        title: "Delete linked database",
        about: "Permanently unlink one configuration database.",
        policy: DELETE,
        view: View::Table(&[Column::new("/id", "ID"), Column::new("/deleted", "Deleted")]),
        cli: ("databases", "delete"),
        mcp: (
            "profilarr_delete_database",
            "Permanently unlink one Profilarr configuration database",
        ),
    };

    async fn call(
        client: &ProfilarrClient,
        params: DatabaseParams,
    ) -> profilarr_core::Result<Self::Output> {
        client.databases().delete(params.id).await?;
        Ok(DeletedDatabase {
            id: params.id,
            deleted: true,
        })
    }
}

/// Queues synchronization for one linked configuration database.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Sync;

impl Operation for Sync {
    type Params = DatabaseParams;
    type Output = SyncTriggerResponse;
    const SPEC: Spec = spec! {
        name: "sync_database",
        title: "Synchronize linked database",
        about: "Queue synchronization for one linked configuration database.",
        long_about: "Queue synchronization for one linked configuration database. Profilarr pulls from the remote repository in a job; follow the returned job id to see it finish.",
        policy: EXTERNAL_ACTION,
        view: View::Table(&[Column::new("/jobId", "Job ID")]),
        cli: ("databases", "sync"),
        mcp: (
            "profilarr_sync_database",
            "Queue synchronization for one linked Profilarr database; poll the returned job ID with profilarr_get_job",
        ),
    };

    async fn call(
        client: &ProfilarrClient,
        params: DatabaseParams,
    ) -> profilarr_core::Result<Self::Output> {
        client.databases().sync(params.id).await
    }
}

mcp_tools!(
    Create => "check with profilarr_list_databases",
    Update => "check with profilarr_get_database",
    Delete => "check with profilarr_list_databases",
    Sync => "check last_synced_at with profilarr_get_database";
    lists: List;
    gets: Get => DatabaseArgs
);

cli_shows!(List, Get);

#[cfg(feature = "cli")]
impl crate::cli::CliOperation for Create {
    type Args = CreateDatabaseParams;
    const EXAMPLES: Option<&'static str> = Some(
        "Examples:\n  profilarr databases create --name Community --repository-url https://github.com/example/database\n  profilarr databases create --name Mine --repository-url https://github.com/example/private --pat \"$TOKEN\" --git-user-name \"Your Name\" --git-user-email you@example.com --auto-pull",
    );
    const MAY_HAVE_RUN: Option<&'static str> = Some(
        "Profilarr may still have created the database; check with `profilarr databases list` before retrying",
    );

    fn params(args: &CreateDatabaseParams) -> CreateDatabaseParams {
        args.clone()
    }

    fn report(
        _args: &CreateDatabaseParams,
        output: &DatabaseInstance,
    ) -> profilarr_core::Result<crate::cli::Report> {
        Ok(crate::cli::Report::Receipt(crate::cli::Touched::Databases(
            output.id.into_iter().collect(),
        )))
    }
}

#[cfg(feature = "cli")]
impl crate::cli::CliOperation for Update {
    type Args = UpdateDatabaseParams;

    fn params(args: &UpdateDatabaseParams) -> UpdateDatabaseParams {
        args.clone()
    }

    fn report(
        args: &UpdateDatabaseParams,
        output: &DatabaseInstance,
    ) -> profilarr_core::Result<crate::cli::Report> {
        Ok(crate::cli::Report::Receipt(crate::cli::Touched::Databases(
            vec![output.id.unwrap_or(args.id)],
        )))
    }
}

#[cfg(feature = "cli")]
impl crate::cli::CliOperation for Delete {
    type Args = DatabaseParams;

    fn params(args: &DatabaseParams) -> DatabaseParams {
        *args
    }

    fn report(
        args: &DatabaseParams,
        _output: &DeletedDatabase,
    ) -> profilarr_core::Result<crate::cli::Report> {
        Ok(crate::cli::Report::Receipt(crate::cli::Touched::Databases(
            vec![args.id],
        )))
    }
}

#[cfg(feature = "cli")]
impl crate::cli::CliOperation for Sync {
    type Args = crate::cli::QueuedArgs<DatabaseParams>;
    const EXAMPLES: Option<&'static str> = Some(
        "Examples:\n  profilarr databases sync 3\n  profilarr databases sync 3 --wait --timeout 600",
    );
    const MAY_HAVE_RUN: Option<&'static str> = Some(
        "Profilarr may still have queued the sync; check with `profilarr status` before retrying",
    );

    fn params(args: &Self::Args) -> DatabaseParams {
        args.params
    }

    fn report(
        args: &Self::Args,
        output: &SyncTriggerResponse,
    ) -> profilarr_core::Result<crate::cli::Report> {
        Ok(crate::cli::Report::Queued {
            job_id: output.job_id,
            wait: args.wait.options()?,
        })
    }
}
