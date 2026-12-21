//! One real lifecycle with a test-only simulated cross-operation host.
use serde_json::json;
use tomoai_core::{edit_intent::EditIntent, host::*, move_contract::MoveIntent, types::*};
fn fault(c: ErrorCode) -> Fault {
    Fault::new(c, "simulated host refusal")
}
fn array() -> EditIntent {
    ArrayIntent::new([600., 0., 0.], 3).into()
}
fn movement() -> EditIntent {
    MoveIntent::new([600., 0., 0.]).into()
}
fn event(id: &str) -> HostConfirmationEvent {
    HostConfirmationEvent {
        token: format!("trusted-{id}"),
    }
}
struct Fake {
    cap: Capability,
    snapshot: Snapshot,
    draft: Option<Draft<EditIntent>>,
    ledger: Option<(RequestRef, CommitStatus)>,
    lose_reply: bool,
    status_unavailable: bool,
    wrong_source: bool,
    previews: usize,
    commits: usize,
    cancels: usize,
    authorizations: usize,
    status_refs: Vec<RequestRef>,
}
impl Fake {
    fn new() -> Self {
        Self {
            cap: Capability {
                protocol_major: 1,
                host_version: "test-only".into(),
                operations: vec!["array_linear".into(), "move".into()],
                max_new: 256,
                preview: true,
                undo: true,
                write_authorized: true,
            },
            snapshot: Snapshot {
                session: "session".into(),
                document: "document".into(),
                revision: 5,
                selection_version: 1,
                plane_version: 1,
                selection_count: 1,
                selection_editable: true,
                selection_exact: true,
            },
            draft: None,
            ledger: None,
            lose_reply: true,
            status_unavailable: true,
            wrong_source: false,
            previews: 0,
            commits: 0,
            cancels: 0,
            authorizations: 0,
            status_refs: vec![],
        }
    }
}
impl HostPort<EditIntent> for Fake {
    fn capabilities(&mut self) -> Result<Capability> {
        Ok(self.cap.clone())
    }
    fn snapshot(&mut self) -> Result<Snapshot> {
        Ok(self.snapshot.clone())
    }
    fn preview(&mut self, i: &EditIntent, s: &Snapshot) -> Result<Draft<EditIntent>> {
        assert_eq!(s, &self.snapshot);
        self.previews += 1;
        let selected_body_id = match (i, self.wrong_source) {
            (EditIntent::Array(_), false) | (EditIntent::Move(_), true) => None,
            _ => Some("C0".into()),
        };
        let d = Draft {
            id: format!("draft-{}", self.previews),
            binding: s.clone(),
            intent: i.clone(),
            selected_body_id,
        };
        self.draft = Some(d.clone());
        Ok(d)
    }
    fn inspect(&mut self, t: &InspectionTarget<EditIntent>) -> Result<Inspection> {
        let (draft_id, op) = match t {
            InspectionTarget::Draft(d) => {
                assert_eq!(self.draft.as_ref(), Some(d));
                (Some(d.id.clone()), d.intent.operation())
            }
            InspectionTarget::Committed(r) => {
                let (_, status) = self.ledger.as_ref().unwrap();
                assert_eq!(status, &CommitStatus::Committed { receipt: r.clone() });
                (
                    None,
                    if r.created.is_empty() {
                        "move"
                    } else {
                        "array_linear"
                    },
                )
            }
        };
        Ok(Inspection {
            session: self.snapshot.session.clone(),
            document: self.snapshot.document.clone(),
            revision: self.snapshot.revision,
            draft_id,
            facts: json!({"operation":op}),
        })
    }
    fn cancel(&mut self, d: &Draft<EditIntent>) -> Result<()> {
        self.cancels += 1;
        if self.draft.as_ref() == Some(d) {
            self.draft = None;
        }
        Ok(())
    }
    fn authorize(
        &mut self,
        d: &Draft<EditIntent>,
        e: &HostConfirmationEvent,
    ) -> Result<Confirmation> {
        self.authorizations += 1;
        if self.draft.as_ref() != Some(d) || d.binding != self.snapshot {
            return Err(fault(ErrorCode::Stale));
        }
        if e.token != format!("trusted-{}", d.id) {
            return Err(fault(ErrorCode::WriteNotAuthorized));
        }
        Ok(Confirmation {
            request_id: format!("req-{}", d.id),
            draft_id: d.id.clone(),
        })
    }
    fn commit(&mut self, d: &Draft<EditIntent>, c: &Confirmation) -> Result<CommitStatus> {
        self.commits += 1;
        assert_eq!(self.draft.as_ref(), Some(d));
        assert_eq!(d.binding, self.snapshot);
        assert_eq!(c.draft_id, d.id);
        assert_eq!(c.request_id, format!("req-{}", d.id));
        self.snapshot.revision += 1;
        self.draft = None;
        let (created, updated) = match &d.intent {
            EditIntent::Array(i) => (
                (0..i.total_including_source - 1)
                    .map(|n| format!("new-{}-{n}", self.commits))
                    .collect(),
                vec![],
            ),
            EditIntent::Move(_) => (vec![], vec!["C0".into()]),
        };
        let r = CommitReceipt {
            request_id: c.request_id.clone(),
            session: self.snapshot.session.clone(),
            document: self.snapshot.document.clone(),
            base_revision: d.binding.revision,
            revision: self.snapshot.revision,
            history_id: format!("simulated-history-{}", self.commits),
            created,
            updated,
            removed: vec![],
        };
        let reference = RequestRef {
            request_id: r.request_id.clone(),
            session: r.session.clone(),
            document: r.document.clone(),
        };
        let result = CommitStatus::Committed { receipt: r };
        self.ledger = Some((reference, result.clone()));
        if self.lose_reply {
            self.lose_reply = false;
            Err(fault(ErrorCode::Unknown))
        } else {
            Ok(result)
        }
    }
    fn status(&mut self, q: &RequestRef) -> Result<CommitStatus> {
        self.status_refs.push(q.clone());
        let (original, result) = self.ledger.as_ref().unwrap();
        assert_eq!(q, original);
        if self.status_unavailable {
            Ok(CommitStatus::Unknown)
        } else {
            Ok(result.clone())
        }
    }
}
fn verify(
    r: &Inspection,
    i: &EditIntent,
    _: &Snapshot,
    _: &InspectionTarget<EditIntent>,
) -> Result<()> {
    if r.facts["operation"] == json!(i.operation()) {
        Ok(())
    } else {
        Err(fault(ErrorCode::InvalidIntent))
    }
}
type Controller = HostLifecycle<
    Fake,
    fn(&Inspection, &EditIntent, &Snapshot, &InspectionTarget<EditIntent>) -> Result<()>,
    EditIntent,
