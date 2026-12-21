//! Synchronous, host-agnostic lifecycle. No CAD implementation, credentials,
//! network access or inferred confirmation. The owning host is authoritative.
use crate::{semantics::check_intent_against_context, types::*};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Draft<I = ArrayIntent> {
    pub id: String,
    pub binding: Snapshot,
    pub intent: I,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_body_id: Option<String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HostConfirmationEvent {
    pub token: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Confirmation {
    pub request_id: String,
    pub draft_id: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RequestRef {
    pub request_id: String,
    pub session: String,
    pub document: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CommitReceipt {
    pub request_id: String,
    pub session: String,
    pub document: String,
    pub base_revision: u64,
    pub revision: u64,
    pub history_id: String,
    pub created: Vec<String>,
    pub updated: Vec<String>,
    pub removed: Vec<String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum CommitStatus {
    Committed { receipt: CommitReceipt },
    Rejected { code: ErrorCode, message: String },
    Pending,
    Unknown,
}
#[derive(Debug, Clone, PartialEq)]
pub enum InspectionTarget<I = ArrayIntent> {
    Draft(Draft<I>),
    Committed(CommitReceipt),
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Inspection {
    pub session: String,
    pub document: String,
    pub revision: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft_id: Option<String>,
    pub facts: Value,
}
/// Host must validate the trusted UI token; no caller token alone authorizes
/// writes. Commit must recheck binding and permission atomically, deduplicate
/// request/content before consuming the draft, and preserve its original
/// status. Authorize never writes geometry. Transport errors at commit are
/// ambiguous and never themselves establish rejection.
pub trait HostPort<I = ArrayIntent> {
    fn capabilities(&mut self) -> Result<Capability>;
    fn snapshot(&mut self) -> Result<Snapshot>;
    fn preview(&mut self, intent: &I, binding: &Snapshot) -> Result<Draft<I>>;
    fn inspect(&mut self, target: &InspectionTarget<I>) -> Result<Inspection>;
    fn cancel(&mut self, draft: &Draft<I>) -> Result<()>;
    fn authorize(
        &mut self,
        draft: &Draft<I>,
        event: &HostConfirmationEvent,
    ) -> Result<Confirmation>;
    fn commit(&mut self, draft: &Draft<I>, confirmation: &Confirmation) -> Result<CommitStatus>;
    fn status(&mut self, request: &RequestRef) -> Result<CommitStatus>;
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum HostState<I = ArrayIntent> {
    Idle,
    Previewing,
    AwaitingConfirmation {
        draft: Draft<I>,
    },
    Submitting,
    Unknown {
        request: RequestRef,
    },
    Rejected {
        code: ErrorCode,
        message: String,
    },
    Committed {
        receipt: CommitReceipt,
        verified: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message: Option<String>,
    },
    Cancelled,
}
struct Active<I> {
    draft: Draft<I>,
    capability: Capability,
}
struct Pending<I> {
    active: Active<I>,
    request: RequestRef,
}
fn fail(code: ErrorCode, message: impl Into<String>) -> Fault {
    Fault::new(code, message)
}
fn text(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= 4096 && !s.contains('\0')
}
// Sealed: only workspace-supported intents can enter lifecycle dispatch.
mod sealed {
    pub trait Sealed {}
}
pub trait LifecycleIntent: sealed::Sealed + Clone + PartialEq {
    fn validate_context(&self, c: &Capability, s: &Snapshot) -> Result<()>;
    fn valid_selected_body(&self, id: Option<&str>) -> bool;
    fn matches_effect(&self, id: Option<&str>, r: &CommitReceipt) -> bool;
}
impl sealed::Sealed for ArrayIntent {}
impl LifecycleIntent for ArrayIntent {
    fn validate_context(&self, c: &Capability, s: &Snapshot) -> Result<()> {
        check_intent_against_context(self, c, s).map(|_| ())
    }
    fn valid_selected_body(&self, id: Option<&str>) -> bool {
        id.is_none()
    }
    fn matches_effect(&self, _: Option<&str>, r: &CommitReceipt) -> bool {
        self.total_including_source.checked_sub(1) == Some(r.created.len() as u64)
            && r.updated.is_empty()
            && r.removed.is_empty()
    }
}
impl sealed::Sealed for crate::move_contract::MoveIntent {}
impl LifecycleIntent for crate::move_contract::MoveIntent {
    fn validate_context(&self, c: &Capability, s: &Snapshot) -> Result<()> {
        crate::move_semantics::check_move_against_context(self, c, s).map(|_| ())
    }
    fn valid_selected_body(&self, id: Option<&str>) -> bool {
        id.is_some_and(text)
    }
    fn matches_effect(&self, id: Option<&str>, r: &CommitReceipt) -> bool {
        r.created.is_empty()
            && r.removed.is_empty()
            && r.updated.len() == 1
            && Some(r.updated[0].as_str()) == id
    }
}
impl sealed::Sealed for crate::edit_intent::EditIntent {}
impl LifecycleIntent for crate::edit_intent::EditIntent {
    fn validate_context(&self, c: &Capability, s: &Snapshot) -> Result<()> {
        match self {
            Self::Array(i) => i.validate_context(c, s),
            Self::Move(i) => i.validate_context(c, s),
        }
    }
    fn valid_selected_body(&self, id: Option<&str>) -> bool {
        match self {
            Self::Array(i) => i.valid_selected_body(id),
            Self::Move(i) => i.valid_selected_body(id),
        }
    }
    fn matches_effect(&self, id: Option<&str>, r: &CommitReceipt) -> bool {
        match self {
            Self::Array(i) => i.matches_effect(id, r),
            Self::Move(i) => i.matches_effect(id, r),
        }
    }
}
fn valid_receipt<I: LifecycleIntent>(receipt: &CommitReceipt, p: &Pending<I>) -> bool {
    let ids = receipt
        .created
        .iter()
        .chain(&receipt.updated)
        .chain(&receipt.removed);
    receipt.request_id == p.request.request_id
        && receipt.session == p.request.session
        && receipt.document == p.request.document
        && receipt.base_revision == p.active.draft.binding.revision
        && receipt.base_revision.checked_add(1) == Some(receipt.revision)
        && receipt.revision <= MAX_SAFE_INTEGER
        && text(&receipt.history_id)
        && ids.clone().all(|s| text(s))
        && ids.clone().collect::<std::collections::BTreeSet<_>>().len() == ids.count()
        && p.active
            .draft
            .intent
            .matches_effect(p.active.draft.selected_body_id.as_deref(), receipt)
}

/// Owned synchronous state transitions. The caller cannot interleave a second
/// call through the same mutable lifecycle while a host operation runs.
/// Separate controllers still require authoritative host-side deduplication.
pub struct HostLifecycle<H, V, I = ArrayIntent> {
    host: H,
    verify: V,
    state: HostState<I>,
    active: Option<Active<I>>,
    pending: Option<Pending<I>>,
}
impl<
        I: LifecycleIntent,
        H: HostPort<I>,
        V: FnMut(&Inspection, &I, &Snapshot, &InspectionTarget<I>) -> Result<()>,
    > HostLifecycle<H, V, I>
{
    pub fn new(host: H, verify: V) -> Self {
        Self {
            host,
            verify,
            state: HostState::Idle,
            active: None,
            pending: None,
        }
    }
    pub fn state(&self) -> &HostState<I> {
        &self.state
    }
    pub fn host(&self) -> &H {
        &self.host
    }
    /// Access to the host for legitimate out-of-band user edits/readbacks.
    /// The lifecycle rechecks all binding versions before confirmation.
    pub fn host_mut(&mut self) -> &mut H {
        &mut self.host
    }
    fn set(&mut self, state: HostState<I>) -> Result<HostState<I>> {
        self.state = state;
        Ok(self.state.clone())
    }
    fn reject(&mut self, fault: Fault) -> Result<HostState<I>> {
        self.state = HostState::Rejected {
            code: fault.code,
            message: fault.message.clone(),
        };
        Err(fault)
    }
    fn release(&mut self, a: &Active<I>) {
        let _result = self.host.cancel(&a.draft);
    }
    fn check(&mut self, a: &Active<I>) -> Result<()> {
        let cap = self.host.capabilities()?;
        let snapshot = self.host.snapshot()?;
        if snapshot != a.draft.binding || cap.host_version != a.capability.host_version {
            return Err(fail(ErrorCode::Stale, "Preview context changed"));
        }
        a.draft.intent.validate_context(&cap, &snapshot)?;
        Ok(())
    }
    fn inspected(&mut self, a: &Active<I>, target: InspectionTarget<I>) -> Result<()> {
        let read = self.host.inspect(&target)?;
        let rev = match &target {
            InspectionTarget::Draft(_) => a.draft.binding.revision,
            InspectionTarget::Committed(r) => r.revision,
        };
        let draft_matches = match &target {
            InspectionTarget::Draft(d) => read.draft_id.as_deref() == Some(d.id.as_str()),
            InspectionTarget::Committed(_) => read.draft_id.is_none(),
        };
        if read.session != a.draft.binding.session
            || read.document != a.draft.binding.document
            || read.revision != rev
            || !draft_matches
        {
            return Err(fail(
                ErrorCode::Stale,
                "Inspection does not identify bound draft/revision",
            ));
        }
        (self.verify)(&read, &a.draft.intent, &a.draft.binding, &target)
    }
    pub fn preview(&mut self, intent: &I) -> Result<HostState<I>> {
        if matches!(
            self.state,
            HostState::Unknown { .. } | HostState::Submitting
        ) {
            return Err(fail(
                ErrorCode::Unknown,
                "Resolve original commit before new preview",
            ));
        }
        self.state = HostState::Previewing;
        if let Some(a) = self.active.take() {
            if self.host.cancel(&a.draft).is_err() {
                return self.reject(fail(
                    ErrorCode::Unknown,
                    "Old draft invalidated locally; host cancellation unconfirmed",
                ));
            }
        }
        let cap = match self.host.capabilities() {
            Ok(v) => v,
            Err(e) => return self.reject(e),
        };
        let binding = match self.host.snapshot() {
            Ok(v) => v,
            Err(e) => return self.reject(e),
        };
        if let Err(e) = intent.validate_context(&cap, &binding) {
            return self.reject(e);
        }
        let draft = match self.host.preview(intent, &binding) {
            Ok(d) => d,
            Err(e) => return self.reject(e),
        };
        let a = Active {
            draft,
            capability: cap,
        };
        if !text(&a.draft.id)
            || a.draft.binding != binding
            || a.draft.intent != *intent
            || !intent.valid_selected_body(a.draft.selected_body_id.as_deref())
        {
            self.release(&a);
            return self.reject(fail(ErrorCode::Stale, "Host draft mismatch"));
        }
        if let Err(e) = self
            .inspected(&a, InspectionTarget::Draft(a.draft.clone()))
            .and_then(|_| self.check(&a))
        {
            self.release(&a);
            return self.reject(e);
        }
        let state = HostState::AwaitingConfirmation {
            draft: a.draft.clone(),
        };
        self.active = Some(a);
        self.set(state)
    }
    pub fn cancel(&mut self) -> Result<HostState<I>> {
        if matches!(
            self.state,
            HostState::Unknown { .. } | HostState::Submitting
        ) {
            return Err(fail(
                ErrorCode::Unknown,
                "Commit pending or unknown; cannot claim cancelled",
            ));
        }
        if matches!(self.state, HostState::Committed { .. }) {
            return Ok(self.state.clone());
        }
        self.state = HostState::Cancelled;
        if let Some(a) = self.active.take() {
            if self.host.cancel(&a.draft).is_err() {
                return Err(fail(
                    ErrorCode::Unknown,
                    "Draft invalidated locally; host cancellation unconfirmed",
                ));
            }
        }
        Ok(self.state.clone())
    }
    pub fn confirm(&mut self, event: &HostConfirmationEvent) -> Result<HostState<I>> {
        match &self.state {
            HostState::Committed { .. } => return Ok(self.state.clone()),
            HostState::Unknown { .. } | HostState::Submitting => {
                return Err(fail(
                    ErrorCode::Unknown,
                    "Original commit status unknown; query status",
                ))
            }
            HostState::Rejected { code, message } => return Err(fail(*code, message.clone())),
            HostState::AwaitingConfirmation { .. } => {}
            _ => return Err(fail(ErrorCode::Stale, "No reviewed draft")),
        }
        if !text(&event.token) {
            return Err(fail(
                ErrorCode::WriteNotAuthorized,
                "Host confirmation required",
            ));
        }
        let Some(a) = self.active.take() else {
            return self.reject(fail(ErrorCode::Stale, "No reviewed draft"));
        };
        self.state = HostState::Submitting;
        if let Err(e) = self.check(&a) {
            self.release(&a);
            return self.reject(e);
        }
        let c = match self.host.authorize(&a.draft, event) {
            Ok(c) => c,
            Err(e) => {
                self.release(&a);
                return self.reject(e);
            }
        };
        if !text(&c.request_id) || c.draft_id != a.draft.id {
            self.release(&a);
            return self.reject(fail(
                ErrorCode::Unknown,
                "Host confirmation mismatch before commit",
            ));
        }
        let r = RequestRef {
            request_id: c.request_id.clone(),
            session: a.draft.binding.session.clone(),
            document: a.draft.binding.document.clone(),
        };
        // Store the original request before invoking the potentially ambiguous
        // transport. A transport error can never trigger another commit call.
        let draft = a.draft.clone();
        self.pending = Some(Pending {
            active: a,
            request: r.clone(),
        });
        let status = match self.host.commit(&draft, &c) {
            Ok(s) => s,
            Err(_) => self.host.status(&r).unwrap_or(CommitStatus::Unknown),
        };
        self.finish(status)
    }
    fn finish(&mut self, status: CommitStatus) -> Result<HostState<I>> {
        let Some(p) = self.pending.take() else {
            return Err(fail(ErrorCode::Stale, "No unresolved commit"));
        };
        match status {
            CommitStatus::Committed { receipt } if valid_receipt(&receipt, &p) => {
                let verification =
                    self.inspected(&p.active, InspectionTarget::Committed(receipt.clone()));
                let message = verification.as_ref().err().map(|e| e.message.clone());
                self.set(HostState::Committed {
                    receipt,
                    verified: verification.is_ok(),
                    message,
                })
            }
            CommitStatus::Rejected { code, message } => {
                self.release(&p.active);
                self.reject(fail(code, message))
            }
            _ => {
                self.state = HostState::Unknown {
                    request: p.request.clone(),
                };
                self.pending = Some(p);
                Err(fail(
                    ErrorCode::Unknown,
                    "Commit status unknown; query original request, never replay",
                ))
            }
        }
    }
    /// Read-only status lookup, never a second commit. If the original
    /// request cannot be found (e.g. host restart), the state remains unknown.
    pub fn recover(&mut self) -> Result<HostState<I>> {
        if !matches!(self.state, HostState::Unknown { .. }) {
            return Err(fail(ErrorCode::Stale, "No unresolved commit"));
        }
        let request = self
            .pending
            .as_ref()
            .ok_or_else(|| fail(ErrorCode::Unknown, "Original request unavailable"))?
            .request
            .clone();
        let status = self.host.status(&request).unwrap_or(CommitStatus::Unknown);
        self.finish(status)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    // Test-only local state; never a real CAD or host implementation.
    struct Fake {
        cap: Capability,
        snap: Snapshot,
        draft: Option<Draft>,
        next: u64,
        count: u64,
        history: u64,
        commits: u64,
        queries: u64,
        lost: bool,
        unavailable: bool,
        bad_draft: bool,
        bad_after: bool,
        stored: Option<CommitStatus>,
        cancel_unavailable: bool,
    }
    impl Fake {
        fn new() -> Self {
            Self {
                cap: Capability {
                    protocol_major: 1,
                    host_version: "test-only".into(),
                    operations: vec!["array_linear".into()],
                    max_new: 256,
                    preview: true,
                    undo: true,
                    write_authorized: true,
                },
                snap: Snapshot {
                    session: "s".into(),
                    document: "d".into(),
                    revision: 0,
                    selection_version: 0,
                    plane_version: 0,
                    selection_count: 1,
                    selection_editable: true,
                    selection_exact: true,
                },
                draft: None,
                next: 0,
                count: 2,
                history: 0,
                commits: 0,
                queries: 0,
                lost: false,
                unavailable: false,
                bad_draft: false,
                bad_after: false,
                stored: None,
                cancel_unavailable: false,
            }
        }
    }
    impl HostPort for Fake {
        fn capabilities(&mut self) -> Result<Capability> {
            Ok(self.cap.clone())
        }
        fn snapshot(&mut self) -> Result<Snapshot> {
            Ok(self.snap.clone())
        }
        fn preview(&mut self, intent: &ArrayIntent, binding: &Snapshot) -> Result<Draft> {
            self.next += 1;
            let d = Draft {
                id: format!("d{}", self.next),
                binding: binding.clone(),
                intent: intent.clone(),
                selected_body_id: None,
            };
            self.draft = Some(d.clone());
            Ok(d)
        }
        fn inspect(&mut self, target: &InspectionTarget) -> Result<Inspection> {
            let (draft_id, count, history) = match target {
                InspectionTarget::Draft(d) => (
                    Some(d.id.clone()),
                    self.count + d.intent.total_including_source - 1 - u64::from(self.bad_draft),
                    self.history,
                ),
                InspectionTarget::Committed(_) => {
                    (None, self.count - u64::from(self.bad_after), self.history)
                }
            };
            Ok(Inspection {
                session: self.snap.session.clone(),
                document: self.snap.document.clone(),
                revision: self.snap.revision,
                draft_id,
                facts: json!({"count":count,"history":history}),
            })
        }
        fn cancel(&mut self, _: &Draft) -> Result<()> {
            if self.cancel_unavailable {
                return Err(fail(ErrorCode::Unknown, "cancel transport"));
            }
            self.draft = None;
            Ok(())
        }
        fn authorize(&mut self, d: &Draft, event: &HostConfirmationEvent) -> Result<Confirmation> {
            if self.draft.as_ref() != Some(d)
                || d.binding != self.snap
                || event.token != format!("ui:{}", d.id)
            {
                return Err(fail(
                    ErrorCode::WriteNotAuthorized,
                    "not a host confirmation",
                ));
            }
            Ok(Confirmation {
                request_id: format!("request:{}", d.id),
                draft_id: d.id.clone(),
            })
        }
        fn commit(&mut self, d: &Draft, c: &Confirmation) -> Result<CommitStatus> {
            self.commits += 1;
            if self.draft.as_ref() != Some(d) || d.binding != self.snap || c.draft_id != d.id {
                return Ok(CommitStatus::Rejected {
                    code: ErrorCode::Stale,
                    message: "stale".into(),
                });
            }
            self.draft = None;
            let created: Vec<_> = (1..d.intent.total_including_source)
                .map(|i| format!("copy-{i}"))
                .collect();
            self.count += created.len() as u64;
            self.history += 1;
            self.snap.revision += 1;
            let status = CommitStatus::Committed {
                receipt: CommitReceipt {
                    request_id: c.request_id.clone(),
                    session: self.snap.session.clone(),
                    document: self.snap.document.clone(),
                    base_revision: d.binding.revision,
                    revision: self.snap.revision,
                    history_id: "history".into(),
                    created,
                    updated: vec![],
                    removed: vec![],
                },
            };
            self.stored = Some(status.clone());
            if self.lost {
                Err(fail(ErrorCode::Unknown, "lost response"))
            } else {
                Ok(status)
            }
        }
        fn status(&mut self, _: &RequestRef) -> Result<CommitStatus> {
            self.queries += 1;
            Ok(if self.unavailable {
                CommitStatus::Unknown
            } else {
                self.stored.clone().unwrap_or(CommitStatus::Unknown)
            })
        }
    }
    fn verify(i: &Inspection, a: &ArrayIntent, _: &Snapshot, t: &InspectionTarget) -> Result<()> {
        if i.facts["count"].as_u64() == Some(2 + a.total_including_source - 1)
            && i.facts["history"].as_u64()
                == Some(if matches!(t, InspectionTarget::Draft(_)) {
                    0
                } else {
                    1
                })
        {
            Ok(())
        } else {
            Err(fail(
                ErrorCode::Unknown,
                "independent fixture count/history mismatch",
            ))
        }
    }
    type Controller = HostLifecycle<
        Fake,
        fn(&Inspection, &ArrayIntent, &Snapshot, &InspectionTarget) -> Result<()>,
    >;
    fn new() -> Controller {
        HostLifecycle::new(Fake::new(), verify)
    }
    fn intent() -> ArrayIntent {
        ArrayIntent::new([8000., 0., 0.], 8)
    }
    fn ready(c: &mut Controller) -> HostConfirmationEvent {
        let HostState::AwaitingConfirmation { draft } = c.preview(&intent()).unwrap() else {
            panic!("not preview")
        };
        HostConfirmationEvent {
            token: format!("ui:{}", draft.id),
        }
    }
    #[test]
    fn n3_cancel_no_write() {
        let mut c = new();
        let e = ready(&mut c);
        assert_eq!(c.cancel().unwrap(), HostState::Cancelled);
        assert_eq!(c.confirm(&e).unwrap_err().code, ErrorCode::Stale);
        assert_eq!(
            (c.host().count, c.host().history, c.host().commits),
            (2, 0, 0)
        );
    }
    #[test]
    fn n4_n5_revision_selection_plane_document_and_host_version() {
        for change in 0..5 {
            let mut c = new();
            let e = ready(&mut c);
            match change {
                0 => {
                    c.host_mut().snap.revision += 1;
                    c.host_mut().history += 1;
                }
                1 => c.host_mut().snap.selection_version += 1,
                2 => c.host_mut().snap.plane_version += 1,
                3 => c.host_mut().snap.document = "other".into(),
                _ => c.host_mut().cap.host_version = "other".into(),
            }
            let history = c.host().history;
            assert_eq!(c.confirm(&e).unwrap_err().code, ErrorCode::Stale);
            assert_eq!((c.host().history, c.host().commits), (history, 0));
        }
    }
    #[test]
    fn c5_lost_response_and_duplicate_confirmation_do_not_replay() {
        let mut c = new();
        let e = ready(&mut c);
        c.host_mut().lost = true;
        let r = c.confirm(&e).unwrap();
        assert!(matches!(r, HostState::Committed { verified: true, .. }));
        assert_eq!(c.confirm(&e).unwrap(), r);
        assert_eq!(
            (c.host().commits, c.host().queries, c.host().history),
            (1, 1, 1)
        );
    }
    #[test]
    fn unknown_freezes_original_request_and_recover_only_queries() {
        let mut c = new();
        let e = ready(&mut c);
        c.host_mut().lost = true;
        c.host_mut().unavailable = true;
        assert_eq!(c.confirm(&e).unwrap_err().code, ErrorCode::Unknown);
        assert_eq!(c.preview(&intent()).unwrap_err().code, ErrorCode::Unknown);
        assert_eq!(c.confirm(&e).unwrap_err().code, ErrorCode::Unknown);
        assert_eq!(c.cancel().unwrap_err().code, ErrorCode::Unknown);
        assert_eq!(c.recover().unwrap_err().code, ErrorCode::Unknown);
        c.host_mut().unavailable = false;
        assert!(matches!(
            c.recover().unwrap(),
            HostState::Committed { verified: true, .. }
        ));
        assert_eq!(
            (c.host().commits, c.host().queries, c.host().history),
            (1, 3, 1)
        );
    }
    #[test]
    fn independent_inspection_distinguishes_failed_draft_and_written_unverified() {
        let mut c = new();
        c.host_mut().bad_draft = true;
        assert!(c.preview(&intent()).is_err());
        assert_eq!(c.host().commits, 0);
        c.host_mut().bad_draft = false;
        c.host_mut().bad_after = true;
        let e = ready(&mut c);
        assert!(matches!(
            c.confirm(&e).unwrap(),
            HostState::Committed {
                verified: false,
                ..
            }
        ));
        assert_eq!(c.host().history, 1);
        assert!(c.confirm(&e).is_ok());
        assert_eq!(c.host().commits, 1);
    }
    #[test]
    fn new_parameters_or_untrusted_confirmation_cannot_commit_old_draft() {
        let mut c = new();
        let old = ready(&mut c);
        c.preview(&ArrayIntent::new([6000., 0., 0.], 8)).unwrap();
        assert_eq!(
            c.confirm(&old).unwrap_err().code,
            ErrorCode::WriteNotAuthorized
        );
        assert_eq!(c.host().commits, 0);
        let e = ready(&mut c);
        c.host_mut().cancel_unavailable = true;
        assert!(c.cancel().is_err());
        assert!(c.confirm(&e).is_err());
        assert_eq!(c.host().commits, 0);
    }
    #[test]
    fn intent_and_capability_shared_gates_no_preview() {
        let mut c = new();
        assert_eq!(
            c.preview(&ArrayIntent::new([8000., 0., 0.], 258))
                .unwrap_err()
                .code,
            ErrorCode::LimitExceeded
        );
        c.host_mut().cap.write_authorized = false;
        assert_eq!(
            c.preview(&intent()).unwrap_err().code,
            ErrorCode::WriteNotAuthorized
        );
        c.host_mut().cap.write_authorized = true;
        c.host_mut().cap.protocol_major = 2;
        assert_eq!(
            c.preview(&intent()).unwrap_err().code,
            ErrorCode::IncompatibleHost
        );
        assert_eq!((c.host().next, c.host().commits), (0, 0));
    }
}
