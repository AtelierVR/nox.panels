using System;
using System.Runtime.InteropServices;

namespace Nox.Panels {
	public enum WindowEventType {
		None = 0,
		Close = 1,
		Resize = 2,
		Move = 3,
		Focus = 4,
		MouseMove = 5,
		MouseDown = 6,
		MouseUp = 7,
		MouseWheel = 8,
		KeyDown = 9,
		KeyUp = 10,
		Char = 11,
		MouseEnter = 12,
		MouseLeave = 13,
		State = 14
	}

	[Flags]
	public enum WindowModifiers {
		None = 0,
		Shift = 1,
		Ctrl = 2,
		Alt = 4,
		Meta = 8
	}

	public enum WindowCursor {
		Arrow = 0,
		IBeam = 1,
		Hand = 2,
		ResizeHorizontal = 3,
		ResizeVertical = 4,
		Hidden = 5
	}

	/// <summary>Blittable mirror of the native event struct (nox_panel.h). Keep the field order identical.</summary>
	[StructLayout(LayoutKind.Sequential)]
	public struct WindowEvent {
		public WindowEventType type;
		public int window;
		public int x, y;
		public float fx, fy;
		public int key;      // UnityEngine.KeyCode
		public int button;   // mouse button, or 1 for key auto-repeat
		public uint mods;    // WindowModifiers
		public uint character;
	}
}
