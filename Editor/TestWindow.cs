using System.Collections.Generic;
using System.Linq;
using System.Text;
using UnityEngine;
using UnityEngine.Rendering;
using Nox.CCK.Utils;
using Nox.Panels.Runtime;
using UnityEditor;

namespace Nox.Panels.Editor {
	public class TestWindow : Window {
		public const int FONT_SIZE = 14;
		public const int LINE_HEIGHT = 18;
		public const int PADDING = 8;
		public const int KEY_COLUMN = 13;
		public const int LOGO_SIZE = 256;

		private Font _font;
		private Mesh _mesh;
		private Mesh _quad;
		private Texture _logo;
		private Material _logoMat;

		private readonly List<Vector3> _verts = new();
		private readonly List<Vector2> _uvs = new();
		private readonly List<Color> _colors = new();
		private readonly List<int> _tris = new();
		private readonly StringBuilder _text = new();
		private readonly StringBuilder _keyText = new();

		private float _fps;

		[MenuItem("Nox/Tests/Open Window")]
		static void Open() {
			var w = GetWindow<TestWindow>("Nox Panel Test");
			if (w == null) return;

			var description = WindowDescription.Default;
			description.Width = 800;
			description.Height = 450;
			description.Center();
			w.Position = new Rect(
				description.X,
				description.Y,
				description.Width,
				description.Height
			);
		}

		protected override void OnEnable() {
			_font = Font.CreateDynamicFontFromOSFont("Consolas", FONT_SIZE)
				?? Font.CreateDynamicFontFromOSFont("Arial", FONT_SIZE);
			_mesh = new Mesh { name = "Nox Panel Text" };
			_quad = BuildQuad();
			_logo = Resources.Load<Texture>("icons/logo")
				?? Resources.Load<Sprite>("icons/logo")?.texture;

			var shader = Shader.Find("Nox/Test/LogoEffect");
			if (shader != null) {
				_logoMat = new Material(shader) { hideFlags = HideFlags.HideAndDontSave };
				if (_logo != null)
					_logoMat.SetTexture("_MainTex", _logo);
			}
		}

		protected override void OnDestroy() {
			_mesh?.DestroyImmediate();
			_quad?.DestroyImmediate();
			_logoMat?.DestroyImmediate();
			_font?.DestroyImmediate();
		}

		protected override void OnKeyDown(KeyCode key, WindowModifiers modifiers, bool repeat) {
			if (!repeat && key == KeyCode.Escape) Close();
		}

		protected override void OnRender(CommandBuffer cmd, RenderTexture target, float deltaTime) {
			cmd.ClearRenderTarget(true, true, Color.black);
			var m = MousePosition;

			float inst = 1f / Mathf.Max(deltaTime, 1e-4f);
			_fps = _fps <= 0f ? inst : Mathf.Lerp(_fps, inst, 0.1f);

			_keyText.Clear();
			foreach (var k in PressedKeys.OrderBy(k => (int)k)) {
				if (_keyText.Length > 0) _keyText.Append(", ");
				_keyText.Append(k);
			}

			_text.Clear();
			Row("title", Title);
			Row("id", Id.ToString());
			Row("size", $"{Size.x} x {Size.y}");
			Row("position", $"{ScreenPosition.x}, {ScreenPosition.y}");
			Row("visible", IsVisible.ToString());
			Row("focused", IsFocused.ToString());
			Row("minimized", IsMinimized.ToString());
			Row("maximized", IsMaximized.ToString());
			Row("mouse inside", IsMouseInside.ToString());
			Row("mouse", $"{(int)m.x}, {(int)m.y}");
			Row("modifiers", Modifiers.ToString());
			Row("keys", _keyText.Length == 0 ? "-" : _keyText.ToString());
			Row("borderless", Borderless.ToString());
			Row("resizable", Resizable.ToString());
			Row("topmost", TopMost.ToString());
			Row("depth bits", DepthBits.ToString());
			Row("auto render", AutoRender.ToString());
			Row("clear before", ClearBeforeRender.ToString());
			Row("fps", Mathf.RoundToInt(_fps).ToString());

			cmd.SetViewProjectionMatrices(
				Matrix4x4.identity,
				Matrix4x4.Ortho(0f, target.width, target.height, 0f, -1f, 1f)
			);
			DrawLogo(cmd, target);
			DrawText(
				cmd,
				target,
				_text.ToString(),
				new Vector2(PADDING, PADDING),
				Color.white
			);
		}

