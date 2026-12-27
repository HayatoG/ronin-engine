using System;
using System.Collections;
using System.IO;
using System.Linq;
using Newtonsoft.Json.Linq;
using NUnit.Framework;
using UnityEngine;
using UnityEngine.TestTools;
using ShaderIds = GLTFast.Materials.MaterialProperty;

namespace Ronin.Forge.EditorTests
{
    public class ForgeImportTests
    {
        const float Epsilon = 1e-5f;

        static void Near(Vector3 actual, Vector3 expected, string note = "")
        {
            Assert.LessOrEqual(Vector3.Distance(actual, expected), Epsilon,
                $"{note} actual={actual:F6} expected={expected:F6}");
        }

        static IEnumerator Import(string fixture, Action<ForgeModel> verify)
        {
            var task = ForgeModel.Load(fixture);
            while (!task.IsCompleted) yield return null;
            using var model = task.GetAwaiter().GetResult();
            Debug.Log($"{fixture} nodes={model.Nodes.Count}, " +
                $"LOD groups={model.Groups.Count}, corrected tangent count={model.CorrectedTangents}");
            verify(model);
        }

        [Test]
        public void T16_RejectsMixedRevisionsAndWrongReferences()
        {
            var bytes = File.ReadAllBytes(Path.Combine(ForgeModel.Corpus, "door/model.glb"));
            var other = JObject.Parse(File.ReadAllText(Path.Combine(ForgeModel.Corpus, "narrow/model.ronin.json")));
            StringAssert.Contains("Revision", Assert.Throws<InvalidDataException>(
                () => ForgeModel.ReadPair(bytes, other)).Message);
            var own = JObject.Parse(File.ReadAllText(Path.Combine(ForgeModel.Corpus, "door/model.ronin.json")));
            ForgeModel.ReadPair(bytes, own);
            own["nodes"]["gate"] = 500;
            StringAssert.Contains("reference", Assert.Throws<InvalidDataException>(
                () => ForgeModel.ReadPair(bytes, own)).Message);
            own["version"] = 100;
            StringAssert.Contains("Version", Assert.Throws<InvalidDataException>(
                () => ForgeModel.ReadPair(bytes, own)).Message);
        }

        [UnityTest]
        public IEnumerator ChestPivotsDimensionsMaterialAndClip() => Import("chest", model =>
        {
            var lid = model.Node("lid");
            var pivot = new Vector3(0,.52f,-.34f);
            Near(lid.transform.position, pivot);
            Near(lid.transform.lossyScale, Vector3.one);
            Near(ForgeModel.MeshOf(lid).bounds.size, new Vector3(1.24f,.10f,.72f));
            Near(ForgeModel.MeshOf(model.Node("base")).bounds.size, new Vector3(1.2f,.06f,.68f));
            var iron = model.Node("band_left").GetComponent<MeshRenderer>().sharedMaterial;
            Assert.AreEqual("iron", iron.name);
            Assert.That(iron.GetFloat(ShaderIds.Metallic), Is.EqualTo(.9f).Within(Epsilon));
            Assert.That(iron.GetFloat(ShaderIds.RoughnessFactor), Is.EqualTo(.35f).Within(Epsilon));
            Color linear = ((Color)iron.GetVector(ShaderIds.BaseColor)).linear;
            Near(new Vector3(linear.r, linear.g, linear.b), new Vector3(.078f,.09f,.115f));
            foreach (float t in new[] {0f,.5f,1f})
            {
                model.Sample("open", t);
                Near(lid.transform.position, pivot, "hinge");
                var reference = Quaternion.AngleAxis(-100f * t, Vector3.right);
                Near(lid.transform.forward, reference * Vector3.forward, "opening angle");
                Near(model.Node("catch").transform.position, pivot + reference * new Vector3(0,.04f,.718f));
                var box = lid.GetComponent<BoxCollider>();
                Near(box.transform.TransformPoint(box.center), pivot + reference * new Vector3(0,.05f,.34f));
            }
            ChestCapture.IfRequested(model);
        });

        [UnityTest]
        public IEnumerator T17_AsymmetricHandednessWindingNormalsAndTangent() => Import("chest", model =>
        {
            Near(model.Node("band_left").transform.position, new Vector3(.42f,.3f,.363f));
            Near(model.Node("hinge_left").transform.up, Vector3.right);
            var oblique = ForgeModel.MeshOf(model.Node("hinge_left"));
            var axis = new Vector3(Mathf.Sin(Mathf.PI/16),0,Mathf.Cos(Mathf.PI/16));
            Near(oblique.tangents[0], axis, "oblique tangent");
            var mesh = ForgeModel.MeshOf(model.Node("lid"));
            var p = mesh.vertices;
            var uv = mesh.uv;
            var indices = mesh.triangles;
            var normals = mesh.normals;
            var tangents = mesh.tangents;
            Near(p[0], new Vector3(.62f,0,.7f));
            Near(p[2], new Vector3(-.62f,0,-.02f));
            Near(uv[0], Vector2.zero);
            CollectionAssert.AreEqual(new[] {0,2,1,2,0,3},indices.Take(6));
            Near(normals[0], Vector3.down);
            for (int j = 0; j < indices.Length; j += 3)
            {
                int a = indices[j], b = indices[j+1], c = indices[j+2];
                Vector3 ab = p[b]-p[a], ac = p[c]-p[a];
                Near(Vector3.Cross(ab,ac).normalized,normals[a],"winding");
                Vector2 u = uv[b]-uv[a], v = uv[c]-uv[a];
                float det = u.x*v.y - v.x*u.y;
                Vector3 du = (ab*v.y - ac*u.y)/det;
                Vector3 dv = (ac*u.x - ab*v.x)/det;
                Near(tangents[a], du.normalized, "dP/du");
                Near(Vector3.Cross(normals[a], tangents[a])*tangents[a].w, dv.normalized, "dP/dv");
            }
        });

