//! Compile-time checks that the client can move across threads and that its
//! futures can be spawned on a multi-threaded runtime.

use super::{JobWaitOptions, ProfilarrClient};
use crate::Method;
use crate::models::{AnnouncementId, BackupName, BackupUploadName, DatabaseId, JobId};

const fn client_is_shareable<T: Send + Sync + Clone + 'static>() {}

const _: () = client_is_shareable::<ProfilarrClient>();

fn future_is_send<T: Send>(_future: T) {}

const _: fn(&ProfilarrClient, DatabaseId, JobId, &AnnouncementId, &BackupName, &BackupUploadName) =
    |client, database, job, announcement, backup, upload| {
        future_is_send(client.system().health());
        future_is_send(client.arr().list());
        future_is_send(client.databases().get(database));
        future_is_send(client.jobs().wait(job, JobWaitOptions::default()));
        future_is_send(client.backups().download(backup, &mut tokio::io::sink()));
        future_is_send(client.backups().upload(upload, tokio::io::empty(), 0));
        future_is_send(client.announcements().get(announcement));
        future_is_send(
            client
                .request(Method::GET, ["api"])
                .send::<serde_json::Value>(),
        );
    };
