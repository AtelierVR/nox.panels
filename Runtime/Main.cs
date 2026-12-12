using Nox.CCK.Mods.Cores;
using Nox.CCK.Mods.Initializers;
using Nox.CCK.Mods.Libs;

namespace Nox.Panels.Runtime {
	public class Main : IMainModInitializer {
		static ILibAPI _libs;

		public void OnInitializeMain(IMainModCoreAPI api) {
			_libs = api.LibAPI;
			_libs.Load(Native.LIB);
			NativeManager.Initialize();
		}

		public void OnLateUpdateMain()
			=> NativeManager.Frame();

		public void OnPreDisposeMain()
			=> NativeManager.Quitting = true;

		public void OnDisposeMain() {
			NativeManager.CloseAll();
			NativeManager.Release();
			_libs?.Unload(Native.LIB);
			_libs = null;
		}
	}
}
