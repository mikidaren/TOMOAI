//! Tests solely simulated host faults and shared lifecycle. No CAD claims.
use serde_json::json;
use tomoai_core::{host::*, move_contract::MoveIntent, types::*};
fn f(c: ErrorCode) -> Fault {
    Fault::new(c, "fixture refusal")
}
fn intent() -> MoveIntent {
    MoveIntent::new([600., 0., 0.])
}
fn event(token: &str) -> HostConfirmationEvent {
    HostConfirmationEvent {
        token: token.into(),
    }
}
fn trusted() -> HostConfirmationEvent {
    event("fixture-local-draft-1")
}
#[derive(Clone, Copy, Debug)]
enum Effect {
    Correct,
    WrongId,
    Duplicate,
    Created,
    Removed,
    CrossDuplicate,
    WrongRequest,
    WrongRevision,
}
struct Fake {
    cap: Capability,
    snap: Snapshot,
    source: Option<String>,
    draft: Option<Draft<MoveIntent>>,
    response: Effect,
    ledger: Option<CommitReceipt>,
    protected_changed: bool,
    preview_bad: bool,
    previews: usize,
    cancels: usize,
    authorizations: usize,
    commits: usize,
    inspects: usize,
    statuses: usize,
    seen_request: Option<RequestRef>,
}
impl Fake {
    fn new(effect: Effect) -> Self {
        Self {
            cap: Capability {
                protocol_major: 1,
                host_version: "fixture".into(),
                operations: vec!["move".into()],
                max_new: 0,
                preview: true,
                undo: true,
                write_authorized: true,
            },
            snap: Snapshot {
                session: "s".into(),
                document: "d".into(),
                revision: 5,
                selection_version: 2,
                plane_version: 3,
                selection_count: 1,
                selection_editable: true,
                selection_exact: true,
            },
            source: Some("C0".into()),
            draft: None,
            response: effect,
            ledger: None,
            protected_changed: false,
            preview_bad: false,
            previews: 0,
            cancels: 0,
            authorizations: 0,
            commits: 0,
            inspects: 0,
            statuses: 0,
            seen_request: None,
        }
    }
    fn outgoing(&self) -> CommitStatus {
        let mut r = self.ledger.clone().expect("fixture ledger");
        match self.response {
            Effect::Correct => {}
            Effect::WrongId => r.updated = vec!["D1".into()],
            Effect::Duplicate => r.updated.push("C0".into()),
            Effect::Created => r.created.push("new".into()),
            Effect::Removed => r.removed.push("D1".into()),
            Effect::CrossDuplicate => r.created.push("C0".into()),
            Effect::WrongRequest => r.request_id = "different".into(),
            Effect::WrongRevision => r.revision += 1,
        };
        CommitStatus::Committed { receipt: r }
    }
}
impl HostPort<MoveIntent> for Fake {
    fn capabilities(&mut self) -> Result<Capability> {
        Ok(self.cap.clone())
    }
    fn snapshot(&mut self) -> Result<Snapshot> {
        Ok(self.snap.clone())
    }
    fn preview(&mut self, i: &MoveIntent, b: &Snapshot) -> Result<Draft<MoveIntent>> {
        assert_eq!(b, &self.snap);
        self.previews += 1;
        let d = Draft {
            id: format!("draft-{}", self.previews),
            binding: b.clone(),
            intent: i.clone(),
            selected_body_id: self.source.clone(),
        };
        self.draft = Some(d.clone());
        Ok(d)
    }
    fn inspect(&mut self, t: &InspectionTarget<MoveIntent>) -> Result<Inspection> {
        self.inspects += 1;
        let (draft_id, protected) = match t {
            InspectionTarget::Draft(d) => {
                assert_eq!(Some(d), self.draft.as_ref());
                (Some(d.id.clone()), !self.preview_bad)
            }
            InspectionTarget::Committed(r) => {
                assert_eq!(Some(r), self.ledger.as_ref());
                (None, !self.protected_changed)
            }
        };
        Ok(Inspection {
            session: self.snap.session.clone(),
            document: self.snap.document.clone(),
            revision: self.snap.revision,
            draft_id,
            facts: json!({"protected":protected}),
        })
    }
    fn cancel(&mut self, d: &Draft<MoveIntent>) -> Result<()> {
        self.cancels += 1;
        if self.draft.as_ref() == Some(d) {
            self.draft = None;
        }
        Ok(())
    }
    fn authorize(
        &mut self,
        d: &Draft<MoveIntent>,
        e: &HostConfirmationEvent,
    ) -> Result<Confirmation> {
        self.authorizations += 1;
        if self.draft.as_ref() != Some(d) || d.binding != self.snap {
            return Err(f(ErrorCode::Stale));
        }
        if e.token != format!("fixture-local-{}", d.id) {
            return Err(f(ErrorCode::WriteNotAuthorized));
        }
        Ok(Confirmation {
            request_id: format!("request-{}", d.id),
            draft_id: d.id.clone(),
        })
    }
    fn commit(&mut self, d: &Draft<MoveIntent>, c: &Confirmation) -> Result<CommitStatus> {
        self.commits += 1;
        assert_eq!(self.draft.as_ref(), Some(d));
        assert_eq!(d.binding, self.snap);
        assert_eq!(c.draft_id, d.id);
        assert_eq!(c.request_id, format!("request-{}", d.id));
        assert!(self.ledger.is_none());
        self.snap.revision += 1;
        self.draft = None;
        self.ledger = Some(CommitReceipt {
            request_id: c.request_id.clone(),
            session: self.snap.session.clone(),
            document: self.snap.document.clone(),
            base_revision: d.binding.revision,
            revision: self.snap.revision,
            history_id: "simulated-history-1".into(),
            created: vec![],
            updated: vec!["C0".into()],
            removed: vec![],
        });
        Ok(self.outgoing())
    }
    fn status(&mut self, r: &RequestRef) -> Result<CommitStatus> {
        self.statuses += 1;
        self.seen_request = Some(r.clone());
        let original = self.ledger.as_ref().expect("status after commit only");
        assert_eq!(
            (&r.request_id, &r.session, &r.document),
            (&original.request_id, &original.session, &original.document)
        );
        Ok(self.outgoing())
    }
}
fn verify(
    read: &Inspection,
    _: &MoveIntent,
    _: &Snapshot,
    _: &InspectionTarget<MoveIntent>,
) -> Result<()> {
    if read.facts["protected"] == json!(true) {
        Ok(())
    } else {
        Err(Fault::new(
            ErrorCode::InvalidIntent,
            "independent simulated protection mismatch",
        ))
    }
}
type Controller = HostLifecycle<
    Fake,
    fn(&Inspection, &MoveIntent, &Snapshot, &InspectionTarget<MoveIntent>) -> Result<()>,
    MoveIntent,
