#include <base/dbg.h>
#include <base/log.h>
#include <base/logger.h>
#include <base/mem.h>
#include <base/str.h>

#include <engine/client/backend/backend_base.h>
#include <engine/client/backend/vulkan/backend_vulkan.h>
#include <engine/client/backend_sdl.h>
#include <engine/client/graphics_threaded.h>
#include <engine/graphics.h>
#include <engine/shared/config.h>
#include <engine/storage.h>

#include <SDL_video.h>

#include <algorithm>
#include <atomic>
#include <cstddef>
#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <memory>
#include <mutex>
#include <string>
#include <vector>

CConfig g_Config;

static_assert(sizeof(CCommandBuffer::SVertex) == 20, "SVertex layout mismatch");
static_assert(sizeof(CCommandBuffer::SVertexTex3DStream) == 24, "SVertexTex3DStream layout mismatch");
static_assert(sizeof(SQuadRenderInfo) == 32, "SQuadRenderInfo layout mismatch");
static_assert(sizeof(IGraphics::SRenderSpriteInfo) == 16, "SRenderSpriteInfo layout mismatch");

extern "C" const uint8_t *renet_vk_lookup_shader(const char *pFilename, size_t *pSize);
extern "C" void renet_vk_log(int32_t Level, const char *pSystem, const char *pMessage);

namespace {

class CRustLogger : public ILogger
{
public:
	void Log(const CLogMessage *pMessage) override
	{
		renet_vk_log((int32_t)pMessage->m_Level, pMessage->m_aSystem, pMessage->Message());
	}
};

void EnsureLogger()
{
	static std::once_flag s_Once;
	std::call_once(s_Once, []() {
		static CRustLogger s_Logger;
		log_set_global_logger(&s_Logger);
	});
}

class CEmbeddedStorage : public IStorage
{
public:
	int NumPaths() const override { return 0; }
	void ListDirectory(int, const char *, FS_LISTDIR_CALLBACK, void *) override {}
	void ListDirectoryInfo(int, const char *, FS_LISTDIR_CALLBACK_FILEINFO, void *) override {}
	IOHANDLE OpenFile(const char *, int, int, char *, int) override { return nullptr; }
	bool FileExists(const char *, int) override { return false; }
	bool FolderExists(const char *, int) override { return false; }
	bool ReadFile(const char *pFilename, int, void **ppBuff, unsigned *pSize) override
	{
		size_t Size = 0;
		const uint8_t *pBytes = renet_vk_lookup_shader(pFilename, &Size);
		if(!pBytes || Size == 0)
			return false;
		void *pCopy = malloc(Size);
		if(!pCopy)
			return false;
		memcpy(pCopy, pBytes, Size);
		*ppBuff = pCopy;
		*pSize = (unsigned)Size;
		return true;
	}
	char *ReadFileStr(const char *, int) override { return nullptr; }
	bool RetrieveTimes(const char *, int, time_t *, time_t *) override { return false; }
	bool CalculateHashes(const char *, int, SHA256_DIGEST *, unsigned *) override { return false; }
	bool FindFile(const char *, const char *, int, char *, int) override { return false; }
	size_t FindFiles(const char *, const char *, int, std::set<std::string> *) override { return 0; }
	bool RemoveFile(const char *, int) override { return false; }
	bool RemoveFolder(const char *, int) override { return false; }
	bool RenameFile(const char *, const char *, int) override { return false; }
	bool CreateFolder(const char *, int) override { return false; }
	void GetCompletePath(int, const char *, char *pBuffer, unsigned BufferSize) override
	{
		if(BufferSize > 0)
			pBuffer[0] = '\0';
	}
	bool RemoveBinaryFile(const char *) override { return false; }
	bool RenameBinaryFile(const char *, const char *) override { return false; }
	const char *GetBinaryPath(const char *, char *pBuffer, unsigned BufferSize) override
	{
		if(BufferSize > 0)
			pBuffer[0] = '\0';
		return pBuffer;
	}
	const char *GetBinaryPathAbsolute(const char *, char *pBuffer, unsigned BufferSize) override
	{
		if(BufferSize > 0)
			pBuffer[0] = '\0';
		return pBuffer;
	}
};

struct CCommandArena
{
	std::vector<std::vector<uint8_t>> m_Chunks;
	size_t m_ChunkIndex = 0;
	size_t m_Offset = 0;

	void Reset()
	{
		m_ChunkIndex = 0;
		m_Offset = 0;
	}

	template<typename T, typename... TArgs>
	T *Alloc(TArgs &&...Args)
	{
		constexpr size_t Align = alignof(T);
		constexpr size_t Size = sizeof(T);
		for(;;)
		{
			if(m_ChunkIndex >= m_Chunks.size())
			{
				m_Chunks.emplace_back(std::max<size_t>(65536, Size + Align));
				m_Offset = 0;
			}
			auto &Chunk = m_Chunks[m_ChunkIndex];
			size_t Aligned = (m_Offset + (Align - 1)) & ~(Align - 1);
			if(Aligned + Size <= Chunk.size())
			{
				m_Offset = Aligned + Size;
				return new(Chunk.data() + Aligned) T(std::forward<TArgs>(Args)...);
			}
			++m_ChunkIndex;
			m_Offset = 0;
		}
	}

