//! Convert a local glTF 2.0 document into a single validated GLB in memory.
//! URI resolution is always relative to the already opened model directory.
use crate::check_cancel;
use anyhow::{Context, Result, bail, ensure};
use ronin_gltf::MAX_BYTES;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs::File,
    io::Read,
    ops::Range,
    path::{Path, PathBuf},
};

#[cfg(any(target_vendor = "apple", target_os = "linux"))]
mod confined {
    use super::*;
    use rustix::{
        fs::{CWD, Mode, OFlags},
        io::Errno,
    };

    pub struct Root(File);
    impl Root {
        pub fn open(dir: &Path) -> Result<Self> {
            let dir = std::path::absolute(dir)?;
            // Darwin exposes its system temporary directories via these aliases.
            #[cfg(target_os = "macos")]
            let dir = if dir.starts_with("/var") || dir.starts_with("/tmp") {
                Path::new("/private").join(dir.strip_prefix("/")?)
            } else {
                dir
            };
            Self::access(None, &dir).map(Self)
        }

        pub fn file(&self, path: &Path) -> Result<File> {
            ensure!(
                path.is_relative()
                    && path
                        .components()
                        .all(|c| matches!(c, std::path::Component::Normal(_))),
                "E_PERMISSION: expected local resource"
            );
            Self::access(Some(&self.0), path)
        }

        // Perform traversal and the open in the same syscall. Neither the model
        // nor a dependency is reopened by name after validating its metadata.
        fn access(root: Option<&File>, path: &Path) -> Result<File> {
            use std::os::fd::AsFd;
            let base = root.map_or(CWD, |f| f.as_fd());
            let mut flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NONBLOCK | OFlags::NOCTTY;
            if root.is_none() {
                flags |= OFlags::DIRECTORY;
            }
            #[cfg(target_vendor = "apple")]
            let fd = rustix::fs::openat(base, path, flags | OFlags::NOFOLLOW_ANY, Mode::empty());
            #[cfg(target_os = "linux")]
            let fd = {
                use rustix::fs::ResolveFlags;
                let mut policy = ResolveFlags::NO_SYMLINKS | ResolveFlags::NO_MAGICLINKS;
                if root.is_some() {
                    policy |= ResolveFlags::BENEATH;
                }
                rustix::fs::openat2(base, path, flags, Mode::empty(), policy)
            };
            fd.map(File::from).map_err(|e| match e {
                Errno::LOOP | Errno::XDEV | Errno::ACCESS | Errno::PERM => {
                    anyhow::anyhow!("E_PERMISSION: link or inaccessible local resource")
                }
                Errno::NOSYS => {
                    anyhow::anyhow!("E_EXTERNAL_UNSUPPORTED: restricted open unavailable")
                }
                _ => anyhow::anyhow!("E_IO: cannot open local resource ({e})"),
            })
        }
    }
}

#[cfg(not(any(target_vendor = "apple", target_os = "linux")))]
mod confined {
    use super::*;
    pub struct Root;
    impl Root {
        pub fn open(_: &Path) -> Result<Self> {
            bail!("E_EXTERNAL_UNSUPPORTED: restricted local glTF open unavailable on this platform")
        }
        pub fn file(&self, _: &Path) -> Result<File> {
            bail!("E_EXTERNAL_UNSUPPORTED: restricted local glTF open unavailable on this platform")
        }
    }
}

/// Split before decoding so that an escaped separator can never introduce
/// another path component. A plus is part of a filename, not a form encoding.
fn local_path(uri: &str) -> Result<PathBuf> {
    ensure!(uri.len() <= 4096, "E_LIMIT: URI exceeds 4096 bytes");
    ensure!(
        !uri.contains(':'),
        "E_EXTERNAL_UNSUPPORTED: URI schemes and drive paths are disabled"
    );
    let mut path = PathBuf::new();
    for (i, part) in uri.split('/').enumerate() {
        ensure!(i < 256, "E_LIMIT: URI depth");
        let mut bytes = Vec::with_capacity(part.len());
        let mut source = part.bytes();
        while let Some(b) = source.next() {
            bytes.push(if b == b'%' {
                let mut hex = || {
                    source
                        .next()
                        .and_then(|v| (v as char).to_digit(16))
                        .context("E_PERMISSION: invalid URI escape")
                };
                (16 * hex()? + hex()?) as u8
            } else {
                b
            });
        }
        let name = std::str::from_utf8(&bytes).context("E_PERMISSION: invalid UTF-8 in URI")?;
        if name == "." {
            continue;
        }
        ensure!(
            !name.is_empty()
                && name != ".."
                && !name.eq_ignore_ascii_case(".forge")
                && !name.contains(['/', '\\', ':', '?', '#'])
                && !name.chars().any(char::is_control)
                && !bytes
                    .windows(3)
                    .any(|s| s[0] == b'%' && s[1].is_ascii_hexdigit() && s[2].is_ascii_hexdigit()),
            "E_PERMISSION: URI must stay inside the model directory"
        );
        path.push(name);
    }
    ensure!(
        !path.as_os_str().is_empty(),
        "E_PERMISSION: missing resource name"
    );
    Ok(path)
}