>;
fn make() -> Controller {
    HostLifecycle::new(Fake::new(), verify)
}
fn reviewed(h: &mut Controller, i: &EditIntent) -> Draft<EditIntent> {
    match h.preview(i).unwrap() {
        HostState::AwaitingConfirmation { draft } => draft,
        s => panic!("unexpected {s:?}"),
    }
}
#[test]
fn one_controller_freezes_other_operation_in_both_directions() {
    for (first, second) in [(array(), movement()), (movement(), array())] {
        let mut h = make();
        let d = reviewed(&mut h, &first);
        assert_eq!(
            h.confirm(&event(&d.id)).unwrap_err().code,
            ErrorCode::Unknown
        );
        let original = match h.state() {
            HostState::Unknown { request } => request.clone(),
            s => panic!("unexpected {s:?}"),
        };
        assert_eq!(h.host().status_refs, vec![original.clone()]);
        assert_eq!(h.preview(&second).unwrap_err().code, ErrorCode::Unknown);
        assert_eq!(h.preview(&first).unwrap_err().code, ErrorCode::Unknown);
        assert_eq!(
            h.confirm(&event(&d.id)).unwrap_err().code,
            ErrorCode::Unknown
        );
        assert_eq!(h.cancel().unwrap_err().code, ErrorCode::Unknown);
        assert_eq!(
            (
                h.host().previews,
                h.host().authorizations,
                h.host().commits,
                h.host().cancels
            ),
            (1, 1, 1, 0)
        );
        assert_eq!(h.recover().unwrap_err().code, ErrorCode::Unknown);
        h.host_mut().status_unavailable = false;
        let result = h.recover().unwrap();
        assert!(matches!(
            result,
            HostState::Committed { verified: true, .. }
        ));
        assert_eq!(
            h.host().status_refs,
            vec![original.clone(), original.clone(), original]
        );
        let other = reviewed(&mut h, &second);
        assert_eq!(other.intent, second);
        assert!(matches!(
            h.confirm(&event(&other.id)).unwrap(),
            HostState::Committed { verified: true, .. }
        ));
        assert_eq!(
            (
                h.host().previews,
                h.host().commits,
                h.host().snapshot.revision
            ),
            (2, 2, 7)
        );
    }
}
#[test]
fn cross_operation_replaces_preview_without_reusing_confirmation() {
    for (first, second) in [(array(), movement()), (movement(), array())] {
        let mut h = make();
        let old = reviewed(&mut h, &first);
        let new = reviewed(&mut h, &second);
        assert_ne!(old.id, new.id);
        assert_eq!(h.host().cancels, 1);
        assert_eq!(
            h.confirm(&event(&old.id)).unwrap_err().code,
            ErrorCode::WriteNotAuthorized
        );
        assert_eq!(
            (
                h.host().commits,
                h.host().authorizations,
                h.host().cancels,
                h.host().snapshot.revision
            ),
            (0, 1, 2, 5)
        );
    }
}
#[test]
fn operation_specific_trusted_source_required_and_no_cross_capability_inference() {
    for i in [array(), movement()] {
        let mut h = make();
        h.host_mut().wrong_source = true;
        assert_eq!(h.preview(&i).unwrap_err().code, ErrorCode::Stale);
        assert_eq!(
            (
                h.host().previews,
                h.host().cancels,
                h.host().authorizations,
                h.host().commits
            ),
            (1, 1, 0, 0)
        );
    }
    for (allowed, denied) in [("array_linear", movement()), ("move", array())] {
        let mut h = make();
        h.host_mut().cap.operations = vec![allowed.into()];
        assert_eq!(h.preview(&denied).unwrap_err().code, ErrorCode::Unsupported);
        assert_eq!((h.host().previews, h.host().commits), (0, 0));
    }
}