>;
fn make(effect: Effect) -> Controller {
    HostLifecycle::new(Fake::new(effect), verify)
}
fn reviewed(h: &mut Controller) {
    match h.preview(&intent()).unwrap() {
        HostState::AwaitingConfirmation { draft } => {
            assert_eq!(draft.selected_body_id.as_deref(), Some("C0"))
        }
        other => panic!("unexpected fixture state {other:?}"),
    }
}
#[test]
fn missing_or_invalid_trusted_selected_body_blocks_before_review() {
    for id in [
        None,
        Some("".into()),
        Some("  ".into()),
        Some("C0\0".into()),
        Some("x".repeat(4097)),
    ] {
        let mut h = make(Effect::Correct);
        h.host_mut().source = id;
        assert_eq!(h.preview(&intent()).unwrap_err().code, ErrorCode::Stale);
        assert_eq!(
            (
                h.host().previews,
                h.host().inspects,
                h.host().cancels,
                h.host().authorizations,
                h.host().commits
            ),
            (1, 0, 1, 0, 0)
        );
        assert!(h.confirm(&trusted()).is_err());
        assert_eq!(h.host().snap.revision, 5);
    }
}
#[test]
fn malformed_move_receipts_freeze_and_only_original_status_can_recover() {
    for effect in [
        Effect::WrongId,
        Effect::Duplicate,
        Effect::Created,
        Effect::Removed,
        Effect::CrossDuplicate,
        Effect::WrongRequest,
        Effect::WrongRevision,
    ] {
        let mut h = make(effect);
        reviewed(&mut h);
        assert_eq!(h.confirm(&trusted()).unwrap_err().code, ErrorCode::Unknown);
        let request = match h.state() {
            HostState::Unknown { request } => request.clone(),
            v => panic!("expected unknown for {effect:?}: {v:?}"),
        };
        assert_eq!(request.request_id, "request-draft-1");
        assert_eq!(h.preview(&intent()).unwrap_err().code, ErrorCode::Unknown);
        assert_eq!(h.cancel().unwrap_err().code, ErrorCode::Unknown);
        assert_eq!(h.confirm(&trusted()).unwrap_err().code, ErrorCode::Unknown);
        assert_eq!(
            (
                h.host().commits,
                h.host().previews,
                h.host().cancels,
                h.host().statuses,
                h.host().inspects
            ),
            (1, 1, 0, 0, 1)
        );
        assert_eq!(h.recover().unwrap_err().code, ErrorCode::Unknown);
        assert_eq!(h.host().seen_request.as_ref(), Some(&request));
        assert_eq!(
            h.state(),
            &HostState::Unknown {
                request: request.clone()
            }
        );
        h.host_mut().response = Effect::Correct;
        let done = h.recover().unwrap();
        assert!(
            matches!(&done,HostState::Committed{receipt,verified:true,..} if receipt.updated==vec!["C0"])
        );
        assert_eq!(h.confirm(&trusted()).unwrap(), done);
        assert_eq!(
            (
                h.host().commits,
                h.host().statuses,
                h.host().inspects,
                h.host().snap.revision
            ),
            (1, 2, 2, 6)
        );
    }
}
#[test]
fn correct_receipt_does_not_override_independent_protection_failure() {
    let mut h = make(Effect::Correct);
    reviewed(&mut h);
    h.host_mut().protected_changed = true;
    let r = h.confirm(&trusted()).unwrap();
    assert!(
        matches!(&r,HostState::Committed{verified:false,message:Some(m),..} if m.contains("protection mismatch"))
    );
    assert_eq!(h.confirm(&trusted()).unwrap(), r);
    assert_eq!(
        (h.host().commits, h.host().inspects, h.host().snap.revision),
        (1, 2, 6)
    );
}
#[test]
fn invalid_independent_preview_cannot_be_authorized() {
    let mut h = make(Effect::Correct);
    h.host_mut().preview_bad = true;
    assert_eq!(
        h.preview(&intent()).unwrap_err().code,
        ErrorCode::InvalidIntent
    );
    assert_eq!(
        (
            h.host().inspects,
            h.host().cancels,
            h.host().authorizations,
            h.host().commits
        ),
        (1, 1, 0, 0)
    );
    assert!(h.confirm(&trusted()).is_err());
}
#[test]
fn changed_selection_workplane_revision_or_protection_blocks_before_authorize() {
    for mutate in [0, 1, 2, 3, 4] {
        let mut h = make(Effect::Correct);
        reviewed(&mut h);
        let host = h.host_mut();
        match mutate {
            0 => host.snap.selection_version += 1,
            1 => host.snap.plane_version += 1,
            2 => host.snap.revision += 1,
            3 => host.snap.selection_editable = false,
            _ => host.cap.write_authorized = false,
        };
        let r = h.confirm(&trusted()).unwrap_err().code;
        assert_eq!(
            r,
            if mutate == 4 {
                ErrorCode::WriteNotAuthorized
            } else {
                ErrorCode::Stale
            }
        );
        assert_eq!(
            (h.host().authorizations, h.host().commits, h.host().cancels),
            (0, 0, 1)
        );
    }
}
#[test]
fn untrusted_token_and_cancel_cannot_write_or_reuse_old_token() {
    let mut h = make(Effect::Correct);
    reviewed(&mut h);
    assert_eq!(
        h.confirm(&event("spoof")).unwrap_err().code,
        ErrorCode::WriteNotAuthorized
    );
    assert_eq!(
        (h.host().authorizations, h.host().cancels, h.host().commits),
        (1, 1, 0)
    );
    reviewed(&mut h);
    assert_eq!(h.cancel().unwrap(), HostState::Cancelled);
    assert!(h.confirm(&trusted()).is_err());
    reviewed(&mut h);
    assert_eq!(
        h.confirm(&trusted()).unwrap_err().code,
        ErrorCode::WriteNotAuthorized
    );
    assert_eq!(
        (h.host().commits, h.host().cancels, h.host().snap.revision),
        (0, 3, 5)
    );
}
