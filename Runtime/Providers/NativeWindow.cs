using System;
using System.Collections.Generic;
using System.Reflection;
using Nox.Panels;
#if UNITY_STANDALONE_WIN || UNITY_EDITOR_WIN
using System.Runtime.InteropServices;
#endif
using UnityEngine;
using UnityEngine.Events;
using UnityEngine.Rendering;

namespace Nox.Panels.Runtime {
	public struct WindowDescription {
		public string Title;
		public int Width, Height;
		public int X, Y;                 // int.MinValue = center on the main window
		public bool Borderless, Resizable, TopMost, Visible;
		public int DepthBits;            // 0, 16 or 24 (depth buffer of Target)
		public Color ClearColor;

		/// <summary>The main window of the application, or the display it lives on when it cannot be read.</summary>
		public static Rect MainWindow {
			get {
#if UNITY_STANDALONE_WIN || UNITY_EDITOR_WIN
				var work = WorkArea();
				if (work.width >= 1f && work.height >= 1f)
					return work;
#endif
				var display = Screen.mainWindowDisplayInfo;
				var area = display.workArea;
				if (area.width >= 1 && area.height >= 1)
					return new Rect(area.x, area.y, area.width, area.height);
				if (display.width >= 1 && display.height >= 1)
					return new Rect(
						Screen.mainWindowPosition.x,
						Screen.mainWindowPosition.y,
						display.width,
						display.height
					);
				var resolution = Screen.currentResolution;
				return new Rect(0f, 0f, resolution.width, resolution.height);
			}
		}

#if UNITY_STANDALONE_WIN || UNITY_EDITOR_WIN
		const uint MONITOR_DEFAULTTONEAREST = 2;

		[StructLayout(LayoutKind.Sequential)]
		struct Rect32 {
			public int Left, Top, Right, Bottom;
		}

		[StructLayout(LayoutKind.Sequential)]
		struct MonitorInfo32 {
			public int Size;
			public Rect32 Monitor;
			public Rect32 Work;
			public uint Flags;
		}

		[DllImport("user32.dll")] static extern IntPtr MonitorFromWindow(IntPtr window, uint flags);

		[DllImport("user32.dll")] static extern bool GetMonitorInfo(IntPtr monitor, ref MonitorInfo32 info);

		static Rect WorkArea() {
			var handle = default(IntPtr);
			using (var process = System.Diagnostics.Process.GetCurrentProcess())
				handle = process.MainWindowHandle;
			if (handle == IntPtr.Zero)
				return default;
			var monitor = MonitorFromWindow(handle, MONITOR_DEFAULTTONEAREST);
			if (monitor == IntPtr.Zero)
				return default;
			var info = new MonitorInfo32 { Size = Marshal.SizeOf<MonitorInfo32>() };
			if (!GetMonitorInfo(monitor, ref info))
				return default;
			return new Rect(
				info.Work.Left,
				info.Work.Top,
				info.Work.Right - info.Work.Left,
				info.Work.Bottom - info.Work.Top
			);
		}
#endif

		/// <summary>Places the window in the middle of the main window.</summary>
		public void Center() {
			var main = MainWindow;
			X = Mathf.RoundToInt(main.center.x - Width / 2f);
			Y = Mathf.RoundToInt(main.center.y - Height / 2f);
		}

		public static WindowDescription Default => new() {
			Title = "Window",
			Width = 1280,
			Height = 720,
			X = int.MinValue,
			Y = int.MinValue,
			Resizable = true,
			Visible = true,
			DepthBits = 0,
			ClearColor = Color.black
		};
	}

