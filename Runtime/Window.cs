#if UNITY_EDITOR && UW_EDITOR_WINDOW
using WindowProvider = Nox.Panels.Runtime.EditorWindow;
#else
using WindowProvider = Nox.Panels.Runtime.NativeWindow;
#endif
using Nox.Panels;

namespace Nox.Panels.Runtime {
	public class Window : WindowProvider, IWindowProvider {
	}
}