fn append(file: File, out: &mut Vec<u8>, expected: Option<usize>) -> Result<Range<usize>> {
    let meta = file.metadata()?;
    ensure!(meta.is_file(), "E_PERMISSION: expected regular file");
    let size = usize::try_from(meta.len()).context("E_LIMIT: file size")?;
    let start = out.len().next_multiple_of(4);
    let end = start
        .checked_add(size)
        .filter(|&n| n <= MAX_BYTES)
        .context("E_LIMIT: local input or combined BIN exceeds 256 MiB")?;
    let len = expected.unwrap_or(size);
    ensure!(
        len > 0 && len <= size && size - len <= 3,
        "E_RANGE: file size differs from declared byteLength"
    );
    out.try_reserve(end - out.len())
        .context("E_LIMIT: local resource allocation")?;
    out.resize(end, 0);
    let mut reader = file;
    for chunk in out[start..].chunks_mut(64 * 1024) {
        check_cancel()?;
        reader
            .read_exact(chunk)
            .context("E_IO: local resource shortened during read")?;
    }
    let after = reader.metadata()?;
    ensure!(
        after.len() == meta.len() && after.modified()? == meta.modified()?,
        "E_SOURCE_INTEGRITY: resource changed during read"
    );
    ensure!(
        out[start + len..].iter().all(|&b| b == 0),
        "E_RANGE: nonzero external padding"
    );
    out.truncate(start + len);
    Ok(start..start + len)
}

struct Pack {
    root: confined::Root,
    bin: Vec<u8>,
    entries: BTreeMap<PathBuf, Range<usize>>,
}

impl Pack {
    fn load(&mut self, uri: &str, len: Option<usize>) -> Result<Range<usize>> {
        check_cancel()?;
        let path = local_path(uri)?;
        if let Some(range) = self.entries.get(&path) {
            ensure!(
                len.is_none_or(|n| n == range.len()),
                "E_RANGE: inconsistent resource byteLength"
            );
            return Ok(range.clone());
        }
        ensure!(
            self.entries.len() < 4096,
            "E_LIMIT: more than 4096 local dependencies"
        );
        let range = append(self.root.file(&path)?, &mut self.bin, len)?;
        self.entries.insert(path, range.clone());
        Ok(range)
    }
}

fn number(item: &Value) -> Result<usize> {
    item.as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .context("E_RANGE: expected unsigned integer")
}

fn array(doc: &mut Value, name: &str) -> Result<Vec<Value>> {
    match doc
        .as_object_mut()
        .context("E_FORMAT: expected glTF object")?
        .remove(name)
    {
        None => Ok(vec![]),
        Some(Value::Array(items)) => Ok(items),
        Some(_) => bail!("E_FORMAT: expected array at /{name}"),
    }
}

fn check_extensions(v: &Value) -> Result<()> {
    match v {
        Value::Object(obj) => {
            for (key, child) in obj {
                match key.as_str() {
                    "extras" => (),
                    "extensions" => ensure!(
                        child.as_object().is_some_and(|ext| ext.is_empty()),
                        "E_EXTENSION_UNSUPPORTED: cannot relocate opaque extension references"
                    ),
                    _ => check_extensions(child)?,
                }
            }
        }
        Value::Array(items) => {
            for child in items {
                check_extensions(child)?;
            }
        }
        _ => (),
    }
    Ok(())
}

