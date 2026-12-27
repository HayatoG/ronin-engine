//! Metallic-roughness materials. Factors and surface data are linear. Only
//! the RGB channels of base color and emissive textures use sRGB transfer.
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

pub fn srgb_to_linear(channel: f32) -> f32 {
    if channel <= 0.04045 {
        channel / 12.92
    } else {
        ((channel + 0.055) / 1.055).powf(2.4)
    }
}
pub fn linear_to_srgb(channel: f32) -> f32 {
    if channel <= 0.0031308 {
        channel * 12.92
    } else {
        1.055 * channel.powf(1. / 2.4) - 0.055
    }
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Default, Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlphaMode {
    /// Preserve the initial Forge behavior, blending translucent factors.
    #[default]
    Auto,
    Opaque,
    Mask,
    Blend,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Default, Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Wrap {
    #[default]
    Repeat,
    MirroredRepeat,
    ClampToEdge,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Filter {
    Nearest,
    Linear,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Default, Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Sampler {
    pub wrap_s: Wrap,
    pub wrap_t: Wrap,
    pub mag_filter: Option<Filter>,
    pub min_filter: Option<Filter>,
    pub mip_filter: Option<Filter>,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Image {
    pub mime_type: String,
    /// Encoded source data shared across slots, materials and instances.
    #[cfg_attr(feature = "schema", schemars(with = "Vec<u8>", length(min = 1)))]
    pub bytes: Arc<[u8]>,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextureSlot {
    pub image: Image,
    #[serde(default)]
    pub sampler: Sampler,
    #[serde(default)]
    pub tex_coord: u32,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Surface {
    #[cfg_attr(feature="schema",schemars(extend("items"={"type":"number","minimum":0,"maximum":1})))]
    pub emissive: [f32; 3],
    pub alpha_mode: AlphaMode,
    #[cfg_attr(feature = "schema", schemars(range(min = 0)))]
    pub alpha_cutoff: f32,
    pub double_sided: bool,
    pub normal_scale: f32,
    #[cfg_attr(feature = "schema", schemars(range(min = 0, max = 1)))]
    pub occlusion_strength: f32,
    pub base_color_texture: Option<TextureSlot>,
    /// Roughness in green, metalness in blue.
    pub metallic_roughness_texture: Option<TextureSlot>,
    pub normal_texture: Option<TextureSlot>,
    /// Occlusion uses the red channel.
    pub occlusion_texture: Option<TextureSlot>,
    pub emissive_texture: Option<TextureSlot>,
}

impl Default for Surface {
    fn default() -> Self {
        Self {
            emissive: [0.; 3],
            alpha_mode: AlphaMode::Auto,
            alpha_cutoff: 0.5,
            double_sided: false,
            normal_scale: 1.,
            occlusion_strength: 1.,
            base_color_texture: None,
            metallic_roughness_texture: None,
            normal_texture: None,
            occlusion_texture: None,
            emissive_texture: None,
        }
    }
}

impl Surface {
    pub fn slots(&self) -> impl Iterator<Item = &TextureSlot> {
        [
            &self.base_color_texture,
            &self.metallic_roughness_texture,
            &self.normal_texture,
            &self.occlusion_texture,
            &self.emissive_texture,
        ]
        .into_iter()
        .flatten()
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.emissive
                .iter()
                .chain([&self.occlusion_strength])
                .all(|v| (0.0..=1.0).contains(v))
                && self.normal_scale.is_finite()
                && self.alpha_cutoff.is_finite()
                && self.alpha_cutoff >= 0.,
            "E_MATERIAL: invalid PBR surface parameters"
        );
        for slot in self.slots() {
            ensure!(
                !slot.image.bytes.is_empty() && !slot.image.mime_type.is_empty(),
                "E_IMAGE: missing encoded data"
            );
            ensure!(
                slot.sampler.mip_filter.is_none() || slot.sampler.min_filter.is_some(),
                "E_SAMPLER: mip filtering requires an explicit minification filter"
            );
        }
        Ok(())
    }

    pub fn is_default(&self) -> bool {
        self == &Self::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(feature = "schema")]
    #[test]
    fn schema_contains_slots_and_encoded_image_arrays() {
        let schema = schemars::schema_for!(Surface).to_value();
        assert!(schema["properties"]["normal_texture"].is_object());
        assert_eq!(
            schema["$defs"]["Image"]["properties"]["bytes"]["type"],
            "array"
        );
    }

    #[test]
    fn srgb_midpoint_is_linearized_once() {
        assert!((srgb_to_linear(0.5) - 0.21404114).abs() < 1e-6);
        for v in [0., 0.02, 0.04045, 0.5, 0.9, 1.] {
            assert!((linear_to_srgb(srgb_to_linear(v)) - v).abs() < 1e-6);
        }
    }

    #[test]
    fn reject_invalid_surface_factors_and_samplers() {
        let mut material = Surface {
            normal_scale: f32::NAN,
            ..Default::default()
        };
        assert!(material.validate().is_err());
        material.normal_scale = 1.;
        material.emissive = [0., 2., 1.];
        assert!(material.validate().is_err());
        material.emissive = [0.; 3];
        material.emissive_texture = Some(TextureSlot {
            image: Image {
                mime_type: "image/png".into(),
                bytes: Arc::from([0u8; 16]),
            },
            sampler: Sampler {
                mip_filter: Some(Filter::Linear),
                ..Default::default()
            },
            tex_coord: 0,
        });
        assert!(material.validate().is_err());
    }
}
