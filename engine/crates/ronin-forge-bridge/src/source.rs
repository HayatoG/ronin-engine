//! Private authoring candidates. Editing never publishes a recipe, encodes a
//! GLB or mutates a bundle that an active consumer still holds.
use anyhow::{Context, Result, ensure};
use ronin_assets::{AssetId, AssetSource, PreparedAsset};
use ronin_forge::{
    bake::{self, BakeProfile},
    model::{self, Builder, Recipe},
};
use std::{
    path::Path,
    sync::{Arc, Mutex},
};

struct Candidate {
    recipe: Recipe,
    bytes: Vec<u8>,
    asset: PreparedAsset,
}

impl Candidate {
    fn build(recipe: Recipe, builder: &mut Builder) -> Result<Self> {
        let bundle = builder.build(&recipe)?;
        let (bundle, _) = bake::prepare(bundle, &BakeProfile::named("game-static")?)?;
        let asset = PreparedAsset::new(AssetId::from(bundle.revision.clone()), bundle)?;
        let bytes = serde_json::to_vec_pretty(&recipe)?;
        Ok(Self {
            recipe,
            bytes,
            asset,
        })
    }
}

// Preparing the same revision under another logical ID shares its resources.
// The internal identity before binding is the immutable source revision.
fn bind(asset: &PreparedAsset, id: AssetId) -> Result<PreparedAsset> {
    ensure!(!id.0.trim().is_empty(), "E_ID: empty asset ID");
    let mut result = asset.clone();
    result.asset_id = id;
    Ok(result)
}

/// Clone before an edit to keep a private candidate until registry activation.
/// Clones share only the content-addressed geometry cache and immutable data.
#[derive(Clone)]
pub struct RecipeSource {
    builder: Arc<Mutex<Builder>>,
    current: Arc<Candidate>,
}

impl RecipeSource {
    pub fn open(path: &Path) -> Result<Self> {
        let mut builder = Builder::default();
        let current = Candidate::build(model::recipe(path)?, &mut builder)?;
        Ok(Self {
            builder: Arc::new(Mutex::new(builder)),
            current: Arc::new(current),
        })
    }

    /// Validated recipe bytes for a private persistence transaction.
    pub fn bytes(&self) -> &[u8] {
        &self.current.bytes
    }

    pub fn revision(&self) -> &str {
        &self.current.asset.revision.0
    }

    fn edit(&mut self, change: impl FnOnce(&mut Recipe) -> Result<()>) -> Result<()> {
        let mut next = self.current.recipe.clone();
        change(&mut next)?;
        next.generation = next
            .generation
            .checked_add(1)
            .context("E_LIMIT: recipe generation overflow")?;
        let mut builder = self
            .builder
            .lock()
            .map_err(|_| anyhow::anyhow!("E_INTERNAL: geometry cache"))?;
        let prepared = Candidate::build(next, &mut builder)?;
        self.current = Arc::new(prepared);
        Ok(())
    }

    pub fn set(&mut self, key: &str, value: f32) -> Result<()> {
        self.edit(|recipe| {
            ensure!(value.is_finite(), "E_PARAMETER: expected finite value");
            *recipe
                .parameters
                .get_mut(key)
                .with_context(|| format!("E_PARAMETER: unknown {key}"))? = value;
            Ok(())
        })
    }

    pub fn remove(&mut self, id: &str) -> Result<()> {
        self.edit(|recipe| {
            let source = recipe
                .nodes
                .remove(id)
                .with_context(|| format!("E_REFERENCE: unknown part {id}"))?;
            // Preserve geometry aliases such as hinge_right when their original
            // is removed. Keep local pivots, rotations, parents and overrides.
            // Other dangling references (children, clips, expressions) fail in
            // the normal Forge validation pass before this candidate is used.
            for node in recipe
                .nodes
                .values_mut()
                .filter(|n| n.instance.as_deref() == Some(id))
            {
                node.instance.clone_from(&source.instance);
                node.kind.clone_from(&source.kind);
                node.size.clone_from(&source.size);
                node.offset.clone_from(&source.offset);
                node.profile.clone_from(&source.profile);
                node.segments = source.segments;
                node.mirror = node.mirror.or(source.mirror);
                if node.material.is_none() {
                    node.material.clone_from(&source.material);
                }
            }
            Ok(())
        })
    }
}

impl AssetSource for RecipeSource {
    fn prepare(&self, asset_id: AssetId) -> Result<PreparedAsset> {
        bind(&self.current.asset, asset_id)
    }
}

pub fn chest() -> Result<RecipeSource> {
    RecipeSource::open(&super::examples("chest")?.join("chest/chest.forge.json"))
}

/// Input for any original skinned or morphing GLB accepted by game-character.
#[derive(Clone)]
pub struct HeroSource(PreparedAsset);

