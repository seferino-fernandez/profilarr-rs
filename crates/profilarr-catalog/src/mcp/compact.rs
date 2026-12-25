//! Compact views: what a list or get tool returns unless the caller asks for
//! the full model with `verbose`.

use std::borrow::Cow;

use jiff::Timestamp;
use profilarr_core::models::{
    AnnouncementDetail, AnnouncementId, AnnouncementSeverity, AnnouncementSummary, ArrInstance,
    ArrInstanceId, ArrType, BackupFile, DatabaseId, DatabaseInstance, JobId, JobResponse,
    JobRunStatus, JobStatus, StatusAnnouncements, StatusArr, StatusBackups, StatusDatabase,
    StatusJobs, StatusResponse,
};
use schemars::generate::SchemaGenerator;
use schemars::{JsonSchema, Schema, json_schema};
use serde::Serialize;
use serde_json::Value;

/// A full model with a compact view.
pub trait Compact: Serialize + JsonSchema + Send {
    /// The compact view.
    type View: Serialize + JsonSchema + Send;

    /// The compact view of the model.
    fn compact(self) -> Self::View;
}

/// A tool result in its compact view `C` or as the full model `F`.
///
/// Its schema accepts either. The full model's schema carries no
/// descriptions: the compact view documents the fields, and the full model
/// is only returned on request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum Shaped<C, F> {
    /// The compact view.
    Compact(C),
    /// The full model.
    Full(Box<F>),
}

impl<F: Compact> Shaped<F::View, F> {
    /// `model` as the full model when `verbose` is set, otherwise as its
    /// compact view.
    pub fn new(model: F, verbose: bool) -> Self {
        if verbose {
            Self::Full(Box::new(model))
        } else {
            Self::Compact(model.compact())
        }
    }
}

impl<C: JsonSchema, F: JsonSchema> JsonSchema for Shaped<C, F> {
    fn schema_name() -> Cow<'static, str> {
        format!("{}View", F::schema_name()).into()
    }

    fn schema_id() -> Cow<'static, str> {
        format!(
            "{}::Shaped<{}, {}>",
            module_path!(),
            C::schema_id(),
            F::schema_id()
        )
        .into()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        let compact = generator.subschema_for::<C>();
        let full = undocumented::<F>(generator);
        json_schema!({"type": "object", "anyOf": [compact, full]})
    }
}

/// The schema of `F` without descriptions, its definitions added to
/// `generator`'s unless already there.
fn undocumented<F: JsonSchema>(generator: &mut SchemaGenerator) -> Value {
    let mut root = generator
        .settings()
        .clone()
        .into_generator()
        .into_root_schema_for::<F>()
        .to_value();
    strip_descriptions(&mut root);
    if let Value::Object(map) = &mut root {
        map.remove("$schema");
        if let Some(Value::Object(definitions)) = map.remove("$defs") {
            let known = generator.definitions_mut();
            for (name, definition) in definitions {
                known.entry(name).or_insert(definition);
            }
        }
    }
    root
}

/// Removes every schema `description` under `schema`, leaving a property
/// named `description` in place.
fn strip_descriptions(schema: &mut Value) {
    match schema {
        Value::Object(map) => {
            if map.get("description").is_some_and(Value::is_string) {
                map.remove("description");
            }
            for (key, value) in map.iter_mut() {
                if key == "properties"
                    && let Value::Object(properties) = value
                {
                    properties.values_mut().for_each(strip_descriptions);
                } else {
                    strip_descriptions(value);
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(strip_descriptions),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
    }
}

/// A linked database's identity and synchronization settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct CompactDatabase {
    /// Database identifier.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<DatabaseId>,
    /// Unique display name.
    pub name: String,
    /// Git repository URL.
    pub repository_url: String,
    /// Whether the database takes part in synchronization.
    pub enabled: bool,
    /// Whether repository updates are pulled automatically.
    pub auto_pull: bool,
    /// Auto-sync interval in minutes; zero is manual only.
    pub sync_strategy: i64,
    /// The last successful synchronization.
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "profilarr_core::models::timestamp::option::serialize"
    )]
    #[schemars(with = "Option<String>", extend("format" = "date-time"))]
    pub last_synced_at: Option<Timestamp>,
    /// Whether a personal access token is stored.
    #[serde(rename = "hasPat")]
    pub has_pat: bool,
}

impl Compact for DatabaseInstance {
    type View = CompactDatabase;

    fn compact(self) -> CompactDatabase {
        CompactDatabase {
            id: self.id,
            name: self.name,
            repository_url: self.repository_url,
            enabled: self.enabled,
            auto_pull: self.auto_pull,
            sync_strategy: self.sync_strategy,
            last_synced_at: self.last_synced_at,
            has_pat: self.has_pat,
        }
    }
}