fn relocate(pack: &mut Pack, doc: &mut Value) -> Result<()> {
    ensure!(
        doc["asset"]["version"] == "2.0"
            && doc["asset"].get("minVersion").is_none_or(|v| v == "2.0"),
        "E_VERSION: expected glTF 2.0"
    );
    for key in ["extensionsRequired", "extensionsUsed"] {
        ensure!(
            doc.get(key)
                .is_none_or(|v| v.as_array().is_some_and(Vec::is_empty)),
            "E_EXTENSION_UNSUPPORTED: local glTF packing requires core features"
        );
    }
    check_extensions(doc)?;
    let mut buffers = array(doc, "buffers")?;
    let mut views = array(doc, "bufferViews")?;
    let mut images = array(doc, "images")?;
    let mut ranges = vec![];
    let original_views = views.len();
    for (i, buffer) in buffers.iter_mut().enumerate() {
        let len = number(&buffer["byteLength"])?;
        ensure!(
            len <= MAX_BYTES,
            "E_LIMIT: /buffers/{i}/byteLength exceeds 256 MiB"
        );
        let uri = buffer["uri"]
            .as_str()
            .with_context(|| format!("E_EXTERNAL_UNSUPPORTED: missing /buffers/{i}/uri"))?;
        let range = pack
            .load(uri, Some(len))
            .map_err(|e| anyhow::anyhow!("{e} (/buffers/{i}/uri)"))?;
        buffer
            .as_object_mut()
            .context("E_FORMAT: buffer")?
            .remove("uri");
        ranges.push(range);
    }
    for (i, v) in views.iter_mut().enumerate() {
        let buf = ranges
            .get(number(&v["buffer"])?)
            .with_context(|| format!("E_REFERENCE: /bufferViews/{i}/buffer"))?;
        let offset = v.get("byteOffset").map(number).transpose()?.unwrap_or(0);
        let length = number(&v["byteLength"])?;
        ensure!(
            length > 0
                && offset
                    .checked_add(length)
                    .is_some_and(|end| end <= buf.len()),
            "E_RANGE: /bufferViews/{i} exceeds original buffer"
        );
        v["buffer"] = json!(0);
        if buf.start > 0 {
            v["byteOffset"] = json!(buf.start + offset);
        }
    }
    // New image views must not make invalid old references valid.
    if let Some(accessors) = doc["accessors"].as_array() {
        for (i, a) in accessors.iter().enumerate() {
            if let Some(view) = a.get("bufferView") {
                ensure!(
                    number(view)? < original_views,
                    "E_REFERENCE: /accessors/{i}/bufferView"
                );
            }
        }
    }
    for (i, img) in images.iter_mut().enumerate() {
        let Some(uri) = img.get("uri") else {
            ensure!(
                number(&img["bufferView"])? < original_views,
                "E_REFERENCE: /images/{i}/bufferView"
            );
            continue;
        };
        ensure!(
            img.get("bufferView").is_none(),
            "E_IMAGE: /images/{i} specifies both URI and bufferView"
        );
        let range = pack
            .load(uri.as_str().context("E_FORMAT: image URI")?, None)
            .map_err(|e| anyhow::anyhow!("{e} (/images/{i}/uri)"))?;
        let mime = match image::guess_format(&pack.bin[range.clone()]) {
            Ok(image::ImageFormat::Png) => "image/png",
            Ok(image::ImageFormat::Jpeg) => "image/jpeg",
            _ => bail!("E_IMAGE_UNSUPPORTED: /images/{i} must be PNG or JPEG"),
        };
        ensure!(
            img.get("mimeType").is_none_or(|v| v == mime),
            "E_IMAGE: /images/{i} MIME mismatch"
        );
        img.as_object_mut()
            .context("E_FORMAT: image")?
            .remove("uri");
        img["mimeType"] = json!(mime);
        img["bufferView"] = json!(views.len());
        views.push(json!({"buffer":0,"byteOffset":range.start,"byteLength":range.len()}));
    }
    if !pack.bin.is_empty() {
        let mut buffer = if buffers.len() == 1 {
            buffers.remove(0)
        } else if buffers
            .iter()
            .any(|v| v.as_object().is_some_and(|m| m.len() > 1))
        {
            // Preserve per-buffer names and extras even after merging the buffers.
            for (v, range) in buffers.iter_mut().zip(ranges) {
                v["byteOffset"] = json!(range.start);
            }
            json!({"extras":{"ronin_source_buffers":buffers}})
        } else {
            json!({})
        };
        buffer["byteLength"] = json!(pack.bin.len());
        doc["buffers"] = Value::Array(vec![buffer]);
    }
    if !images.is_empty() {
        doc["images"] = Value::Array(images);
    }
    if !views.is_empty() {
        doc["bufferViews"] = Value::Array(views);
    }
    Ok(())
}

