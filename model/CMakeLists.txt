cmake_minimum_required(VERSION 3.16)
project(gate_reference LANGUAGES CXX)

add_executable(gate_reference main.cpp gate.cpp auth.cpp)
target_compile_features(gate_reference PRIVATE cxx_std_17)
set_target_properties(gate_reference PROPERTIES CXX_EXTENSIONS OFF)
target_include_directories(gate_reference PRIVATE "${CMAKE_CURRENT_SOURCE_DIR}/../generated")

if(WIN32)
    target_link_libraries(gate_reference PRIVATE bcrypt)
else()
    find_package(OpenSSL REQUIRED COMPONENTS Crypto)
    target_link_libraries(gate_reference PRIVATE OpenSSL::Crypto)
endif()