	template<typename T>
	T *AllocArray(size_t Count)
	{
		if(Count == 0)
			return nullptr;
		constexpr size_t Align = alignof(T);
		size_t Size = sizeof(T) * Count;
		for(;;)
		{
			if(m_ChunkIndex >= m_Chunks.size())
			{
				m_Chunks.emplace_back(std::max<size_t>(65536, Size + Align));
				m_Offset = 0;
			}
			auto &Chunk = m_Chunks[m_ChunkIndex];
			size_t Aligned = (m_Offset + (Align - 1)) & ~(Align - 1);
			if(Aligned + Size <= Chunk.size())
			{
				m_Offset = Aligned + Size;
				return reinterpret_cast<T *>(Chunk.data() + Aligned);
			}
			++m_ChunkIndex;
			m_Offset = 0;
		}
	}
};

struct VkShimContext
{
	CCommandProcessorFragment_GLBase *m_pFragment = nullptr;
	CEmbeddedStorage m_Storage;
	std::atomic<uint64_t> m_TexMem{0};
	std::atomic<uint64_t> m_BufMem{0};
	std::atomic<uint64_t> m_StreamMem{0};
	std::atomic<uint64_t> m_StagingMem{0};
	TTwGraphicsGpuList m_GpuList;
	TGLBackendReadPresentedImageData m_ReadPresented;
	char m_aVendor[GPU_INFO_STRING_SIZE]{};
	char m_aVersion[GPU_INFO_STRING_SIZE]{};
	char m_aRenderer[GPU_INFO_STRING_SIZE]{};
	std::string m_ErrorString;
	std::vector<uint8_t> m_PresentedData;
	std::vector<uint8_t> m_ScreenshotData;
	CCommandArena m_Arena;
	bool m_PreInitialized = false;
	bool m_Initialized = false;
};

CCommandBuffer::SState MakeState(
	uint32_t BlendMode,
	uint32_t WrapMode,
	int32_t Texture,
	float TlX,
	float TlY,
	float BrX,
	float BrY,
	uint8_t ClipEnable,
	int32_t ClipX,
	int32_t ClipY,
	int32_t ClipW,
	int32_t ClipH)
{
	CCommandBuffer::SState S;
	S.m_BlendMode = BlendMode == 0 ? EBlendMode::NONE : (BlendMode == 1 ? EBlendMode::ALPHA : EBlendMode::ADDITIVE);
	S.m_WrapMode = WrapMode == 0 ? EWrapMode::REPEAT : EWrapMode::CLAMP;
	S.m_Texture = Texture;
	S.m_ScreenTL.x = TlX;
	S.m_ScreenTL.y = TlY;
	S.m_ScreenBR.x = BrX;
	S.m_ScreenBR.y = BrY;
	S.m_ClipEnable = ClipEnable != 0;
	S.m_ClipX = ClipX;
	S.m_ClipY = ClipY;
	S.m_ClipW = ClipW;
	S.m_ClipH = ClipH;
	return S;
}

EPrimitiveType MakePrim(uint32_t PrimType)
{
	if(PrimType == 0)
		return EPrimitiveType::LINES;
	if(PrimType == 1)
		return EPrimitiveType::QUADS;
	return EPrimitiveType::TRIANGLES;
}

void RunSingleCommand(VkShimContext *pCtx, const CCommandBuffer::SCommand *pCmd)
{
	pCtx->m_pFragment->RunCommand(pCmd);
}

} // namespace

struct VkStatePod
{
	uint32_t blend_mode;
	uint32_t wrap_mode;
	int32_t texture;
	float tl_x;
	float tl_y;
	float br_x;
	float br_y;
	uint8_t clip_enable;
	int32_t clip_x;
	int32_t clip_y;
	int32_t clip_w;
	int32_t clip_h;
};

struct VkBufferAttributePod
{
	int32_t data_type_count;
	uint32_t ty;
	uint8_t normalized;
	size_t offset;
	uint32_t func_type;
};

struct VkCapsPod
{
	uint8_t use_triangles_as_quad;
	uint8_t tile_buffering;
	uint8_t quad_buffering;
	uint8_t text_buffering;
	uint8_t quad_container_buffering;
	uint8_t uses_2d_texture_arrays;
	uint8_t texture_arrays_support;
	int32_t context_major;
	int32_t context_minor;
	int32_t context_patch;
};

static CCommandBuffer::SState ToState(const VkStatePod *pS)
{
	return MakeState(
		pS->blend_mode,
		pS->wrap_mode,
		pS->texture,
		pS->tl_x,
		pS->tl_y,
		pS->br_x,
		pS->br_y,
		pS->clip_enable,
		pS->clip_x,
		pS->clip_y,
		pS->clip_w,
		pS->clip_h);
}