/// A job's queue state and the outcome of its latest run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CompactJob {
    /// Job identifier.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<JobId>,
    /// Backend operation, such as `backup.create`.
    pub job_type: String,
    /// Current queue state.
    pub status: JobStatus,
    /// The latest completed run.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<CompactJobRun>,
    /// When the latest run finished.
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "profilarr_core::models::timestamp::option::serialize"
    )]
    #[schemars(with = "Option<String>", extend("format" = "date-time"))]
    pub finished_at: Option<Timestamp>,
}

/// How a job's latest run ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct CompactJobRun {
    /// Run outcome.
    pub status: JobRunStatus,
}

impl Compact for JobResponse {
    type View = CompactJob;

    fn compact(self) -> CompactJob {
        CompactJob {
            id: self.id,
            job_type: self.job_type,
            status: self.status,
            result: self.result.map(|run| CompactJobRun { status: run.status }),
            finished_at: self.finished_at,
        }
    }
}

/// A connected Radarr or Sonarr instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct CompactArrInstance {
    /// Instance identifier.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<ArrInstanceId>,
    /// Display name.
    pub name: String,
    /// Application family.
    #[serde(rename = "type")]
    pub arr_type: ArrType,
    /// Base URL.
    pub url: String,
    /// Whether the instance takes part in synchronization.
    pub enabled: bool,
    /// Detected API version, such as `v3`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detected_api: Option<String>,
}

impl Compact for ArrInstance {
    type View = CompactArrInstance;

    fn compact(self) -> CompactArrInstance {
        CompactArrInstance {
            id: self.id,
            name: self.name,
            arr_type: self.arr_type,
            url: self.url,
            enabled: self.enabled,
            detected_api: self.detected_api,
        }
    }
}

/// A backup archive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct CompactBackup {
    /// Archive filename.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filename: Option<String>,
    /// When the archive was created.
    #[serde(serialize_with = "profilarr_core::models::timestamp::serialize")]
    #[schemars(with = "String", extend("format" = "date-time"))]
    pub created: Timestamp,
    /// Archive size in bytes.
    pub size: i64,
}

impl Compact for BackupFile {
    type View = CompactBackup;

    fn compact(self) -> CompactBackup {
        CompactBackup {
            filename: self.filename,
            created: self.created,
            size: self.size,
        }
    }
}

/// An announcement's headline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CompactAnnouncement {
    /// Announcement identifier.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<AnnouncementId>,
    /// Title.
    pub title: String,
    /// Urgency.
    pub severity: AnnouncementSeverity,
    /// When it was published.
    #[serde(serialize_with = "profilarr_core::models::timestamp::serialize")]
    #[schemars(with = "String", extend("format" = "date-time"))]
    pub published_at: Timestamp,
    /// When it was read; absent while unread.
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "profilarr_core::models::timestamp::option::serialize"
    )]
    #[schemars(with = "Option<String>", extend("format" = "date-time"))]
    pub read_at: Option<Timestamp>,
}

impl Compact for AnnouncementSummary {
    type View = CompactAnnouncement;

    fn compact(self) -> CompactAnnouncement {
        CompactAnnouncement {
            id: self.id,
            title: self.title,
            severity: self.severity,
            published_at: self.published_at,
            read_at: self.read_at,
        }
    }
}

/// An announcement with its body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CompactAnnouncementDetail {
    /// Announcement identifier.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<AnnouncementId>,
    /// Title.
    pub title: String,
    /// Urgency.
    pub severity: AnnouncementSeverity,
    /// When it was published.
    #[serde(serialize_with = "profilarr_core::models::timestamp::serialize")]
    #[schemars(with = "String", extend("format" = "date-time"))]
    pub published_at: Timestamp,
    /// Link to more information.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// Markdown body; absent when Profilarr could not fetch it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
}

impl Compact for AnnouncementDetail {
    type View = CompactAnnouncementDetail;

    fn compact(self) -> CompactAnnouncementDetail {
        CompactAnnouncementDetail {
            id: self.summary.id,
            title: self.summary.title,
            severity: self.summary.severity,
            published_at: self.summary.published_at,
            link: self.summary.link,
            body: self.body,
        }
    }
}

/// Aggregate status with one line per database and Arr instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct CompactStatus {
    /// Running Profilarr version.
    pub version: String,
    /// Uptime in seconds.
    pub uptime: i64,
    /// IANA timezone.
    pub timezone: String,
    /// Linked databases.
    pub databases: Vec<CompactStatusDatabase>,
    /// Connected Arr instances.
    pub arrs: Vec<CompactStatusArr>,
    /// Job queue counts.
    pub jobs: StatusJobs,
    /// Automatic-backup state.
    pub backups: StatusBackups,
    /// Unread announcements.
    pub announcements: StatusAnnouncements,
}

