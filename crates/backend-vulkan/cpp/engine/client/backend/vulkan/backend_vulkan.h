#ifndef ENGINE_CLIENT_BACKEND_VULKAN_BACKEND_VULKAN_H
#define ENGINE_CLIENT_BACKEND_VULKAN_BACKEND_VULKAN_H

#include <cstddef>
#include <cstdint>

class CCommandProcessorFragment_GLBase;

static constexpr int BACKEND_VULKAN_VERSION_MAJOR = 1;
static constexpr int BACKEND_VULKAN_VERSION_MINOR = 1;

CCommandProcessorFragment_GLBase *CreateVulkanCommandProcessorFragment();
void VulkanSetMotionBlur(bool Enabled, int Strength);
void VulkanSetColorLut(bool Enabled, uint64_t Version, const uint8_t *pData, size_t Len);
void VulkanSetShockwaves(float Aspect, const float (*pWaves)[4], size_t Count);

#endif