extern "C" {

VkShimContext *renet_vk_create()
{
	EnsureLogger();
	auto *pCtx = new VkShimContext();
	pCtx->m_pFragment = CreateVulkanCommandProcessorFragment();
	return pCtx;
}

void renet_vk_destroy(VkShimContext *pCtx)
{
	if(!pCtx)
		return;
	if(pCtx->m_Initialized)
	{
		CCommandProcessorFragment_GLBase::SCommand_Shutdown ShutdownCmd;
		pCtx->m_pFragment->StartCommands(1, 0);
		pCtx->m_pFragment->RunCommand(&ShutdownCmd);
		pCtx->m_pFragment->EndCommands();
		pCtx->m_Initialized = false;
	}
	if(pCtx->m_PreInitialized)
	{
		CCommandProcessorFragment_GLBase::SCommand_PostShutdown PostCmd;
		pCtx->m_pFragment->StartCommands(1, 0);
		pCtx->m_pFragment->RunCommand(&PostCmd);
		pCtx->m_pFragment->EndCommands();
		pCtx->m_PreInitialized = false;
	}
	delete pCtx->m_pFragment;
	delete pCtx;
}

int32_t renet_vk_pre_init(
	VkShimContext *pCtx,
	SDL_Window *pWindow,
	uint32_t Width,
	uint32_t Height,
	const char *pGpuName,
	int32_t DbgGfx,
	int32_t RenderThreads)
{
	str_copy(g_Config.m_GfxGpuName, pGpuName ? pGpuName : "auto", sizeof(g_Config.m_GfxGpuName));
	g_Config.m_DbgGfx = DbgGfx;
	g_Config.m_GfxRenderThreadCount = RenderThreads;
	str_copy(g_Config.m_GfxBackend, "Vulkan", sizeof(g_Config.m_GfxBackend));

	CCommandProcessorFragment_GLBase::SCommand_PreInit Cmd;
	Cmd.m_pWindow = pWindow;
	Cmd.m_Width = Width;
	Cmd.m_Height = Height;
	Cmd.m_pVendorString = pCtx->m_aVendor;
	Cmd.m_pVersionString = pCtx->m_aVersion;
	Cmd.m_pRendererString = pCtx->m_aRenderer;
	Cmd.m_pGpuList = &pCtx->m_GpuList;

	pCtx->m_pFragment->StartCommands(1, 0);
	ERunCommandReturnTypes Res = pCtx->m_pFragment->RunCommand(&Cmd);
	pCtx->m_pFragment->EndCommands();
	pCtx->m_PreInitialized = true;
	return Res == RUN_COMMAND_COMMAND_HANDLED ? 0 : -1;
}

int32_t renet_vk_init(
	VkShimContext *pCtx,
	SDL_Window *pWindow,
	uint32_t Width,
	uint32_t Height,
	int32_t TextureLodBias,
	int32_t FsaaSamples,
	int32_t DbgGfx,
	int32_t Vsync,
	VkCapsPod *pCapsOut,
	int32_t *pInitErrorOut)
{
	g_Config.m_GfxGLTextureLODBIAS = TextureLodBias;
	g_Config.m_GfxFsaaSamples = FsaaSamples;
	g_Config.m_DbgGfx = DbgGfx;
	g_Config.m_GfxVsync = Vsync;

	SBackendCapabilities Caps{};
	int InitError = 0;
	const char *pErrString = nullptr;

	CCommandProcessorFragment_GLBase::SCommand_Init Cmd;
	Cmd.m_pWindow = pWindow;
	Cmd.m_Width = Width;
	Cmd.m_Height = Height;
	Cmd.m_pStorage = &pCtx->m_Storage;
	Cmd.m_pTextureMemoryUsage = &pCtx->m_TexMem;
	Cmd.m_pBufferMemoryUsage = &pCtx->m_BufMem;
	Cmd.m_pStreamMemoryUsage = &pCtx->m_StreamMem;
	Cmd.m_pStagingMemoryUsage = &pCtx->m_StagingMem;
	Cmd.m_pGpuList = &pCtx->m_GpuList;
	Cmd.m_pReadPresentedImageDataFunc = &pCtx->m_ReadPresented;
	Cmd.m_pCapabilities = &Caps;
	Cmd.m_pInitError = &InitError;
	Cmd.m_pErrStringPtr = &pErrString;
	Cmd.m_pVendorString = pCtx->m_aVendor;
	Cmd.m_pVersionString = pCtx->m_aVersion;
	Cmd.m_pRendererString = pCtx->m_aRenderer;
	Cmd.m_RequestedMajor = BACKEND_VULKAN_VERSION_MAJOR;
	Cmd.m_RequestedMinor = BACKEND_VULKAN_VERSION_MINOR;
	Cmd.m_RequestedPatch = 0;
	Cmd.m_RequestedBackend = BACKEND_TYPE_VULKAN;
	Cmd.m_GlewMajor = 0;
	Cmd.m_GlewMinor = 0;
	Cmd.m_GlewPatch = 0;

	pCtx->m_pFragment->StartCommands(1, 0);
	ERunCommandReturnTypes Res = pCtx->m_pFragment->RunCommand(&Cmd);
	pCtx->m_pFragment->EndCommands();

	if(pErrString)
		pCtx->m_ErrorString = pErrString;
	*pInitErrorOut = InitError;

	pCapsOut->use_triangles_as_quad = Caps.m_TrianglesAsQuads ? 1 : 0;
	pCapsOut->tile_buffering = Caps.m_TileBuffering ? 1 : 0;
	pCapsOut->quad_buffering = Caps.m_QuadBuffering ? 1 : 0;
	pCapsOut->text_buffering = Caps.m_TextBuffering ? 1 : 0;
	pCapsOut->quad_container_buffering = Caps.m_QuadContainerBuffering ? 1 : 0;
	pCapsOut->uses_2d_texture_arrays = Caps.m_2DArrayTextures ? 1 : 0;
	pCapsOut->texture_arrays_support = (Caps.m_2DArrayTextures || Caps.m_2DArrayTexturesAsExtension) ? 1 : 0;
	pCapsOut->context_major = Caps.m_ContextMajor;
	pCapsOut->context_minor = Caps.m_ContextMinor;
	pCapsOut->context_patch = Caps.m_ContextPatch;

	if(Res != RUN_COMMAND_COMMAND_HANDLED || InitError != 0)
	{
		return -1;
	}
	pCtx->m_Initialized = true;
	return 0;
}

void renet_vk_shutdown(VkShimContext *pCtx)
{
	if(!pCtx)
		return;
	if(pCtx->m_Initialized)
	{
		CCommandProcessorFragment_GLBase::SCommand_Shutdown Cmd;
		pCtx->m_pFragment->StartCommands(1, 0);
		pCtx->m_pFragment->RunCommand(&Cmd);
		pCtx->m_pFragment->EndCommands();
		pCtx->m_Initialized = false;
	}
	if(pCtx->m_PreInitialized)
	{
		CCommandProcessorFragment_GLBase::SCommand_PostShutdown PostCmd;
		pCtx->m_pFragment->StartCommands(1, 0);
		pCtx->m_pFragment->RunCommand(&PostCmd);
		pCtx->m_pFragment->EndCommands();
		pCtx->m_PreInitialized = false;
	}
}

void renet_vk_start_commands(VkShimContext *pCtx, size_t CommandCount, size_t EstimatedRenderCalls)
{
	pCtx->m_Arena.Reset();
	pCtx->m_pFragment->StartCommands(CommandCount > 0 ? CommandCount : 1, EstimatedRenderCalls);
}

void renet_vk_end_commands(VkShimContext *pCtx)
{
	pCtx->m_pFragment->EndCommands();
}

void renet_vk_cmd_texture_create(
	VkShimContext *pCtx,
	int32_t Slot,
	size_t Width,
	size_t Height,
	int32_t Flags,
	const uint8_t *pData,
	size_t DataLen)
{
	uint8_t *pOwned = (uint8_t *)malloc(DataLen > 0 ? DataLen : 1);
	if(DataLen > 0)
		memcpy(pOwned, pData, DataLen);
	auto *pCmd = pCtx->m_Arena.Alloc<CCommandBuffer::SCommand_Texture_Create>();
	pCmd->m_Slot = Slot;
	pCmd->m_Width = Width;
	pCmd->m_Height = Height;
	pCmd->m_Flags = Flags;
	pCmd->m_pData = pOwned;
	RunSingleCommand(pCtx, pCmd);
}

void renet_vk_cmd_texture_destroy(VkShimContext *pCtx, int32_t Slot)
{
	auto *pCmd = pCtx->m_Arena.Alloc<CCommandBuffer::SCommand_Texture_Destroy>();
	pCmd->m_Slot = Slot;
	RunSingleCommand(pCtx, pCmd);
}

void renet_vk_cmd_text_textures_create(
	VkShimContext *pCtx,
	int32_t Slot,
	int32_t SlotOutline,
	size_t Width,
	size_t Height,
	const uint8_t *pTextData,
	size_t TextLen,
	const uint8_t *pOutlineData,
	size_t OutlineLen)
{
	uint8_t *pOwnedText = (uint8_t *)malloc(TextLen > 0 ? TextLen : 1);
	if(TextLen > 0)
		memcpy(pOwnedText, pTextData, TextLen);
	uint8_t *pOwnedOutline = (uint8_t *)malloc(OutlineLen > 0 ? OutlineLen : 1);
	if(OutlineLen > 0)
		memcpy(pOwnedOutline, pOutlineData, OutlineLen);
	auto *pCmd = pCtx->m_Arena.Alloc<CCommandBuffer::SCommand_TextTextures_Create>();
	pCmd->m_Slot = Slot;
	pCmd->m_SlotOutline = SlotOutline;
	pCmd->m_Width = Width;
	pCmd->m_Height = Height;
	pCmd->m_pTextData = pOwnedText;
	pCmd->m_pTextOutlineData = pOwnedOutline;
	RunSingleCommand(pCtx, pCmd);
}

void renet_vk_cmd_text_textures_destroy(VkShimContext *pCtx, int32_t Slot, int32_t SlotOutline)
{
	auto *pCmd = pCtx->m_Arena.Alloc<CCommandBuffer::SCommand_TextTextures_Destroy>();
	pCmd->m_Slot = Slot;
	pCmd->m_SlotOutline = SlotOutline;
	RunSingleCommand(pCtx, pCmd);
}

void renet_vk_cmd_text_texture_update(
	VkShimContext *pCtx,
	int32_t Slot,
	int32_t X,
	int32_t Y,
	size_t Width,
	size_t Height,
	const uint8_t *pData,
	size_t DataLen)
{
	uint8_t *pOwned = (uint8_t *)malloc(DataLen > 0 ? DataLen : 1);
	if(DataLen > 0)
		memcpy(pOwned, pData, DataLen);
	auto *pCmd = pCtx->m_Arena.Alloc<CCommandBuffer::SCommand_TextTexture_Update>();
	pCmd->m_Slot = Slot;
	pCmd->m_X = X;
	pCmd->m_Y = Y;
	pCmd->m_Width = Width;
	pCmd->m_Height = Height;
	pCmd->m_pData = pOwned;
	RunSingleCommand(pCtx, pCmd);
}

void renet_vk_cmd_clear(VkShimContext *pCtx, float R, float G, float B, float A, uint8_t ForceClear)
{
	auto *pCmd = pCtx->m_Arena.Alloc<CCommandBuffer::SCommand_Clear>();
	pCmd->m_Color = ColorRGBA(R, G, B, A);
	pCmd->m_ForceClear = ForceClear != 0;
	RunSingleCommand(pCtx, pCmd);
}

void renet_vk_cmd_render(
	VkShimContext *pCtx,
	const VkStatePod *pState,
	uint32_t PrimType,
	size_t PrimCount,
	const void *pVertices)
{
	auto *pCmd = pCtx->m_Arena.Alloc<CCommandBuffer::SCommand_Render>();
	pCmd->m_State = ToState(pState);
	pCmd->m_PrimType = MakePrim(PrimType);
	pCmd->m_PrimCount = (unsigned)PrimCount;
	pCmd->m_pVertices = (CCommandBuffer::SVertex *)const_cast<void *>(pVertices);
	RunSingleCommand(pCtx, pCmd);
}

void renet_vk_cmd_render_tex3d(
	VkShimContext *pCtx,
	const VkStatePod *pState,
	uint32_t PrimType,
	size_t PrimCount,
	const void *pVertices)
{
	auto *pCmd = pCtx->m_Arena.Alloc<CCommandBuffer::SCommand_RenderTex3D>();
	pCmd->m_State = ToState(pState);
	pCmd->m_PrimType = MakePrim(PrimType);
	pCmd->m_PrimCount = (unsigned)PrimCount;
	pCmd->m_pVertices = (CCommandBuffer::SVertexTex3DStream *)const_cast<void *>(pVertices);
	RunSingleCommand(pCtx, pCmd);
}

void renet_vk_cmd_create_buffer_object(
	VkShimContext *pCtx,
	int32_t BufferIndex,
	const void *pUploadData,
	size_t DataSize,
	int32_t Flags)
{
	auto *pCmd = pCtx->m_Arena.Alloc<CCommandBuffer::SCommand_CreateBufferObject>();
	pCmd->m_BufferIndex = BufferIndex;
	pCmd->m_DeletePointer = false;
	pCmd->m_pUploadData = const_cast<void *>(pUploadData);
	pCmd->m_DataSize = DataSize;
	pCmd->m_Flags = Flags;
	RunSingleCommand(pCtx, pCmd);
}

void renet_vk_cmd_recreate_buffer_object(
	VkShimContext *pCtx,
	int32_t BufferIndex,
	const void *pUploadData,
	size_t DataSize,
	int32_t Flags)
{
	auto *pCmd = pCtx->m_Arena.Alloc<CCommandBuffer::SCommand_RecreateBufferObject>();
	pCmd->m_BufferIndex = BufferIndex;
	pCmd->m_DeletePointer = false;
	pCmd->m_pUploadData = const_cast<void *>(pUploadData);
	pCmd->m_DataSize = DataSize;
	pCmd->m_Flags = Flags;
	RunSingleCommand(pCtx, pCmd);
}

void renet_vk_cmd_update_buffer_object(
	VkShimContext *pCtx,
	int32_t BufferIndex,
	size_t Offset,
	const void *pUploadData,
	size_t DataSize)
{
	auto *pCmd = pCtx->m_Arena.Alloc<CCommandBuffer::SCommand_UpdateBufferObject>();
	pCmd->m_BufferIndex = BufferIndex;
	pCmd->m_DeletePointer = false;
	pCmd->m_pOffset = (void *)(uintptr_t)Offset;
	pCmd->m_pUploadData = const_cast<void *>(pUploadData);
	pCmd->m_DataSize = DataSize;
	RunSingleCommand(pCtx, pCmd);
}

void renet_vk_cmd_copy_buffer_object(
	VkShimContext *pCtx,
	int32_t WriteBufferIndex,
	int32_t ReadBufferIndex,
	size_t ReadOffset,
	size_t WriteOffset,
	size_t CopySize)
{
	auto *pCmd = pCtx->m_Arena.Alloc<CCommandBuffer::SCommand_CopyBufferObject>();
	pCmd->m_WriteBufferIndex = WriteBufferIndex;
	pCmd->m_ReadBufferIndex = ReadBufferIndex;
	pCmd->m_ReadOffset = ReadOffset;
	pCmd->m_WriteOffset = WriteOffset;
	pCmd->m_CopySize = CopySize;
	RunSingleCommand(pCtx, pCmd);
}

void renet_vk_cmd_delete_buffer_object(VkShimContext *pCtx, int32_t BufferIndex)
{
	auto *pCmd = pCtx->m_Arena.Alloc<CCommandBuffer::SCommand_DeleteBufferObject>();
	pCmd->m_BufferIndex = BufferIndex;
	RunSingleCommand(pCtx, pCmd);
}

void renet_vk_cmd_create_buffer_container(
	VkShimContext *pCtx,
	int32_t BufferContainerIndex,
	int32_t Stride,
	int32_t VertBufferBindingIndex,
	const VkBufferAttributePod *pAttrs,
	size_t AttrCount)
{
	auto *pCppAttrs = pCtx->m_Arena.AllocArray<SBufferContainerInfo::SAttribute>(AttrCount);
	for(size_t i = 0; i < AttrCount; ++i)
	{
		pCppAttrs[i].m_DataTypeCount = pAttrs[i].data_type_count;
		pCppAttrs[i].m_Type = pAttrs[i].ty;
		pCppAttrs[i].m_Normalized = pAttrs[i].normalized != 0;
		pCppAttrs[i].m_pOffset = (void *)(uintptr_t)pAttrs[i].offset;
		pCppAttrs[i].m_FuncType = pAttrs[i].func_type;
	}
	auto *pCmd = pCtx->m_Arena.Alloc<CCommandBuffer::SCommand_CreateBufferContainer>();
	pCmd->m_BufferContainerIndex = BufferContainerIndex;
	pCmd->m_Stride = Stride;
	pCmd->m_VertBufferBindingIndex = VertBufferBindingIndex;
	pCmd->m_AttrCount = AttrCount;
	pCmd->m_pAttributes = pCppAttrs;
	RunSingleCommand(pCtx, pCmd);
}

void renet_vk_cmd_update_buffer_container(
	VkShimContext *pCtx,
	int32_t BufferContainerIndex,
	int32_t Stride,
	int32_t VertBufferBindingIndex,
	const VkBufferAttributePod *pAttrs,
	size_t AttrCount)
{
	auto *pCppAttrs = pCtx->m_Arena.AllocArray<SBufferContainerInfo::SAttribute>(AttrCount);
	for(size_t i = 0; i < AttrCount; ++i)
	{
		pCppAttrs[i].m_DataTypeCount = pAttrs[i].data_type_count;
		pCppAttrs[i].m_Type = pAttrs[i].ty;
		pCppAttrs[i].m_Normalized = pAttrs[i].normalized != 0;
		pCppAttrs[i].m_pOffset = (void *)(uintptr_t)pAttrs[i].offset;
		pCppAttrs[i].m_FuncType = pAttrs[i].func_type;
	}
	auto *pCmd = pCtx->m_Arena.Alloc<CCommandBuffer::SCommand_UpdateBufferContainer>();
	pCmd->m_BufferContainerIndex = BufferContainerIndex;
	pCmd->m_Stride = Stride;
	pCmd->m_VertBufferBindingIndex = VertBufferBindingIndex;
	pCmd->m_AttrCount = AttrCount;
	pCmd->m_pAttributes = pCppAttrs;
	RunSingleCommand(pCtx, pCmd);
}

void renet_vk_cmd_delete_buffer_container(
	VkShimContext *pCtx,
	int32_t BufferContainerIndex,
	uint8_t DestroyAllBo)
{
	auto *pCmd = pCtx->m_Arena.Alloc<CCommandBuffer::SCommand_DeleteBufferContainer>();
	pCmd->m_BufferContainerIndex = BufferContainerIndex;
	pCmd->m_DestroyAllBO = DestroyAllBo != 0;
	RunSingleCommand(pCtx, pCmd);
}

void renet_vk_cmd_indices_required_num_notify(VkShimContext *pCtx, uint32_t RequiredIndicesNum)
{
	auto *pCmd = pCtx->m_Arena.Alloc<CCommandBuffer::SCommand_IndicesRequiredNumNotify>();
	pCmd->m_RequiredIndicesNum = RequiredIndicesNum;
	RunSingleCommand(pCtx, pCmd);
}

void renet_vk_cmd_render_tile_layer(
	VkShimContext *pCtx,
	const VkStatePod *pState,
	float R,
	float G,
	float B,
	float A,
	const size_t *pIndicesOffsets,
	const uint32_t *pDrawCount,
	size_t CountLen,
	int32_t IndicesDrawNum,
	int32_t BufferContainerIndex)
{
	auto *pOffsets = pCtx->m_Arena.AllocArray<char *>(CountLen + 1);
	auto *pCounts = pCtx->m_Arena.AllocArray<unsigned>(CountLen + 1);
	for(size_t i = 0; i < CountLen; ++i)
	{
		pOffsets[i] = (char *)(uintptr_t)pIndicesOffsets[i];
		pCounts[i] = pDrawCount[i];
	}
	pOffsets[CountLen] = nullptr;
	pCounts[CountLen] = 0;

	auto *pCmd = pCtx->m_Arena.Alloc<CCommandBuffer::SCommand_RenderTileLayer>();
	pCmd->m_State = ToState(pState);
	pCmd->m_Color = ColorRGBA(R, G, B, A);
	pCmd->m_pIndicesOffsets = pOffsets;
	pCmd->m_pDrawCount = pCounts;
	pCmd->m_IndicesDrawNum = IndicesDrawNum;
	pCmd->m_BufferContainerIndex = BufferContainerIndex;
	RunSingleCommand(pCtx, pCmd);
}

void renet_vk_cmd_render_border_tile(
	VkShimContext *pCtx,
	const VkStatePod *pState,
	float R,
	float G,
	float B,
	float A,
	size_t IndicesOffset,
	uint32_t DrawNum,
	int32_t BufferContainerIndex,
	float OffsetX,
	float OffsetY,
	float ScaleX,
	float ScaleY)
{
	auto *pCmd = pCtx->m_Arena.Alloc<CCommandBuffer::SCommand_RenderBorderTile>();
	pCmd->m_State = ToState(pState);
	pCmd->m_Color = ColorRGBA(R, G, B, A);
	pCmd->m_pIndicesOffset = (char *)(uintptr_t)IndicesOffset;
	pCmd->m_DrawNum = DrawNum;
	pCmd->m_BufferContainerIndex = BufferContainerIndex;
	pCmd->m_Offset = vec2(OffsetX, OffsetY);
	pCmd->m_Scale = vec2(ScaleX, ScaleY);
	RunSingleCommand(pCtx, pCmd);
}

void renet_vk_cmd_render_quad_layer(
	VkShimContext *pCtx,
	uint8_t Grouped,
	const VkStatePod *pState,
	int32_t BufferContainerIndex,
	const void *pQuadInfo,
	size_t QuadNum,
	int32_t QuadOffset)
{
	auto *pCmd = pCtx->m_Arena.Alloc<CCommandBuffer::SCommand_RenderQuadLayer>(Grouped != 0);
	pCmd->m_State = ToState(pState);
	pCmd->m_BufferContainerIndex = BufferContainerIndex;
	pCmd->m_pQuadInfo = (SQuadRenderInfo *)const_cast<void *>(pQuadInfo);
	pCmd->m_QuadNum = QuadNum;
	pCmd->m_QuadOffset = QuadOffset;
	RunSingleCommand(pCtx, pCmd);
}

void renet_vk_cmd_render_text(
	VkShimContext *pCtx,
	const VkStatePod *pState,
	int32_t BufferContainerIndex,
	int32_t TextureSize,
	int32_t TextTextureIndex,
	int32_t TextOutlineTextureIndex,
	int32_t DrawNum,
	float TextR,
	float TextG,
	float TextB,
	float TextA,
	float OutlineR,
	float OutlineG,
	float OutlineB,
	float OutlineA)
{
	auto *pCmd = pCtx->m_Arena.Alloc<CCommandBuffer::SCommand_RenderText>();
	pCmd->m_State = ToState(pState);
	pCmd->m_BufferContainerIndex = BufferContainerIndex;
	pCmd->m_TextureSize = TextureSize;
	pCmd->m_TextTextureIndex = TextTextureIndex;
	pCmd->m_TextOutlineTextureIndex = TextOutlineTextureIndex;
	pCmd->m_DrawNum = DrawNum;
	pCmd->m_TextColor = ColorRGBA(TextR, TextG, TextB, TextA);
	pCmd->m_TextOutlineColor = ColorRGBA(OutlineR, OutlineG, OutlineB, OutlineA);
	RunSingleCommand(pCtx, pCmd);
}

void renet_vk_cmd_render_quad_container(
	VkShimContext *pCtx,
	const VkStatePod *pState,
	int32_t BufferContainerIndex,
	uint32_t DrawNum,
	size_t Offset)
{
	auto *pCmd = pCtx->m_Arena.Alloc<CCommandBuffer::SCommand_RenderQuadContainer>();
	pCmd->m_State = ToState(pState);
	pCmd->m_BufferContainerIndex = BufferContainerIndex;
	pCmd->m_DrawNum = DrawNum;
	pCmd->m_pOffset = (void *)(uintptr_t)Offset;
	RunSingleCommand(pCtx, pCmd);
}

void renet_vk_cmd_render_quad_container_ex(
	VkShimContext *pCtx,
	const VkStatePod *pState,
	int32_t BufferContainerIndex,
	float Rotation,
	float CenterX,
	float CenterY,
	float R,
	float G,
	float B,
	float A,
	uint32_t DrawNum,
	size_t Offset)
{
	auto *pCmd = pCtx->m_Arena.Alloc<CCommandBuffer::SCommand_RenderQuadContainerEx>();
	pCmd->m_State = ToState(pState);
	pCmd->m_BufferContainerIndex = BufferContainerIndex;
	pCmd->m_Rotation = Rotation;
	pCmd->m_Center = vec2(CenterX, CenterY);
	pCmd->m_VertexColor = ColorRGBA(R, G, B, A);
	pCmd->m_DrawNum = DrawNum;
	pCmd->m_pOffset = (void *)(uintptr_t)Offset;
	RunSingleCommand(pCtx, pCmd);
}

void renet_vk_cmd_render_quad_container_as_sprite_multiple(
	VkShimContext *pCtx,
	const VkStatePod *pState,
	int32_t BufferContainerIndex,
	const void *pRenderInfo,
	float CenterX,
	float CenterY,
	float R,
	float G,
	float B,
	float A,
	uint32_t DrawNum,
	uint32_t DrawCount,
	size_t Offset)
{
	auto *pCmd = pCtx->m_Arena.Alloc<CCommandBuffer::SCommand_RenderQuadContainerAsSpriteMultiple>();
	pCmd->m_State = ToState(pState);
	pCmd->m_BufferContainerIndex = BufferContainerIndex;
	pCmd->m_pRenderInfo = (IGraphics::SRenderSpriteInfo *)const_cast<void *>(pRenderInfo);
	pCmd->m_Center = vec2(CenterX, CenterY);
	pCmd->m_VertexColor = ColorRGBA(R, G, B, A);
	pCmd->m_DrawNum = DrawNum;
	pCmd->m_DrawCount = DrawCount;
	pCmd->m_pOffset = (void *)(uintptr_t)Offset;
	RunSingleCommand(pCtx, pCmd);
}

void renet_vk_cmd_swap(VkShimContext *pCtx)
{
	auto *pCmd = pCtx->m_Arena.Alloc<CCommandBuffer::SCommand_Swap>();
	RunSingleCommand(pCtx, pCmd);
}

void renet_vk_set_motion_blur(uint8_t Enabled, int32_t Strength)
{
	VulkanSetMotionBlur(Enabled != 0, Strength);
}

void renet_vk_set_color_lut(uint8_t Enabled, uint64_t Version, const uint8_t *pData, size_t Len)
{
	VulkanSetColorLut(Enabled != 0, Version, pData, Len);
}

void renet_vk_set_shockwaves(float Aspect, const float (*pWaves)[4], size_t Count)
{
	VulkanSetShockwaves(Aspect, pWaves, Count);
}

void renet_vk_cmd_multisampling(
	VkShimContext *pCtx,
	uint32_t RequestedCount,
	uint32_t *pRetCount,
	uint8_t *pRetOk)
{
	uint32_t Count = 0;
	bool Ok = false;
	auto *pCmd = pCtx->m_Arena.Alloc<CCommandBuffer::SCommand_MultiSampling>();
	pCmd->m_RequestedMultiSamplingCount = RequestedCount;
	pCmd->m_pRetMultiSamplingCount = &Count;
	pCmd->m_pRetOk = &Ok;
	RunSingleCommand(pCtx, pCmd);
	*pRetCount = Count;
	*pRetOk = Ok ? 1 : 0;
}

void renet_vk_cmd_vsync(VkShimContext *pCtx, int32_t Vsync, uint8_t *pRetOk)
{
	g_Config.m_GfxVsync = Vsync;
	bool Ok = false;
	auto *pCmd = pCtx->m_Arena.Alloc<CCommandBuffer::SCommand_VSync>();
	pCmd->m_VSync = Vsync;
	pCmd->m_pRetOk = &Ok;
	RunSingleCommand(pCtx, pCmd);
	*pRetOk = Ok ? 1 : 0;
}

void renet_vk_cmd_read_pixel(
	VkShimContext *pCtx,
	int32_t X,
	int32_t Y,
	float *pR,
	float *pG,
	float *pB,
	float *pA,
	uint8_t *pSwapped)
{
	ColorRGBA Color(0, 0, 0, 0);
	bool Swapped = false;
	auto *pCmd = pCtx->m_Arena.Alloc<CCommandBuffer::SCommand_TrySwapAndReadPixel>();
	pCmd->m_Position = ivec2(X, Y);
	pCmd->m_pColor = &Color;
	pCmd->m_pSwapped = &Swapped;
	RunSingleCommand(pCtx, pCmd);
	*pR = Color.r;
	*pG = Color.g;
	*pB = Color.b;
	*pA = Color.a;
	*pSwapped = Swapped ? 1 : 0;
}

uint8_t renet_vk_cmd_screenshot(
	VkShimContext *pCtx,
	size_t *pWidth,
	size_t *pHeight,
	int32_t *pFormat,
	const uint8_t **ppData,
	size_t *pDataLen,
	uint8_t *pSwapped)
{
	CImageInfo Image;
	bool Swapped = false;
	auto *pCmd = pCtx->m_Arena.Alloc<CCommandBuffer::SCommand_TrySwapAndScreenshot>();
	pCmd->m_pImage = &Image;
	pCmd->m_pSwapped = &Swapped;
	RunSingleCommand(pCtx, pCmd);
	*pSwapped = Swapped ? 1 : 0;
	if(Image.m_pData && Image.m_Format != CImageInfo::FORMAT_UNDEFINED)
	{
		size_t Size = Image.DataSize();
		pCtx->m_ScreenshotData.assign(Image.m_pData, Image.m_pData + Size);
		*pWidth = Image.m_Width;
		*pHeight = Image.m_Height;
		*pFormat = (int32_t)Image.m_Format;
		*ppData = pCtx->m_ScreenshotData.data();
		*pDataLen = Size;
		Image.Free();
		return 1;
	}
	Image.Free();
	*pWidth = 0;
	*pHeight = 0;
	*pFormat = 0;
	*ppData = nullptr;
	*pDataLen = 0;
	return 0;
}

void renet_vk_cmd_update_viewport(
	VkShimContext *pCtx,
	int32_t X,
	int32_t Y,
	int32_t Width,
	int32_t Height,
	int32_t DrawableWidth,
	int32_t DrawableHeight,
	uint8_t ByResize)
{
	auto *pCmd = pCtx->m_Arena.Alloc<CCommandBuffer::SCommand_Update_Viewport>();
	pCmd->m_X = X;
	pCmd->m_Y = Y;
	pCmd->m_Width = Width;
	pCmd->m_Height = Height;
	pCmd->m_DrawableWidth = DrawableWidth;
	pCmd->m_DrawableHeight = DrawableHeight;
	pCmd->m_ByResize = ByResize != 0;
	RunSingleCommand(pCtx, pCmd);
}

void renet_vk_cmd_window_create_ntf(VkShimContext *pCtx, uint32_t WindowId)
{
	auto *pCmd = pCtx->m_Arena.Alloc<CCommandBuffer::SCommand_WindowCreateNtf>();
	pCmd->m_WindowId = WindowId;
	RunSingleCommand(pCtx, pCmd);
}

void renet_vk_cmd_window_destroy_ntf(VkShimContext *pCtx, uint32_t WindowId)
{
	auto *pCmd = pCtx->m_Arena.Alloc<CCommandBuffer::SCommand_WindowDestroyNtf>();
	pCmd->m_WindowId = WindowId;
	RunSingleCommand(pCtx, pCmd);
}

uint8_t renet_vk_presented_image(
	VkShimContext *pCtx,
	uint32_t *pWidth,
	uint32_t *pHeight,
	int32_t *pFormat,
	const uint8_t **ppData,
	size_t *pDataLen)
{
	if(!pCtx || !pCtx->m_ReadPresented)
		return 0;
	uint32_t W = 0, H = 0;
	CImageInfo::EImageFormat Format = CImageInfo::FORMAT_UNDEFINED;
	pCtx->m_PresentedData.clear();
	if(!pCtx->m_ReadPresented(W, H, Format, pCtx->m_PresentedData))
		return 0;
	*pWidth = W;
	*pHeight = H;
	*pFormat = (int32_t)Format;
	*ppData = pCtx->m_PresentedData.data();
	*pDataLen = pCtx->m_PresentedData.size();
	return 1;
}

void renet_vk_memory_usage(
	const VkShimContext *pCtx,
	uint64_t *pTex,
	uint64_t *pBuf,
	uint64_t *pStream,
	uint64_t *pStaging)
{
	*pTex = pCtx->m_TexMem.load(std::memory_order_relaxed);
	*pBuf = pCtx->m_BufMem.load(std::memory_order_relaxed);
	*pStream = pCtx->m_StreamMem.load(std::memory_order_relaxed);
	*pStaging = pCtx->m_StagingMem.load(std::memory_order_relaxed);
}

void renet_vk_strings(
	const VkShimContext *pCtx,
	const char **ppVendor,
	const char **ppVersion,
	const char **ppRenderer,
	const char **ppError)
{
	*ppVendor = pCtx->m_aVendor;
	*ppVersion = pCtx->m_aVersion;
	*ppRenderer = pCtx->m_aRenderer;
	*ppError = pCtx->m_ErrorString.empty() ? nullptr : pCtx->m_ErrorString.c_str();
}

const char *renet_vk_fatal_error(const VkShimContext *pCtx)
{
	const auto &Err = pCtx->m_pFragment->GetError();
	if(Err.m_vErrors.empty())
		return nullptr;
	return Err.m_vErrors.front().m_Err.c_str();
}

size_t renet_vk_warnings_count(const VkShimContext *pCtx)
{
	return pCtx->m_pFragment->GetWarning().m_vWarnings.size();
}

const char *renet_vk_warning_at(const VkShimContext *pCtx, size_t Index)
{
	const auto &W = pCtx->m_pFragment->GetWarning().m_vWarnings;
	return Index < W.size() ? W[Index].c_str() : nullptr;
}

size_t renet_vk_gpus_count(const VkShimContext *pCtx)
{
	return pCtx->m_GpuList.m_vGpus.size();
}

void renet_vk_gpu_at(const VkShimContext *pCtx, size_t Index, const char **ppName, int32_t *pType)
{
	if(Index < pCtx->m_GpuList.m_vGpus.size())
	{
		*ppName = pCtx->m_GpuList.m_vGpus[Index].m_aName;
		*pType = (int32_t)pCtx->m_GpuList.m_vGpus[Index].m_GpuType;
	}
	else
	{
		*ppName = "";
		*pType = 3;
	}
}

void renet_vk_auto_gpu(const VkShimContext *pCtx, const char **ppName, int32_t *pType)
{
	*ppName = pCtx->m_GpuList.m_AutoGpu.m_aName;
	*pType = (int32_t)pCtx->m_GpuList.m_AutoGpu.m_GpuType;
}

} // extern "C"
