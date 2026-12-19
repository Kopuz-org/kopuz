//! Snapshot reads and conditional writes shared by every snapshot kind.

use api::ApiError;
use hub_proto::tonic::Code;
use hub_proto::v1::sync_service_client::SyncServiceClient;
use hub_proto::v1::{GetSnapshotRequest, PutSnapshotRequest, SnapshotMeta, SnapshotResponse};

use super::{HubService, authed_request};

/// How many times a writer refetches and merges after losing a conditional
/// write before it gives up until the next sync.
pub(crate) const CONFLICT_RETRIES: usize = 3;

pub(crate) async fn get(hub: &HubService, kind: &str) -> Result<SnapshotResponse, ApiError> {
    hub.authed_channel_rpc(|channel, token| {
        let kind = kind.to_owned();
        async move {
            let req = authed_request(GetSnapshotRequest { kind }, &token)?;
            SyncServiceClient::new(channel)
                .get_snapshot(req)
                .await
                .map(|r| r.into_inner())
        }
    })
    .await
}

/// The guard to send for a write that replaces `seen`: the stored row's
/// timestamp, or none when there was no row, because the hub refuses a
/// conditional write against a missing snapshot.
pub(crate) fn expected_from(seen: &SnapshotResponse) -> Option<u64> {
    seen.meta
        .as_ref()
        .filter(|_| seen.found)
        .map(|meta| u64::try_from(meta.updated_at_unix_ms).unwrap_or(0))
}

/// Writes `payload`; `Ok(None)` means another device wrote the snapshot since
/// it was read and the caller should refetch, merge and retry. A hub older
/// than the guard ignores the field and overwrites unconditionally.
pub(crate) async fn put(
    hub: &HubService,
    payload: PutSnapshotRequest,
) -> Result<Option<SnapshotMeta>, ApiError> {
    hub.authed_channel_rpc(|channel, token| {
        let payload = payload.clone();
        async move {
            let req = authed_request(payload, &token)?;
            match SyncServiceClient::new(channel).put_snapshot(req).await {
                Ok(meta) => Ok(Some(meta.into_inner())),
                Err(status) if status.code() == Code::Aborted => Ok(None),
                Err(status) => Err(status),
            }
        }
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_snapshot_writes_unconditionally() {
        assert_eq!(expected_from(&SnapshotResponse::default()), None);
        let found = SnapshotResponse {
            found: true,
            meta: Some(SnapshotMeta {
                updated_at_unix_ms: 1_760_000_000_123,
                ..Default::default()
            }),
            ..Default::default()
        };
        assert_eq!(expected_from(&found), Some(1_760_000_000_123));
    }
}
