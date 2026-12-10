cmake_minimum_required(VERSION 3.21)
project(ho52-qt VERSION 0.1.0 LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_AUTOMOC ON)

find_package(Qt6 REQUIRED COMPONENTS Widgets)

# Build the Rust driver (crates/ho52-ffi) as a static library with cargo.
set(RUST_ROOT ${CMAKE_CURRENT_SOURCE_DIR}/..)
set(RUST_TARGET_DIR ${CMAKE_CURRENT_BINARY_DIR}/cargo)
set(HO52_FFI_LIB ${RUST_TARGET_DIR}/release/libho52_ffi.a)
add_custom_target(ho52_ffi_build
    COMMAND cargo build --release -p ho52-ffi --target-dir ${RUST_TARGET_DIR}
    WORKING_DIRECTORY ${RUST_ROOT}
    BYPRODUCTS ${HO52_FFI_LIB}
    COMMENT "Building Rust driver (ho52-ffi)"
    USES_TERMINAL)
add_library(ho52_ffi STATIC IMPORTED)
set_target_properties(ho52_ffi PROPERTIES IMPORTED_LOCATION ${HO52_FFI_LIB})
add_dependencies(ho52_ffi ho52_ffi_build)

add_executable(ho52-qt
    src/main.cpp
    src/mainwindow.cpp src/mainwindow.h
    src/scopeworker.cpp src/scopeworker.h
    src/waveformview.cpp src/waveformview.h)
target_include_directories(ho52-qt PRIVATE ${RUST_ROOT}/crates/ho52-ffi/include)
target_link_libraries(ho52-qt PRIVATE Qt6::Widgets ho52_ffi ${CMAKE_DL_LIBS} pthread m)

install(TARGETS ho52-qt)
