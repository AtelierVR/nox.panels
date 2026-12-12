using System;
using System.Collections.Generic;
using Nox.Panels;

namespace Nox.Panels.Runtime {
	/// <summary>Registry of every open window, whatever its backend.</summary>
	public static class WindowManager {
		private static readonly Dictionary<Type, IWindowProvider> _open = new();
		private static readonly List<IWindowProvider> _scratch = new();

		public static IReadOnlyCollection<IWindowProvider> All
			=> _open.Values;

		public static int Count
			=> _open.Count;

		public static void Register(IWindowProvider window) {
			if (window == null) return;
			_open[window.GetType()] = window;
			if (window is NativeWindow native)
				NativeManager.Register(native);
		}

		public static void Unregister(IWindowProvider window) {
			if (window == null) return;
			if (_open.TryGetValue(window.GetType(), out var open) && ReferenceEquals(open, window))
				_open.Remove(window.GetType());
			if (window is NativeWindow native)
				NativeManager.Unregister(native);
		}

		public static T Get<T>() where T : class, IWindowProvider
			=> _open.TryGetValue(typeof(T), out var window)
				? window as T
				: null;

		public static void Tick() {
			_scratch.Clear();
			_scratch.AddRange(_open.Values);
			foreach (var window in _scratch)
				window.Tick();
		}

		public static void ShowAll() {
			_scratch.Clear();
			_scratch.AddRange(_open.Values);
			foreach (var window in _scratch)
				window.Show();
		}

		public static void RepaintAll() {
			_scratch.Clear();
			_scratch.AddRange(_open.Values);
			foreach (var window in _scratch)
				window.Repaint();
		}

		public static void CloseAll() {
			_scratch.Clear();
			_scratch.AddRange(_open.Values);
			foreach (var window in _scratch)
				window.Close();
		}
	}
}
