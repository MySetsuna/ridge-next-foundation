//! Commune domain types (product-ux §7): agent session registry records,
//! grouping/lead records, capability tiers and honest delivery states.
//!
//! These are **pure data types only** — serde derives, zero zgx, zero I/O,
//! no new dependencies. Persisting them, wiring them to the kernel registry
//! and freezing dispatch revisions are a **later change**; nothing here
//! owns storage or process lifecycle.
//!
//! The honesty rules from product-ux §7.5 (spec invariant 6) live in the doc
//! comments below and are load-bearing, not commentary:
//!
//! - a protocol **transport failure may already have executed** the request
//!   and must **never** be auto-retried ([`ProtocolDelivery::TransportFailed`]);
//! - a successful PTY write only proves bytes reached the terminal — whether
//!   the *agent* received them is **unknown** ([`InjectionDelivery`]);
//! - uncertain injection outcomes are resolved only by an explicit user
//!   choice ([`UncertainAction`]), never automatically.

use core::fmt;

use serde::{Deserialize, Serialize};

/// Lifecycle of the agent process behind an [`AgentRecord`] (§7.1, §7.3).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentLifecycle {
    /// Process observed running; history/roster shows the loading marker and
    /// the session must not be re-opened as a second session (§7.3).
    Running,
    /// Process exited. `code` is the real exit code when the OS reported one
    /// (`None` when unknown — never fabricate one, D3).
    Exited { code: Option<i32> },
    /// State cannot be determined (e.g. after kernel restart before
    /// full re-validation of runtime epoch / process instance / session id).
    Unknown,
}

/// Capability tier of an agent, per the E1 declarative capability table
/// (§7.2). Tiers are **cumulative**: `T{n}` includes every capability of
/// `T{n-1}`.
///
/// | Tier | Meaning (capability)                          | Example |
/// |------|-----------------------------------------------|---------|
/// | `T0` | record + relaunch (fallback for any agent)    | any CLI, custom command template |
/// | `T1` | resume argv (rebuild restore command from session id) | `claude --resume <id>` |
/// | `T2` | official history enumeration                 | `grok sessions list`, `mimo session list --format json` |
/// | `T3` | running-communication side-channel           | `claude attach`, OpenCode HTTP `prompt` |
/// | `T4` | ACP protocol endpoint                        | `mimo acp`, `opencode acp`, `gemini --acp` |
///
/// The UI degrades by tier (§7.2): only T2 offers "import history", only T3
/// offers a send box, T0 shows record + relaunch only.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CapabilityTier {
    T0,
    T1,
    T2,
    T3,
    T4,
}

/// A single capability a tier may provide; checked with
/// [`CapabilityTier::supports`].
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Capability {
    /// T0: keep the record and relaunch the agent from stored argv + cwd.
    Relaunch,
    /// T1: rebuild a restore command from the agent's session id (resume argv).
    Resume,
    /// T2: import history via the agent's official enumeration surface.
    Enumerate,
    /// T3: reach the agent while it runs (side-channel, L1).
    SideChannel,
    /// T4: speak ACP to the agent (L3).
    Acp,
}

impl Capability {
    /// Lowest tier that provides this capability (cumulative ladder, §7.2).
    fn minimum_tier(self) -> CapabilityTier {
        match self {
            Self::Relaunch => CapabilityTier::T0,
            Self::Resume => CapabilityTier::T1,
            Self::Enumerate => CapabilityTier::T2,
            Self::SideChannel => CapabilityTier::T3,
            Self::Acp => CapabilityTier::T4,
        }
    }
}

impl CapabilityTier {
    /// Cumulative rank on the T0..T4 ladder.
    fn rank(self) -> u8 {
        match self {
            Self::T0 => 0,
            Self::T1 => 1,
            Self::T2 => 2,
            Self::T3 => 3,
            Self::T4 => 4,
        }
    }

