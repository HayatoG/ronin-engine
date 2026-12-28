//! Resolve package data against the current tick before crossing the UI boundary.
use ronin_game::Game;
use ronin_project::presentation::{Caption, Presentation};
use ronin_ui::{Icon, Label, Model, Screen};
use serde_json::json;

pub fn gameplay_model(game: &Game) -> Model {
    presentation(
        game,
        if game.state.flags.victory {
            Screen::Victory
        } else {
            Screen::Playing
        },
    )
}

/// Only the selected labels and drawings reach the renderer and its cache.
pub fn presentation(game: &Game, screen: Screen) -> Model {
    let mut model = Model::new(screen);
    model.title.clone_from(&game.project.title);
    let state = &game.state;
    model.objective = state
        .objective
        .as_ref()
        .filter(|s| !s.is_empty())
        .map(Label::plain);
    let Some(hud) = &game.project.presentation else {
        // Existing, unconfigured projects can supply live interaction and item names.
        model.prompt = state.target.as_deref().and_then(|id| {
            let interaction = game.world().component(&id.into(), "Interaction").ok()?;
            Some(Label::plain(interaction["action"].as_str()?))
        });
        let mut items = state.items.iter().filter(|(_, n)| **n > 0);
        if let Some((item, count)) = items.next() {
            let mut text = format!("{} × {count}", item.replace('_', " "));
            let extra = items.count();
            if extra != 0 {
                text.push_str(&format!("   +{extra}"));
            }
            model.inventory = Some(Label::plain(text));
        }
        return model;
    };

    model.theme = hud.theme;
    model.menu.clone_from(&hud.menu);
    model.hints.clone_from(&hud.hints);
    model.emblem = icon(hud, hud.emblem.as_ref());
    if let Some(word) = model
        .title
        .as_deref()
        .and_then(|t| t.split_whitespace().next_back())
    {
        model.lettering = icon(hud, hud.lettering.get(word));
    }
    model.objective_label.clone_from(&hud.objective_label);

    // E18 exposes some flags and counts as records, others as maps. Read
    // both by logical ID, without coupling the adapter to any game's fields.
    let data = json!(state);
    let flag = |id: &str| {
        data["custom_flags"][id]
            .as_bool()
            .or_else(|| data["flags"][id].as_bool())
            .unwrap_or_default()
    };
    let count = |id: &str| {
        data["items"][id]
            .as_u64()
            .or_else(|| data["inventory"][id].as_u64())
            .unwrap_or_default()
    };
    let select = |rows: &[Caption]| {
        let row = rows.iter().find(|row| {
            row.target
                .as_ref()
                .is_none_or(|id| state.target.as_ref() == Some(id))
                && row
                    .event
                    .as_ref()
                    .is_none_or(|event| state.events.contains(event))
                && row.item.as_deref().is_none_or(|id| count(id) > 0)
                && row.flags.iter().all(|(id, &expected)| flag(id) == expected)
        })?;
        let text = match &row.count {
            Some(id) => row.text.replace("{count}", &count(id).to_string()),
            None => row.text.clone(),
        };
        Some(Label {
            text,
            icon: icon(hud, row.icon.as_ref()),
        })
    };
    model.objective = model.objective.or_else(|| select(&hud.objectives));
    if let Some(label) = &mut model.objective
        && label.icon.is_none()
    {
        label.icon = icon(hud, hud.objective_icon.as_ref());
    }
    model.inventory = select(&hud.inventory);
    model.prompt = select(&hud.prompts);
    model.status = select(&hud.notices);
    model
}

fn icon(hud: &Presentation, name: Option<&String>) -> Option<Icon> {
    let id = name?;
    Some(Icon {
        id: id.clone(),
        layers: hud.icons.get(id)?.clone(),
    })
}
