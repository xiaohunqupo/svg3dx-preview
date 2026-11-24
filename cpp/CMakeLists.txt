cmake_minimum_required(VERSION 3.16)
project(svg3dx_preview_cpp_examples LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)

add_executable(dump_preview examples/dump_preview.cpp)
target_include_directories(dump_preview PRIVATE include)

if(UNIX AND NOT APPLE)
  target_link_libraries(dump_preview PRIVATE dl)
endif()

install(TARGETS dump_preview RUNTIME DESTINATION bin)