    /// Whether this tier provides `cap`. Cumulative: T0 → Relaunch only;
    /// T1 adds Resume; T2 adds Enumerate; T3 adds SideChannel; T4 adds Acp.
    pub fn supports(self, cap: Capability) -> bool {
        self.rank() >= cap.minimum_tier().rank()
    }
}

/// One agent session in the kernel-owned registry (§7.1). The registry is
/// the single source of truth — the old five-way scattered storage (roster
/// json / jsonl / sqlite / workspace-graph / localStorage) must not return;
/// UI is a pure projection of this record.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AgentRecord {
    /// Agent kind (e.g. `claude`, `codex`). A plain `String`, not an enum:
    /// kinds are an **open set** declared by per-agent manifests (§7.2), so a
    /// closed enum would need a core edit for every new agent.
    pub kind: String,
    /// Launch command argv, kept so an exited session can be relaunched (T0)
    /// and the resume command can be rebuilt from it (T1).
    pub argv: Vec<String>,
    /// Working directory the agent was started in.
    pub cwd: String,
    /// The agent's own session id when the CLI exposes one; required to
    /// build resume argv (T1) and to re-validate identity on reconnect.
    #[serde(default)]
    pub agent_session_id: Option<String>,
    /// Process lifecycle state (§7.3): running / exited / unknown.
    pub state: AgentLifecycle,
    /// Workspace binding, encoded as the crate's opaque id string
    /// (`identity::WorkspaceId` renders as 32 hex digits). A plain string
    /// rather than the typed id because the opaque ids have no serde support
    /// and `identity.rs` is outside this change's scope; typed binding is a
    /// later wiring concern.
    #[serde(default)]
    pub workspace_id: Option<String>,
    /// Pane binding the agent's PTY lives in; same encoding rules as
    /// `workspace_id`.
    #[serde(default)]
    pub pane_id: Option<String>,
    /// Capability tier assigned from the agent's manifest (§7.2).
    pub capability: CapabilityTier,
    /// Group membership — **at most ONE group at a time** (one-to-many,
    /// §7.7). `None` = ungrouped, the default state. Cross-group membership
    /// is impossible by construction; moving groups is an explicit move-out /
    /// move-in and never rewrites task records already produced.
    #[serde(default)]
    pub group: Option<GroupId>,
    /// Whether this agent is a lead. *Which* group it leads is derived from
    /// the group records ([`GroupRecord::lead`]) — never stored twice.
    /// `is_lead == true` while `group == None` is invalid data.
    #[serde(default)]
    pub is_lead: bool,
    /// Unix seconds when this record was created.
    #[serde(default)]
    pub created_at: u64,
    /// Unix seconds of the last observed activity, if any.
    #[serde(default)]
    pub last_active_at: Option<u64>,
}

/// Opaque identifier of a group (§7.7).
///
/// A newtype rather than a string alias so group ids cannot be mixed up with
/// member/agent ids at call sites; serde-transparent so the wire form stays
/// a plain string.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(transparent)]
pub struct GroupId(String);

impl GroupId {
    /// Wrap a raw id string. Non-empty-ness of ids is not validated here —
    /// group identity validation belongs with the future storage layer.
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    /// Borrow the raw id string.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for GroupId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Why [`GroupRecord::new`] rejected a candidate group.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupError {
    /// §7.7: a lead can never be empty — the model contains no "no lead"
    /// state, so any group is always dispatchable.
    EmptyLead,
    /// The lead must be one of the group's members (no lead outside the
    /// group, no cross-group lead).
    LeadNotMember,
}

impl fmt::Display for GroupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyLead => write!(f, "group lead must not be empty"),
            Self::LeadNotMember => write!(f, "group lead must be a member of the group"),
        }
    }
}

impl std::error::Error for GroupError {}

