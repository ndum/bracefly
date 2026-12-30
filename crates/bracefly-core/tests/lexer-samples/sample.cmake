# Tides of a harbor
cmake_minimum_required(VERSION 3.30...4.1)
project(tide VERSION 1.0.1 LANGUAGES CXX)
#[[ A block
comment ]]
set(CMAKE_CXX_STANDARD 23) # behind
option(TIDE_TESTS "Build the tests" ON)
file(GLOB SOURCES CONFIGURE_DEPENDS src/*.cpp)
add_executable(tide ${SOURCES} main.cpp)
target_link_libraries(tide PRIVATE fmt::fmt $<$<CONFIG:Debug>:asan>)
if(NOT MSVC AND "${CMAKE_BUILD_TYPE}" STREQUAL "Debug")
  target_compile_options(tide PRIVATE -Wall "-DNAME=\"${PROJECT_NAME}\"")
elseif(DEFINED ENV{CI})
  message(STATUS "It's ${CMAKE_VERSION} and $ENV{HOME}")
endif()
function(add_tide name)
  foreach(own IN LISTS ARGN)
    install(TARGETS ${own} DESTINATION bin)
  endforeach()
endfunction()