	/// <summary>
	/// An OS window you can render into. Draw with any of:
	///  - the <see cref="Render"/> event (record into a CommandBuffer targeting <see cref="Target"/>),
	///  - <see cref="Source"/> (any Texture blitted to the window each frame),
	///  - <see cref="BindCamera"/> (a Camera renders into Target),
	///  - or write into <see cref="Target"/> yourself (UI Toolkit PanelSettings.targetTexture, compute, Graphics.Blit...)
	///    and call <see cref="RequestRender"/> when <see cref="AutoRender"/> is off.
	/// </summary>
	public class NativeWindow : IDisposable, IWindowProvider {
		// ---------------------------------------------------------------- state
		public int Id { get; private set; }
		public bool IsOpen { get; private set; }
		public string Title {
			get => _title;
			set {
				_title = value ?? "";
				if (IsOpen)
					Native.UW_SetTitle(Id, _title);
			}
		}
		public Vector2Int Size { get; private set; }           // client size in pixels
		public Vector2Int ScreenPosition { get; private set; } // screen position of the client area
		public bool IsFocused { get; private set; }
		public bool IsMinimized { get; private set; }
		public bool IsMaximized { get; private set; }
		public bool IsMouseInside { get; private set; }
		public Vector2 MousePosition { get; private set; }     // pixels, origin = top-left
		public WindowModifiers Modifiers { get; private set; }
		public float DeltaTime { get; private set; }           // seconds since the last effective render

		/// <summary>Texture shown in the window. Recreated when the window is resized (see <see cref="TargetRecreated"/>).</summary>
		public RenderTexture Target { get; private set; }
		public Color ClearColor { get; set; }
		public bool ClearBeforeRender { get; set; } = true;
		public bool AutoRender { get; set; } = true;
		public bool CloseOnRequest { get; set; } = true;
		public Texture Source { get; set; }

		// ---------------------------------------------------------------- events
		public UnityEvent<CommandBuffer, RenderTexture> Render = new();
		public UnityEvent<RenderTexture> TargetRecreated = new();
		public UnityEvent<NativeWindow> CloseRequested = new();
		public UnityEvent<NativeWindow> Closed = new();
		public UnityEvent<Vector2Int> Resized = new();
		public UnityEvent<Vector2Int> Moved = new();
		public UnityEvent<bool> FocusChanged = new();
		public UnityEvent<Vector2> MouseMoved = new();
		public UnityEvent<int, Vector2> MouseDown = new();
		public UnityEvent<int, Vector2> MouseUp = new();
		public UnityEvent<Vector2, Vector2> Scrolled = new();
		public UnityEvent<KeyCode, WindowModifiers, bool> KeyDown = new();
		public UnityEvent<KeyCode, WindowModifiers> KeyUp = new();
		public UnityEvent<string> TextInput = new();
		public UnityEvent MouseEntered = new();
		public UnityEvent MouseLeft = new();
		public UnityEvent<WindowEvent> RawEvent = new();

		// ---------------------------------------------------------------- internals
		string _title = "";
		WindowDescription _desc = WindowDescription.Default;
		bool _overrideRender;
		bool _visible = true;
		bool _dirty = true;
		bool _hasRendered;
		float _lastRender;
		int _buttons;
		Camera _camera;
		readonly HashSet<KeyCode> _keys = new HashSet<KeyCode>();
		CommandBuffer _cmd;
		static IntPtr _renderEvent;

		protected NativeWindow() { }

		public static NativeWindow Create(string title, int width, int height) {
			var d = WindowDescription.Default;
			d.Title = title;
			d.Width = width;
			d.Height = height;
			return Create(d);
		}

		public static NativeWindow Create(WindowDescription d) {
			var w = new NativeWindow();
			return w.Open(d)
				? w
				: null;
		}

		public static T GetWindow<T>(string title = null) where T : NativeWindow, new() {
			var existing = WindowManager.Get<T>();
			if (existing != null && existing.IsOpen) {
				if (!string.IsNullOrEmpty(title))
					existing.Title = title;
				existing.Show();
				return existing;
			}
			var w = new T();
			if (!string.IsNullOrEmpty(title))
				w._desc.Title = title;
			w.Show();
			return w.IsOpen
				? w
				: null;
		}

		public static T CreateInstance<T>() where T : NativeWindow, new()
			=> new T();

		public Rect Position {
			get => IsOpen
				? new Rect(
					ScreenPosition.x,
					ScreenPosition.y,
					Size.x,
					Size.y
				)
				: new Rect(_desc.X == int.MinValue
					? 0
					: _desc.X, _desc.Y == int.MinValue
						? 0
						: _desc.Y, Mathf.Max(1, _desc.Width),
					Mathf.Max(1, _desc.Height)
				);
			set {
				_desc.X = (int)value.x;
				_desc.Y = (int)value.y;
				_desc.Width = Mathf.Max(1, (int)value.width);
				_desc.Height = Mathf.Max(1, (int)value.height);
				if (IsOpen) {
					SetPosition(_desc.X, _desc.Y);
					SetSize(_desc.Width, _desc.Height);
				}
			}
		}