/// A group (§7.7, CHG-016): a **global** object, not bound to any workspace.
///
/// The lead is a non-optional member id: "lead can never be empty" is part
/// of the data model. Since a plain `String` can still be empty, the
/// validating constructor [`GroupRecord::new`] is the type-level enforcement
/// point and returns [`Result`] — construct groups through it. (Direct serde
/// deserialization can bypass validation; untrusted persisted input must be
/// re-checked through `new` by the future storage layer.)
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct GroupRecord {
    /// Stable group id.
    pub id: GroupId,
    /// Human-readable group name shown on the group card (§7.4).
    pub name: String,
    /// Group color as a hex string (e.g. `#5b8def`, leading `#` kept).
    pub color: String,
    /// Member agent ids. A member belongs to **at most one** group at a time
    /// (one-to-many); moving groups is explicit.
    pub members: Vec<String>,
    /// The lead member id — non-optional and guaranteed non-empty and a
    /// member of `members` when built via [`GroupRecord::new`]. Lead exists
    /// the instant grouping happens (focused/first member) and is only ever
    /// changed by explicit user re-selection (§7.7).
    pub lead: String,
    /// Dispatch revision of this group. Frozen at dispatch time by the
    /// kernel — freezing is a kernel concern, the field is documented here
    /// so its meaning stays unambiguous; monotonic within the group.
    pub revision: u64,
    /// Unix seconds when the group was created.
    #[serde(default)]
    pub created_at: u64,
    /// Unix seconds of the last group mutation (rename, membership, lead
    /// change, …).
    #[serde(default)]
    pub updated_at: u64,
}

impl GroupRecord {
    /// Validating constructor: rejects an empty lead ([`GroupError::EmptyLead`])
    /// and a lead that is not one of `members` ([`GroupError::LeadNotMember`]).
    ///
    /// `now` seeds both `created_at` and `updated_at` as unix seconds.
    pub fn new(
        id: GroupId,
        name: impl Into<String>,
        color: impl Into<String>,
        members: Vec<String>,
        lead: impl Into<String>,
        now: u64,
    ) -> Result<Self, GroupError> {
        let lead = lead.into();
        if lead.is_empty() {
            return Err(GroupError::EmptyLead);
        }
        if !members.contains(&lead) {
            return Err(GroupError::LeadNotMember);
        }
        Ok(Self {
            id,
            name: name.into(),
            color: color.into(),
            members,
            lead,
            revision: 0,
            created_at: now,
            updated_at: now,
        })
    }
}

/// Result of a **protocol** delivery (L1 side-channel or L3 ACP, §7.5).
///
/// Honesty rules (spec invariant 6) — load-bearing:
///
/// - [`Self::TransportFailed`] means the transport broke **and the request
///   may already have executed**. It must **never** be auto-retried:
///   retrying a request the agent possibly already ran would execute it
///   twice. Any retry is an explicit user action.
/// - [`Self::Rejected`] carries the protocol's/agent's reason and is a
///   definite non-execution.
/// - [`Self::Delivered`] means the protocol accepted the message; it does
///   not claim the agent finished acting on it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProtocolDelivery {
    /// The protocol accepted the message.
    Delivered,
    /// The protocol or agent rejected it; `reason` is shown to the user
    /// verbatim (never swallowed).
    Rejected { reason: String },
    /// Transport failure: **may have executed, never auto-retry** (§7.5).
    ///
    /// Encoded as a **unit variant** on purpose — `may_have_executed` is
    /// `true` *by construction*, so there is no field that could ever
    /// serialize `false` and lie about the risk.
    TransportFailed,
}

impl ProtocolDelivery {
    /// Whether the outcome leaves open that the request executed anyway.
    ///
    /// `Some(true)` only for [`Self::TransportFailed`] (always `true` by
    /// construction); `None` for outcomes that do not carry this risk
    /// (`Delivered` / `Rejected`).
    pub fn may_have_executed(&self) -> Option<bool> {
        matches!(self, Self::TransportFailed).then_some(true)
    }
}

/// Result of a **PTY injection** delivery (L2, §7.5).
///
/// [`Self::WrittenToTerminal`] states only that bytes were written to the
/// terminal. Whether the *agent* received or processed them is **UNKNOWN** —
/// never render or log this as "delivered to the agent" (spec invariant 6).
/// Content-fidelity limits (newline normalization, control-character
/// stripping, the ~16KB single-shot cap) belong to the future injection
/// layer, not to this type. When receipt matters, the uncertainty is
/// resolved by an explicit [`UncertainAction`] — never automatically.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InjectionDelivery {
    /// Bytes were written to the terminal; agent receipt is unknown.
    WrittenToTerminal,
}

