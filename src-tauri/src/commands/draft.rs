use crate::card_db;
use crate::db::DatabaseManager;
use crate::draft::{DraftState, PackStatus};
use sqlx::Row;

#[derive(Clone)]
pub struct SharedDraftState(pub std::sync::Arc<tokio::sync::Mutex<DraftState>>);

/// Minimum games-in-hand before a win rate is treated as signal. Under a few
/// hundred games the rate swings by whole percentage points on noise, which is
/// exactly the regime a freshly released set sits in — so these cards are shown
/// with their sample size and no grade, rather than being ranked on noise.
const MIN_GIH_SAMPLE: i64 = 200;

/// Grades a card against the spread of its own set rather than a fixed cutoff.
/// Absolute win rates are not comparable across sets — a 57% card is unremarkable
/// in a high-variance set and a bomb in a flat one — so the bands are in standard
/// deviations from the set's mean.
pub fn grade_for(gih_wr: f64, mean: f64, stddev: f64) -> &'static str {
    if stddev <= 0.0 {
        return "C";
    }
    let z = (gih_wr - mean) / stddev;
    if z >= 2.0 {
        "A+"
    } else if z >= 1.5 {
        "A"
    } else if z >= 1.0 {
        "B+"
    } else if z >= 0.5 {
        "B"
    } else if z >= 0.0 {
        "C+"
    } else if z >= -0.5 {
        "C"
    } else if z >= -1.0 {
        "C-"
    } else if z >= -1.5 {
        "D"
    } else {
        "F"
    }
}

/// Current draft state, with the pack enriched from the cached 17Lands ratings
/// and sorted best-first. Cards without a usable sample sort last and carry no
/// grade.
#[tauri::command]
pub async fn get_draft_state(
    state: tauri::State<'_, SharedDraftState>,
) -> Result<serde_json::Value, String> {
    let draft = state.0.lock().await;

    if !draft.is_active && draft.current.is_none() {
        return Ok(serde_json::json!({ "is_active": false }));
    }

    let db = DatabaseManager::init().await.map_err(|e| e.to_string())?;
    let set_code = draft.set_code.clone().unwrap_or_default();
    let format = draft.api_format.clone().unwrap_or_default();

    let meta = sqlx::query(
        "SELECT card_count, mean_gih, stddev_gih, fetched_at FROM draft_ratings_meta WHERE set_code = ? AND format = ?",
    )
    .bind(&set_code)
    .bind(&format)
    .fetch_optional(db.pool())
    .await
    .map_err(|e| e.to_string())?;

    let (mean, stddev, fetched_at) = match &meta {
        Some(row) => (
            row.try_get::<Option<f64>, _>("mean_gih").unwrap_or(None).unwrap_or(0.0),
            row.try_get::<Option<f64>, _>("stddev_gih").unwrap_or(None).unwrap_or(0.0),
            row.try_get::<String, _>("fetched_at").ok(),
        ),
        None => (0.0, 0.0, None),
    };

    let mut cards: Vec<serde_json::Value> = Vec::new();
    if let Some(current) = &draft.current {
        for grp_id in &current.card_ids {
            let rating = sqlx::query(
                "SELECT name, rarity, color, gih_wr, gih_count, alsa, ata, iwd FROM draft_ratings WHERE set_code = ? AND format = ? AND grp_id = ?",
            )
            .bind(&set_code)
            .bind(&format)
            .bind(*grp_id as i64)
            .fetch_optional(db.pool())
            .await
            .map_err(|e| e.to_string())?;

            // Fall back to the local card cache for the name so an unrated card
            // (a new printing, or a set 17Lands has no data for) still renders.
            let local = card_db::get_card_metadata(db.pool(), *grp_id as i64)
                .await
                .ok()
                .flatten();

            let (name, rarity, color, gih_wr, gih_count, alsa, ata, iwd) = match &rating {
                Some(r) => (
                    r.try_get::<String, _>("name").unwrap_or_default(),
                    r.try_get::<Option<String>, _>("rarity").unwrap_or(None),
                    r.try_get::<Option<String>, _>("color").unwrap_or(None),
                    r.try_get::<Option<f64>, _>("gih_wr").unwrap_or(None),
                    r.try_get::<Option<i64>, _>("gih_count").unwrap_or(None),
                    r.try_get::<Option<f64>, _>("alsa").unwrap_or(None),
                    r.try_get::<Option<f64>, _>("ata").unwrap_or(None),
                    r.try_get::<Option<f64>, _>("iwd").unwrap_or(None),
                ),
                None => (String::new(), None, None, None, None, None, None, None),
            };

            let name = if name.is_empty() {
                local.as_ref().map(|m| m.name.clone()).unwrap_or_else(|| format!("#{}", grp_id))
            } else {
                name
            };

            let sample_ok = gih_count.unwrap_or(0) >= MIN_GIH_SAMPLE;
            let grade = match (gih_wr, sample_ok) {
                (Some(wr), true) => Some(grade_for(wr, mean, stddev)),
                _ => None,
            };

            cards.push(serde_json::json!({
                "grp_id": grp_id,
                "name": name,
                "rarity": rarity,
                "color": color,
                "gih_wr": gih_wr,
                "gih_count": gih_count,
                "alsa": alsa,
                "ata": ata,
                "iwd": iwd,
                "grade": grade,
                "low_sample": !sample_ok,
            }));
        }
    }

    // Best first; anything without a usable sample sinks to the bottom rather
    // than being interleaved on a number we do not trust.
    cards.sort_by(|a, b| {
        let key = |c: &serde_json::Value| {
            if c["low_sample"].as_bool().unwrap_or(true) {
                f64::MIN
            } else {
                c["gih_wr"].as_f64().unwrap_or(f64::MIN)
            }
        };
        key(b).partial_cmp(&key(a)).unwrap_or(std::cmp::Ordering::Equal)
    });

    let mut pool: Vec<serde_json::Value> = Vec::new();
    for grp_id in &draft.pool {
        let meta = card_db::get_card_metadata(db.pool(), *grp_id as i64).await.ok().flatten();
        pool.push(serde_json::json!({
            "grp_id": grp_id,
            "name": meta.as_ref().map(|m| m.name.clone()).unwrap_or_else(|| format!("#{}", grp_id)),
            "colors": meta.as_ref().and_then(|m| m.colors.clone()),
        }));
    }

    let (status, pack, pick, picked) = match &draft.current {
        Some(c) => {
            let (status, picked) = match &c.status {
                PackStatus::AwaitingPick => ("awaiting_pick", None),
                PackStatus::AlreadyPicked { picked } => ("already_picked", *picked),
            };
            (Some(status), Some(c.pack), Some(c.pick), picked)
        }
        None => (None, None, None, None),
    };

    Ok(serde_json::json!({
        "is_active": draft.is_active,
        "event_name": draft.event_name,
        "set_code": draft.set_code,
        "api_format": draft.api_format,
        "status": status,
        "pack": pack,
        "pick": pick,
        "picked": picked,
        "ratings_available": meta.is_some(),
        "ratings_fetched_at": fetched_at,
        "cards": cards,
        "pool": pool,
    }))
}

