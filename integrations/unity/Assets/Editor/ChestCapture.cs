using System;
using System.IO;
using UnityEngine;
using UnityEngine.Rendering;
using Object = UnityEngine.Object;

namespace Ronin.Forge.EditorTests
{
    // Optional evidence for a second invocation with a graphics device.
    internal static class ChestCapture
    {
        static void AddLight(Transform rig, Vector3 direction, float intensity, Color tint)
        {
            var light = new GameObject("Studio").AddComponent<Light>();
            light.transform.SetParent(rig);
            light.type = LightType.Directional;
            light.transform.rotation = Quaternion.LookRotation(direction);
            light.intensity = intensity;
            light.color = tint;
            light.cullingMask = 1 << 29;
            if (intensity > .8f)
            {
                light.shadows = LightShadows.Soft;
                light.shadowResolution = LightShadowResolution.VeryHigh;
                light.shadowNormalBias = .2f;
                light.shadowBias = .02f;
            }
        }

        internal static void IfRequested(ForgeModel model)
        {
            string path = Environment.GetEnvironmentVariable("RONIN_UNITY_CAPTURE");
            if (string.IsNullOrEmpty(path)) return;
            ForgeModel.Require(Path.IsPathRooted(path) && path.EndsWith(".png",StringComparison.OrdinalIgnoreCase),
                "Expected an absolute capture PNG path");
            ForgeModel.Require(SystemInfo.graphicsDeviceType != GraphicsDeviceType.Null,
                "Run the capture without -nographics");
            model.Sample("open", .8f);
            foreach (var t in model.Root.GetComponentsInChildren<Transform>()) t.gameObject.layer = 29;
            var rig = new GameObject("Capture");
            var previous = RenderTexture.active;
            RenderTexture target = null;
            Texture2D frame = null;
            Material floor = null;
            try
            {
                var camera = rig.AddComponent<Camera>();
                camera.enabled = false;
                camera.clearFlags = CameraClearFlags.SolidColor;
                camera.backgroundColor = new Color(.055f,.074f,.10f);
                camera.cullingMask = 1 << 29;
                camera.orthographic = true;
                camera.orthographicSize = .96f;
                camera.nearClipPlane = .1f;
                camera.farClipPlane = 15;
                camera.transform.position = new Vector3(1.9f,1.7f,3.1f);
                camera.transform.LookAt(new Vector3(0,.61f,0));
                var stage = GameObject.CreatePrimitive(PrimitiveType.Plane);
                stage.layer = 29;
                stage.transform.localScale = new Vector3(3,1,3);
                stage.transform.SetParent(rig.transform);
                stage.transform.position = new Vector3(0,-.002f,0);
                floor = new Material(Shader.Find("Standard")) { color = new Color(.095f,.135f,.19f) };
                floor.SetFloat("_Glossiness",0);
                floor.EnableKeyword("_GLOSSYREFLECTIONS_OFF");
                floor.EnableKeyword("_SPECULARHIGHLIGHTS_OFF");
                stage.GetComponent<Renderer>().sharedMaterial = floor;
                AddLight(rig.transform,new Vector3(.85f,-2,-.9f),.94f,new Color(1,.92f,.85f));
                AddLight(rig.transform,new Vector3(-1,-.35f,-.6f),.35f,new Color(.76f,.88f,1));
                AddLight(rig.transform,new Vector3(.3f,-.5f,1),.40f,new Color(1,.82f,.63f));
                const int width=1280, height=920;
                target = RenderTexture.GetTemporary(width,height,24,RenderTextureFormat.ARGB32,
                    RenderTextureReadWrite.sRGB,4);
                camera.targetTexture=target;
                camera.Render();
                camera.targetTexture=null;
                RenderTexture.active=target;
                frame=new Texture2D(width,height,TextureFormat.RGB24,false);
                frame.ReadPixels(new Rect(0,0,width,height),0,0);
                frame.Apply();
                var png = frame.EncodeToPNG();
                ForgeModel.Require(png.Length > 12000, "Empty capture");
                Directory.CreateDirectory(Path.GetDirectoryName(path));
                File.WriteAllBytes(path,png);
            }
            finally
            {
                RenderTexture.active=previous;
                Object.DestroyImmediate(rig);
                if (floor != null) Object.DestroyImmediate(floor);
                if (target != null) RenderTexture.ReleaseTemporary(target);
                if (frame != null) Object.DestroyImmediate(frame);
            }
        }
    }
}