impl HeroSource {
    pub fn open(path: &Path) -> Result<Self> {
        Self::from_glb(&ronin_forge::read_limited(path)?)
    }

    pub fn from_glb(bytes: &[u8]) -> Result<Self> {
        let original = ronin_asset_io::decode(bytes)?;
        let (bundle, _) = bake::prepare(original, &BakeProfile::named("game-character")?)?;
        Ok(Self(PreparedAsset::new(
            AssetId::from(bundle.revision.clone()),
            bundle,
        )?))
    }
}

impl AssetSource for HeroSource {
    fn prepare(&self, asset_id: AssetId) -> Result<PreparedAsset> {
        bind(&self.0, asset_id)
    }
}

/// The portable authoring source used to bake the character.
pub fn hero_bytes() -> Result<Vec<u8>> {
    ronin_fixtures::generate()?
        .remove("hero.glb")
        .context("E_REFERENCE: missing hero")
}

pub fn hero() -> Result<HeroSource> {
    HeroSource::from_glb(&hero_bytes()?)
}

/// Create related authoring files privately and expose the directory in one
/// exclusive rename. Reuse the same path checks as Forge publication.
pub fn install_project(target: &Path, write: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
    let stage = ronin_forge::storage::StageDir::new(target)?;
    write(stage.path())?;
    stage.commit()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ronin_forge::activity::Activity;
    use std::fs;

    #[test]
    fn staged_recipe_preserves_disk_and_previous_shared_resources() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("chest.forge.json");
        let original = fs::read(super::super::examples("chest")?.join("chest/chest.forge.json"))?;
        fs::write(&file, &original)?;
        let src = RecipeSource::open(&file)?;
        let mut candidate = src.clone();
        let activity = Activity::snapshot();
        let a = src.prepare("chest".into())?;
        let b = src.prepare("chest".into())?;
        assert!(Arc::ptr_eq(&a.bundle, &b.bundle));
        assert_eq!(activity.since(), Activity::default());
        candidate.set("width_m", 1.5)?;
        let changed = candidate.prepare("chest".into())?;
        assert_ne!(changed.revision, a.revision);
        assert_eq!(src.revision(), a.revision.0);
        assert_eq!(changed.bundle.clips, a.bundle.clips);
        let i = changed.bindings["base"];
        let local = changed.bundle.meshes[changed.bundle.nodes[i].mesh.unwrap()].bounds()?;
        assert!((local.max[0] - local.min[0] - 1.5).abs() < 1e-5);
        let recipe: Recipe = serde_json::from_slice(candidate.bytes())?;
        assert_eq!(recipe.revision()?, candidate.revision());
        assert_eq!(recipe.generation, 1);
        assert_eq!(fs::read(&file)?, original);
        assert_eq!(fs::read_dir(dir.path())?.count(), 1);
        Ok(())
    }

    #[test]
    fn rejected_candidates_keep_last_valid_revision_and_binding() -> Result<()> {
        let mut src = chest()?;
        src.set("width_m", 1.45)?;
        let before = src.prepare("chest".into())?;
        let bytes = src.bytes().to_vec();
        assert!(src.set("width_m", f32::NAN).is_err());
        assert!(src.set("width_m", -1.).is_err());
        assert!(src.set("missing", 1.).is_err());
        assert!(src.remove("lid").is_err());
        assert!(src.remove("missing").is_err());
        assert_eq!(src.bytes(), bytes);
        assert!(Arc::ptr_eq(
            &before.bundle,
            &src.prepare("chest".into())?.bundle
        ));
        let mut missing = src.clone();
        missing.remove("hinge_left")?;
        let next = missing.prepare("chest".into())?;
        assert!(!next.bindings.contains_key("hinge_left"));
        assert!(before.bindings.contains_key("hinge_left"));
        let retained = |a: &PreparedAsset| a.bundle.nodes[a.bindings["hinge_right"]].clone();
        let old = retained(&before);
        let new = retained(&next);
        assert_eq!(old.translation, new.translation);
        assert_eq!(
            before.bundle.meshes[old.mesh.unwrap()],
            next.bundle.meshes[new.mesh.unwrap()]
        );
        assert_eq!(src.bytes(), bytes);
        Ok(())
    }

    #[test]
    fn character_uses_original_bytes_and_shares_preparation() -> Result<()> {
        let src = hero()?;
        let first = src.prepare("actor".into())?;
        let second = src.prepare("actor-2".into())?;
        assert!(Arc::ptr_eq(&first.bundle, &second.bundle));
        assert_eq!(*first.bundle, crate::native("hero")?);
        assert!(src.prepare(" ".into()).is_err());
        assert!(HeroSource::from_glb(b"invalid").is_err());
        Ok(())
    }
}
