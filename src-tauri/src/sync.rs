//! Publishing local edits to Backlog (design §6.3): the I/O around `doc_sync_engine::plan_push`.

use std::future::Future;

use backlog_api::{Client, ContentUpdate, ContentUpdateCode, Document};
use doc_sync_engine::{PushPlan, Snapshot, plan_push};
use serde::Serialize;
use ts_rs::TS;

use crate::error::{CommandError, ErrorKind};
use crate::store::Store;

/// How many times a publish starts over when Backlog reports a concurrent edit.
const MAX_ATTEMPTS: usize = 3;

/// The Backlog calls that publishing makes. Tests use a fake.
pub trait DocumentApi {
    fn document(
        &self,
        id: &str,
    ) -> impl Future<Output = Result<Document, backlog_api::Error>> + Send;

    fn update_document_content(
        &self,
        id: &str,
        content: &str,
    ) -> impl Future<Output = Result<ContentUpdate, backlog_api::Error>> + Send;
}

impl DocumentApi for Client {
    fn document(
        &self,
        id: &str,
    ) -> impl Future<Output = Result<Document, backlog_api::Error>> + Send {
        Client::document(self, id)
    }

    fn update_document_content(
        &self,
        id: &str,
        content: &str,
    ) -> impl Future<Output = Result<ContentUpdate, backlog_api::Error>> + Send {
        Client::update_document_content(self, id, content)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum PublishOutcome {
    /// Backlog has the local edits, and the body it stored is the new base.
    Published,
    /// Backlog changed meanwhile. The local edits became a conflict copy, and Backlog's body is
    /// the new base.
    Conflict,
    /// There were no local edits, or Backlog already had them.
    NothingToSend,
    /// The connection dropped after the edits were sent, and Backlog's body has changed since,
    /// most likely by this publish. The local edits became a conflict copy, as in `Conflict`.
    Unconfirmed,
}

/// Publishes the local edits of a stored document. Fetching and sending happen back to back to
/// keep the window for a lost update short (design §6.4). Whatever happens, the local edits stay
/// in the store, are published, or become a conflict copy.
pub async fn publish(
    api: &impl DocumentApi,
    store: &Store,
    id: &str,
) -> Result<PublishOutcome, CommandError> {
    let doc = store.document(id)?.ok_or_else(CommandError::not_stored)?;
    if doc.read_only {
        return Err(CommandError::new(
            ErrorKind::InvalidInput,
            "the document is read-only",
        ));
    }
    let Some(local) = doc.local_plain else {
        return Ok(PublishOutcome::NothingToSend);
    };
    let base = Snapshot {
        plain: doc.base_plain.as_deref().unwrap_or_default(),
        updated: doc.base_updated.as_deref().unwrap_or_default(),
    };
    for _ in 0..MAX_ATTEMPTS {
        let remote = api.document(id).await?;
        // Without the current Markdown, an unchanged-looking remote may hold a body this app
        // cannot see, and sending would replace it.
        if remote.plain.is_none() {
            return Err(CommandError::new(
                ErrorKind::Api,
                "Backlog did not return this document's Markdown, so publishing could replace its content; nothing was sent",
            ));
        }
        let content = match plan_push(base, &local, snapshot(&remote)) {
            PushPlan::Send(content) => content,
            PushPlan::Conflict => {
                store.record_conflict(&remote, &local)?;
                return Ok(PublishOutcome::Conflict);
            }
            PushPlan::NothingToSend => {
                store.settle(&remote, &local)?;
                return Ok(PublishOutcome::NothingToSend);
            }
        };
        match api.update_document_content(id, &content).await {
            Ok(update) => {
                if update.document.id != id || update.document.plain.is_none() {
                    return Err(CommandError::new(
                        ErrorKind::Api,
                        "Backlog's update response did not include the expected document Markdown",
                    ));
                }
                store.settle(&update.document, &local)?;
                return Ok(match update.code {
                    None => PublishOutcome::Published,
                    Some(ContentUpdateCode::NoChange) => PublishOutcome::NothingToSend,
                });
            }
            // Backlog has no conditional update. A 409 says the document changed while it was
            // sent, so start over from the fetch.
            Err(e) if e.status() == Some(409) => continue,
            Err(e) if e.is_offline() => {
                return after_lost_response(api, store, id, &remote.updated, &content, &local)
                    .await?
                    .ok_or_else(|| e.into());
            }
            Err(e) => return Err(content_update_error(e)),
        }
    }
    Err(CommandError::new(
        ErrorKind::Api,
        "the document kept changing on Backlog while publishing; try again",
    ))
}

/// The update was sent but its response is lost, so it may or may not have been applied.
/// Fetches once more and settles only on what is certain; `None` means the update did not
/// apply, or Backlog still cannot be reached, and the edits stay as they are.
async fn after_lost_response(
    api: &impl DocumentApi,
    store: &Store,
    id: &str,
    updated_before: &str,
    sent: &str,
    local: &str,
) -> Result<Option<PublishOutcome>, CommandError> {
    let Ok(remote) = api.document(id).await else {
        return Ok(None);
    };
    if remote.updated == updated_before {
        return Ok(None);
    }
    if remote.plain.as_deref() == Some(sent) {
        store.settle(&remote, local)?;
        return Ok(Some(PublishOutcome::Published));
    }
    // Backlog normalizes what it stores, so a changed body is probably this publish, but it
    // could be someone else's save: keep the edits as a conflict copy to compare.
    store.record_conflict(&remote, local)?;
    Ok(Some(PublishOutcome::Unconfirmed))
}

fn content_update_error(error: backlog_api::Error) -> CommandError {
    if let backlog_api::Error::Api { errors, .. } = &error
        && !error.is_unauthorized()
        && let Some(detail) = errors
            .iter()
            .map(|item| item.more_info.trim())
            .find(|detail| !detail.is_empty())
    {
        return CommandError::new(ErrorKind::Api, format!("{error} ({detail})"));
    }
    error.into()
}

fn snapshot(doc: &Document) -> Snapshot<'_> {
    Snapshot {
        plain: doc.plain.as_deref().unwrap_or_default(),
        updated: &doc.updated,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use tauri::async_runtime::block_on;

    use super::*;
    use crate::commands::{SyncState, document_view};

    const T1: &str = "2026-11-20T01:00:00Z";
    const T2: &str = "2026-11-20T01:05:00Z";
    const T3: &str = "2026-11-20T01:10:00Z";

    /// How the fake answers the next content update.
    enum Reply {
        /// Stores the body with a trailing newline, as a stand-in for Backlog's normalization.
        Accept,
        NoChange,
        MissingMarkdown,
        RejectMarkdown,
        Fail(u16),
        /// Someone else saved this body first, then the update failed with 409.
        LoseRace(&'static str),
        /// Stores the body like `Accept`, then the connection drops before the response.
        LoseResponse,
        /// Stores the body exactly as sent, then the connection drops before the response.
        LoseResponseVerbatim,
        /// The connection drops before Backlog gets the update.
        LoseRequest,
        /// Stores the body like `Accept`, then Backlog becomes unreachable.
        LoseResponseAndGoOffline,
    }

    struct FakeBacklog {
        remote: Mutex<Document>,
        /// Replies to the next content updates; `Accept` once these run out.
        replies: Mutex<VecDeque<Reply>>,
        sent: Mutex<Vec<String>>,
        reads: AtomicUsize,
        offline: AtomicBool,
    }

    impl FakeBacklog {
        fn new(plain: &str, updated: &str) -> Self {
            Self {
                remote: Mutex::new(document(plain, updated)),
                replies: Mutex::default(),
                sent: Mutex::default(),
                reads: AtomicUsize::default(),
                offline: AtomicBool::default(),
            }
        }

        fn reply(self, replies: impl IntoIterator<Item = Reply>) -> Self {
            self.replies.lock().unwrap().extend(replies);
            self
        }

        fn sent(&self) -> Vec<String> {
            self.sent.lock().unwrap().clone()
        }
    }

    impl DocumentApi for FakeBacklog {
        fn document(
            &self,
            _id: &str,
        ) -> impl Future<Output = Result<Document, backlog_api::Error>> + Send {
            self.reads.fetch_add(1, Ordering::Relaxed);
            let doc = self.remote.lock().unwrap().clone();
            let offline = self.offline.load(Ordering::Relaxed);
            async move {
                if offline {
                    return Err(backlog_api::refused_connection().await);
                }
                Ok(doc)
            }
        }

        fn update_document_content(
            &self,
            _id: &str,
            content: &str,
        ) -> impl Future<Output = Result<ContentUpdate, backlog_api::Error>> + Send {
            self.sent.lock().unwrap().push(content.to_owned());
            let reply = self.replies.lock().unwrap().pop_front();
            let mut remote = self.remote.lock().unwrap();
            // A lost connection is answered with a real network error below; `result` is unused then.
            let mut lost = false;
            let result = match reply.unwrap_or(Reply::Accept) {
                Reply::LoseResponse => {
                    *remote = document(&format!("{content}\n"), T3);
                    lost = true;
                    Err(api_error(0))
                }
                Reply::LoseResponseVerbatim => {
                    *remote = document(content, T3);
                    lost = true;
                    Err(api_error(0))
                }
                Reply::LoseRequest => {
                    lost = true;
                    Err(api_error(0))
                }
                Reply::LoseResponseAndGoOffline => {
                    *remote = document(&format!("{content}\n"), T3);
                    self.offline.store(true, Ordering::Relaxed);
                    lost = true;
                    Err(api_error(0))
                }
                Reply::Accept => {
                    *remote = document(&format!("{content}\n"), T3);
                    Ok(ContentUpdate {
                        document: remote.clone(),
                        code: None,
                    })
                }
                Reply::NoChange => Ok(ContentUpdate {
                    document: remote.clone(),
                    code: Some(ContentUpdateCode::NoChange),
                }),
                Reply::MissingMarkdown => Ok(ContentUpdate {
                    document: Document {
                        plain: None,
                        ..remote.clone()
                    },
                    code: None,
                }),
                Reply::RejectMarkdown => Err(backlog_api::Error::Api {
                    status: 400,
                    errors: vec![backlog_api::ApiErrorItem {
                        code: 7,
                        message: "Invalid request".into(),
                        more_info: "This Markdown contains an unsupported block".into(),
                    }],
                }),
                Reply::Fail(status) => Err(api_error(status)),
                Reply::LoseRace(theirs) => {
                    *remote = document(theirs, T2);
                    Err(api_error(409))
                }
            };
            async move {
                if lost {
                    return Err(backlog_api::refused_connection().await);
                }
                result
            }
        }
    }

    fn document(plain: &str, updated: &str) -> Document {
        Document {
            id: "d1".into(),
            project_id: 1,
            title: "title".into(),
            plain: Some(plain.into()),
            created: T1.into(),
            updated: updated.into(),
        }
    }

    fn api_error(status: u16) -> backlog_api::Error {
        backlog_api::Error::Api {
            status,
            errors: Vec::new(),
        }
    }

    /// A store whose document `d1` has base "a" at T1 and the local edits "a b".
    fn edited_store() -> Store {
        let store = Store::open_in_memory().unwrap();
        store.put_document(&document("a", T1)).unwrap();
        store.save_local("d1", "a b").unwrap();
        store
    }

    #[test]
    fn publishes_the_edits_and_adopts_the_stored_body() {
        let store = edited_store();
        let backlog = FakeBacklog::new("a", T1);
        let outcome = block_on(publish(&backlog, &store, "d1")).unwrap();
        assert_eq!(outcome, PublishOutcome::Published);
        assert_eq!(backlog.sent(), ["a b"]);
        assert_eq!(backlog.reads.load(Ordering::Relaxed), 1);
        let view = document_view(&store, "d1").unwrap();
        assert_eq!(view.plain.as_deref(), Some("a b\n"));
        assert_eq!(view.updated.as_deref(), Some(T3));
        assert_eq!(view.local_plain, None);
        assert_eq!(view.state, SyncState::Synced);
    }

    #[test]
    fn remote_change_keeps_the_edits_as_a_conflict_copy() {
        let store = edited_store();
        let backlog = FakeBacklog::new("a c", T2);
        let outcome = block_on(publish(&backlog, &store, "d1")).unwrap();
        assert_eq!(outcome, PublishOutcome::Conflict);
        assert!(backlog.sent().is_empty());
        let view = document_view(&store, "d1").unwrap();
        assert_eq!(view.plain.as_deref(), Some("a c"));
        assert_eq!(view.local_plain, None);
        assert_eq!(view.state, SyncState::Conflict);
        assert_eq!(view.conflicts.len(), 1);
        assert_eq!(view.conflicts[0].local_plain, "a b");
        assert_eq!(view.conflicts[0].remote_plain, "a c");

        // The user reapplies the edits by hand, then marks the copy resolved.
        store.save_local("d1", "a b c").unwrap();
        assert_eq!(
            document_view(&store, "d1").unwrap().state,
            SyncState::Conflict
        );
        store.resolve_conflict("d1", view.conflicts[0].id).unwrap();
        assert_eq!(
            document_view(&store, "d1").unwrap().state,
            SyncState::Edited
        );
    }

    #[test]
    fn nothing_to_send_when_backlog_already_has_the_edits() {
        let store = edited_store();
        let backlog = FakeBacklog::new("a b", T2);
        let outcome = block_on(publish(&backlog, &store, "d1")).unwrap();
        assert_eq!(outcome, PublishOutcome::NothingToSend);
        assert!(backlog.sent().is_empty());
        let view = document_view(&store, "d1").unwrap();
        assert_eq!(view.updated.as_deref(), Some(T2));
        assert_eq!(view.state, SyncState::Synced);
    }

    #[test]
    fn refuses_to_publish_when_backlog_returns_no_markdown() {
        let store = Store::open_in_memory().unwrap();
        let empty = Document {
            plain: None,
            ..document("", T1)
        };
        store.put_document(&empty).unwrap();
        store.save_local("d1", "mine").unwrap();
        let backlog = FakeBacklog::new("", T1);
        *backlog.remote.lock().unwrap() = empty;
        let error = block_on(publish(&backlog, &store, "d1")).unwrap_err();
        assert!(matches!(error.kind, ErrorKind::Api));
        assert!(backlog.sent().is_empty());
        let view = document_view(&store, "d1").unwrap();
        assert_eq!(view.local_plain.as_deref(), Some("mine"));
    }

    #[test]
    fn a_lost_response_after_backlog_stored_the_edits_keeps_them_as_unconfirmed() {
        let store = edited_store();
        let backlog = FakeBacklog::new("a", T1).reply([Reply::LoseResponse]);
        let outcome = block_on(publish(&backlog, &store, "d1")).unwrap();
        assert_eq!(outcome, PublishOutcome::Unconfirmed);
        assert_eq!(backlog.sent(), ["a b"]);
        let view = document_view(&store, "d1").unwrap();
        assert_eq!(view.plain.as_deref(), Some("a b\n"));
        assert_eq!(view.local_plain, None);
        assert_eq!(view.conflicts.len(), 1);
        assert_eq!(view.conflicts[0].local_plain, "a b");
    }

    #[test]
    fn a_lost_response_is_published_when_backlog_has_exactly_the_edits() {
        let store = edited_store();
        let backlog = FakeBacklog::new("a", T1).reply([Reply::LoseResponseVerbatim]);
        let outcome = block_on(publish(&backlog, &store, "d1")).unwrap();
        assert_eq!(outcome, PublishOutcome::Published);
        let view = document_view(&store, "d1").unwrap();
        assert_eq!(view.plain.as_deref(), Some("a b"));
        assert_eq!(view.local_plain, None);
        assert_eq!(view.state, SyncState::Synced);
    }

    #[test]
    fn a_lost_request_keeps_the_edits_and_reports_offline() {
        let store = edited_store();
        let backlog = FakeBacklog::new("a", T1).reply([Reply::LoseRequest]);
        let error = block_on(publish(&backlog, &store, "d1")).unwrap_err();
        assert!(matches!(error.kind, ErrorKind::Offline));
        let view = document_view(&store, "d1").unwrap();
        assert_eq!(view.local_plain.as_deref(), Some("a b"));
        assert!(view.conflicts.is_empty());
    }

    #[test]
    fn a_lost_response_while_backlog_stays_unreachable_keeps_the_edits() {
        let store = edited_store();
        let backlog = FakeBacklog::new("a", T1).reply([Reply::LoseResponseAndGoOffline]);
        let error = block_on(publish(&backlog, &store, "d1")).unwrap_err();
        assert!(matches!(error.kind, ErrorKind::Offline));
        let view = document_view(&store, "d1").unwrap();
        assert_eq!(view.local_plain.as_deref(), Some("a b"));
        assert!(view.conflicts.is_empty());
    }

    #[test]
    fn nothing_to_send_without_edits() {
        let store = Store::open_in_memory().unwrap();
        store.put_document(&document("a", T1)).unwrap();
        let backlog = FakeBacklog::new("a", T1);
        let outcome = block_on(publish(&backlog, &store, "d1")).unwrap();
        assert_eq!(outcome, PublishOutcome::NothingToSend);
        assert!(backlog.sent().is_empty());
    }

    #[test]
    fn concurrent_edit_error_retries() {
        let store = edited_store();
        let backlog = FakeBacklog::new("a", T1).reply([Reply::Fail(409)]);
        let outcome = block_on(publish(&backlog, &store, "d1")).unwrap();
        assert_eq!(outcome, PublishOutcome::Published);
        assert_eq!(backlog.sent(), ["a b", "a b"]);
    }

    #[test]
    fn retry_starts_over_from_the_fetch() {
        let store = edited_store();
        let backlog = FakeBacklog::new("a", T1).reply([Reply::LoseRace("a c")]);
        let outcome = block_on(publish(&backlog, &store, "d1")).unwrap();
        assert_eq!(outcome, PublishOutcome::Conflict);
        assert_eq!(backlog.sent(), ["a b"]);
        let view = document_view(&store, "d1").unwrap();
        assert_eq!(view.conflicts[0].remote_plain, "a c");
    }

    #[test]
    fn gives_up_after_three_concurrent_edit_errors_and_keeps_the_edits() {
        let store = edited_store();
        let backlog = FakeBacklog::new("a", T1).reply([409, 409, 409, 409].map(Reply::Fail));
        let error = block_on(publish(&backlog, &store, "d1")).unwrap_err();
        assert!(matches!(error.kind, ErrorKind::Api));
        assert_eq!(backlog.sent().len(), MAX_ATTEMPTS);
        let view = document_view(&store, "d1").unwrap();
        assert_eq!(view.local_plain.as_deref(), Some("a b"));
        assert_eq!(view.state, SyncState::Edited);
    }

    #[test]
    fn other_errors_do_not_retry_and_keep_the_edits() {
        let store = edited_store();
        let backlog = FakeBacklog::new("a", T1).reply([Reply::Fail(403)]);
        let error = block_on(publish(&backlog, &store, "d1")).unwrap_err();
        assert!(matches!(error.kind, ErrorKind::Api));
        assert_eq!(backlog.sent(), ["a b"]);
        let view = document_view(&store, "d1").unwrap();
        assert_eq!(view.local_plain.as_deref(), Some("a b"));
    }

    #[test]
    fn no_change_uses_the_returned_body_and_clears_the_draft() {
        let store = edited_store();
        store.save_local("d1", "a\n").unwrap();
        let backlog = FakeBacklog::new("a", T1).reply([Reply::NoChange]);
        let outcome = block_on(publish(&backlog, &store, "d1")).unwrap();
        assert_eq!(outcome, PublishOutcome::NothingToSend);
        assert_eq!(backlog.sent(), ["a\n"]);
        assert_eq!(backlog.reads.load(Ordering::Relaxed), 1);
        let view = document_view(&store, "d1").unwrap();
        assert_eq!(view.plain.as_deref(), Some("a"));
        assert_eq!(view.local_plain, None);
        assert_eq!(view.state, SyncState::Synced);
    }

    #[test]
    fn incomplete_or_rejected_update_keeps_the_draft() {
        for (reply, reason) in [
            (Reply::MissingMarkdown, "expected document Markdown"),
            (
                Reply::RejectMarkdown,
                "This Markdown contains an unsupported block",
            ),
        ] {
            let store = edited_store();
            let backlog = FakeBacklog::new("a", T1).reply([reply]);
            let error = block_on(publish(&backlog, &store, "d1")).unwrap_err();
            assert!(error.message.contains(reason), "{}", error.message);
            let view = document_view(&store, "d1").unwrap();
            assert_eq!(view.plain.as_deref(), Some("a"));
            assert_eq!(view.local_plain.as_deref(), Some("a b"));
            assert_eq!(view.state, SyncState::Edited);
        }
    }
}
