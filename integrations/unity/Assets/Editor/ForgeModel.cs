using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;
using System.Threading.Tasks;
using GLTFast;
using Newtonsoft.Json.Linq;
using UnityEngine;
using Object = UnityEngine.Object;

namespace Ronin.Forge.EditorTests
{
    // Reader for the four reference pairs. The repository runner checks BLAKE3
    // before and after staging. This adapter also checks the revision embedded
    // in the GLB, the table of IDs and index ranges before instantiation.
    internal sealed class ForgeModel : IDisposable
    {
        internal static string Corpus => Path.GetFullPath(Path.Combine(
            Application.dataPath, "../../../examples/game"));

        internal readonly JObject Manifest;
        internal readonly JObject Document;
        internal readonly GameObject Root;
        internal readonly Dictionary<int, GameObject> Nodes = new();
        internal readonly Dictionary<int, LODGroup> Groups = new();
        internal readonly GltfImport Import;
        internal int CorrectedTangents { get; private set; }

        ForgeModel(string name, JObject manifest, JObject document)
        {
            Manifest = manifest;
            Document = document;
            Root = new GameObject(name);
            Import = new GltfImport(deferAgent: new UninterruptedDeferAgent());
        }

        internal static void Require(bool ok, string reason)
        {
            if (!ok) throw new InvalidDataException(reason);
        }

        internal static JObject ReadPair(byte[] glb, JObject manifest)
        {
            Require(glb.Length >= 20 && BitConverter.ToUInt32(glb, 0) == 0x46546c67 &&
                BitConverter.ToUInt32(glb, 4) == 2 && BitConverter.ToUInt32(glb, 8) == glb.Length &&
                BitConverter.ToUInt32(glb, 16) == 0x4e4f534a, "GLB header");
            int length = BitConverter.ToInt32(glb, 12);
            Require(length > 0 && length <= glb.Length - 20, "JSON length");
            var doc = JObject.Parse(Encoding.UTF8.GetString(glb, 20, length));
            var source = doc["extras"]?["ronin"];
            Require((int?)manifest["version"] == 1 && (int?)source?["version"] == 1, "Version");
            Require(!string.IsNullOrEmpty((string)manifest["revision"]) &&
                (string)manifest["revision"] == (string)source?["revision"], "Revision mismatch");
            Require((string)manifest["file"] == "model.glb" &&
                (manifest["dependencies"] as JArray)?.Count == 0, "External dependency");
            foreach (string key in new[] {"buffers", "images"})
                foreach (var entry in doc[key] ?? new JArray())
                    Require(entry["uri"] == null, "URI in a self-contained model");
            foreach (string key in new[] {"nodes", "meshes", "materials", "clips", "skins"})
            {
                var rows = (JArray)doc[key == "clips" ? "animations" : key] ?? new JArray();
                var map = manifest[key] as JObject;
                Require(map != null && map.Count == rows.Count, "Table length " + key);
                foreach (var entry in map.Properties())
                {
                    int i = (int)entry.Value;
                    Require(i >= 0 && i < rows.Count && (string)rows[i]["name"] == entry.Name,
                        "Invalid " + key + " reference " + entry.Name);
                }
            }
            return doc;
        }

        internal static async Task<ForgeModel> Load(string name)
        {
            string directory = Path.Combine(Corpus, name);
            var bytes = File.ReadAllBytes(Path.Combine(directory, "model.glb"));
            var sidecar = JObject.Parse(File.ReadAllText(Path.Combine(directory, "model.ronin.json")));
            var reference = JObject.Parse(File.ReadAllText(Path.Combine(Corpus, "checksums.json")));
            Require((string)reference["algorithm"] == "blake3" &&
                (string)sidecar["blake3"] == (string)reference["files"][name + "/model.glb"],
                "Unexpected GLB digest");
            var doc = ReadPair(bytes, sidecar);
            var result = new ForgeModel(name, sidecar, doc);
            try
            {
                var settings = new ImportSettings {
                    NodeNameMethod = NameImportMethod.OriginalUnique,
                    AnimationMethod = AnimationMethod.Legacy,
                    TexturesReadable = true,
                    GenerateMipMaps = false
                };
                Require(await result.Import.Load(bytes, importSettings: settings), "glTFast load " + name);
                var instance = new GameObjectInstantiator(result.Import, result.Root.transform,
                    settings: new InstantiationSettings { SceneObjectCreation = SceneObjectCreation.Never });
                instance.NodeCreated += (index, node) => result.Nodes.Add((int)index, node);
                Require(await result.Import.InstantiateMainSceneAsync(instance), "glTFast scene " + name);
                Require(result.Nodes.Count == ((JArray)doc["nodes"]).Count, "Node count");
                result.ApplyManifest();
                return result;
            }
            catch
            {
                result.Dispose();
                throw;
            }
        }

