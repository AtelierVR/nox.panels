using System.Collections.Generic;
using System.Text;
using Nox.CCK.Utils;
using Nox.Panels;
using UnityEngine;
#if UNITY_EDITOR
using UnityEditor;
#endif

namespace Nox.Panels.Runtime {
	/// <summary>Drives the native backend: pumps its events, ticks the windows once per frame and keeps them alive across a domain reload.</summary>
	internal static class NativeManager {
		private static readonly Dictionary<int, NativeWindow> _windows = new();
		private static readonly List<KeyValuePair<RenderTexture, int>> _retired = new();
		private static readonly WindowEvent[] _eventBuffer = new WindowEvent[256];
		private static readonly byte[] _logBuffer = new byte[1024];
		static int _frame;
		static float _lastFrame;
		static bool _hooked;

		public static bool Quitting;

		public static int Count
			=> _windows.Count;

		public static void Register(NativeWindow window) {
			_windows[window.Id] = window;
			Initialize();
		}

		public static void Unregister(NativeWindow window)
			=> _windows.Remove(window.Id);

		// Textures may still be referenced by render events already queued: free them a few frames later.
		public static void Retire(RenderTexture texture) {
			if (texture != null)
				_retired.Add(new KeyValuePair<RenderTexture, int>(texture, _frame + 8));
		}

		/// <summary>Hooks the editor loop so windows keep rendering outside play mode.</summary>
		public static void Initialize() {
#if UNITY_EDITOR
			if (Application.isPlaying || _hooked) return;
			_hooked = true;
			EditorApplication.update += Frame;
			AssemblyReloadEvents.beforeAssemblyReload += SaveForReload;
#endif
		}

		/// <summary>Unhooks everything, used when the module is disposed.</summary>
		public static void Release() {
			Quitting = false;
#if UNITY_EDITOR
			if (!_hooked) return;
			_hooked = false;
			EditorApplication.update -= Frame;
			AssemblyReloadEvents.beforeAssemblyReload -= SaveForReload;
#endif
		}

		internal static void Frame() {
			var now = Time.realtimeSinceStartup;
			if (now - _lastFrame < Framerate.Interval * 0.9f) return;
			_lastFrame = now;

			_frame++;
			DrainLog();
			PumpEvents();
			WindowManager.Tick();
			ReleaseRetired();
		}

		private static void PumpEvents() {
			int count;
			do {
				count = Native.UW_PollEvents(_eventBuffer, _eventBuffer.Length);
				for (var i = 0; i < count; i++)
					if (_windows.TryGetValue(_eventBuffer[i].window, out var window))
						window.Dispatch(_eventBuffer[i]);
			} while (count == _eventBuffer.Length);
		}

		private static void DrainLog() {
			int length;
			while ((length = Native.UW_PollLog(_logBuffer, _logBuffer.Length)) > 0)
				Debug.Log("[Nox.Panels] " + Encoding.UTF8.GetString(_logBuffer, 0, length));
		}

		private static void ReleaseRetired() {
			for (var i = _retired.Count - 1; i >= 0; i--) {
				if (_retired[i].Value > _frame) continue;
				_retired[i].Key.Release();
				if (Application.isPlaying) Object.Destroy(_retired[i].Key);
				else Object.DestroyImmediate(_retired[i].Key);
				_retired.RemoveAt(i);
			}
		}

		public static void CloseAll() {
			var windows = new List<NativeWindow>(_windows.Values);
			foreach (var window in windows)
				window.Close();
		}

#if UNITY_EDITOR
		public const string RELOAD_KEY = "Nox.Panels.Windows";

		[System.Serializable]
		sealed class WindowState {
			public string type;
			public int id;
			public string title;
			public bool borderless, resizable, topmost, visible;
			public int depthBits;
			public float r, g, b, a;
			public int px, py, pw, ph;
		}

		[System.Serializable]
		private sealed class WindowStateList {
			public List<WindowState> items = new();
		}

		private static void SaveForReload() {
			var list = new WindowStateList();
			foreach (var w in _windows.Values) {
				var d = w.Desc;
				list.items.Add(new WindowState {
					type = w.GetType().AssemblyQualifiedName,
					id = w.Id,
					title = w.Title,
					borderless = d.Borderless,
					resizable = d.Resizable,
					topmost = d.TopMost,
					visible = w.IsVisible,
					depthBits = d.DepthBits,
					r = d.ClearColor.r,
					g = d.ClearColor.g,
					b = d.ClearColor.b,
					a = d.ClearColor.a,
					px = w.ScreenPosition.x,
					py = w.ScreenPosition.y,
					pw = w.Size.x,
					ph = w.Size.y
				});
			}
			SessionState.SetString(RELOAD_KEY, JsonUtility.ToJson(list));
		}

		[InitializeOnLoadMethod]
		private static void RestoreAfterReload() {
			var json = SessionState.GetString(RELOAD_KEY, "");
			if (string.IsNullOrEmpty(json)) return;
			SessionState.EraseString(RELOAD_KEY);

			WindowStateList list;
			try { list = JsonUtility.FromJson<WindowStateList>(json); } catch { return; }
			if (list == null || list.items == null) return;

			foreach (var state in list.items) {
				var type = System.Type.GetType(state.type);
				if (type == null || !typeof(NativeWindow).IsAssignableFrom(type) || type.IsAbstract) continue;

				NativeWindow window;
				try { window = (NativeWindow)System.Activator.CreateInstance(type, true); } catch { continue; }

				var d = WindowDescription.Default;
				d.Title = state.title;
				d.Borderless = state.borderless;
				d.Resizable = state.resizable;
				d.TopMost = state.topmost;
				d.DepthBits = state.depthBits;
				d.ClearColor = new Color(state.r, state.g, state.b, state.a);
				d.X = state.px;
				d.Y = state.py;
				d.Width = state.pw;
				d.Height = state.ph;

				int width = 0, height = 0;
				try { Native.UW_GetSize(state.id, out width, out height); } catch { width = 0; }

				if (width > 0 && height > 0) window.Adopt(state.id, d, state.visible);
				else {
					window.Configure(d);
					window.Show();
				}
			}
		}
#endif
	}
}
