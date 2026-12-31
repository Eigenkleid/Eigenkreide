# SPDX-License-Identifier: MPL-2.0
cmake_minimum_required(VERSION 3.16)
project(kreideshim CXX)

set(EIGENKLEID_BUILD_LIBRARY ON CACHE BOOL "")
foreach(O CLI TESTS BENCH)
  set(EIGENKLEID_BUILD_${O} OFF CACHE BOOL "")
endforeach()
# The downloaded PCRE2 is a part of the library, so the package does not need an installed one.
set(EIGENKLEID_USE_SYSTEM_PCRE2 OFF CACHE BOOL "" FORCE)

# MAT-files of version 7.3 need HDF5. The static library becomes a part of the program.
set(HDF5_USE_STATIC_LIBRARIES ON)
find_package(HDF5 COMPONENTS C)
set(PARTS)
if(HDF5_FOUND)
  foreach(PART hdf5 sz aec)
    set(PLACES)
    foreach(D ${HDF5_C_INCLUDE_DIRS})
      list(APPEND PLACES ${D}/../lib ${D}/../lib64)
    endforeach()
    find_library(PART_${PART} NAMES lib${PART}.a HINTS ${PLACES} PATH_SUFFIXES hdf5/serial)
    if(PART_${PART})
      list(APPEND PARTS ${PART_${PART}})
    endif()
  endforeach()
endif()
if(PART_hdf5)
  set(EIGENKLEID_WITH_HDF5 ON CACHE BOOL "" FORCE)
else()
  set(EIGENKLEID_WITH_HDF5 OFF CACHE BOOL "" FORCE)
  set(PARTS)
endif()
list(JOIN PARTS "\n" PARTS)
file(WRITE ${CMAKE_BINARY_DIR}/hdf5.txt "${PARTS}")

add_subdirectory(${EIGENKLEID_DIR} eigenkleid)

# The lists of small blocks replace operator new; as object files, the linker keeps them.
add_library(kreideshim STATIC shim.cpp $<TARGET_OBJECTS:eigenkleid_small_blocks>)
target_compile_features(kreideshim PRIVATE cxx_std_17)
target_compile_options(kreideshim PRIVATE -Wall -Wextra)
target_link_libraries(kreideshim PRIVATE EigenKleid::eigenkleid)
