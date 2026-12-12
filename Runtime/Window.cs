#if UNITY_EDITOR && UW_EDITOR_WINDOW
using WindowProvider = Nox.Panels.EditorWindow;
#else
using WindowProvider = Nox.Panels.NativeWindow;
#endif

namespace Nox.Panels {
	public class Window : WindowProvider, IWindowProvider {
	}
}
