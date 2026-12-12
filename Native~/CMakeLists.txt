cmake_minimum_required(VERSION 3.16)
project(uwin CXX)
set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_VISIBILITY_PRESET hidden)

set(SRC src/core.cpp src/gfx.cpp src/gfx_vulkan.cpp)
if(WIN32)
  list(APPEND SRC src/platform_win32.cpp src/gfx_d3d11.cpp)
else()
  list(APPEND SRC src/platform_x11.cpp)
endif()

add_library(uwin SHARED ${SRC})
target_include_directories(uwin PRIVATE include src third_party/unity third_party/vulkan)
target_compile_definitions(uwin PRIVATE VK_NO_PROTOTYPES)
if(WIN32)
  target_compile_definitions(uwin PRIVATE VK_USE_PLATFORM_WIN32_KHR UNICODE _UNICODE)
  target_link_libraries(uwin PRIVATE d3d11 dxgi user32)
  if(MINGW)
    target_link_options(uwin PRIVATE -static -static-libgcc -static-libstdc++)
  endif()
  set_target_properties(uwin PROPERTIES PREFIX "")
else()
  find_package(X11 REQUIRED)
  target_compile_definitions(uwin PRIVATE VK_USE_PLATFORM_XLIB_KHR)
  target_include_directories(uwin PRIVATE ${X11_INCLUDE_DIR})
  target_link_libraries(uwin PRIVATE ${X11_LIBRARIES} pthread)
endif()

# Sortie dans ../Plugins (à côté de Native~), sans sous-dossier Debug/Release
get_filename_component(UWIN_OUT "${CMAKE_CURRENT_SOURCE_DIR}/../Plugins" ABSOLUTE)
set_target_properties(uwin PROPERTIES
  RUNTIME_OUTPUT_DIRECTORY "${UWIN_OUT}"
  LIBRARY_OUTPUT_DIRECTORY "${UWIN_OUT}")
foreach(cfg DEBUG RELEASE RELWITHDEBINFO MINSIZEREL)
  set_target_properties(uwin PROPERTIES
    RUNTIME_OUTPUT_DIRECTORY_${cfg} "${UWIN_OUT}"
    LIBRARY_OUTPUT_DIRECTORY_${cfg} "${UWIN_OUT}")
endforeach()
