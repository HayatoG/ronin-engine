use super::*;

fn event(name: &str, sequence: u64) -> Event {
    Event {
        priority: 0,
        entity: "player".into(),
        name: name.into(),
        sequence,
        data: json!({"position":[2,0,-1]}),
    }
}

#[test]
fn silent_path_counts_once_across_pause_and_replayed_batches() {
    let mut mixer = Mixer::new(true);
    let first = event("key_collected", 0);
    let events = [first.clone(), first, event("foot_left", 1)];
    mixer.tick(4, &events, [0.; 3], 0.);
    mixer.tick(4, &events, [0.; 3], 0.);
    mixer.tick(1, &events, [0.; 3], 0.);
    mixer.tick(5, &[event("not_an_effect", 0)], [0.; 3], 0.);
    mixer.ui("pause");
    mixer.volumes(f32::NAN, 1.3);
    let report = mixer.metrics();
    assert_eq!(report["backend"], "silent");
    assert!(report["fallback"].is_null());
    assert_eq!(report["effects"], 2);
    assert_eq!(report["spatial"], 2);
    assert_eq!(report["duplicates"], 7);
    assert_eq!(report["ignored"], 1);
    assert_eq!(report["ui"], 1);
    assert_eq!(report["volumes"], json!({"effects":0.,"ui":1.}));
    assert_eq!(report["output_frames"], 0);
    mixer.reset();
    mixer.tick(1, &events, [0.; 3], 0.);
    assert_eq!(mixer.metrics()["effects"], 4);
    assert_eq!(mixer.metrics()["last_tick"], 1);
    assert_eq!(mixer.metrics()["resets"], 1);
}

#[test]
fn every_effect_has_a_distinct_finite_attack_and_release() {
    let mut signatures = BTreeSet::new();
    for (index, sound) in effects::EFFECTS.into_iter().enumerate() {
        assert_eq!(sound as usize, index);
        let clip = sound.render(48_000);
        assert_eq!(clip.first(), Some(&0.));
        assert_eq!(clip.last(), Some(&0.));
        assert!(clip.iter().all(|v| v.is_finite() && v.abs() <= 1.));
        let rms = (clip.iter().map(|s| s * s).sum::<f32>() / clip.len() as f32).sqrt();
        assert!(rms > 0.006 && rms < 0.45, "{sound:?} RMS {rms}");
        assert!(signatures.insert((clip.len(), clip[643].to_bits())));
    }
}

#[test]
fn listener_yaw_and_distance_change_the_stereo_image() {
    let pan = |pos: Vec3, yaw| spatial(Effect::Bolt, Some(pos), Vec3::ZERO, yaw);
    let [l, r] = pan(Vec3::X, 0.);
    assert_eq!(l, 0.);
    assert!(r > 0.5);
    assert_eq!(pan(Vec3::NEG_X, 0.), [r, l]);
    assert!(pan(Vec3::X * 6., 0.)[1] < r * 0.2);
    let turned = pan(Vec3::Z, std::f32::consts::FRAC_PI_2);
    assert!(turned[1] > turned[0]);
    let [l, r] = spatial(Effect::SoleLeft, None, Vec3::ZERO, 0.);
    assert!(l > r);
    assert_eq!(spatial(Effect::SoleRight, None, Vec3::ZERO, 0.), [r, l]);
    assert_eq!(position(&json!({"position":[1,2]})), None);
}

#[test]
#[ignore = "opens the local CPAL output with both buses muted"]
fn local_muted_output_probe() {
    use std::{thread, time::Duration};
    let mut mixer = Mixer::new(false);
    mixer.volumes(0., 0.);
    mixer.tick(1, &[event("gate_opened", 0)], [0.; 3], 0.);
    mixer.ui("confirm");
    for _ in 0..100 {
        if !mixer.audible() || mixer.shared.frames.load(Relaxed) > 1024 {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    let result = mixer.metrics();
    eprintln!("{result}");
    assert_eq!(result["peak"], 0.);
    if mixer.audible() {
        assert!(mixer.shared.frames.load(Relaxed) > 0);
    } else {
        assert!(result["fallback"].is_string());
    }
}