/// Reports whether cached ratings for a set+format are present and how old they
/// are, so the frontend can decide whether to re-fetch from 17Lands.
#[tauri::command]
pub async fn get_draft_ratings_status(
    set_code: String,
    format: String,
) -> Result<serde_json::Value, String> {
    let db = DatabaseManager::init().await.map_err(|e| e.to_string())?;
    let row = sqlx::query(
        "SELECT fetched_at, card_count FROM draft_ratings_meta WHERE set_code = ? AND format = ?",
    )
    .bind(set_code.to_uppercase())
    .bind(&format)
    .fetch_optional(db.pool())
    .await
    .map_err(|e| e.to_string())?;

    Ok(match row {
        Some(r) => serde_json::json!({
            "cached": true,
            "fetched_at": r.try_get::<String, _>("fetched_at").ok(),
            "card_count": r.try_get::<i64, _>("card_count").unwrap_or(0),
        }),
        None => serde_json::json!({ "cached": false }),
    })
}

/// Persists a 17Lands `card_ratings` payload fetched by the frontend, and
/// recomputes the set's mean/standard deviation for grading.
///
/// 17Lands keys rows by `mtga_id`, which is the Arena GrpId, so the rows join
/// straight onto cards_cache with no name matching. Rows without an id are
/// dropped rather than guessed at.
#[tauri::command]
pub async fn save_draft_ratings(
    set_code: String,
    format: String,
    cards: serde_json::Value,
) -> Result<serde_json::Value, String> {
    let db = DatabaseManager::init().await.map_err(|e| e.to_string())?;
    let set_code = set_code.to_uppercase();
    let rows = cards.as_array().cloned().unwrap_or_default();

    let mut saved = 0usize;
    let mut unmatched = 0usize;
    let mut samples: Vec<f64> = Vec::new();

    let mut tx = db.pool().begin().await.map_err(|e| e.to_string())?;
    for c in &rows {
        let grp_id = match c.get("mtga_id").and_then(|v| v.as_i64()) {
            Some(id) => id,
            None => continue,
        };
        let name = c.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
        if name.is_empty() {
            continue;
        }
        let gih_wr = c.get("ever_drawn_win_rate").and_then(|v| v.as_f64());
        let gih_count = c.get("ever_drawn_game_count").and_then(|v| v.as_i64());

        if let (Some(wr), Some(n)) = (gih_wr, gih_count) {
            if n >= MIN_GIH_SAMPLE {
                samples.push(wr);
            }
        }

        sqlx::query(
            r#"
            INSERT INTO draft_ratings
                (set_code, format, grp_id, name, rarity, color, gih_wr, gih_count, alsa, ata, iwd, win_rate)
            VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
            ON CONFLICT(set_code, format, grp_id) DO UPDATE SET
                name = excluded.name,
                rarity = excluded.rarity,
                color = excluded.color,
                gih_wr = excluded.gih_wr,
                gih_count = excluded.gih_count,
                alsa = excluded.alsa,
                ata = excluded.ata,
                iwd = excluded.iwd,
                win_rate = excluded.win_rate
            "#,
        )
        .bind(&set_code)
        .bind(&format)
        .bind(grp_id)
        .bind(&name)
        .bind(c.get("rarity").and_then(|v| v.as_str()))
        .bind(c.get("color").and_then(|v| v.as_str()))
        .bind(gih_wr)
        .bind(gih_count)
        .bind(c.get("avg_seen").and_then(|v| v.as_f64()))
        .bind(c.get("avg_pick").and_then(|v| v.as_f64()))
        .bind(c.get("drawn_improvement_win_rate").and_then(|v| v.as_f64()))
        .bind(c.get("win_rate").and_then(|v| v.as_f64()))
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;
        saved += 1;
    }
    tx.commit().await.map_err(|e| e.to_string())?;

    // The whole feature rests on mtga_id matching the local card database, so
    // surface any drift instead of silently showing packs with missing cards.
    for c in &rows {
        if let Some(id) = c.get("mtga_id").and_then(|v| v.as_i64()) {
            if card_db::get_card_metadata(db.pool(), id).await.ok().flatten().is_none() {
                unmatched += 1;
            }
        }
    }

    let count = samples.len() as f64;
    let (mean, stddev) = if count > 1.0 {
        let mean = samples.iter().sum::<f64>() / count;
        let variance = samples.iter().map(|s| (s - mean).powi(2)).sum::<f64>() / (count - 1.0);
        (Some(mean), Some(variance.sqrt()))
    } else {
        (None, None)
    };

    sqlx::query(
        r#"
        INSERT INTO draft_ratings_meta (set_code, format, fetched_at, card_count, mean_gih, stddev_gih)
        VALUES (?, ?, ?, ?, ?, ?)
        ON CONFLICT(set_code, format) DO UPDATE SET
            fetched_at = excluded.fetched_at,
            card_count = excluded.card_count,
            mean_gih = excluded.mean_gih,
            stddev_gih = excluded.stddev_gih
        "#,
    )
    .bind(&set_code)
    .bind(&format)
    .bind(chrono::Utc::now().to_rfc3339())
    .bind(saved as i64)
    .bind(mean)
    .bind(stddev)
    .execute(db.pool())
    .await
    .map_err(|e| e.to_string())?;

    Ok(serde_json::json!({
        "saved": saved,
        "graded_sample": samples.len(),
        "unmatched_in_card_cache": unmatched,
        "mean_gih": mean,
        "stddev_gih": stddev,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grades_are_relative_to_the_set_spread() {
        // HOB's real shape: mean ~0.55, sigma ~0.035.
        let (mean, stddev) = (0.55, 0.035);
        assert_eq!(grade_for(0.633, mean, stddev), "A+"); // Bilbo, Luckwearer
        assert_eq!(grade_for(0.601, mean, stddev), "B+"); // Patient Instructor
        assert_eq!(grade_for(0.524, mean, stddev), "C-"); // z = -0.74
        assert_eq!(grade_for(0.545, mean, stddev), "C"); // z = -0.14
        assert_eq!(grade_for(0.480, mean, stddev), "F");

        // The same absolute win rate lands differently in a flatter set.
        assert_eq!(grade_for(0.601, 0.55, 0.015), "A+");
    }

    #[test]
    fn a_degenerate_spread_does_not_produce_a_division_by_zero() {
        assert_eq!(grade_for(0.60, 0.55, 0.0), "C");
    }
}