		void DrawLogo(CommandBuffer cmd, RenderTexture target) {
			if (_logo == null || _logoMat == null || _quad == null) return;
			_logoMat.SetFloat("_Phase", Time.realtimeSinceStartup);
			var x = target.width - LOGO_SIZE - PADDING;
			var matrix = Matrix4x4.TRS(
				new Vector3(x, PADDING, 0f),
				Quaternion.identity,
				new Vector3(LOGO_SIZE, LOGO_SIZE, 1f)
			);
			cmd.DrawMesh(_quad, matrix, _logoMat);
		}

		static Mesh BuildQuad() {
			var m = new Mesh { name = "Nox Panel Logo" };
			m.SetVertices(new List<Vector3> {
				new(0f, 0f, 0f),
				new(1f, 0f, 0f),
				new(1f, 1f, 0f),
				new(0f, 1f, 0f)
			});
			m.SetUVs(0, new List<Vector2> {
				new(0f, 1f),
				new(1f, 1f),
				new(1f, 0f),
				new(0f, 0f)
			});
			m.SetTriangles(new[] { 0, 1, 2, 0, 2, 3 }, 0);
			return m;
		}

		void Row(string key, string value) {
			_text.Append(key.PadRight(KEY_COLUMN)).Append(": ").Append(value).Append('\n');
		}

		void DrawText(CommandBuffer cmd, RenderTexture target, string text, Vector2 origin, Color color) {
			if (_font == null || _mesh == null || string.IsNullOrEmpty(text)) return;
			_font.RequestCharactersInTexture(text, FONT_SIZE, FontStyle.Normal);

			_verts.Clear();
			_uvs.Clear();
			_colors.Clear();
			_tris.Clear();

			var penX = origin.x;
			var penY = origin.y + FONT_SIZE;

			for (var i = 0; i < text.Length; i++) {
				var ch = text[i];
				if (ch == '\n') {
					penX = origin.x;
					penY += LINE_HEIGHT;
					continue;
				}

				if (!_font.GetCharacterInfo(ch, out var ci, FONT_SIZE, FontStyle.Normal))
					continue;

				var x0 = penX + ci.minX;
				var x1 = penX + ci.maxX;
				var y0 = penY - ci.maxY;
				var y1 = penY - ci.minY;

				var b = _verts.Count;
				_verts.Add(new Vector3(x0, y1, 0f));
				_uvs.Add(ci.uvBottomLeft);
				_colors.Add(color);

				_verts.Add(new Vector3(x0, y0, 0f));
				_uvs.Add(ci.uvTopLeft);
				_colors.Add(color);

				_verts.Add(new Vector3(x1, y0, 0f));
				_uvs.Add(ci.uvTopRight);
				_colors.Add(color);

				_verts.Add(new Vector3(x1, y1, 0f));
				_uvs.Add(ci.uvBottomRight);
				_colors.Add(color);

				_tris.Add(b);
				_tris.Add(b + 1);
				_tris.Add(b + 2);
				_tris.Add(b);
				_tris.Add(b + 2);
				_tris.Add(b + 3);

				penX += ci.advance;
			}

			if (_verts.Count == 0) return;

			var mat = _font.material;
			if (mat == null) return;
			_mesh.Clear();
			_mesh.SetVertices(_verts);
			_mesh.SetUVs(0, _uvs);
			_mesh.SetColors(_colors);
			_mesh.SetTriangles(_tris, 0);

			cmd.SetViewProjectionMatrices(
				Matrix4x4.identity,
				Matrix4x4.Ortho(0f, target.width, target.height, 0f, -1f, 1f)
			);
			cmd.DrawMesh(_mesh, Matrix4x4.identity, mat);
		}
	}
}
