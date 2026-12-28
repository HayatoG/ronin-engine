use super::*;

fn sample(screen: Screen, theme: Theme) -> Model {
    let mut m = Model::new(screen);
    m.theme = theme;
    m.title = Some("Ilhas de âmbar".into());
    m.objective = Some(Label::plain("Acenda os faróis"));
    m.inventory = Some(Label::plain("Luzes × 3"));
    m.prompt = Some(Label::plain("Acender"));
    m.hints = Hints {
        movement: Some(Hint {
            key: "AS".into(),
            text: "Girar".into(),
        }),
        pause: Some(Hint {
            key: "P".into(),
            text: "Parar".into(),
        }),
        interact: Some("F".into()),
        navigation: Some("Escolha uma opção".into()),
    };
    m
}

const THEMES: [Theme; 2] = [Theme::Minimal, Theme::Illustrated];
const SCREENS: [Screen; 4] = [
    Screen::Start,
    Screen::Playing,
    Screen::Paused,
    Screen::Victory,
];
const SIZES: [(u32, u32); 3] = [(1280, 720), (1920, 1080), (1024, 768)];

#[test]
fn tree_and_hits_match_at_all_anchors_and_scales() -> Result<()> {
    for theme in THEMES {
        for screen in SCREENS {
            let mut model = sample(screen, theme);
            model.status = Some(Label::plain("Partida salva"));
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
    }
    Ok(())
}

#[test]
fn overlay_renders_in_each_aspect_ratio_and_keeps_center_clear() -> Result<()> {
    for theme in THEMES {
        for (w, h) in SIZES {
            let model = sample(Screen::Playing, theme);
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
            let mut model = sample(screen, theme);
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
    }
    Ok(())
}

#[test]
fn missing_fields_leave_no_nodes_or_pixels_in_either_theme() -> Result<()> {
    for theme in THEMES {
        let mut m = Model::new(Screen::Playing);
        m.theme = theme;
        for (w, h) in [(1280, 720), (1024, 768)] {
            assert_eq!(m.tree(w, h)["children"], json!([]));
            assert!(m.render(w, h)?.pixels().all(|p| p[3] == 0));
        }
        m.objective = Some(Label::plain(
            "Acenda os faróis antes do anoitecer e leve o navio para o porto",
        ));
        let only = m.render(1024, 768)?;
        assert!(only.pixels().any(|p| p[3] > 220));
        assert_eq!(m.tree(1024, 768)["children"].as_array().unwrap().len(), 1);
        m.screen = Screen::Victory;
        m.menu.restart = "Outra vez".into();
        let tree = m.tree(1024, 768);
        let restart = tree["children"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["focused"] == true)
            .unwrap();
        assert_eq!(restart["label"], "Outra vez");
        assert_eq!(restart["action"], "restart");
    }
    Ok(())
}

#[test]
fn identical_text_can_have_different_artwork_and_bindings() -> Result<()> {
    for theme in THEMES {
        let mut m = sample(Screen::Playing, theme);
        let before = m.render(1280, 720)?;
        m.inventory.as_mut().unwrap().icon = Some(Icon {
            id: "dot".into(),
            layers: Arc::new(vec![Layer::Circle {
                color: [255, 0, 0, 255],
                radius: 100,
                stroke: None,
            }]),
        });
        let after = m.render(1280, 720)?;
        assert!(before != after);
        assert!(after.pixels().any(|p| p.0 == [255, 0, 0, 255]));
        let tree = m.tree(1280, 720);
        let nodes = tree["children"].as_array().unwrap();
        assert!(
            nodes
                .iter()
                .any(|n| n["icon"] == "dot" && n["id"] == "inventory")
        );
        assert!(nodes.iter().any(|n| n["label"] == "AS   Girar"));
        assert!(nodes.iter().any(|n| n["key"] == "F" && n["id"] == "prompt"));
        m.hints.interact = None;
        assert!(m.render(1280, 720)? != after);
    }
    Ok(())
}
