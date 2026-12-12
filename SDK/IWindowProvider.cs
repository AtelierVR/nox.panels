using System.Collections.Generic;
using UnityEngine;

namespace Nox.Panels {
	public interface IWindowProvider {
		/// <summary>
		/// The unique identifier of this window.
		/// This is used to identify the window in the WindowManager.
		/// </summary>
		public int Id { get; }

		/// <summary>
		/// True while the window is open.
		/// </summary>
		public bool IsOpen { get; }

		/// <summary>
		/// True while the window is shown.
		/// </summary>
		public bool IsVisible { get; }

		/// <summary>
		/// True while the window holds the keyboard focus.
		/// </summary>
		public bool IsFocused { get; }

		/// <summary>
		/// True while the window is minimized.
		/// </summary>
		public bool IsMinimized { get; }

		/// <summary>
		/// True while the window is maximized.
		/// </summary>
		public bool IsMaximized { get; }

		/// <summary>
		/// True while the pointer is inside the window.
		/// </summary>
		public bool IsMouseInside { get; }

		/// <summary>
		/// The title shown by the window.
		/// </summary>
		public string Title { get; set; }

		/// <summary>
		/// The title shown by the window, with its optional icon.
		/// </summary>
		public GUIContent TitleContent { get; set; }

		/// <summary>
		/// The screen rectangle of the window.
		/// </summary>
		public Rect Position { get; set; }

		/// <summary>
		/// The client size, in pixels.
		/// </summary>
		public Vector2Int Size { get; }

		/// <summary>
		/// The screen position of the client area.
		/// </summary>
		public Vector2Int ScreenPosition { get; }

		/// <summary>
		/// The pointer position, in pixels, with its origin at the top left of the client area.
		/// </summary>
		public Vector2 MousePosition { get; }

		/// <summary>
		/// The keyboard modifiers held during the last event.
		/// </summary>
		public WindowModifiers Modifiers { get; }

		/// <summary>
		/// The seconds elapsed since the last effective render.
		/// </summary>
		public float DeltaTime { get; }

		/// <summary>
		/// The texture shown by the window. Recreated when the window is resized.
		/// </summary>
		public RenderTexture Target { get; }

		/// <summary>
		/// The color the target is cleared with before each render.
		/// </summary>
		public Color ClearColor { get; set; }

		/// <summary>
		/// Clear the target before each render.
		/// </summary>
		public bool ClearBeforeRender { get; set; }

		/// <summary>
		/// Render every frame. When off, call <see cref="RequestRender"/> to draw once.
		/// </summary>
		public bool AutoRender { get; set; }

		/// <summary>
		/// Close the window when the user asks for it.
		/// </summary>
		public bool CloseOnRequest { get; set; }

		/// <summary>
		/// A texture blitted into the target before the render events.
		/// </summary>
		public Texture Source { get; set; }

		/// <summary>
		/// The keys currently held.
		/// </summary>
		public IEnumerable<KeyCode> PressedKeys { get; }

		public bool Borderless { get; }

		public bool Resizable { get; }

		public bool TopMost { get; }

		public int DepthBits { get; }

		/// <summary>
		/// Opens the window, or brings it back if it is already open.
		/// </summary>
		public void Show();

		/// <summary>
		/// Hides the window without closing it.
		/// </summary>
		public void Hide();

		/// <summary>
		/// Closes the window.
		/// </summary>
		public void Close();

		/// <summary>
		/// Asks the window to draw itself once more.
		/// </summary>
		public void Repaint();

		/// <summary>
		/// Marks the window for a single render, used when <see cref="AutoRender"/> is off.
		/// </summary>
		public void RequestRender();

		public void SetSize(int width, int height);

		public void SetPosition(int x, int y);

		public void SetVisible(bool visible);

		public void Minimize();

		public void Maximize();

		public void Restore();

		public bool IsKeyDown(KeyCode key);

		public bool IsMouseButtonDown(int button);

		/// <summary>
		/// Renders this camera into the window. Pass null to unbind.
		/// </summary>
		public void BindCamera(Camera cam);

		/// <summary>
		/// Called every frame to update the window.
		/// </summary>
		public void Tick();
	}
}