		public GUIContent TitleContent {
			get => new(Title);
			set => Title = value != null
				? value.text
				: "";
		}

		public bool IsVisible
			=> _visible;

		public bool Borderless
			=> _desc.Borderless;

		public bool Resizable
			=> _desc.Resizable;

		public bool TopMost
			=> _desc.TopMost;

		public int DepthBits
			=> _desc.DepthBits;

		public void Show() {
			if (IsOpen) {
				SetVisible(true);
				RequestRender();
				return;
			}
			var d = _desc;
			if (string.IsNullOrEmpty(d.Title))
				d.Title = GetType().Name;
			if (d.Width <= 0)
				d.Width = 1280;
			if (d.Height <= 0)
				d.Height = 720;
			d.Visible = true;
			Open(d);
		}

		public void Hide() { SetVisible(false); }

		public void Repaint() { RequestRender(); }

		protected virtual void OnEnable() { }
		protected virtual void OnDisable() { }
		protected virtual void OnDestroy() { }
		protected virtual void Update() { }
		protected virtual void OnRender(CommandBuffer cmd, RenderTexture target, float deltaTime) { }
		protected virtual void OnFocus() { }
		protected virtual void OnLostFocus() { }
		protected virtual void OnMinimized() { }
		protected virtual void OnMaximized() { }
		protected virtual void OnRestored() { }
		protected virtual void OnResized(Vector2Int size) { }
		protected virtual void OnMoved(Vector2Int position) { }
		protected virtual void OnMouseMove(Vector2 position) { }
		protected virtual void OnMouseDown(int button, Vector2 position) { }
		protected virtual void OnMouseUp(int button, Vector2 position) { }
		protected virtual void OnScrolled(Vector2 delta, Vector2 position) { }
		protected virtual void OnKeyDown(KeyCode key, WindowModifiers modifiers, bool repeat) { }
		protected virtual void OnKeyUp(KeyCode key, WindowModifiers modifiers) { }
		protected virtual void OnTextInput(string text) { }
		protected virtual void OnMouseEnter() { }
		protected virtual void OnMouseLeave() { }
		protected virtual void OnCloseRequested() { }
		protected virtual void OnClosed() { }

		bool Open(WindowDescription d) {
			if (d.X == int.MinValue && d.Y == int.MinValue)
				d.Center();

			uint flags = 0;
			if (d.Borderless) flags |= 1;
			if (!d.Resizable) flags |= 2;
			if (d.TopMost) flags |= 4;
			if (!d.Visible) flags |= 8;
			int id;
			try {
				id = Native.UW_CreateWindow(
					d.Title ?? "",
					d.X,
					d.Y,
					Mathf.Max(1, d.Width),
					Mathf.Max(1, d.Height),
					flags
				);
			} catch (DllNotFoundException e) {
				Debug.LogError("[Nox.Panels] native plugin 'nox_panel' not found: " + e.Message);
				return false;
			}
			if (id == 0) {
				Debug.LogError("[Nox.Panels] window creation failed");
				return false;
			}

			Id = id;
			IsOpen = true;
			_desc = d;
			_visible = d.Visible;
			_title = d.Title ?? "";
			ClearColor = d.ClearColor;
			Native.UW_GetSize(id, out int cw, out int ch);
			Size = new Vector2Int(cw, ch);
			ScreenPosition = new Vector2Int(
				d.X == int.MinValue
					? 0
					: d.X,
				d.Y == int.MinValue
					? 0
					: d.Y
			);
			if (_renderEvent == IntPtr.Zero)
				_renderEvent = Native.UW_GetRenderEventFunc();
			_cmd = new CommandBuffer { name = "Nox Panel " + id };
			_overrideRender = GetType()
				.GetMethod("OnRender", BindingFlags.Instance | BindingFlags.NonPublic | BindingFlags.Public)
				?.DeclaringType != typeof(NativeWindow);
			WindowManager.Register(this);
			OnEnable();
			return true;
		}

		internal WindowDescription Desc
			=> _desc;

		internal void Configure(WindowDescription d) {
			_desc = d;
			_title = d.Title ?? "";
			ClearColor = d.ClearColor;
		}

