cmake_minimum_required(VERSION 3.16)
project(gate_reference LANGUAGES CXX)

set(GATE_PROFILE_DIR "${CMAKE_CURRENT_SOURCE_DIR}/../generated" CACHE PATH "Generated policy headers")
add_library(boundary_gate STATIC gate.cpp auth.cpp)
target_compile_features(boundary_gate PUBLIC cxx_std_17)
set_target_properties(boundary_gate PROPERTIES CXX_EXTENSIONS OFF)
target_include_directories(boundary_gate PUBLIC "${CMAKE_CURRENT_SOURCE_DIR}" "${GATE_PROFILE_DIR}")

if(WIN32)
    target_link_libraries(boundary_gate PRIVATE bcrypt)
else()
    find_package(OpenSSL REQUIRED COMPONENTS Crypto)
    target_link_libraries(boundary_gate PRIVATE OpenSSL::Crypto)
endif()

add_executable(gate-filter filter.cpp)
target_link_libraries(gate-filter PRIVATE boundary_gate)
install(TARGETS gate-filter RUNTIME DESTINATION bin)
