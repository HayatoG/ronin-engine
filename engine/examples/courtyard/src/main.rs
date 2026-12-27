//! Reference controller in metres. The engine owns the fixed 60 Hz clock.
pub fn displacement([right, forward]: [f32; 2]) -> [f32; 3] {
    let step = 3.0 / 60.0 / right.hypot(forward).max(1.0);
    [right * step, 0., -forward * step]
}

fn main() {
    let mut position = [0_f32; 3];
    for _ in 0..60 {
        let delta = displacement([0., 1.]);
        for i in 0..3 {
            position[i] += delta[i];
        }
    }
    println!("After one second of forward input {position:?}");
}

#[test]
fn diagonal_speed_is_limited() {
    let [x, y, z] = displacement([1., 1.]);
    assert!(x > 0. && z < 0. && y == 0.);
    assert!((60. * x.hypot(z) - 3.).abs() < 1e-6);
}