		internal void Adopt(int id, WindowDescription d, bool visible) {
			Id = id;
			IsOpen = true;
			_desc = d;
			_visible = visible;
			_title = d.Title ?? "";
			ClearColor = d.ClearColor;
			Native.UW_GetSize(id, out int cw, out int ch);
			Size = new Vector2Int(cw, ch);
			ScreenPosition = new Vector2Int(
				d.X == int.MinValue
					? 0
					: d.X,
				d.Y == int.MinValue
					? 0
					: d.Y
			);
			if (_renderEvent == IntPtr.Zero)
				_renderEvent = Native.UW_GetRenderEventFunc();
			_cmd = new CommandBuffer { name = "Nox Panel " + id };
			_overrideRender = GetType()
				.GetMethod("OnRender", BindingFlags.Instance | BindingFlags.NonPublic | BindingFlags.Public)
				?.DeclaringType != typeof(NativeWindow);
			WindowManager.Register(this);
			OnEnable();
		}

		// ---------------------------------------------------------------- control
		public void SetSize(int width, int height) {
			if (IsOpen)
				Native.UW_SetSize(Id, width, height);
		}

		public void SetPosition(int x, int y) {
			if (IsOpen)
				Native.UW_SetPosition(Id, x, y);
		}
		public void SetVisible(bool visible) {
			_visible = visible;
			if (IsOpen)
				Native.UW_SetVisible(Id, visible ? 1 : 0);
		}
		public void SetCursor(WindowCursor cursor) {
			if (IsOpen)
				Native.UW_SetCursor(Id, (int)cursor);
		}
		public void Minimize() {
			if (IsOpen)
				Native.UW_SetWindowState(Id, 1);
		}
		public void Maximize() {
			if (IsOpen)
				Native.UW_SetWindowState(Id, 2);
		}
		public void Restore() {
			if (IsOpen)
				Native.UW_SetWindowState(Id, 0);
		}
		public void RequestRender()
			=> _dirty = true;

		public bool IsKeyDown(KeyCode key)
			=> _keys.Contains(key);
		public IEnumerable<KeyCode> PressedKeys
			=> _keys;
		public bool IsMouseButtonDown(int button)
			=> (_buttons & (1 << button)) != 0;

		/// <summary>Render this camera into the window. Pass null to unbind. Re-bound automatically when the window is resized.</summary>
		public void BindCamera(Camera cam) {
			if (_camera != null && _camera.targetTexture == Target)
				_camera.targetTexture = null;
			_camera = cam;
			if (_camera != null && Target != null)
				_camera.targetTexture = Target;
		}

		public void Close() {
			if (!IsOpen) return;
			IsOpen = false;
			OnDisable();
			WindowManager.Unregister(this);
			BindCamera(null);
			Native.UW_SetPresentTexture(Id, IntPtr.Zero);
			NativeManager.Retire(Target);
			Target = null;
			if (!NativeManager.Quitting) {
				if (SystemInfo.graphicsDeviceType == GraphicsDeviceType.Null)
					Native.UW_Destroy(Id);
				else {
					// GPU resources (swapchain) are destroyed on the render thread, then the OS window goes away.
					_cmd.Clear();
					_cmd.IssuePluginEvent(_renderEvent, (Id << 1) | 1);
					Graphics.ExecuteCommandBuffer(_cmd);
				}
			}
			_cmd.Release();
			_cmd = null;
			Closed.Invoke(this);
			OnClosed();
			OnDestroy();
		}

		public void Dispose() { Close(); }

		// ---------------------------------------------------------------- per-frame
		void EnsureTarget() {
			int w = Mathf.Max(1, Size.x), h = Mathf.Max(1, Size.y);
			if (Target != null && Target.width == w && Target.height == h) return;

			if (_camera != null && _camera.targetTexture == Target)
				_camera.targetTexture = null;
			NativeManager.Retire(Target);

			var rt = new RenderTexture(
				w,
				h,
				_desc.DepthBits,
				RenderTextureFormat.ARGB32,
				RenderTextureReadWrite.Default
			) {
				name = "Nox Panel " + Id,
				antiAliasing = 1,
				useMipMap = false,
				autoGenerateMips = false
			};
			rt.Create();
			Target = rt;
			Native.UW_SetPresentTexture(Id, rt.GetNativeTexturePtr());
			_camera?.targetTexture = rt;
			_dirty = true;
			TargetRecreated.Invoke(rt);
		}

