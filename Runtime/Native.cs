using System;
using System.Runtime.InteropServices;
using Nox.Panels;

namespace Nox.Panels.Runtime {
	internal static class Native {
		public const string LIB = "nox_panel";

		[DllImport(LIB)] public static extern int UW_CreateWindow([MarshalAs(UnmanagedType.LPUTF8Str)] string title, int x, int y, int w, int h, uint flags);
		[DllImport(LIB)] public static extern void UW_Destroy(int window);
		[DllImport(LIB)] public static extern void UW_SetTitle(int window, [MarshalAs(UnmanagedType.LPUTF8Str)] string title);
		[DllImport(LIB)] public static extern void UW_SetSize(int window, int w, int h);
		[DllImport(LIB)] public static extern void UW_SetPosition(int window, int x, int y);
		[DllImport(LIB)] public static extern void UW_SetVisible(int window, int visible);
		[DllImport(LIB)] public static extern void UW_SetCursor(int window, int cursor);
		[DllImport(LIB)] public static extern void UW_SetWindowState(int window, int state);
		[DllImport(LIB)] public static extern void UW_GetSize(int window, out int w, out int h);
		[DllImport(LIB)] public static extern void UW_SetPresentTexture(int window, IntPtr nativeTexture);
		[DllImport(LIB)] public static extern int UW_PollEvents([Out] WindowEvent[] buffer, int capacity);
		[DllImport(LIB)] public static extern int UW_PollLog([Out] byte[] buffer, int capacity);
		[DllImport(LIB)] public static extern IntPtr UW_GetRenderEventFunc();
		[DllImport(LIB)] public static extern int UW_GetBackend();
	}
}
