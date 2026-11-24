// Minimal host: load svg3dx_preview shared library and write a PNG preview.
//
// Usage:
//   dump_preview <file.svg3dx[z]> -o out.png [--dll path] [--quality fast|near]
//                [--size 512] [--model id] [--params '{"R":40}']

#include <cstdint>
#include <cstdlib>
#include <fstream>
#include <iostream>
#include <string>

#include "svg3dx_preview.h"

#ifdef _WIN32
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#else
#include <dlfcn.h>
#endif

using FnFile = Svg3dxPreviewBuffer *(*)(const char *, uint32_t, uint32_t, const char *,
                                        const char *, const char *);
using FnData = const uint8_t *(*)(const Svg3dxPreviewBuffer *);
using FnLen = size_t (*)(const Svg3dxPreviewBuffer *);
using FnFree = void (*)(Svg3dxPreviewBuffer *);
using FnErr = const char *(*)();

struct Api {
#ifdef _WIN32
  HMODULE mod = nullptr;
#else
  void *mod = nullptr;
#endif
  FnFile preview_file = nullptr;
  FnData buffer_data = nullptr;
  FnLen buffer_len = nullptr;
  FnFree buffer_free = nullptr;
  FnErr last_error = nullptr;

  bool load(const std::string &path) {
#ifdef _WIN32
    mod = LoadLibraryA(path.c_str());
    if (!mod) {
      std::cerr << "LoadLibrary failed: " << path << " (err=" << GetLastError() << ")\n";
      return false;
    }
    preview_file = reinterpret_cast<FnFile>(GetProcAddress(mod, "svg3dx_preview_file"));
    buffer_data = reinterpret_cast<FnData>(GetProcAddress(mod, "svg3dx_preview_buffer_data"));
    buffer_len = reinterpret_cast<FnLen>(GetProcAddress(mod, "svg3dx_preview_buffer_len"));
    buffer_free = reinterpret_cast<FnFree>(GetProcAddress(mod, "svg3dx_preview_buffer_free"));
    last_error = reinterpret_cast<FnErr>(GetProcAddress(mod, "svg3dx_preview_last_error"));
#else
    mod = dlopen(path.c_str(), RTLD_NOW);
    if (!mod) {
      std::cerr << "dlopen failed: " << dlerror() << "\n";
      return false;
    }
    preview_file = reinterpret_cast<FnFile>(dlsym(mod, "svg3dx_preview_file"));
    buffer_data = reinterpret_cast<FnData>(dlsym(mod, "svg3dx_preview_buffer_data"));
    buffer_len = reinterpret_cast<FnLen>(dlsym(mod, "svg3dx_preview_buffer_len"));
    buffer_free = reinterpret_cast<FnFree>(dlsym(mod, "svg3dx_preview_buffer_free"));
    last_error = reinterpret_cast<FnErr>(dlsym(mod, "svg3dx_preview_last_error"));
#endif
    if (!preview_file || !buffer_data || !buffer_len || !buffer_free) {
      std::cerr << "missing required exports in " << path << "\n";
      return false;
    }
    return true;
  }

  ~Api() {
    if (!mod) return;
#ifdef _WIN32
    FreeLibrary(mod);
#else
    dlclose(mod);
#endif
  }
};

static std::string default_dll() {
#ifdef _WIN32
  return "svg3dx_preview.dll";
#elif defined(__APPLE__)
  return "libsvg3dx_preview.dylib";
#else
  return "libsvg3dx_preview.so";
#endif
}

int main(int argc, char **argv) {
  std::string input;
  std::string output = "preview.png";
  std::string dll = default_dll();
  std::string quality = "fast";
  std::string params;
  std::string model;
  uint32_t size = 512;

  for (int i = 1; i < argc; ++i) {
    std::string a = argv[i];
    if (a == "-o" && i + 1 < argc) {
      output = argv[++i];
    } else if (a == "--dll" && i + 1 < argc) {
      dll = argv[++i];
    } else if (a == "--quality" && i + 1 < argc) {
      quality = argv[++i];
    } else if (a == "--size" && i + 1 < argc) {
      size = static_cast<uint32_t>(std::atoi(argv[++i]));
    } else if (a == "--params" && i + 1 < argc) {
      params = argv[++i];
    } else if (a == "--model" && i + 1 < argc) {
      model = argv[++i];
    } else if (a == "-h" || a == "--help") {
      std::cout << "Usage: dump_preview <file> -o out.png [--dll path] [--quality fast|near]\n";
      return 0;
    } else if (!a.empty() && a[0] != '-') {
      input = a;
    }
  }

  if (input.empty()) {
    std::cerr << "missing input file\n";
    return 1;
  }

  Api api;
  if (!api.load(dll)) return 1;

  const char *params_c = params.empty() ? nullptr : params.c_str();
  const char *model_c = model.empty() ? nullptr : model.c_str();
  Svg3dxPreviewBuffer *buf =
      api.preview_file(input.c_str(), size, size, quality.c_str(), params_c, model_c);
  if (!buf) {
    const char *err = api.last_error ? api.last_error() : nullptr;
    std::cerr << "preview failed";
    if (err && err[0]) std::cerr << ": " << err;
    std::cerr << "\n";
    return 1;
  }

  const uint8_t *data = api.buffer_data(buf);
  size_t len = api.buffer_len(buf);
  {
    std::ofstream out(output, std::ios::binary);
    out.write(reinterpret_cast<const char *>(data), static_cast<std::streamsize>(len));
  }
  api.buffer_free(buf);
  std::cout << "wrote " << output << " (" << len << " bytes)\n";
  return 0;
}