// Shift BIN in place to make room for the GLB and JSON headers.
fn glb(mut doc: Value, mut bin: Vec<u8>) -> Result<Vec<u8>> {
    doc.sort_all_objects();
    let json = serde_json::to_vec(&doc)?;
    drop(doc);
    let json_len = json.len().next_multiple_of(4);
    let payload = bin.len();
    let bin_len = payload.next_multiple_of(4);
    let offset = 20 + json_len + if bin_len == 0 { 0 } else { 8 };
    let total = offset
        .checked_add(bin_len)
        .filter(|&n| n <= MAX_BYTES)
        .context("E_LIMIT: packed GLB exceeds 256 MiB")?;
    bin.try_reserve_exact(total - payload)
        .context("E_LIMIT: GLB allocation")?;
    bin.resize(total, 0);
    bin.copy_within(0..payload, offset);
    bin[..8].copy_from_slice(b"glTF\x02\0\0\0");
    bin[8..12].copy_from_slice(&(total as u32).to_le_bytes());
    bin[12..16].copy_from_slice(&(json_len as u32).to_le_bytes());
    bin[16..20].copy_from_slice(b"JSON");
    bin[20..20 + json.len()].copy_from_slice(&json);
    bin[20 + json.len()..20 + json_len].fill(b' ');
    if bin_len > 0 {
        bin[offset - 8..offset - 4].copy_from_slice(&(bin_len as u32).to_le_bytes());
        bin[offset - 4..offset].copy_from_slice(b"BIN\0");
    }
    Ok(bin)
}

/// Open a glTF and its local dependencies without following links. Successful
/// conversion establishes the GLB used by SourceAsset for all subsequent edits.
pub fn pack(path: &Path) -> Result<Vec<u8>> {
    check_cancel()?;
    let dir = path.parent().context("E_IO: missing glTF directory")?;
    let root = confined::Root::open(if dir.as_os_str().is_empty() {
        Path::new(".")
    } else {
        dir
    })?;
    let name = Path::new(path.file_name().context("E_IO: missing glTF filename")?);
    let mut doc = {
        let mut bytes = vec![];
        append(root.file(name)?, &mut bytes, None)?;
        ronin_gltf::parse_json(&bytes)?
    };
    let mut pack = Pack {
        root,
        bin: vec![],
        entries: BTreeMap::new(),
    };
    relocate(&mut pack, &mut doc)?;
    check_cancel()?;
    let bytes = glb(doc, pack.bin)?;
    let (doc, raw) = ronin_gltf::borrowed(&bytes)?;
    ronin_gltf::validate(&doc, raw.bin)?;
    // Decode complete streams only after the size and aggregate memory checks.
    for img in doc["images"].as_array().into_iter().flatten() {
        check_cancel()?;
        let view = &doc["bufferViews"][number(&img["bufferView"])?];
        let start = view.get("byteOffset").map(number).transpose()?.unwrap_or(0);
        let length = number(&view["byteLength"])?;
        let data = raw
            .bin
            .get(start..)
            .and_then(|p| p.get(..length))
            .context("E_IMAGE: invalid embedded range")?;
        let format = match img["mimeType"].as_str() {
            Some("image/png") => image::ImageFormat::Png,
            Some("image/jpeg") => image::ImageFormat::Jpeg,
            _ => bail!("E_IMAGE_UNSUPPORTED: expected PNG or JPEG"),
        };
        crate::activity::add(|v| v.image_decodes += 1);
        image::load_from_memory_with_format(data, format)
            .context("E_IMAGE: malformed image data")?;
    }
    check_cancel()?;
    Ok(bytes)
}

