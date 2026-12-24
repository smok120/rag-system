# CMake generated Testfile for 
# Source directory: /home/dm4593/1RUSTIK/linux/vkbuild/Vulkan-Headers-vulkan-sdk-1.4.370.0/tests
# Build directory: /home/dm4593/1RUSTIK/linux/vkbuild/headers-build/tests
# 
# This file includes the relevant testing commands required for 
# testing this directory and lists subdirectories to be tested as well.
add_test([=[integration.add_subdirectory]=] "/usr/bin/ctest" "--build-and-test" "/home/dm4593/1RUSTIK/linux/vkbuild/Vulkan-Headers-vulkan-sdk-1.4.370.0/tests/integration" "/home/dm4593/1RUSTIK/linux/vkbuild/headers-build/tests/add_subdirectory" "--build-generator" "Unix Makefiles" "--build-options" "-DFIND_PACKAGE_TESTING=OFF")
set_tests_properties([=[integration.add_subdirectory]=] PROPERTIES  _BACKTRACE_TRIPLES "/home/dm4593/1RUSTIK/linux/vkbuild/Vulkan-Headers-vulkan-sdk-1.4.370.0/tests/CMakeLists.txt;10;add_test;/home/dm4593/1RUSTIK/linux/vkbuild/Vulkan-Headers-vulkan-sdk-1.4.370.0/tests/CMakeLists.txt;0;")
add_test([=[integration.install]=] "/usr/bin/cmake" "--install" "/home/dm4593/1RUSTIK/linux/vkbuild/headers-build" "--prefix" "/home/dm4593/1RUSTIK/linux/vkbuild/headers-build/tests/install" "--config" "Release")
set_tests_properties([=[integration.install]=] PROPERTIES  _BACKTRACE_TRIPLES "/home/dm4593/1RUSTIK/linux/vkbuild/Vulkan-Headers-vulkan-sdk-1.4.370.0/tests/CMakeLists.txt;20;add_test;/home/dm4593/1RUSTIK/linux/vkbuild/Vulkan-Headers-vulkan-sdk-1.4.370.0/tests/CMakeLists.txt;0;")
add_test([=[integration.find_package]=] "/usr/bin/ctest" "--build-and-test" "/home/dm4593/1RUSTIK/linux/vkbuild/Vulkan-Headers-vulkan-sdk-1.4.370.0/tests/integration" "/home/dm4593/1RUSTIK/linux/vkbuild/headers-build/tests/find_package" "--build-generator" "Unix Makefiles" "--build-options" "-DFIND_PACKAGE_TESTING=ON" "-DCMAKE_PREFIX_PATH=/home/dm4593/1RUSTIK/linux/vkbuild/headers-build/tests/install")
set_tests_properties([=[integration.find_package]=] PROPERTIES  DEPENDS "integration.install" _BACKTRACE_TRIPLES "/home/dm4593/1RUSTIK/linux/vkbuild/Vulkan-Headers-vulkan-sdk-1.4.370.0/tests/CMakeLists.txt;25;add_test;/home/dm4593/1RUSTIK/linux/vkbuild/Vulkan-Headers-vulkan-sdk-1.4.370.0/tests/CMakeLists.txt;0;")
