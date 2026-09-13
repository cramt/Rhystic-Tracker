use serde::Serialize;

use crate::parser::ParsedEvent;

/// Why a pack is on screen. Arena emits packs through two paths — one before
/// the pick and one after it — and conflating them would show a resolved pack
/// as though it were still a live decision, so the provenance travels with the
/// pack rather than in a separate flag the UI could forget to check.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum PackStatus {
    /// Presented by Arena and waiting on the player.
    AwaitingPick,
    /// Reconstructed after the fact. Review only; never a recommendation.
    AlreadyPicked { picked: Option<u32> },
}

#[derive(Debug, Clone, Serialize)]
pub struct CurrentPack {
    pub pack: u32,
    pub pick: u32,
    pub card_ids: Vec<u32>,
    #[serde(flatten)]
    pub status: PackStatus,
}

#[derive(Debug, Default, Clone, Serialize)]
pub struct DraftState {
    pub is_active: bool,
    pub event_name: Option<String>,
    pub set_code: Option<String>,
    pub api_format: Option<String>,
    pub current: Option<CurrentPack>,
    pub pool: Vec<u32>,

    /// Coordinate of the last pick added to the pool. Human drafts report a
    /// pick twice — once as a standalone MakePick and once inside the combined
    /// record — so a repeat for the same coordinate is dropped. Comparing
    /// coordinates rather than card ids keeps back-to-back picks of the same
    /// common working.
    #[serde(skip)]
    last_pick_coord: Option<(u32, u32)>,
}

impl DraftState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn apply(&mut self, event: &ParsedEvent) {
        match event {
            ParsedEvent::DraftStarted { event_name, set_code, api_format } => {
                *self = DraftState {
                    is_active: true,
                    event_name: Some(event_name.clone()),
                    set_code: set_code.clone(),
                    api_format: Some(api_format.clone()),
                    ..Default::default()
                };
            }

            ParsedEvent::DraftPack { pack, pick, card_ids, picked, live } => {
                // A pack can arrive without a preceding pod join when the app
                // starts mid-draft, so treat it as enough to go active.
                self.is_active = true;

                if *live {
                    self.current = Some(CurrentPack {
                        pack: *pack,
                        pick: *pick,
                        card_ids: card_ids.clone(),
                        status: PackStatus::AwaitingPick,
                    });
                } else {
                    self.current = Some(CurrentPack {
                        pack: *pack,
                        pick: *pick,
                        card_ids: card_ids.clone(),
                        status: PackStatus::AlreadyPicked { picked: *picked },
                    });
                    if let Some(grp_id) = picked {
                        self.record_pick(*grp_id, (*pack, *pick));
                    }
                }
            }

            ParsedEvent::DraftPick { grp_id } => {
                // The standalone pick event carries no usable coordinate of its
                // own, so it is attributed to the pack currently on screen.
                if let Some(coord) = self.current.as_ref().map(|c| (c.pack, c.pick)) {
                    self.record_pick(*grp_id, coord);
                } else {
                    self.pool.push(*grp_id);
                }

                if let Some(current) = self.current.as_mut() {
                    current.status = PackStatus::AlreadyPicked { picked: Some(*grp_id) };
                }
            }

            ParsedEvent::DraftComplete => {
                self.is_active = false;
                self.current = None;
            }

            _ => {}
        }
    }

    fn record_pick(&mut self, grp_id: u32, coord: (u32, u32)) {
        if self.last_pick_coord == Some(coord) {
            return;
        }
        self.pool.push(grp_id);
        self.last_pick_coord = Some(coord);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pack(pack: u32, pick: u32, ids: &[u32], picked: Option<u32>, live: bool) -> ParsedEvent {
        ParsedEvent::DraftPack {
            pack,
            pick,
            card_ids: ids.to_vec(),
            picked,
            live,
        }
    }

    fn started() -> ParsedEvent {
        ParsedEvent::DraftStarted {
            event_name: "PremierDraft_HOB_20260901".to_string(),
            set_code: Some("HOB".to_string()),
            api_format: "PremierDraft".to_string(),
        }
    }

    #[test]
    fn live_pack_awaits_a_pick_and_resolves() {
        let mut state = DraftState::new();
        state.apply(&started());
        state.apply(&pack(1, 1, &[10, 11, 12], None, true));

        let current = state.current.as_ref().expect("pack should be on screen");
        assert_eq!(current.status, PackStatus::AwaitingPick);
        assert_eq!(current.card_ids, vec![10, 11, 12]);
        assert!(state.pool.is_empty());

        state.apply(&ParsedEvent::DraftPick { grp_id: 11 });
        assert_eq!(state.pool, vec![11]);
        assert_eq!(
            state.current.as_ref().unwrap().status,
            PackStatus::AlreadyPicked { picked: Some(11) }
        );
    }

    #[test]
    fn post_pick_record_is_never_marked_awaiting() {
        let mut state = DraftState::new();
        state.apply(&started());
        state.apply(&pack(1, 1, &[10, 11], Some(11), false));

        assert_eq!(
            state.current.as_ref().unwrap().status,
            PackStatus::AlreadyPicked { picked: Some(11) }
        );
        assert_eq!(state.pool, vec![11]);
    }

    #[test]
    fn duplicate_pick_reports_for_one_pack_count_once() {
        // Human drafts emit the pick standalone and again inside the combined
        // record; the pool must not gain two copies.
        let mut state = DraftState::new();
        state.apply(&started());
        state.apply(&pack(1, 1, &[10, 11], None, true));
        state.apply(&ParsedEvent::DraftPick { grp_id: 11 });
        state.apply(&pack(1, 1, &[10, 11], Some(11), false));

        assert_eq!(state.pool, vec![11]);
    }

    #[test]
    fn repeated_picks_of_the_same_card_are_both_kept() {
        let mut state = DraftState::new();
        state.apply(&started());
        state.apply(&pack(1, 1, &[10, 11], None, true));
        state.apply(&ParsedEvent::DraftPick { grp_id: 10 });
        state.apply(&pack(1, 2, &[10, 12], None, true));
        state.apply(&ParsedEvent::DraftPick { grp_id: 10 });

        assert_eq!(state.pool, vec![10, 10], "different packs, same card");
    }

    #[test]
    fn a_new_draft_clears_the_previous_pool() {
        let mut state = DraftState::new();
        state.apply(&started());
        state.apply(&pack(1, 1, &[10], None, true));
        state.apply(&ParsedEvent::DraftPick { grp_id: 10 });
        state.apply(&ParsedEvent::DraftComplete);
        assert!(!state.is_active);

        state.apply(&started());
        assert!(state.pool.is_empty());
        assert!(state.current.is_none());
        assert!(state.is_active);
    }
}
