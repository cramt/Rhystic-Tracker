//! Replays the draft events in a Player.log through the parser and DraftState,
//! printing each pack and pick. Use it to confirm a real draft parses correctly
//! without having to sit in a queue:
//!
//!     cargo run --example offline_draft -- /path/to/Player.log
//!
//! The summary at the end reports which pack path the client actually used.
//! That matters: only Draft.Notify and the quick-draft DraftStatus messages
//! arrive *before* the pick, so a log carrying nothing but the combined
//! post-pick record cannot drive a live assistant.

use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;

use rhystic_tracker::draft::{DraftState, PackStatus};
use rhystic_tracker::parser::{parse_line, ParsedEvent};

fn main() {
    let log_path = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("Player.log"));
    println!("Replaying draft events from {:?}\n", log_path);

    let file = File::open(&log_path).expect("failed to open Player.log");
    let reader = BufReader::new(file);

    let mut state = DraftState::new();
    let (mut live_packs, mut post_pick_packs, mut picks, mut drafts) = (0u32, 0u32, 0u32, 0u32);

    for line in reader.lines().map_while(Result::ok) {
        let event = parse_line(&line);
        match &event {
            ParsedEvent::DraftStarted { event_name, set_code, api_format } => {
                drafts += 1;
                println!(
                    "[DRAFT START] {} (set {}, 17Lands format {})",
                    event_name,
                    set_code.as_deref().unwrap_or("?"),
                    api_format
                );
            }
            ParsedEvent::DraftPack { pack, pick, card_ids, picked, live } => {
                if *live {
                    live_packs += 1;
                } else {
                    post_pick_packs += 1;
                }
                println!(
                    "[PACK {}.{}] {} cards{}{}",
                    pack,
                    pick,
                    card_ids.len(),
                    if *live { " (awaiting pick)" } else { " (after the pick)" },
                    picked.map(|p| format!(", took {}", p)).unwrap_or_default(),
                );
            }
            ParsedEvent::DraftPick { grp_id } => {
                picks += 1;
                println!("[PICK] {}", grp_id);
            }
            ParsedEvent::DraftComplete => println!("[DRAFT COMPLETE]"),
            _ => continue,
        }
        state.apply(&event);
    }

    println!("\n--- summary ---");
    println!("drafts started:        {}", drafts);
    println!("packs before the pick: {}  <- the live assistant needs these", live_packs);
    println!("packs after the pick:  {}", post_pick_packs);
    println!("pick events:           {}", picks);
    println!("final pool size:       {}", state.pool.len());
    match state.current.as_ref().map(|c| &c.status) {
        Some(PackStatus::AwaitingPick) => println!("ended mid-pick with a pack on screen"),
        Some(PackStatus::AlreadyPicked { .. }) => println!("ended just after a pick"),
        None => println!("no pack in progress at end of log"),
    }

    if live_packs == 0 && post_pick_packs > 0 {
        println!(
            "\nWARNING: this log contains only post-pick pack records. Live pick \
             recommendations are not possible from it; check that Detailed Logs \
             (Plugin Support) is enabled in MTGA."
        );
    }
}