        [UnityTest]
        public IEnumerator HeroJointsMorphTextureAndInstances() => Import("hero", model =>
        {
            var body = model.Node("Body").GetComponent<SkinnedMeshRenderer>();
            var helmet = model.Node("Helmet");
            var spare = model.Node("Spare");
            Assert.AreSame(ForgeModel.MeshOf(helmet), ForgeModel.MeshOf(spare));
            Assert.AreSame(model.Node("Head").transform, helmet.transform.parent);
            Assert.AreSame(model.Node("Root").transform, body.bones[0]);
            Assert.AreSame(model.Node("Head").transform, body.bones[1]);
            Assert.AreEqual(2, body.sharedMesh.bindposes.Length);
            Near(body.sharedMesh.bindposes[1].MultiplyPoint3x4(Vector3.zero), new Vector3(0,-1.5f,0));
            var texture = (Texture2D)body.sharedMaterial.GetTexture(ShaderIds.BaseColorTexture);
            Assert.AreEqual(2, texture.width);
            Assert.AreEqual(2, texture.height);
            CollectionAssert.AreEqual(new Color32[] {
                new(0,0,255,255),new(255,255,0,255),new(255,0,0,255),new(0,255,0,255)
            },texture.GetPixels32());
            Near(ForgeModel.MeshOf(helmet).vertices[0],new Vector3(-.1f,0,0));
            foreach (float t in new[] {0f,.5f,1f})
            {
                model.Sample("turn",t);
                float a = t*Mathf.PI/2;
                Near(helmet.transform.TransformPoint(ForgeModel.MeshOf(helmet).vertices[0]),
                    new Vector3(-.1f*Mathf.Cos(a),1.7f,-.1f*Mathf.Sin(a)));
                Near(spare.transform.position,new Vector3(-.8f,1.7f,0));
                float frame = body.sharedMesh.GetBlendShapeFrameWeight(0, 0);
                Assert.Greater(frame, 0);
                Assert.That(body.GetBlendShapeWeight(0)/frame, Is.EqualTo(t).Within(Epsilon));
                var baked = new Mesh();
                try
                {
                    body.BakeMesh(baked);
                    float s = Mathf.Sin(a), c = Mathf.Cos(a);
                    Near(body.transform.TransformPoint(baked.vertices[0]),
                        new Vector3(-.1f*c-.02f*t*s, 1.6f, -.1f*s+.02f*t*c), "morph then skin");
                    Near(body.transform.TransformPoint(baked.vertices[1]),
                        new Vector3(.05f*(1+c), 1.35f, .05f*s), "joint blend");
                }
                finally { UnityEngine.Object.DestroyImmediate(baked); }
            }
        });

        [UnityTest]
        public IEnumerator DoorOpen() => Import("door", model => CheckDoor(model, .9f));

        [UnityTest]
        public IEnumerator NarrowOpen() => Import("narrow", model => CheckDoor(model, .65f));

        static void CheckDoor(ForgeModel model, float width)
        {
            var gate = model.Node("gate");
            var gateBox = gate.GetComponent<BoxCollider>();
            Near(gate.transform.position,new Vector3(width/2,0,0));
            Near(gateBox.center,new Vector3(-width/2,1.15f,-.032f));
            Near(gateBox.size,new Vector3(width,2.27f,.04f));
            model.Sample("open",1f);
            Near(gate.transform.forward,Vector3.left);
            Near(gateBox.bounds.center,new Vector3(width/2+.032f,1.15f,-width/2));
            var left = model.Node("pillar_left").GetComponent<BoxCollider>().bounds;
            var right = model.Node("pillar_right").GetComponent<BoxCollider>().bounds;
            Assert.That(left.min.x-right.max.x, Is.EqualTo(width).Within(Epsilon));
            Assert.That(model.Node("lintel").GetComponent<BoxCollider>().bounds.min.y,
                Is.EqualTo(2.3f).Within(Epsilon));
            foreach (var (id, group) in model.Groups)
            {
                var levels = group.GetLODs();
                Assert.AreEqual(3, levels.Length);
                var renderer = model.Nodes[id].GetComponent<Renderer>();
                for (int i=0; i<3; ++i)
                {
                    Assert.AreSame(renderer,levels[i].renderers.Single());
                    Assert.AreEqual(new[] {.5f,.25f,0}[i],levels[i].screenRelativeTransitionHeight);
                }
            }
        }
    }
}
