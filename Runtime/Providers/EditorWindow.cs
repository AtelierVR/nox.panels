#if UNITY_EDITOR
using System;
using System.Collections.Generic;
using System.Reflection;
using Nox.CCK.Utils;
using Nox.Panels;
using UnityEditor;
using UnityEngine;
using UnityEngine.Events;
using UnityEngine.Rendering;
using UnityWindow = UnityEditor.EditorWindow;

namespace Nox.Panels.Runtime {
	/// <summary>Editor backed window provider: renders into a RenderTexture and shows it inside a dockable editor window.</summary>
	public class EditorWindow : UnityWindow, IWindowProvider, IDisposable {
		// ---------------------------------------------------------------- state
		public int Id { get; }
		public bool IsOpen
			=> _open;

		public string Title {
			get => titleContent != null
				? titleContent.text
				: "";
			set => titleContent = new GUIContent(value ?? "");
		}
		public Vector2Int Size
			=> new(
				Mathf.Max(1, (int)position.width),
				Mathf.Max(1, (int)position.height)
			);

		public Vector2Int ScreenPosition
			=> new Vector2Int((int)position.x, (int)position.y);

		public bool IsFocused { get; private set; }
		public bool IsMinimized { get; private set; }
		public bool IsMaximized
			=> maximized;

		public bool IsMouseInside { get; private set; }
		public Vector2 MousePosition { get; private set; }
		public WindowModifiers Modifiers { get; private set; }
		public float DeltaTime { get; private set; }

		public RenderTexture Target { get; private set; }
		public Color ClearColor { get; set; }
		public bool ClearBeforeRender { get; set; } = true;
		public bool AutoRender { get; set; } = true;
		public bool CloseOnRequest { get; set; } = true;
		public Texture Source { get; set; }

		// ---------------------------------------------------------------- events
		public UnityEvent<CommandBuffer, RenderTexture> Render = new();
		public UnityEvent<RenderTexture> TargetRecreated = new();
		public UnityEvent<EditorWindow> CloseRequested = new();
		public UnityEvent<EditorWindow> Closed = new();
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
		static int _nextId;
		WindowDescription _desc = WindowDescription.Default;
		bool _open;
		bool _overrideRender;
		bool _dirty = true;
		bool _hasRendered;
		float _lastRender;
		int _buttons;
		Camera _camera;
		readonly HashSet<KeyCode> _keys = new();
		CommandBuffer _cmd;

		public EditorWindow() {
			Id = ++_nextId;
			ClearColor = _desc.ClearColor;
		}

		public static EditorWindow Create(string title, int width, int height) {
			var d = WindowDescription.Default;
			d.Title = title;
			d.Width = width;
			d.Height = height;
			return Create(d);
		}

		public static EditorWindow Create(WindowDescription d) {
			var w = CreateInstance<EditorWindow>();
			w.Open(d);
			return w.IsOpen
				? w
				: null;
		}

		public static new T GetWindow<T>(string title = null) where T : EditorWindow {
			var existing = WindowManager.Get<T>();
			if (existing != null) {
				if (!string.IsNullOrEmpty(title))
					existing.Title = title;
				existing.Show();
				return existing;
			}
			var w = CreateInstance<T>();
			if (!string.IsNullOrEmpty(title))
				w.Title = title;
			w.Show();
			return w;
		}

		public static new T CreateInstance<T>() where T : EditorWindow
			=> ScriptableObject.CreateInstance<T>();

		public Rect Position {
			get => position;
			set => position = value;
		}

		public GUIContent TitleContent {
			get => titleContent;
			set => titleContent = value;
		}

		public bool IsVisible
			=> _open;

		public bool Borderless
			=> _desc.Borderless;

		public bool Resizable
			=> _desc.Resizable;

		public bool TopMost
			=> _desc.TopMost;

		public int DepthBits
			=> _desc.DepthBits;

