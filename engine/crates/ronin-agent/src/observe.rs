//! Bounded, stable pages shared by one-shot queries and live sessions.
use anyhow::{Result, ensure};
use ronin_game::Game;
use serde_json::{Value, json};

fn bounds(offset: u64, limit: u64) -> Result<(usize, usize)> {
    ensure!((1..=100).contains(&limit), "E_LIMIT: limit 1..100");
    Ok((offset.try_into()?, limit as usize))
}
pub fn page(doc: &mut Value, key: &str, offset: u64, limit: u64) -> Result<()> {
    let (start, limit) = bounds(offset, limit)?;
    let mut remaining = 49000usize;
    let mut size = |val: &Value, extra: usize| -> Result<bool> {
        if let Some(left) = remaining.checked_sub(serde_json::to_vec(val)?.len() + extra + 1) {
            remaining = left;
            return Ok(true);
        }
        Ok(false)
    };
    let (count, len) = match doc.get_mut(key) {
        Some(Value::Array(list)) => {
            let count = list.len();
            let mut page = vec![];
            for row in std::mem::take(list).into_iter().skip(start).take(limit) {
                if !size(&row, 0)? {
                    break;
                }
                page.push(row);
            }
            *list = page;
            (count, list.len())
        }
        Some(Value::Object(map)) => {
            let count = map.len();
            for (id, row) in std::mem::take(map).into_iter().skip(start).take(limit) {
                if !size(&row, id.len() + 3)? {
                    break;
                }
                map.insert(id, row);
            }
            (count, map.len())
        }
        _ => return Ok(()),
    };
    ensure!(len > 0 || start >= count, "E_LIMIT: row too large");
    let end = start.saturating_add(len);
    doc["count"] = json!(count);
    doc["next_offset"] = json!((end < count).then_some(end));
    Ok(())
}

pub fn region(game: &Game, region: [f32; 6], offset: u64, limit: u64) -> Result<Value> {
    ensure!(
        region.iter().all(|v| v.is_finite()) && (0..3).all(|i| region[i] <= region[i + 3]),
        "E_INPUT: region requires min xyz followed by max xyz in metres"
    );
    let world = game.world();
    let (start, limit) = bounds(offset, limit)?;
    let mut count = 0;
    let mut rows = vec![];
    for id in world.query("Transform")? {
        let position = world.global(&id)?.w_axis.truncate().to_array();
        if (0..3).any(|i| position[i] < region[i] || position[i] > region[i + 3]) {
            continue;
        }
        if count >= start && rows.len() < limit {
            let item = world.entity(&id)?;
            rows.push(json!({"id":id,"position":position,"parent":item.parent,"asset":item.components.get("Renderable").map(|r|&r["asset"]),"tag":item.components.get("Tag").map(|t|&t["value"])}));
        }
        count += 1;
    }
    let end = start.saturating_add(rows.len());
    Ok(
        json!({"bounds":region,"count":count,"entities":rows,"next_offset":(end<count).then_some(end)}),
    )
}
