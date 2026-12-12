// nox_panel - cross-platform windows for Unity native rendering.
// Public C API (P/Invoke friendly). All functions are thread-safe unless noted.
#pragma once
#include <stdint.h>

#ifdef __cplusplus
#define UW_EXTERN extern "C"
#else
#define UW_EXTERN
#endif
#ifdef _WIN32
#define UW_API UW_EXTERN __declspec(dllexport)
#else
#define UW_API UW_EXTERN __attribute__((visibility("default")))
#endif

enum UWEventType {
    UW_EVENT_NONE = 0,
    UW_EVENT_CLOSE = 1,       // user asked to close (X button / WM_DELETE_WINDOW). Window is NOT destroyed.
    UW_EVENT_RESIZE = 2,      // x,y = new client size in pixels
    UW_EVENT_MOVE = 3,        // x,y = new screen position of the client area
    UW_EVENT_FOCUS = 4,       // x = 1 gained / 0 lost
    UW_EVENT_MOUSE_MOVE = 5,  // x,y = client position (pixels, origin top-left)
    UW_EVENT_MOUSE_DOWN = 6,  // x,y, button (0 left, 1 right, 2 middle, 3/4 extra)
    UW_EVENT_MOUSE_UP = 7,
    UW_EVENT_MOUSE_WHEEL = 8, // fx = horizontal, fy = vertical (+up) in "notches", x,y position
    UW_EVENT_KEY_DOWN = 9,    // key = UnityEngine.KeyCode value, button = 1 if auto-repeat, mods
    UW_EVENT_KEY_UP = 10,
    UW_EVENT_CHAR = 11,       // character = UTF-32 code point of typed text
    UW_EVENT_MOUSE_ENTER = 12,
    UW_EVENT_MOUSE_LEAVE = 13,
    UW_EVENT_STATE = 14      // x = 0 restored / 1 minimized / 2 maximized
};

enum UWModifiers { UW_MOD_SHIFT = 1, UW_MOD_CTRL = 2, UW_MOD_ALT = 4, UW_MOD_META = 8 };

enum UWFlags {
    UW_FLAG_BORDERLESS = 1,
    UW_FLAG_FIXED_SIZE = 2,
    UW_FLAG_TOPMOST = 4,
    UW_FLAG_HIDDEN = 8
};

enum UWCursor { UW_CURSOR_ARROW = 0, UW_CURSOR_IBEAM, UW_CURSOR_HAND, UW_CURSOR_SIZE_WE, UW_CURSOR_SIZE_NS, UW_CURSOR_HIDDEN };

#pragma pack(push, 4)
typedef struct UWEvent {
    int32_t type;
    int32_t window;
    int32_t x, y;
    float fx, fy;
    int32_t key;
    int32_t button;
    uint32_t mods;
    uint32_t character;
} UWEvent;
#pragma pack(pop)

// x / y == INT32_MIN lets the OS choose the position. Returns window id (>0) or 0 on failure.
UW_API int UW_CreateWindow(const char* titleUtf8, int x, int y, int width, int height, uint32_t flags);
// OS-only destruction (use when no graphics device exists). Normally close through the render event (id<<1|1).
UW_API void UW_Destroy(int window);
UW_API void UW_SetTitle(int window, const char* titleUtf8);
UW_API void UW_SetSize(int window, int clientWidth, int clientHeight);
UW_API void UW_SetPosition(int window, int x, int y);
UW_API void UW_SetVisible(int window, int visible);
UW_API void UW_SetCursor(int window, int cursor);
UW_API void UW_SetWindowState(int window, int state);  // 0 restored, 1 minimized, 2 maximized
UW_API void UW_GetSize(int window, int* w, int* h);
// Texture shown by the present event: Texture.GetNativeTexturePtr().
UW_API void UW_SetPresentTexture(int window, void* nativeTexture);
// Drain queued input/window events. Returns the number written.
UW_API int UW_PollEvents(UWEvent* buffer, int capacity);
// Drain plugin log lines (UTF-8). Returns length written or 0 if empty.
UW_API int UW_PollLog(char* buffer, int capacity);
// UnityRenderingEvent: eventId = (window << 1) | op   (op 0 = present, 1 = destroy GPU resources + window)
UW_API void* UW_GetRenderEventFunc(void);
// 0 none, 1 D3D11, 2 Vulkan (renderer currently used by the plugin)
UW_API int UW_GetBackend(void);