#[cfg(all(test, any(target_vendor = "apple", target_os = "linux")))]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::symlink};
    use tempfile::tempdir;

    fn write(root: &Path, doc: &Value) -> Result<PathBuf> {
        let file = root.join("herói original.gltf");
        fs::write(&file, serde_json::to_vec_pretty(doc)?)?;
        Ok(file)
    }

    fn simple(uri: &str) -> Value {
        json!({"asset":{"version":"2.0"},"buffers":[{"uri":uri,"byteLength":4}]})
    }

    #[test]
    fn external_hero_restores_the_complete_original_glb() -> Result<()> {
        let dir = tempdir()?;
        let root = dir.path().join("cena da 橋");
        let sub = root.join("conteúdo");
        fs::create_dir_all(&sub)?;
        let hero = &ronin_fixtures::generate()?["hero.glb"];
        let (mut doc, bin) = ronin_gltf::parse(hero)?;
        let views = doc["bufferViews"].as_array_mut().unwrap();
        let png = views.pop().unwrap();
        let offset = number(&png["byteOffset"])?;
        let len = number(&png["byteLength"])?;
        let split = number(&views[3]["byteOffset"])?;
        for v in &mut views[3..] {
            v["buffer"] = json!(1);
            v["byteOffset"] = json!(number(&v["byteOffset"])? - split);
        }
        fs::write(sub.join("posição 01.bin"), &bin[..split])?;
        fs::write(sub.join("rosto 2.bin"), &bin[split..offset])?;
        fs::write(sub.join("azul e verde.png"), &bin[offset..offset + len])?;
        doc["buffers"] = json!([
            {"uri":"./conteúdo/posição 01.bin","byteLength":split},
            {"uri":"conte%C3%BAdo/rosto%202.bin","byteLength":offset-split}
        ]);
        doc["images"] = json!([{"uri":"conteúdo/azul%20e%20verde.png"}]);
        let model = write(&root, &doc)?;
        let packed = pack(&model)?;
        assert_eq!(packed, *hero);
        assert_eq!(pack(&model)?, packed);
        fs::remove_dir_all(&sub)?;
        let asset = crate::SourceAsset::parse(packed)?;
        assert_eq!(asset.json()["nodes"][3]["name"], "Helmet");
        assert_eq!(asset.json()["animations"][0]["name"], "turn");
        assert_eq!(crate::error_code(&pack(&model).unwrap_err()), "E_IO");
        Ok(())
    }

    #[test]
    fn aligns_odd_buffers_and_preserves_metadata_and_empty_scenes() -> Result<()> {
        let dir = tempdir()?;
        let root = dir.path();
        fs::write(root.join("a.bin"), [1u8, 2, 3])?;
        fs::write(root.join("b.bin"), [4u8, 5])?;
        let doc = json!({
            "asset":{"version":"2.0"},
            "buffers":[{"name":"A","uri":"a.bin","byteLength":3},{"uri":"b.bin","byteLength":2,"extras":{"slot":2}}],
            "bufferViews":[{"buffer":0,"byteLength":3},{"buffer":1,"byteLength":2}]
        });
        let (packed, bin) = ronin_gltf::parse(&pack(&write(root, &doc)?)?)?;
        assert_eq!(bin, [1, 2, 3, 0, 4, 5, 0, 0]);
        assert_eq!(packed["bufferViews"][1]["byteOffset"], 4);
        assert_eq!(packed["buffers"][0]["byteLength"], 6);
        assert_eq!(
            packed["buffers"][0]["extras"]["ronin_source_buffers"][1]["extras"]["slot"],
            2
        );
        let empty = json!({"asset":{"version":"2.0"}});
        let bytes = pack(&write(root, &empty)?)?;
        assert_eq!(ronin_gltf::parse(&bytes)?, (empty, vec![]));
        Ok(())
    }

    #[test]
    fn rejects_ambiguous_paths_schemes_private_storage_and_escapes() -> Result<()> {
        for path in [
            "",
            ".",
            "..",
            "/path",
            "//host/f",
            "../outside",
            "x/../other",
            "%2e./secret",
            "%252e%252e/secret",
            "%2Fetc",
            "x%5cy",
            "x%3Ay",
            "x%00",
            "%zz",
            "%FF",
            "name?file",
            "x#fragment",
            "file:///etc",
            "https://host/",
            "data:abc",
            "C:/path",
            "windows\\path",
            ".FoRgE/sources/x",
            "%2eforge/x",
        ] {
            assert!(local_path(path).is_err(), "{path}");
        }
        assert_eq!(local_path("./subdir/Q%20%2B%25")?, Path::new("subdir/Q +%"));
        assert!(local_path(&"x".repeat(4097)).is_err());
        Ok(())
    }

    #[test]
    fn rejects_cross_buffer_ranges_invalid_images_and_oversized_files() -> Result<()> {
        let dir = tempdir()?;
        let root = dir.path();
        fs::write(root.join("a"), [1u8, 2, 3, 4])?;
        fs::write(root.join("b"), [5u8, 6, 7, 8])?;
        let mut invalid = simple("a");
        invalid["buffers"]
            .as_array_mut()
            .unwrap()
            .push(json!({"uri":"b","byteLength":4}));
        invalid["bufferViews"] = json!([{"buffer":0,"byteOffset":3,"byteLength":2}]);
        let reject = |doc: &Value| -> Result<String> {
            Ok(crate::error_code(&pack(&write(root, doc)?).unwrap_err()))
        };
        assert_eq!(reject(&invalid)?, "E_RANGE");
        invalid["bufferViews"][0]["byteOffset"] = json!(u64::MAX);
        assert_eq!(reject(&invalid)?, "E_RANGE");
        invalid["bufferViews"][0]["buffer"] = json!(2);
        assert_eq!(reject(&invalid)?, "E_REFERENCE");
        invalid = simple("a");
        invalid["images"] = json!([{"uri":"b"}]);
        assert_eq!(reject(&invalid)?, "E_IMAGE_UNSUPPORTED");
        invalid["images"][0]["bufferView"] = json!(0);
        assert_eq!(reject(&invalid)?, "E_IMAGE");
        invalid = simple("a");
        invalid["buffers"][0]["byteLength"] = json!(5);
        assert_eq!(reject(&invalid)?, "E_RANGE");
        invalid = simple("a");
        invalid["extensionsUsed"] = json!(["KHR_draco_mesh_compression"]);
        assert_eq!(reject(&invalid)?, "E_EXTENSION_UNSUPPORTED");
        assert_eq!(reject(&simple("absent"))?, "E_IO");
        let sparse = root.join("large");
        File::create(&sparse)?.set_len((MAX_BYTES + 1) as u64)?;
        assert_eq!(reject(&simple("large"))?, "E_LIMIT");
        assert_eq!(crate::error_code(&pack(&sparse).unwrap_err()), "E_LIMIT");
        Ok(())
    }

    #[test]
    fn checks_image_payload_mime_type_and_dimensions() -> Result<()> {
        let dir = tempdir()?;
        let root = dir.path();
        let image = root.join("image");
        image::RgbImage::new(2, 2).save_with_format(&image, image::ImageFormat::Jpeg)?;
        let doc = json!({"asset":{"version":"2.0"},"images":[{"uri":"image"}]});
        let model = write(root, &doc)?;
        let (packed, _) = ronin_gltf::parse(&pack(&model)?)?;
        assert_eq!(packed["images"][0]["mimeType"], "image/jpeg");
        let mut mismatch = doc.clone();
        mismatch["images"][0]["mimeType"] = json!("image/png");
        assert_eq!(
            crate::error_code(&pack(&write(root, &mismatch)?).unwrap_err()),
            "E_IMAGE"
        );
        write(root, &doc)?;
        image::RgbImage::new(8193, 1).save_with_format(&image, image::ImageFormat::Png)?;
        assert_eq!(crate::error_code(&pack(&model).unwrap_err()), "E_LIMIT");
        image::RgbImage::new(4, 4).save_with_format(&image, image::ImageFormat::Png)?;
        let mut png = fs::read(&image)?;
        png.truncate(png.len() - 22);
        fs::write(&image, png)?;
        assert_eq!(crate::error_code(&pack(&model).unwrap_err()), "E_IMAGE");
        Ok(())
    }

    #[test]
    fn rejects_all_links_and_keeps_directory_and_file_handles_pinned() -> Result<()> {
        let temp = tempdir()?;
        let root = temp.path().join("model");
        let outside = temp.path().join("outside");
        fs::create_dir(&root)?;
        fs::create_dir(&outside)?;
        fs::write(outside.join("data"), b"evil")?;
        fs::write(root.join("data"), b"safe")?;
        symlink(outside.join("data"), root.join("linked"))?;
        symlink(&outside, root.join("nested"))?;
        for name in ["linked", "nested/data"] {
            assert_eq!(
                crate::error_code(&pack(&write(&root, &simple(name))?).unwrap_err()),
                "E_PERMISSION"
            );
        }
        let path = write(&root, &simple("data"))?;
        symlink(&path, root.join("copy.gltf"))?;
        assert!(pack(&root.join("copy.gltf")).is_err());
        let opened = confined::Root::open(&root)?;
        let moved = temp.path().join("moved");
        fs::rename(&root, &moved)?;
        symlink(&outside, &root)?;
        assert!(confined::Root::open(&root).is_err());
        let original = opened.file(Path::new("data"))?;
        fs::rename(moved.join("data"), moved.join("kept"))?;
        symlink(outside.join("data"), moved.join("data"))?;
        assert!(opened.file(Path::new("data")).is_err());
        let mut bin = vec![];
        append(original, &mut bin, Some(4))?;
        assert_eq!(bin, b"safe");
        Ok(())
    }
}