/// A linked database in the aggregate status.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CompactStatusDatabase {
    /// Database identifier.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<DatabaseId>,
    /// Display name.
    pub name: String,
    /// Whether it takes part in synchronization.
    pub enabled: bool,
    /// The last successful synchronization.
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "profilarr_core::models::timestamp::option::serialize"
    )]
    #[schemars(with = "Option<String>", extend("format" = "date-time"))]
    pub last_synced_at: Option<Timestamp>,
}

/// A connected Arr instance in the aggregate status.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct CompactStatusArr {
    /// Instance identifier.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<ArrInstanceId>,
    /// Display name.
    pub name: String,
    /// Application family.
    #[serde(rename = "type")]
    pub arr_type: ArrType,
    /// Whether it takes part in synchronization.
    pub enabled: bool,
    /// Configuration drift; absent before the first drift check, and always
    /// absent on Profilarr 2.3.1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drift: Option<CompactStatusArrDrift>,
}

/// Whether an Arr instance's configuration drifted from Profilarr's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct CompactStatusArrDrift {
    /// Whether any configuration section drifted.
    pub drifted: bool,
}

impl From<StatusDatabase> for CompactStatusDatabase {
    fn from(database: StatusDatabase) -> Self {
        Self {
            id: database.id,
            name: database.name,
            enabled: database.enabled,
            last_synced_at: database.last_synced_at,
        }
    }
}

impl From<StatusArr> for CompactStatusArr {
    fn from(arr: StatusArr) -> Self {
        Self {
            id: arr.id,
            name: arr.name,
            arr_type: arr.arr_type,
            enabled: arr.enabled,
            drift: arr.drift.map(|drift| CompactStatusArrDrift {
                drifted: drift.drifted,
            }),
        }
    }
}

impl Compact for StatusResponse {
    type View = CompactStatus;

    fn compact(self) -> CompactStatus {
        CompactStatus {
            version: self.version,
            uptime: self.uptime,
            timezone: self.timezone,
            databases: self.databases.into_iter().map(Into::into).collect(),
            arrs: self.arrs.into_iter().map(Into::into).collect(),
            jobs: self.jobs,
            backups: self.backups,
            announcements: self.announcements,
        }
    }
}

#[cfg(test)]
mod tests {
    use profilarr_core::models::{DatabaseInstance, JobResponse};
    use schemars::JsonSchema;
    use serde_json::{Value, json};

    use super::{CompactDatabase, CompactJob, Shaped, strip_descriptions};
    use crate::mcp::Items;

    /// Two different shaped results side by side.
    #[derive(JsonSchema)]
    struct Both {
        _jobs: Items<Shaped<CompactJob, JobResponse>>,
        _database: Shaped<CompactDatabase, DatabaseInstance>,
    }

    fn schema() -> Value {
        schemars::generate::SchemaSettings::draft2020_12()
            .for_serialize()
            .into_generator()
            .into_root_schema_for::<Both>()
            .to_value()
    }

    #[test]
    fn a_shaped_schema_accepts_the_compact_view_or_the_undocumented_full_model() {
        let schema = schema();
        let definitions = &schema["$defs"];

        let view = &definitions["JobResponseView"];
        assert_eq!(view["type"], "object");
        assert_eq!(view["anyOf"][0], json!({"$ref": "#/$defs/CompactJob"}));
        let full = &view["anyOf"][1];
        assert_eq!(full["title"], "JobResponse");
        assert!(full["properties"]["jobType"].is_object(), "{full}");
        assert!(!full.to_string().contains("\"description\""), "{full}");
        assert!(
            !definitions["JobRunResult"]
                .to_string()
                .contains("\"description\"")
        );
        assert!(definitions["CompactJob"]["description"].is_string());
        let list = definitions["JobResponseViewList"]["properties"]
            .as_object()
            .unwrap();
        assert_eq!(list.keys().collect::<Vec<_>>(), ["items", "count"]);
        assert_eq!(
            list["items"]["items"],
            json!({"$ref": "#/$defs/JobResponseView"})
        );
        assert_eq!(
            definitions["DatabaseInstanceView"]["anyOf"][0],
            json!({"$ref": "#/$defs/CompactDatabase"})
        );
    }

    #[test]
    fn stripping_descriptions_keeps_a_property_named_description() {
        let mut schema = json!({
            "description": "a model",
            "properties": {
                "description": {"type": "string", "description": "its text"},
                "name": {"type": "string", "description": "its name"}
            },
            "$defs": {"Inner": {"description": "inner", "type": "object"}}
        });

        strip_descriptions(&mut schema);

        assert_eq!(
            schema,
            json!({
                "properties": {
                    "description": {"type": "string"},
                    "name": {"type": "string"}
                },
                "$defs": {"Inner": {"type": "object"}}
            })
        );
    }
}
