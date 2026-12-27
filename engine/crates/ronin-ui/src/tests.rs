use super::*;
use std::path::Path;
fn game() -> Result<ronin_game::Game> {
    ronin_game::Game::open(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/courtyard"),
        "courtyard",
        48291,
    )
}

const SCREENS: [Screen; 4] = [
    Screen::Start,
    Screen::Playing,
    Screen::Paused,
    Screen::Victory,
];
const SIZES: [(u32, u32); 3] = [(1280, 720), (1920, 1080), (1024, 768)];

#[test]
fn tree_and_hits_match_at_all_anchors_and_scales() -> Result<()> {
    let g = game()?;
    for screen in SCREENS {
        let mut model = Model::game(&g, screen);
        model.status = Some("Partida salva".into());
        model.prompt = Some("Abrir o baú".into());
        for (w, h) in SIZES
            .into_iter()
            .chain([(640, 480), (900, 900), (1680, 720)])
        {
            for scale in [0.75, 1., 1.15, 1.5] {
                model.scale = scale;
                let mut ids = std::collections::BTreeSet::new();
                let tree = model.tree(w, h);
                let nodes = tree["children"].as_array().unwrap();
                assert_eq!(tree["actions"], json!(model.actions()));
                let mut boxes: Vec<Rect> = vec![];
                for node in nodes {
                    assert!(ids.insert(node["id"].as_str().unwrap()));
                    let [x, y, a, b]: Rect = serde_json::from_value(node["rect"].clone())?;
                    assert!(
                        a > 0.
                            && b > 0.
                            && x >= 0.
                            && y >= 0.
                            && x + a <= w as f32
                            && y + b <= h as f32,
                        "{node} at {w}x{h}"
                    );
                    for &[u, v, d, e] in &boxes {
                        assert!(
                            u + d <= x || x + a <= u || v + e <= y || y + b <= v,
                            "overlap {node} with {:?} at {w}x{h}",
                            [u, v, d, e]
                        );
                    }
                    boxes.push([x, y, a, b]);
                    assert_eq!(
                        model.hit(w, h, x + a * 0.5, y + b * 0.5),
                        node["index"].as_u64().map(|x| x as usize)
                    );
                    if let Some(index) = node["index"].as_u64() {
                        let index = index as usize;
                        assert_eq!(model.actions()[index], node["action"]);
                        assert_eq!(model.hit(w, h, x, y), Some(index));
                        assert_eq!(model.hit(w, h, x + a, y), None);
                        assert_eq!(model.hit(w, h, x, y + b), None);
                        model.focus = index;
                        let after = model.tree(w, h);
                        let focused = after["children"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .filter(|r| r["focused"] == true)
                            .collect::<Vec<_>>();
                        assert_eq!(focused.len(), 1);
                        assert_eq!(focused[0]["action"], model.actions()[index]);
                    }
                }
            }
        }
        assert!(model.hit(1280, 720, f32::NAN, 0.).is_none());
        assert!(model.hit(1280, 720, 0., -1.).is_none());
        assert!(model.render(0, 768).is_err());
        assert!(model.render(u32::MAX, 768).is_err());
    }
    Ok(())
}

#[test]
fn overlay_renders_in_each_aspect_ratio_and_keeps_center_clear() -> Result<()> {
    let mut g = game()?;
    g.state.target = Some("key".into());
    for (w, h) in SIZES {
        let model = Model::game(&g, Screen::Playing);
        let layer = model.render(w, h)?;
        assert_eq!(layer.dimensions(), (w, h));
        assert_eq!(layer[(w / 2, h / 2)][3], 0);
        let layout = Layout::new(&model, w, h);
        for node in &layout.nodes {
            let [x, y, w, h] = layout.pixels(node);
            assert!(
                (y as u32..(y + h) as u32)
                    .any(|py| (x as u32..(x + w) as u32).any(|px| layer[(px, py)][3] > 220)),
                "{}",
                node.id
            );
        }
    }
    for screen in [Screen::Start, Screen::Paused, Screen::Victory] {
        let mut model = Model::game(&g, screen);
        let first = model.render(640, 480)?;
        model.focus = 1;
        let second = model.render(640, 480)?;
        let layout = Layout::new(&model, 640, 480);
        for row in layout
            .nodes
            .iter()
            .filter(|n| n.index.is_some_and(|i| i < 2))
        {
            let [x, y, w, h] = layout.pixels(row);
            let point = ((x + w * 0.72) as u32, (y + h * 0.5) as u32);
            assert_ne!(first[point], second[point]);
        }
    }
    Ok(())
}

#[test]
fn prompts_follow_progress_and_hide_consumed_interactions() -> Result<()> {
    let mut g = game()?;
    let playing = |g: &ronin_game::Game| Model::game(g, Screen::Playing);
    assert_eq!(playing(&g).objective, "Encontre a chave");
    g.state.target = Some("gate_frame".into());
    assert!(playing(&g).prompt.is_none());
    g.state.target = Some("key".into());
    assert_eq!(playing(&g).prompt.as_deref(), Some("Pegar a chave"));
    g.state.inventory.key = 1;
    g.state.flags.key_taken = true;
    assert!(playing(&g).prompt.is_none());
    assert_eq!(playing(&g).inventory, "Chave");
    g.state.target = Some("gate_frame".into());
    assert_eq!(playing(&g).prompt.as_deref(), Some("Destrancar o portão"));
    g.state.inventory.key = 0;
    g.state.flags.gate_open = true;
    assert_eq!(playing(&g).objective, "Atravesse o portão");
    g.state.flags.crossed = true;
    g.state.target = Some("reward_chest".into());
    assert_eq!(playing(&g).prompt.as_deref(), Some("Abrir o baú"));
    g.state.flags.chest_open = true;
    g.state.inventory.seal = 1;
    g.state.target = Some("altar".into());
    assert_eq!(playing(&g).inventory, "Selo");
    assert_eq!(playing(&g).prompt.as_deref(), Some("Entregar o selo"));
    g.state.flags.victory = true;
    assert!(playing(&g).prompt.is_none());
    Ok(())
}

#[test]
fn project_hud_uses_title_live_action_objective_and_generic_restart() -> Result<()> {
    let mut g = game()?;
    g.project.id = "mist".into();
    g.project.title = Some("Ilhas de âmbar".into());
    // A copy of the illustrated template still has the courtyard entry.
    assert_eq!(Model::game(&g, Screen::Start).title, TITLE);
    g.project.scene = "islands".into();
    g.project.entry_scene = "scenes/islands.scene.json".into();
    g.state.target = Some("key".into());
    g.state.items.insert("luz".into(), 3);
    let blank = Model::game(&g, Screen::Playing);
    assert!(blank.objective.is_empty());
    assert_eq!(blank.prompt.as_deref(), Some("pickup"));
    assert_eq!(blank.inventory, "luz × 3");
    g.state.objective =
        Some("Acenda os faróis antes do anoitecer e leve o navio para o porto".into());
    for screen in SCREENS {
        let model = Model::game(&g, screen);
        assert_eq!(model.title, "Ilhas de âmbar");
        assert_eq!(model.objective, g.state.objective.as_deref().unwrap());
        for (w, h) in [(640, 480), (1280, 720)] {
            let layout = Layout::new(&model, w, h);
            for node in &layout.nodes {
                let [x, y, a, b] = layout.pixels(node);
                assert!(x >= 0. && y >= 0. && x + a <= w as f32 && y + b <= h as f32);
                assert_eq!(model.hit(w, h, x + a / 2., y + b / 2.), node.index);
            }
            if screen == Screen::Victory {
                let restart = layout.nodes.iter().find(|n| n.id == "restart").unwrap();
                assert!(restart.focused);
                assert_eq!(restart.label, "Reiniciar");
            }
            let layer = model.render(w, h)?;
            if screen == Screen::Playing {
                assert_eq!(layer[(w / 2, h / 2)][3], 0);
            }
        }
    }
    g.project.title = None;
    g.state.target = Some("missing".into());
    let model = Model::game(&g, Screen::Playing);
    assert_eq!(model.title, "mist");
    assert!(model.prompt.is_none());
    Ok(())
}