		public new void Show() {
			if (_open) {
				base.Repaint();
				return;
			}
			_open = true;
			wantsMouseMove = true;
			EditorApplication.update += OnEditorUpdate;
			_cmd = new CommandBuffer { name = "Nox Panel " + Id };
			_overrideRender = GetType()
				.GetMethod("OnRender", BindingFlags.Instance | BindingFlags.NonPublic | BindingFlags.Public)
				?.DeclaringType != typeof(EditorWindow);
			WindowManager.Register(this);
			_dirty = true;
			base.Show();
		}

		public void Hide()
			=> Close();

		public new void Repaint() {
			_dirty = true;
			base.Repaint();
		}

		public void RequestRender()
			=> _dirty = true;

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

			_desc = d;
			ClearColor = d.ClearColor;
			Title = string.IsNullOrEmpty(d.Title)
				? GetType().Name
				: d.Title;
			position = new Rect(
				d.X,
				d.Y,
				Mathf.Max(1, d.Width),
				Mathf.Max(1, d.Height)
			);
			Show();
			return _open;
		}

		// ---------------------------------------------------------------- control
		public void SetSize(int width, int height)
			=> position = new Rect(position.x, position.y, Mathf.Max(1, width), Mathf.Max(1, height));

		public void SetPosition(int x, int y)
			=> position = new Rect(x, y, position.width, position.height);

		public void SetVisible(bool visible) {
			if (visible) Show();
			else Close();
		}

		public void SetCursor(WindowCursor cursor) { }

		public void Minimize() {
			IsMinimized = true;
			maximized = false;
			OnMinimized();
		}

		public void Maximize() {
			IsMinimized = false;
			maximized = true;
			OnMaximized();
		}

		public void Restore() {
			IsMinimized = false;
			maximized = false;
			OnRestored();
		}

		public bool IsKeyDown(KeyCode key)
			=> _keys.Contains(key);

		public IEnumerable<KeyCode> PressedKeys
			=> _keys;

		public bool IsMouseButtonDown(int button)
			=> (_buttons & (1 << button)) != 0;

		public void BindCamera(Camera cam) {
			if (_camera != null && _camera.targetTexture == Target)
				_camera.targetTexture = null;
			_camera = cam;
			if (_camera != null && Target != null)
				_camera.targetTexture = Target;
		}

		public new void Close() {
			if (!_open) return;
			_open = false;
			EditorApplication.update -= OnEditorUpdate;
			WindowManager.Unregister(this);
			BindCamera(null);
			ReleaseTarget();
			_cmd?.Release();
			_cmd = null;
			Closed.Invoke(this);
			OnClosed();
			base.Close();
		}

		public void Dispose()
			=> Close();