		public void Tick() {
			if (!IsOpen) return;
			Update();
			EnsureTarget();
			if (!AutoRender && !_dirty)
				return;
			_dirty = false;

			var now = Time.realtimeSinceStartup;
			DeltaTime = _hasRendered
				? Mathf.Max(0f, now - _lastRender)
				: 0f;
			_lastRender = now;
			_hasRendered = true;

			_cmd.Clear();
			if (Render != null || Source != null || _overrideRender) {
				_cmd.SetRenderTarget(Target);
				if (ClearBeforeRender)
					_cmd.ClearRenderTarget(true, true, ClearColor);
				if (Source != null)
					_cmd.Blit(Source, Target);
				Render.Invoke(_cmd, Target);
				if (_overrideRender)
					OnRender(_cmd, Target, DeltaTime);
			}
			_cmd.IssuePluginEvent(_renderEvent, Id << 1);
			Graphics.ExecuteCommandBuffer(_cmd);
		}

		// ---------------------------------------------------------------- native event dispatch
		internal void Dispatch(WindowEvent e) {
			if (!IsOpen) return;
			Modifiers = (WindowModifiers)e.mods;
			RawEvent.Invoke(e);
			var pos = new Vector2(e.x, e.y);
			switch (e.type) {
				case WindowEventType.Close:
					OnCloseRequested();
					CloseRequested.Invoke(this);
					if (CloseOnRequest) Close();
					break;
				case WindowEventType.Resize:
					Size = new Vector2Int(e.x, e.y);
					OnResized(Size);
					Resized.Invoke(Size);
					break;
				case WindowEventType.Move:
					ScreenPosition = new Vector2Int(e.x, e.y);
					OnMoved(ScreenPosition);
					Moved.Invoke(ScreenPosition);
					break;
				case WindowEventType.Focus:
					IsFocused = e.x != 0;
					if (IsFocused) OnFocus();
					else { _keys.Clear(); _buttons = 0; OnLostFocus(); }
					FocusChanged.Invoke(IsFocused);
					break;
				case WindowEventType.State:
					IsMinimized = e.x == 1;
					IsMaximized = e.x == 2;
					if (IsMinimized) OnMinimized();
					else if (IsMaximized) OnMaximized();
					else OnRestored();
					break;
				case WindowEventType.MouseMove:
					MousePosition = pos;
					OnMouseMove(pos);
					MouseMoved.Invoke(pos);
					break;
				case WindowEventType.MouseDown:
					MousePosition = pos; _buttons |= 1 << e.button;
					OnMouseDown(e.button, pos);
					MouseDown.Invoke(e.button, pos);
					break;
				case WindowEventType.MouseUp:
					MousePosition = pos; _buttons &= ~(1 << e.button);
					OnMouseUp(e.button, pos);
					MouseUp.Invoke(e.button, pos);
					break;
				case WindowEventType.MouseWheel:
					MousePosition = pos;
					var delta = new Vector2(e.fx, e.fy);
					OnScrolled(delta, pos);
					Scrolled.Invoke(delta, pos);
					break;
				case WindowEventType.KeyDown:
					_keys.Add((KeyCode)e.key);
					OnKeyDown((KeyCode)e.key, (WindowModifiers)e.mods, e.button != 0);
					KeyDown.Invoke((KeyCode)e.key, (WindowModifiers)e.mods, e.button != 0);
					break;
				case WindowEventType.KeyUp:
					_keys.Remove((KeyCode)e.key);
					OnKeyUp((KeyCode)e.key, (WindowModifiers)e.mods);
					KeyUp.Invoke((KeyCode)e.key, (WindowModifiers)e.mods);
					break;
				case WindowEventType.Char:
					var text = char.ConvertFromUtf32((int)e.character);
					OnTextInput(text);
					TextInput.Invoke(text);
					break;
				case WindowEventType.MouseEnter:
					IsMouseInside = true; MousePosition = pos;
					OnMouseEnter();
					MouseEntered.Invoke();
					break;
				case WindowEventType.MouseLeave:
					IsMouseInside = false;
					OnMouseLeave();
					MouseLeft.Invoke();
					break;
			}
		}
	}
}
