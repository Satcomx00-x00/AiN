# CMake toolchain file for the native code built from source on Windows (llama.cpp): the static
# CRT (/MT), as sherpa-onnx's prebuilt libraries. Its CMake policies leave the runtime to this
# setting, overriding the /MT flag cmake-rs passes for LLAMA_STATIC_CRT. Set in .cargo/config.toml.
set(CMAKE_MSVC_RUNTIME_LIBRARY "MultiThreaded$<$<CONFIG:Debug>:Debug>")
# libopus (built by opusic-sys for the conversation feature) picks its runtime with an option of
# its own, off by default: without it, it alone would link the DLL runtime (LNK4098).
set(OPUS_STATIC_RUNTIME ON CACHE BOOL "build with static runtime library.")