        internal GameObject Node(string id) => Nodes[(int)Manifest["nodes"][id]];

        internal static Mesh MeshOf(GameObject node)
        {
            var skin = node.GetComponent<SkinnedMeshRenderer>();
            return skin != null ? skin.sharedMesh : node.GetComponent<MeshFilter>().sharedMesh;
        }

        static Vector3 Vector(JToken data) => new((float)data[0], (float)data[1], (float)data[2]);

        void ApplyManifest()
        {
            var colliders = new HashSet<int>();
            foreach (var item in Manifest["colliders"])
            {
                int index = (int)item["node"];
                Require(Nodes.ContainsKey(index) && colliders.Add(index), "Collider target");
                var shape = item["shape"];
                Require((string)shape["kind"] == "box", "Expected box collider in test corpus");
                var half = Vector(shape["half_extents"]);
                Require(half.x > 0 && half.y > 0 && half.z > 0, "Invalid box");
                var box = Nodes[index].AddComponent<BoxCollider>();
                // glTFast has already reflected all GLB geometry across X.
                // Only the separate sidecar's local point needs conversion.
                Vector3 center = Vector(shape["center"]);
                box.center = new Vector3(-center.x, center.y, center.z);
                box.size = 2 * half;
            }
            var visited = new HashSet<Mesh>();
            foreach (var (index, node) in Nodes)
            {
                var meshId = (int?)Document["nodes"][index]["mesh"];
                Require(meshId.HasValue == colliders.Contains(index), "Collider coverage " + node.name);
                if (!meshId.HasValue) continue;
                var renderer = node.GetComponent<Renderer>();
                var mesh = MeshOf(node);
                Require(renderer && mesh && mesh.isReadable, "Missing renderer " + node.name);
                var prim = Document["meshes"][meshId.Value]["primitives"][0];
                if (visited.Add(mesh) && prim["attributes"]["TANGENT"] != null)
                    CorrectTangents(mesh);

                var entries = Manifest["lods"].Where(e => (int)e["mesh"] == meshId.Value).ToArray();
                Require(entries.Length == 3, "Expected three LOD descriptors");
                var levels = new LOD[entries.Length];
                for (int i = 0; i < levels.Length; ++i)
                {
                    var entry = entries[i];
                    Require((int)entry["level"] == i && (int)entry["triangles"] * 3 == mesh.triangles.Length,
                        "LOD index or triangle count");
                    // All four reference assets retain the base mesh at each
                    // protected level. Reject alternate geometry explicitly.
                    Require(entry["geometry"] == null, "Alternate LOD requires another renderer");
                    float cutoff = i + 1 < levels.Length ? (float)entries[i+1]["ratio"] : 0;
                    levels[i] = new LOD(cutoff, new[] {renderer});
                }
                var group = node.AddComponent<LODGroup>();
                group.SetLODs(levels);
                group.RecalculateBounds();
                Groups.Add(index, group);
            }
        }

        // The float tangent import job in glTFast 6.21.0 flips Z, while the
        // geometry is reflected on X. UV V is also flipped. dP/du must retain
        // Y, flip X and retain Z. The two orientation changes leave W intact.
        void CorrectTangents(Mesh mesh)
        {
            var data = mesh.tangents;
            Require(data.Length == mesh.vertexCount, "Missing tangents");
            for (int i = 0; i < data.Length; i++)
            {
                data[i].x *= -1;
                data[i].z *= -1;
            }
            mesh.tangents = data;
            CorrectedTangents += data.Length;
        }

        internal void Sample(string id, float time)
        {
            var clip = Import.GetAnimationClips()[(int)Manifest["clips"][id]];
            Require(clip.name == id && time >= 0 && time <= clip.length, "Clip or sample time");
            clip.wrapMode = WrapMode.ClampForever;
            clip.SampleAnimation(Root, time);
            Physics.SyncTransforms();
        }

        public void Dispose()
        {
            Object.DestroyImmediate(Root);
            Import.Dispose();
        }
    }
}