/// The three explicit ways to resolve an uncertain injection (§7.5).
///
/// **Never auto-retry**: Ridge always waits for the user to pick one of
/// these; the system never re-sends on its own.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UncertainAction {
    /// Ask/confirm with the agent whether the original request arrived.
    ConfirmOriginal,
    /// Inspect the terminal first, then retry only if nothing arrived.
    CheckAndRetry,
    /// Re-send a byte-identical request (same bytes, no edits).
    RetryByteIdentical,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample_agent() -> AgentRecord {
        AgentRecord {
            kind: "claude".to_string(),
            argv: vec!["claude".to_string(), "--continue".to_string()],
            cwd: "D:/Coding/demo".to_string(),
            agent_session_id: Some("sess-42".to_string()),
            state: AgentLifecycle::Running,
            workspace_id: Some("0123456789abcdef0123456789abcdef".to_string()),
            pane_id: Some("feedfacefeedfacefeedfacefeedface".to_string()),
            capability: CapabilityTier::T3,
            group: None,
            is_lead: false,
            created_at: 1_766_000_000,
            last_active_at: Some(1_766_000_123),
        }
    }

    #[test]
    fn agent_record_serde_roundtrip_ungrouped() {
        let record = sample_agent();
        let text = serde_json::to_string(&record).unwrap();
        let back: AgentRecord = serde_json::from_str(&text).unwrap();
        assert_eq!(back, record);
        assert!(back.group.is_none());
        assert!(!back.is_lead);
    }

    #[test]
    fn agent_record_serde_roundtrip_grouped_lead() {
        let mut record = sample_agent();
        record.group = Some(GroupId::new("grp-alpha"));
        record.is_lead = true;
        record.state = AgentLifecycle::Exited { code: Some(0) };
        let text = serde_json::to_string(&record).unwrap();
        let back: AgentRecord = serde_json::from_str(&text).unwrap();
        assert_eq!(back, record);
        assert_eq!(back.group.as_ref().map(GroupId::as_str), Some("grp-alpha"));
        assert!(back.is_lead);
    }

    /// One-to-many (§7.7): membership is `Option<GroupId>` — one record with
    /// `None` (ungrouped) and one with `Some` (exactly one group); there is
    /// no field shape that could hold two groups.
    #[test]
    fn agent_record_one_to_many_at_most_one_group() {
        let ungrouped = sample_agent();
        let mut grouped = sample_agent();
        grouped.group = Some(GroupId::new("grp-alpha"));

        assert!(ungrouped.group.is_none());
        assert!(grouped.group.is_some());

        let value = serde_json::to_value(&ungrouped).unwrap();
        assert_eq!(value["group"], json!(null));
        let value = serde_json::to_value(&grouped).unwrap();
        assert_eq!(value["group"], json!("grp-alpha"));
    }

    #[test]
    fn lifecycle_serde_shapes_all_variants() {
        for state in [
            AgentLifecycle::Running,
            AgentLifecycle::Exited { code: Some(3) },
            AgentLifecycle::Exited { code: None },
            AgentLifecycle::Unknown,
        ] {
            let text = serde_json::to_string(&state).unwrap();
            let back: AgentLifecycle = serde_json::from_str(&text).unwrap();
            assert_eq!(back, state);
        }
        assert_eq!(serde_json::to_value(AgentLifecycle::Running).unwrap(), json!("running"));
        assert_eq!(
            serde_json::to_value(AgentLifecycle::Exited { code: None }).unwrap(),
            json!({ "exited": { "code": null } })
        );
        assert_eq!(serde_json::to_value(AgentLifecycle::Unknown).unwrap(), json!("unknown"));
    }

    #[test]
    fn group_record_new_accepts_non_empty_lead() {
        let record = GroupRecord::new(
            GroupId::new("grp-alpha"),
            "Alpha",
            "#5b8def",
            vec!["agent-a".to_string(), "agent-b".to_string()],
            "agent-a",
            1_766_000_000,
        )
        .expect("non-empty lead that is a member must be accepted");
        assert_eq!(record.lead, "agent-a");
        assert_eq!(record.revision, 0);
        assert_eq!(record.created_at, 1_766_000_000);
        assert_eq!(record.updated_at, 1_766_000_000);
    }

    /// §7.7: "lead can never be empty" — the model has no no-lead state.
    #[test]
    fn group_record_new_rejects_empty_lead() {
        let err = GroupRecord::new(
            GroupId::new("grp-beta"),
            "Beta",
            "#ff0000",
            vec!["agent-a".to_string()],
            "",
            0,
        )
        .expect_err("empty lead must not construct a GroupRecord");
        assert_eq!(err, GroupError::EmptyLead);
        assert!(!err.to_string().is_empty());
    }

    #[test]
    fn group_record_new_rejects_lead_outside_members() {
        let err = GroupRecord::new(
            GroupId::new("grp-beta"),
            "Beta",
            "#ff0000",
            vec!["agent-a".to_string()],
            "agent-z",
            0,
        )
        .expect_err("a lead that is not a member must not construct");
        assert_eq!(err, GroupError::LeadNotMember);
    }

    #[test]
    fn group_record_and_id_serde_roundtrip() {
        let record = GroupRecord::new(
            GroupId::new("grp-alpha"),
            "Alpha",
            "#5b8def",
            vec!["agent-a".to_string(), "agent-b".to_string()],
            "agent-b",
            1_766_000_000,
        )
        .unwrap();
        let text = serde_json::to_string(&record).unwrap();
        let back: GroupRecord = serde_json::from_str(&text).unwrap();
        assert_eq!(back, record);

        let id_text = serde_json::to_string(&GroupId::new("grp-alpha")).unwrap();
        assert_eq!(serde_json::from_str::<GroupId>(&id_text).unwrap(), record.id);
        assert_eq!(id_text, "\"grp-alpha\"");
    }

    #[test]
    fn capability_tier_matrix_is_cumulative() {
        let all = [
            Capability::Relaunch,
            Capability::Resume,
            Capability::Enumerate,
            Capability::SideChannel,
            Capability::Acp,
        ];
        // (tier, capabilities it supports) per §7.2: T0 Relaunch only,
        // each tier adds exactly one capability on top.
        let expected = [
            (CapabilityTier::T0, vec![Capability::Relaunch]),
            (CapabilityTier::T1, vec![Capability::Relaunch, Capability::Resume]),
            (
                CapabilityTier::T2,
                vec![Capability::Relaunch, Capability::Resume, Capability::Enumerate],
            ),
            (
                CapabilityTier::T3,
                vec![
                    Capability::Relaunch,
                    Capability::Resume,
                    Capability::Enumerate,
                    Capability::SideChannel,
                ],
            ),
            (CapabilityTier::T4, all.to_vec()),
        ];
        for (tier, supported) in expected {
            for cap in all {
                let want = supported.contains(&cap);
                assert_eq!(tier.supports(cap), want, "tier {tier:?} vs capability {cap:?}");
            }
        }
        // Spot-check the exact matrix wording from the task: T0 Relaunch only,
        // T1 adds Resume, T2 adds Enumerate, T3 adds SideChannel, T4 adds Acp.
        assert!(CapabilityTier::T0.supports(Capability::Relaunch));
        assert!(!CapabilityTier::T0.supports(Capability::Resume));
        assert!(CapabilityTier::T1.supports(Capability::Resume));
        assert!(CapabilityTier::T2.supports(Capability::Enumerate));
        assert!(CapabilityTier::T3.supports(Capability::SideChannel));
        assert!(CapabilityTier::T4.supports(Capability::Acp));
        assert!(!CapabilityTier::T3.supports(Capability::Acp));
    }

    #[test]
    fn capability_tier_serde_lowercase_roundtrip() {
        for (tier, wire) in [
            (CapabilityTier::T0, "t0"),
            (CapabilityTier::T1, "t1"),
            (CapabilityTier::T2, "t2"),
            (CapabilityTier::T3, "t3"),
            (CapabilityTier::T4, "t4"),
        ] {
            assert_eq!(serde_json::to_value(tier).unwrap(), json!(wire));
            assert_eq!(serde_json::from_value::<CapabilityTier>(json!(wire)).unwrap(), tier);
        }
        for cap in [
            Capability::Relaunch,
            Capability::Resume,
            Capability::Enumerate,
            Capability::SideChannel,
            Capability::Acp,
        ] {
            let text = serde_json::to_string(&cap).unwrap();
            assert_eq!(serde_json::from_str::<Capability>(&text).unwrap(), cap);
        }
    }

    /// Honesty (§7.5): transport failure serializes as a bare variant name —
    /// there is no `may_have_executed` field that could ever carry `false`.
    #[test]
    fn transport_failed_serializes_as_plain_string_and_always_may_have_executed() {
        let value = serde_json::to_value(ProtocolDelivery::TransportFailed).unwrap();
        assert_eq!(value, json!("transport_failed"));
        assert!(value.is_string());

        let back = serde_json::from_str::<ProtocolDelivery>("\"transport_failed\"").unwrap();
        assert_eq!(back, ProtocolDelivery::TransportFailed);
        assert_eq!(back.may_have_executed(), Some(true));
        assert_eq!(ProtocolDelivery::TransportFailed.may_have_executed(), Some(true));

        // The other outcomes carry no "may have executed" risk flag.
        assert_eq!(ProtocolDelivery::Delivered.may_have_executed(), None);
        assert_eq!(
            ProtocolDelivery::Rejected { reason: "policy".to_string() }.may_have_executed(),
            None
        );
    }

    #[test]
    fn protocol_delivery_rejected_roundtrip_keeps_reason() {
        let delivery = ProtocolDelivery::Rejected { reason: "context window exceeded".to_string() };
        let value = serde_json::to_value(&delivery).unwrap();
        assert_eq!(value, json!({ "rejected": { "reason": "context window exceeded" } }));
        let back: ProtocolDelivery = serde_json::from_value(value).unwrap();
        assert_eq!(back, delivery);
        assert_eq!(serde_json::to_value(ProtocolDelivery::Delivered).unwrap(), json!("delivered"));
    }

    /// Delivery distinctness (§7.5): protocol transport failure and PTY
    /// injection write are different states with different wire shapes —
    /// they must never alias into one "sent" claim.
    #[test]
    fn delivery_states_are_distinct() {
        let written = serde_json::to_value(InjectionDelivery::WrittenToTerminal).unwrap();
        let transport = serde_json::to_value(ProtocolDelivery::TransportFailed).unwrap();
        assert_eq!(written, json!("written_to_terminal"));
        assert_ne!(written, transport);

        let back: InjectionDelivery = serde_json::from_value(written).unwrap();
        assert_eq!(back, InjectionDelivery::WrittenToTerminal);
    }

    #[test]
    fn uncertain_action_roundtrip_all_variants() {
        for action in [
            UncertainAction::ConfirmOriginal,
            UncertainAction::CheckAndRetry,
            UncertainAction::RetryByteIdentical,
        ] {
            let text = serde_json::to_string(&action).unwrap();
            let back: UncertainAction = serde_json::from_str(&text).unwrap();
            assert_eq!(back, action);
        }
        assert_eq!(
            serde_json::to_value(UncertainAction::ConfirmOriginal).unwrap(),
            json!("confirm_original")
        );
        assert_eq!(
            serde_json::to_value(UncertainAction::CheckAndRetry).unwrap(),
            json!("check_and_retry")
        );
        assert_eq!(
            serde_json::to_value(UncertainAction::RetryByteIdentical).unwrap(),
            json!("retry_byte_identical")
        );
    }
}
