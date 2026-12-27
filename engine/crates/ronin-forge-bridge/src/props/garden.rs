//! A walled garden beyond the walkable perimeter. Fixed game boundaries live
//! just inside the plaster walls. All of the trees are outside those walls.
use super::{block, row, spin};
use glam::{Quat, Vec3};
use serde_json::{Value, json};

pub(super) fn compose(nodes: &mut Value) {
    let mut place = |name: &str,
                     mat: &str,
                     pos: Vec3,
                     size: [f32; 3],
                     rotation: Quat,
                     kind: &str| {
        nodes[name] = json!({"kind":kind,"material":mat,"pivot":pos.to_array(),"size":size,"rotation":rotation.to_array(),"segments":8});
    };
    for (i, (x, z, w)) in [
        (0., -10.19, 12.3),
        (6.19, -1., 18.5),
        (0., 8.19, 12.3),
        (-6.19, -1., 18.5),
    ]
    .into_iter()
    .enumerate()
    {
        let rot = Quat::from_rotation_y(-(i as f32) * std::f32::consts::FRAC_PI_2);
        for (key, mat, y, h, d) in [
            ("plaster", "cream", 0.78, 1.58, 0.30),
            ("skirt", "slate", 0.22, 0.46, 0.37),
            ("ledge", "wood", 1.43, 0.14, 0.38),
            ("roof", "tile", 1.66, 0.18, 0.71),
            ("ridge", "blue", 1.81, 0.14, 0.34),
        ] {
            place(
                &format!("edge_{i}_{key}"),
                mat,
                Vec3::new(x, y, z),
                [w, h, d],
                rot,
                "box",
            );
        }
        for j in -3..=3 {
            let pos = Vec3::new(x, 0.79, z) + rot * Vec3::X * (j as f32 * w / 7.);
            place(
                &format!("post_{i}_{j}").replace('-', "m"),
                "red",
                pos,
                [0.15, 1.59, 0.42],
                rot,
                "box",
            );
        }
    }
    for (i, (x, z, s)) in [
        (-6.9, -6.0, 1.2),
        (7.1, -3.6, 1.35),
        (-4.6, -11.8, 1.32),
        (4.4, -11.6, 1.0),
        (-6.95, 2.4, 1.),
        (7.25, 4.1, 1.2),
        (-2.3, 9.7, 1.2),
        (5.4, 9.6, 1.15),
    ]
    .into_iter()
    .enumerate()
    {
        let pivot = Vec3::new(x, 0., z);
        let yaw = Quat::from_rotation_y(i as f32 * 1.15);
        let point = |x: f32, y: f32, z: f32| pivot + yaw * Vec3::new(x, y, z) * s;
        for (j, (a, b, width)) in [
            (pivot, point(0.4, 2.25, 0.1), 0.42),
            (point(0.4, 2.2, 0.), point(-1.55, 3.3, 0.25), 0.21),
            (point(0.38, 2.0, 0.), point(1.82, 3.06, -0.24), 0.25),
            (point(0.29, 2.1, 0.), point(-0.24, 4.02, -0.56), 0.32),
        ]
        .into_iter()
        .enumerate()
        {
            let d = b - a;
            place(
                &format!("tree_{i}_b{j}"),
                "bark",
                (a + b) * 0.5,
                [width, d.length(), width],
                Quat::from_rotation_arc(Vec3::Y, d.normalize()),
                "cylinder",
            );
        }
        for (j, (dx, dy, dz, layer)) in [
            (-1.78, 3.32, 0.22, 0),
            (1.7, 3.02, -0.35, 0),
            (0.53, 3.45, 0.62, 0),
            (1.43, 3.63, -0.55, 1),
            (-0.51, 3.96, -0.55, 1),
            (-1.71, 3.74, 0.43, 1),
            (-0.64, 4.38, -0.25, 2),
            (0.72, 4.13, -0.83, 2),
            (0.6, 3.91, 1.24, 1),
        ]
        .into_iter()
        .enumerate()
        {
            let colors = if i % 3 == 0 {
                ["pine", "jade", "leaf"]
            } else {
                ["wine", "coral", "sakura"]
            };
            place(
                &format!("tree_{i}_c{j}"),
                colors[layer],
                point(dx, dy, dz),
                [2.8, 1.35, 2.55],
                yaw * Quat::from_rotation_z(0.13 * (j % 3) as f32 - 0.16),
                "sphere",
            );
        }
    }
    nodes["temple_columns"] = row(
        block("red", [0.55, 5.5, 0.55], [-2.5, 2.75, -12.25]),
        2,
        [5., 0., 0.],
    );
    nodes["crossbar"] = block("red", [7.4, 0.33, 0.42], [0., 3.85, -12.25]);
    nodes["pole"] = block("red", [0.47, 1.1, 0.38], [0., 4.4, -12.25]);
    nodes["roof"] = block("tile", [8., 0.32, 1.24], [0., 5.45, -12.25]);
    nodes["lacquer"] = block("red", [7.98, 0.54, 0.95], [0., 5.08, -12.25]);
    for (name, sign) in [("left", -1.), ("right", 1.)] {
        nodes[name] = spin(
            block("tile", [1.75, 0.32, 1.24], [sign * 4.81, 5.59, -12.25]),
            0.17 * sign,
        );
    }
    nodes["rope"] = block("gold", [5.0, 0.07, 0.08], [0., 3.31, -12.25]);
    nodes["paper"] = row(
        spin(
            block("white", [0.19, 0.5, 0.035], [-1.75, 3.11, -12.22]),
            0.21,
        ),
        6,
        [0.7, 0., 0.],
    );
    nodes["plate"] = block("tile", [0.78, 1.32, 0.09], [0., 4.31, -11.69]);
    nodes["medallion"] = spin(
        block("gold", [0.36, 0.36, 0.05], [0., 4.31, -11.61]),
        std::f32::consts::FRAC_PI_4,
    );
}