		// ---------------------------------------------------------------- per-frame
		void EnsureTarget() {
			var width = Size.x;
			var height = Size.y;
			if (Target != null && Target.width == width && Target.height == height) return;

			BindCamera(null);
			ReleaseTarget();

			var rt = new RenderTexture(
				width,
				height,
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
			_camera?.targetTexture = rt;
			_dirty = true;
			TargetRecreated.Invoke(rt);
		}

		void ReleaseTarget() {
			if (_camera != null && _camera.targetTexture == Target)
				_camera.targetTexture = null;
			if (Target == null) return;
			Target.Release();
			DestroyImmediate(Target);
			Target = null;
		}

		public void Tick() {
			if (!_open) return;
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

			if (_cmd == null)
				_cmd = new CommandBuffer { name = "Nox Panel " + Id };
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
			Graphics.ExecuteCommandBuffer(_cmd);
		}

		bool IsFrameDue()
			=> _dirty
				|| !_hasRendered
				|| Time.realtimeSinceStartup - _lastRender >= Framerate.Interval;

		private void OnEditorUpdate() {
			if (!_open) return;
			if (!IsFrameDue()) return;
			Tick();
			base.Repaint();
		}

		// ---------------------------------------------------------------- editor event dispatch
		private void OnGUI() {
			if (!_open) return;
			EnsureTarget();
			PollInput(Event.current);

			if (Target != null)
				GUI.DrawTexture(
					new Rect(0f, 0f, position.width, position.height),
					Target,
					ScaleMode.StretchToFill,
					false
				);
		}

		private void PollInput(Event e) {
			var mouse = e.mousePosition;
			var pos = new Vector2((int)mouse.x, (int)mouse.y);
			var mods = ModifiersOf(e);
			var inside = mouse.x >= 0f
				&& mouse.y >= 0f
				&& mouse.x < position.width
				&& mouse.y < position.height;

			if (inside) {
				Modifiers = mods;
				if (pos != MousePosition) {
					MousePosition = pos;
					OnMouseMove(pos);
					MouseMoved.Invoke(pos);
				}
			}

			if (inside != IsMouseInside)
				Dispatch(MakeEvent(
					inside
						? WindowEventType.MouseEnter
						: WindowEventType.MouseLeave,
					pos,
					mods
				));

			if (hasFocus != IsFocused)
				Dispatch(MakeEvent(WindowEventType.Focus, pos, mods, x: hasFocus
					? 1
					: 0));

			switch (e.type) {
				case EventType.MouseDown:
					Dispatch(MakeEvent(WindowEventType.MouseDown, pos, mods, button: e.button));
					break;
				case EventType.MouseUp:
					Dispatch(MakeEvent(WindowEventType.MouseUp, pos, mods, button: e.button));
					break;
				case EventType.ScrollWheel:
					Dispatch(MakeEvent(WindowEventType.MouseWheel, pos, mods, fx: e.delta.y, fy: -e.delta.y));
					break;
				case EventType.KeyDown:
					Dispatch(MakeEvent(WindowEventType.KeyDown, pos, mods, key: (int)e.keyCode));
					if (e.character >= 32)
						Dispatch(MakeEvent(WindowEventType.Char, pos, mods, character: e.character));
					break;
				case EventType.KeyUp:
					Dispatch(MakeEvent(WindowEventType.KeyUp, pos, mods, key: (int)e.keyCode));
					break;
			}
		}

		static WindowModifiers ModifiersOf(Event e) {
			var mods = WindowModifiers.None;
			if ((e.modifiers & EventModifiers.Shift) != 0) mods |= WindowModifiers.Shift;
			if ((e.modifiers & EventModifiers.Control) != 0) mods |= WindowModifiers.Ctrl;
			if ((e.modifiers & EventModifiers.Alt) != 0) mods |= WindowModifiers.Alt;
			if ((e.modifiers & EventModifiers.Command) != 0) mods |= WindowModifiers.Meta;
			return mods;
		}

		static WindowEvent MakeEvent(
			WindowEventType type,
			Vector2 position,
			WindowModifiers mods,
			int key = 0,
			int button = 0,
			float fx = 0f,
			float fy = 0f,
			uint character = 0,
			int x = 0
		) => new WindowEvent {
			type = type,
			window = 0,
			x = (int)position.x,
			y = (int)position.y,
			fx = fx,
			fy = fy,
			key = key,
			button = button,
			mods = (uint)mods,
			character = character
		};

		void Dispatch(WindowEvent e) {
			if (!_open) return;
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
					OnResized(Size);
					Resized.Invoke(Size);
					break;
				case WindowEventType.Move:
					OnMoved(ScreenPosition);
					Moved.Invoke(ScreenPosition);
					break;
				case WindowEventType.Focus:
					IsFocused = e.x != 0;
					if (IsFocused) OnFocus();
					else {
						_keys.Clear();
						_buttons = 0;
						OnLostFocus();
					}
					FocusChanged.Invoke(IsFocused);
					break;
				case WindowEventType.MouseMove:
					MousePosition = pos;
					OnMouseMove(pos);
					MouseMoved.Invoke(pos);
					break;
				case WindowEventType.MouseDown:
					MousePosition = pos;
					_buttons |= 1 << e.button;
					OnMouseDown(e.button, pos);
					MouseDown.Invoke(e.button, pos);
					break;
				case WindowEventType.MouseUp:
					MousePosition = pos;
					_buttons &= ~(1 << e.button);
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
					IsMouseInside = true;
					MousePosition = pos;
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
#endif
