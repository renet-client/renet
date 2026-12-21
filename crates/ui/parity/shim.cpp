// Differential-test shim for renet-ui: the original CUi (game/client/ui*.cpp,
// lineinput.cpp, tooltips.cpp) over the original CGraphics_Threaded (with a
// recording backend) and CTextRender, a scripted fake IInput and a fake
// IClient clock. A program of ops (input state changes, events, clock steps,
// frames) drives a fixed mini-layout that uses every widget; every return
// value, layout rect, line input state, hot/active item and the serialized
// command buffers go into a byte log that tests/parity.rs reproduces with
// renet-ui. The recording backend, its serializer, the font storage and the
// op reader are copied from crates/render-parity/cpp/shim.cpp (its lines
// 46-612 at the time of copying).

// system headers first: the UI headers below are included with private and
// protected members opened up, to name a few private ids in the log and to
// set the clock of the fake IClient
#include <algorithm>
#include <array>
#include <atomic>
#include <chrono>
#include <cinttypes>
#include <cmath>
#include <condition_variable>
#include <cstdarg>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <ctime>
#include <deque>
#include <functional>
#include <limits>
#include <list>
#include <map>
#include <memory>
#include <mutex>
#include <new>
#include <optional>
#include <set>
#include <string>
#include <string_view>
#include <thread>
#include <type_traits>
#include <unordered_map>
#include <unordered_set>
#include <utility>
#include <variant>
#include <vector>

#include <base/io.h>
#include <base/mem.h>
#include <base/str.h>
#include <base/time.h>
#include <engine/client/graphics_threaded.h>
#include <engine/gfx/image_manipulation.h>
#include <engine/graphics.h>
#include <engine/kernel.h>
#include <engine/shared/config.h>
#include <engine/storage.h>
#include <engine/textrender.h>

#define private public
#define protected public
#include <engine/client.h>
#include <engine/font_icons.h>
#include <engine/input.h>
#include <engine/keys.h>
#include <game/client/lineinput.h>
#include <game/client/tooltips.h>
#include <game/client/ui.h>
#include <game/client/ui_listbox.h>
#include <game/client/ui_rect.h>
#include <game/client/ui_scrollregion.h>
#undef private
#undef protected

CConfig g_Config;

const char *Localize(const char *pStr, const char *pContext) { return pStr; }

// `IInterface::m_pKernel` is private with `friend class CKernel`.
class CKernel
{
public:
	static void Attach(IInterface *pInterface, IKernel *pKernel) { pInterface->m_pKernel = pKernel; }
};

namespace {

class CNullKernel : public IKernel
{
	void RegisterInterfaceImpl(const char *, IInterface *, bool) override {}
	void ReregisterInterfaceImpl(const char *, IInterface *) override {}
	IInterface *RequestInterfaceImpl(const char *) override { return nullptr; }

public:
	void Shutdown() override {}
};

std::vector<uint8_t> g_Log;

void Put(const void *p, size_t n) { g_Log.insert(g_Log.end(), (const uint8_t *)p, (const uint8_t *)p + n); }
void U32(uint32_t v) { Put(&v, 4); }
void I32(int32_t v) { Put(&v, 4); }
void U64(uint64_t v) { Put(&v, 8); }
void F32(float v) { Put(&v, 4); }
void U8(uint8_t v) { Put(&v, 1); }
void Blob(const void *p, size_t n)
{
	U64(n);
	if(n)
		Put(p, n);
}
void Str(const char *s) { Blob(s, strlen(s)); }

void State(const CCommandBuffer::SState &S)
{
	U32((uint32_t)S.m_BlendMode);
	U32((uint32_t)S.m_WrapMode);
	I32(S.m_Texture);
	F32(S.m_ScreenTL.x);
	F32(S.m_ScreenTL.y);
	F32(S.m_ScreenBR.x);
	F32(S.m_ScreenBR.y);
	U8(S.m_ClipEnable);
	I32(S.m_ClipX);
	I32(S.m_ClipY);
	I32(S.m_ClipW);
	I32(S.m_ClipH);
}
void Color(const ColorRGBA &C)
{
	F32(C.r);
	F32(C.g);
	F32(C.b);
	F32(C.a);
}
void Attrs(size_t Count, const SBufferContainerInfo::SAttribute *pAttrs)
{
	U64(Count);
	for(size_t i = 0; i < Count; i++)
	{
		I32(pAttrs[i].m_DataTypeCount);
		U32(pAttrs[i].m_Type);
		U8(pAttrs[i].m_Normalized);
		U64((uint64_t)(uintptr_t)pAttrs[i].m_pOffset);
		U32(pAttrs[i].m_FuncType);
	}
}

// backend knobs, set by the test
struct SFakeConfig
{
	int m_UseTrianglesAsQuad, m_TileBuffering, m_QuadBuffering, m_TextBuffering, m_QuadContainerBuffering, m_Uses2DTextureArrays, m_TextureArraysSupport;
	int m_CanvasWidth, m_CanvasHeight;
	int m_CutoutLeft, m_CutoutRight;
} g_Fake;

class CRecordingBackend : public IGraphicsBackend
{
public:
	TTwGraphicsGpuList m_Gpus;
	TGLBackendReadPresentedImageData m_ReadFunc;
	int m_ViewportW = 0, m_ViewportH = 0;

	int Init(const char *pName, int *pScreen, int *pWidth, int *pHeight, int *pRefreshRate, int *pFsaaSamples, int Flags, int *pDesktopWidth, int *pDesktopHeight, int *pCurrentWidth, int *pCurrentHeight, class IStorage *pStorage) override
	{
		U32(0xA1000000);
		Str(pName);
		I32(*pScreen);
		I32(*pWidth);
		I32(*pHeight);
		I32(*pRefreshRate);
		I32(*pFsaaSamples);
		I32(Flags);
		*pDesktopWidth = 1920;
		*pDesktopHeight = 1080;
		*pCurrentWidth = g_Fake.m_CanvasWidth;
		*pCurrentHeight = g_Fake.m_CanvasHeight;
		m_ViewportW = g_Fake.m_CanvasWidth;
		m_ViewportH = g_Fake.m_CanvasHeight;
		return 0;
	}
	int Shutdown() override { return 0; }
	uint64_t TextureMemoryUsage() const override { return 0; }
	uint64_t BufferMemoryUsage() const override { return 0; }
	uint64_t StreamedMemoryUsage() const override { return 0; }
	uint64_t StagingMemoryUsage() const override { return 0; }
	const TTwGraphicsGpuList &GetGpus() const override { return m_Gpus; }
	void GetVideoModes(CVideoMode *pModes, int MaxModes, int *pNumModes, float HiDPIScale, int MaxWindowWidth, int MaxWindowHeight, int Screen) override { *pNumModes = 0; }
	void GetCurrentVideoMode(CVideoMode &CurMode, float HiDPIScale, int MaxWindowWidth, int MaxWindowHeight, int Screen) override { CurMode = {m_ViewportW, m_ViewportH, m_ViewportW, m_ViewportH, 60}; }
	int GetNumScreens() const override { return 1; }
	const char *GetScreenName(int Screen) const override { return "fake"; }
	void Minimize() override {}
	void SetWindowParams(int FullscreenMode, bool IsBorderless) override {}
	bool SetWindowScreen(int Index, bool MoveToCenter, ivec2 *pDesktopSize) override { return true; }
	bool UpdateDisplayMode(int Index, ivec2 *pDesktopSize) override { return true; }
	int GetWindowScreen() override { return 0; }
	int WindowActive() override { return 1; }
	int WindowOpen() override { return 1; }
	void SetWindowGrab(bool Grab) override {}
	bool ResizeWindow(int w, int h, int RefreshRate) override { return true; }
	void GetViewportSize(int &w, int &h) override
	{
		w = m_ViewportW;
		h = m_ViewportH;
	}
	void GetDisplayCutoutInsets(int &Left, int &Right) override
	{
		Left = g_Fake.m_CutoutLeft;
		Right = g_Fake.m_CutoutRight;
	}
	void NotifyWindow() override {}
	bool IsScreenKeyboardShown() override { return false; }
	void WindowDestroyNtf(uint32_t WindowId) override {}
	void WindowCreateNtf(uint32_t WindowId) override {}

	void RunBuffer(CCommandBuffer *pBuffer) override;
	void RunBufferSingleThreadedUnsafe(CCommandBuffer *pBuffer) override { RunBuffer(pBuffer); }
	bool IsIdle() const override { return true; }
	void WaitForIdle() override {}
	bool GetDriverVersion(EGraphicsDriverAgeType DriverAgeType, int &Major, int &Minor, int &Patch, const char *&pName, EBackendType BackendType) override { return false; }
	bool UseTrianglesAsQuad() override { return g_Fake.m_UseTrianglesAsQuad; }
	bool HasTileBuffering() override { return g_Fake.m_TileBuffering; }
	bool HasQuadBuffering() override { return g_Fake.m_QuadBuffering; }
	bool HasTextBuffering() override { return g_Fake.m_TextBuffering; }
	bool HasQuadContainerBuffering() override { return g_Fake.m_QuadContainerBuffering; }
	bool Uses2DTextureArrays() override { return g_Fake.m_Uses2DTextureArrays; }
	bool HasTextureArraysSupport() override { return g_Fake.m_TextureArraysSupport; }
	const char *GetVendorString() override { return "vendor"; }
	const char *GetVersionString() override { return "version"; }
	const char *GetRendererString() override { return "renderer"; }
	TGLBackendReadPresentedImageData &GetReadPresentedImageDataFuncUnsafe() override { return m_ReadFunc; }
	const char *GetFatalError() const override { return ""; }
	bool GetWarning(std::vector<std::string> &WarningStrings) override { return false; }
	std::optional<int> ShowMessageBox(const IGraphics::CMessageBox &MessageBox) override { return std::nullopt; }
};

CRecordingBackend *g_pBackend = nullptr;

void CRecordingBackend::RunBuffer(CCommandBuffer *pBuffer)
{
	U32(0xB0000000);
	U64(pBuffer->m_CommandCount);
	U64(pBuffer->m_RenderCallCount);
	U64(pBuffer->m_CmdBuffer.DataUsed());
	U64(pBuffer->m_DataBuffer.DataUsed());
	using C = CCommandBuffer;
	for(const C::SCommand *pCmd = pBuffer->Head(); pCmd; pCmd = pCmd->m_pNext)
	{
		U32(pCmd->m_Cmd);
		switch(pCmd->m_Cmd)
		{
		case C::CMD_SIGNAL: break;
		case C::CMD_TEXTURE_CREATE:
		{
			auto *p = (const C::SCommand_Texture_Create *)pCmd;
			I32(p->m_Slot);
			U64(p->m_Width);
			U64(p->m_Height);
			I32(p->m_Flags);
			Blob(p->m_pData, p->m_Width * p->m_Height * 4);
			free(p->m_pData);
			break;
		}
		case C::CMD_TEXTURE_DESTROY: I32(((const C::SCommand_Texture_Destroy *)pCmd)->m_Slot); break;
		case C::CMD_TEXT_TEXTURES_CREATE:
		{
			auto *p = (const C::SCommand_TextTextures_Create *)pCmd;
			I32(p->m_Slot);
			I32(p->m_SlotOutline);
			U64(p->m_Width);
			U64(p->m_Height);
			Blob(p->m_pTextData, p->m_Width * p->m_Height);
			Blob(p->m_pTextOutlineData, p->m_Width * p->m_Height);
			free(p->m_pTextData);
			free(p->m_pTextOutlineData);
			break;
		}
		case C::CMD_TEXT_TEXTURES_DESTROY:
		{
			auto *p = (const C::SCommand_TextTextures_Destroy *)pCmd;
			I32(p->m_Slot);
			I32(p->m_SlotOutline);
			break;
		}
		case C::CMD_TEXT_TEXTURE_UPDATE:
		{
			auto *p = (const C::SCommand_TextTexture_Update *)pCmd;
			I32(p->m_Slot);
			I32(p->m_X);
			I32(p->m_Y);
			U64(p->m_Width);
			U64(p->m_Height);
			Blob(p->m_pData, p->m_Width * p->m_Height);
			free(p->m_pData);
			break;
		}
		case C::CMD_CLEAR:
		{
			auto *p = (const C::SCommand_Clear *)pCmd;
			Color(p->m_Color);
			U8(p->m_ForceClear);
			break;
		}
		case C::CMD_RENDER:
		{
			auto *p = (const C::SCommand_Render *)pCmd;
			State(p->m_State);
			U32((uint32_t)p->m_PrimType);
			U64(p->m_PrimCount);
			size_t n = p->m_PrimType == EPrimitiveType::LINES ? p->m_PrimCount * 2 : p->m_PrimType == EPrimitiveType::QUADS ? p->m_PrimCount * 4 : p->m_PrimCount * 3;
			Blob(p->m_pVertices, n * sizeof(C::SVertex));
			break;
		}
		case C::CMD_RENDER_TEX3D:
		{
			auto *p = (const C::SCommand_RenderTex3D *)pCmd;
			State(p->m_State);
			U32((uint32_t)p->m_PrimType);
			U64(p->m_PrimCount);
			size_t n = p->m_PrimType == EPrimitiveType::LINES ? p->m_PrimCount * 2 : p->m_PrimType == EPrimitiveType::QUADS ? p->m_PrimCount * 4 : p->m_PrimCount * 3;
			Blob(p->m_pVertices, n * sizeof(C::SVertexTex3DStream));
			break;
		}
		case C::CMD_CREATE_BUFFER_OBJECT:
		case C::CMD_RECREATE_BUFFER_OBJECT:
		{
			auto *p = (const C::SCommand_CreateBufferObject *)pCmd;
			I32(p->m_BufferIndex);
			U64(p->m_DataSize);
			I32(p->m_Flags);
			U8(p->m_pUploadData != nullptr);
			if(p->m_pUploadData)
				Blob(p->m_pUploadData, p->m_DataSize);
			if(p->m_DeletePointer)
				free(p->m_pUploadData);
			break;
		}
		case C::CMD_UPDATE_BUFFER_OBJECT:
		{
			auto *p = (const C::SCommand_UpdateBufferObject *)pCmd;
			I32(p->m_BufferIndex);
			U64((uint64_t)(uintptr_t)p->m_pOffset);
			Blob(p->m_pUploadData, p->m_DataSize);
			if(p->m_DeletePointer)
				free(p->m_pUploadData);
			break;
		}
		case C::CMD_COPY_BUFFER_OBJECT:
		{
			auto *p = (const C::SCommand_CopyBufferObject *)pCmd;
			I32(p->m_WriteBufferIndex);
			I32(p->m_ReadBufferIndex);
			U64(p->m_ReadOffset);
			U64(p->m_WriteOffset);
			U64(p->m_CopySize);
			break;
		}
		case C::CMD_DELETE_BUFFER_OBJECT: I32(((const C::SCommand_DeleteBufferObject *)pCmd)->m_BufferIndex); break;
		case C::CMD_CREATE_BUFFER_CONTAINER:
		case C::CMD_UPDATE_BUFFER_CONTAINER:
		{
			auto *p = (const C::SCommand_CreateBufferContainer *)pCmd;
			I32(p->m_BufferContainerIndex);
			I32(p->m_Stride);
			I32(p->m_VertBufferBindingIndex);
			Attrs(p->m_AttrCount, p->m_pAttributes);
			break;
		}
		case C::CMD_DELETE_BUFFER_CONTAINER:
		{
			auto *p = (const C::SCommand_DeleteBufferContainer *)pCmd;
			I32(p->m_BufferContainerIndex);
			U8(p->m_DestroyAllBO);
			break;
		}
		case C::CMD_INDICES_REQUIRED_NUM_NOTIFY: U32(((const C::SCommand_IndicesRequiredNumNotify *)pCmd)->m_RequiredIndicesNum); break;
		case C::CMD_RENDER_TILE_LAYER:
		{
			auto *p = (const C::SCommand_RenderTileLayer *)pCmd;
			State(p->m_State);
			Color(p->m_Color);
			I32(p->m_IndicesDrawNum);
			I32(p->m_BufferContainerIndex);
			for(int i = 0; i < p->m_IndicesDrawNum; i++)
			{
				U64((uint64_t)(uintptr_t)p->m_pIndicesOffsets[i]);
				U32(p->m_pDrawCount[i]);
			}
			break;
		}
		case C::CMD_RENDER_BORDER_TILE:
		{
			auto *p = (const C::SCommand_RenderBorderTile *)pCmd;
			State(p->m_State);
			Color(p->m_Color);
			U64((uint64_t)(uintptr_t)p->m_pIndicesOffset);
			U32(p->m_DrawNum);
			I32(p->m_BufferContainerIndex);
			F32(p->m_Offset.x);
			F32(p->m_Offset.y);
			F32(p->m_Scale.x);
			F32(p->m_Scale.y);
			break;
		}
		case C::CMD_RENDER_QUAD_LAYER:
		case C::CMD_RENDER_QUAD_LAYER_GROUPED:
		{
			auto *p = (const C::SCommand_RenderQuadLayer *)pCmd;
			State(p->m_State);
			I32(p->m_BufferContainerIndex);
			U64(p->m_QuadNum);
			I32(p->m_QuadOffset);
			Blob(p->m_pQuadInfo, (pCmd->m_Cmd == C::CMD_RENDER_QUAD_LAYER ? p->m_QuadNum : 1) * sizeof(SQuadRenderInfo));
			break;
		}
		case C::CMD_RENDER_TEXT:
		{
			auto *p = (const C::SCommand_RenderText *)pCmd;
			State(p->m_State);
			I32(p->m_BufferContainerIndex);
			I32(p->m_TextureSize);
			I32(p->m_TextTextureIndex);
			I32(p->m_TextOutlineTextureIndex);
			I32(p->m_DrawNum);
			Color(p->m_TextColor);
			Color(p->m_TextOutlineColor);
			break;
		}
		case C::CMD_RENDER_QUAD_CONTAINER:
		{
			auto *p = (const C::SCommand_RenderQuadContainer *)pCmd;
			State(p->m_State);
			I32(p->m_BufferContainerIndex);
			U32(p->m_DrawNum);
			U64((uint64_t)(uintptr_t)p->m_pOffset);
			break;
		}
		case C::CMD_RENDER_QUAD_CONTAINER_EX:
		{
			auto *p = (const C::SCommand_RenderQuadContainerEx *)pCmd;
			State(p->m_State);
			I32(p->m_BufferContainerIndex);
			F32(p->m_Rotation);
			F32(p->m_Center.x);
			F32(p->m_Center.y);
			Color(p->m_VertexColor);
			U32(p->m_DrawNum);
			U64((uint64_t)(uintptr_t)p->m_pOffset);
			break;
		}
		case C::CMD_RENDER_QUAD_CONTAINER_SPRITE_MULTIPLE:
		{
			auto *p = (const C::SCommand_RenderQuadContainerAsSpriteMultiple *)pCmd;
			State(p->m_State);
			I32(p->m_BufferContainerIndex);
			Blob(p->m_pRenderInfo, p->m_DrawCount * sizeof(IGraphics::SRenderSpriteInfo));
			F32(p->m_Center.x);
			F32(p->m_Center.y);
			Color(p->m_VertexColor);
			U32(p->m_DrawNum);
			U32(p->m_DrawCount);
			U64((uint64_t)(uintptr_t)p->m_pOffset);
			break;
		}
		case C::CMD_SWAP: break;
		case C::CMD_MULTISAMPLING:
		{
			auto *p = (const C::SCommand_MultiSampling *)pCmd;
			U32(p->m_RequestedMultiSamplingCount);
			*p->m_pRetMultiSamplingCount = std::min(p->m_RequestedMultiSamplingCount, 8u);
			*p->m_pRetOk = true;
			break;
		}
		case C::CMD_VSYNC:
		{
			auto *p = (const C::SCommand_VSync *)pCmd;
			I32(p->m_VSync);
			*p->m_pRetOk = p->m_VSync == 1;
			break;
		}
		case C::CMD_TRY_SWAP_AND_READ_PIXEL:
		{
			auto *p = (const C::SCommand_TrySwapAndReadPixel *)pCmd;
			I32(p->m_Position.x);
			I32(p->m_Position.y);
			*p->m_pColor = ColorRGBA(p->m_Position.x / 1000.0f, p->m_Position.y / 1000.0f, 0.5f, 1.0f);
			*p->m_pSwapped = true;
			break;
		}
		case C::CMD_TRY_SWAP_AND_SCREENSHOT: break;
		case C::CMD_UPDATE_VIEWPORT:
		{
			auto *p = (const C::SCommand_Update_Viewport *)pCmd;
			I32(p->m_X);
			I32(p->m_Y);
			I32(p->m_Width);
			I32(p->m_Height);
			I32(p->m_DrawableWidth);
			I32(p->m_DrawableHeight);
			U8(p->m_ByResize);
			break;
		}
		case C::CMD_WINDOW_CREATE_NTF: U32(((const C::SCommand_WindowCreateNtf *)pCmd)->m_WindowId); break;
		case C::CMD_WINDOW_DESTROY_NTF: U32(((const C::SCommand_WindowDestroyNtf *)pCmd)->m_WindowId); break;
		default: U32(0xDEADBEEF); break;
		}
	}
}


// ---- text renderer environment ----

int64_t g_ClockNs = 0;
std::string g_FontDir;
std::string g_IndexJson;

// font files are read once per process
const std::vector<uint8_t> *FontFile(const std::string &Path)
{
	static std::map<std::string, std::vector<uint8_t>> s_Cache;
	auto It = s_Cache.find(Path);
	if(It != s_Cache.end())
		return &It->second;
	FILE *f = fopen(Path.c_str(), "rb");
	if(!f)
		return nullptr;
	std::vector<uint8_t> v;
	uint8_t aBuf[65536];
	size_t n;
	while((n = fread(aBuf, 1, sizeof(aBuf), f)) > 0)
		v.insert(v.end(), aBuf, aBuf + n);
	fclose(f);
	return &s_Cache.emplace(Path, std::move(v)).first->second;
}

// IStorage with only ReadFile: "fonts/index.json" is the program's index,
// other "fonts/..." files come from the data directory.
class CFontStorage : public IStorage
{
public:
	int NumPaths() const override { return 1; }
	void ListDirectory(int, const char *, FS_LISTDIR_CALLBACK, void *) override {}
	void ListDirectoryInfo(int, const char *, FS_LISTDIR_CALLBACK_FILEINFO, void *) override {}
	IOHANDLE OpenFile(const char *, int, int, char *, int) override { return nullptr; }
	bool FileExists(const char *, int) override { return false; }
	bool FolderExists(const char *, int) override { return false; }
	bool ReadFile(const char *pFilename, int Type, void **ppResult, unsigned *pResultLen) override
	{
		U32(0xF1000000);
		Str(pFilename);
		I32(Type);
		const std::vector<uint8_t> *pData = nullptr;
		std::vector<uint8_t> Index;
		if(std::string(pFilename) == "fonts/index.json")
		{
			if(g_IndexJson == "<missing>")
				return false;
			Index.assign(g_IndexJson.begin(), g_IndexJson.end());
			pData = &Index;
		}
		else if(strncmp(pFilename, "fonts/", 6) == 0)
			pData = FontFile(g_FontDir + "/" + (pFilename + 6));
		if(!pData)
			return false;
		void *p = malloc(pData->size() + 1);
		if(!pData->empty())
			memcpy(p, pData->data(), pData->size());
		*ppResult = p;
		*pResultLen = pData->size();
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
	void GetCompletePath(int, const char *, char *pBuffer, unsigned BufferSize) override { pBuffer[0] = 0; }
	bool RemoveBinaryFile(const char *) override { return false; }
	bool RenameBinaryFile(const char *, const char *) override { return false; }
	const char *GetBinaryPath(const char *, char *pBuffer, unsigned) override { return pBuffer; }
	const char *GetBinaryPathAbsolute(const char *, char *pBuffer, unsigned) override { return pBuffer; }
};

class CTextKernel : public IKernel
{
	void RegisterInterfaceImpl(const char *, IInterface *, bool) override {}
	void ReregisterInterfaceImpl(const char *, IInterface *) override {}
	IInterface *RequestInterfaceImpl(const char *pName) override
	{
		if(strcmp(pName, "graphics") == 0)
			return static_cast<IInterface *>(m_pGraphics);
		if(strcmp(pName, "storage") == 0)
			return static_cast<IInterface *>(m_pStorage);
		return nullptr;
	}

public:
	IGraphics *m_pGraphics = nullptr;
	IStorage *m_pStorage = nullptr;
	void Shutdown() override {}
};

// ---- op program reader ----
struct SOp
{
	uint32_t m_Op;
	std::vector<int32_t> m_aI;
	std::vector<float> m_aF;
	std::vector<uint8_t> m_aB;
};

std::vector<SOp> Parse(const uint8_t *p, size_t n)
{
	std::vector<SOp> v;
	size_t o = 0;
	auto Rd = [&](void *d, size_t s) { memcpy(d, p + o, s); o += s; };
	while(o < n)
	{
		SOp Op;
		uint32_t ni, nf, nb;
		Rd(&Op.m_Op, 4);
		Rd(&ni, 4);
		Rd(&nf, 4);
		Rd(&nb, 4);
		Op.m_aI.resize(ni);
		Op.m_aF.resize(nf);
		Op.m_aB.resize(nb);
		if(ni)
			Rd(Op.m_aI.data(), ni * 4);
		if(nf)
			Rd(Op.m_aF.data(), nf * 4);
		if(nb)
			Rd(Op.m_aB.data(), nb);
		v.push_back(std::move(Op));
	}
	return v;
}

ColorRGBA Col(const float *f) { return ColorRGBA(f[0], f[1], f[2], f[3]); }



// ---- UI environment ----

int64_t g_TimeGet = 0;

void Bytes(const std::vector<uint8_t> &v) { Blob(v.data(), v.size()); }

// IInput with scripted state; the calls with effects are logged
class CFakeInput : public IInput
{
public:
	bool m_aKeys[KEY_LAST] = {};
	bool m_aPress[KEY_LAST] = {};
	std::vector<CTouchFingerState> m_vTouch;
	std::string m_Clipboard;
	std::string m_Composition;
	int m_CompositionCursor = 0;
	std::vector<std::string> m_vCandidates;
	int m_CandidateSelected = -1;

	void ConsumeEvents(std::function<void(const CEvent &Event)> Consumer) const override {}
	void Clear() override {}
	float GetUpdateTime() const override { return 0.0f; }
	bool ModifierIsPressed() const override { return m_aKeys[KEY_LCTRL] || m_aKeys[KEY_RCTRL] || m_aKeys[KEY_LGUI] || m_aKeys[KEY_RGUI]; }
	bool ShiftIsPressed() const override { return m_aKeys[KEY_LSHIFT] || m_aKeys[KEY_RSHIFT]; }
	bool AltIsPressed() const override { return m_aKeys[KEY_LALT] || m_aKeys[KEY_RALT]; }
	bool KeyIsPressed(int Key) const override { return m_aKeys[Key]; }
	bool KeyPress(int Key) const override { return m_aPress[Key]; }
	int FindKeyByName(const char *pKeyName) const override { return KEY_UNKNOWN; }
	size_t NumJoysticks() const override { return 0; }
	IJoystick *GetJoystick(size_t Index) override { return nullptr; }
	IJoystick *GetActiveJoystick() override { return nullptr; }
	void SetActiveJoystick(size_t Index) override {}
	vec2 NativeMousePos() const override { return vec2(0.0f, 0.0f); }
	bool NativeMousePressed(int Index) const override { return false; }
	void MouseModeRelative() override {}
	void MouseModeAbsolute() override {}
	bool MouseRelative(float *pX, float *pY) override { return false; }
	const std::vector<CTouchFingerState> &TouchFingerStates() const override { return m_vTouch; }
	void ClearTouchDeltas() override {}
	std::string GetClipboardText() override
	{
		U32(0x56000000);
		return m_Clipboard;
	}
	void SetClipboardText(const char *pText) override
	{
		U32(0x53000000);
		Str(pText);
		m_Clipboard = pText;
	}
	void StartTextInput() override { U32(0x51000000); }
	void StopTextInput() override { U32(0x52000000); }
	void EnsureScreenKeyboardShown() override { U32(0x54000000); }
	const char *GetComposition() const override { return m_Composition.c_str(); }
	bool HasComposition() const override { return !m_Composition.empty(); }
	int GetCompositionCursor() const override { return m_CompositionCursor; }
	int GetCompositionLength() const override { return m_Composition.size(); }
	const char *GetCandidate(int Index) const override { return m_vCandidates[Index].c_str(); }
	int GetCandidateCount() const override { return m_vCandidates.size(); }
	int GetCandidateSelectedIndex() const override { return m_CandidateSelected; }
	void SetCompositionWindowPosition(float X, float Y, float H) override
	{
		U32(0x55000000);
		F32(X);
		F32(Y);
		F32(H);
	}
	bool GetDropFile(char *aBuf, int Len) override { return false; }
};

// IClient is only read for GlobalTime() and RenderFrameTime() (non-virtual
// member reads) by the UI: a zeroed block of its size stands in for it.
alignas(alignof(std::max_align_t)) unsigned char g_aClientMem[sizeof(IClient)];
IClient *FakeClient() { return reinterpret_cast<IClient *>(g_aClientMem); }

class CUiKernel : public IKernel
{
	void RegisterInterfaceImpl(const char *, IInterface *, bool) override {}
	void ReregisterInterfaceImpl(const char *, IInterface *) override {}
	IInterface *RequestInterfaceImpl(const char *pName) override
	{
		if(strcmp(pName, "graphics") == 0)
			return static_cast<IInterface *>(m_pGraphics);
		if(strcmp(pName, "textrender") == 0)
			return static_cast<IInterface *>(m_pTextRender);
		if(strcmp(pName, "input") == 0)
			return static_cast<IInterface *>(m_pInput);
		if(strcmp(pName, "client") == 0)
			return reinterpret_cast<IInterface *>(g_aClientMem);
		return nullptr;
	}

public:
	IGraphics *m_pGraphics = nullptr;
	ITextRender *m_pTextRender = nullptr;
	IInput *m_pInput = nullptr;
	void Shutdown() override {}
};

// ---- the mini-layout (mirrored in tests/parity.rs) ----

constexpr int NUM_BTN = 12;
constexpr int NUM_LIST = 30;
constexpr int NUM_REGION = 20;
constexpr int NUM_HREGION = 10;
const char *DROP_STRS[] = {"First", "Second", "Third ä", "Fourth", "Fifth"};

struct SLayout
{
	CUi *m_pUi;
	CFakeInput *m_pInput;
	CButtonContainer m_aBtn[NUM_BTN];
	CUIElement *m_apEl[4];
	CLineInputBuffered<64> m_Input1;
	CLineInputBuffered<32, 8> m_Input2;
	CLineInputBuffered<48> m_Input3;
	char m_aIds[16] = {};
	char m_aListIds[NUM_LIST] = {};
	CButtonContainer m_aRegionBtns[NUM_REGION];
	char m_CustomId = 0;
	int m_Toggle = 0;
	int m_ConfirmCount = 0;
	int m_Opt1 = 30, m_Opt2 = 0, m_Opt3 = 70;
	float m_SV = 0.0f, m_SH = 0.25f, m_SC = 0.5f;
	int64_t m_Val1 = 12, m_Val2 = 0x123456;
	int m_DropSel = 1;
	CUi::SDropDownState m_DropDown;
	CScrollRegion m_DropDownRegion;
	CListBox m_ListBox;
	int m_ListSel = 3;
	CScrollRegion m_Region;
	CScrollRegion m_HRegion;
	bool m_ScrollHere = false;
	CUi::SMessagePopupContext m_Msg;
	CUi::SMessagePopupContext m_Msg2;
	CUi::SConfirmPopupContext m_Confirm;
	CUi::SColorPickerPopupContext m_Picker;
	CUi::SSelectionPopupContext m_Sel;
	CScrollRegion m_SelRegion;
	unsigned m_PickerHsla = 0;
	CCachedText m_SecondsText, m_MillisText;
	int m_Frame = 0;
	char m_aStreamText[64] = {};
	std::vector<const void *> m_vIds;
};

int32_t IdIndex(SLayout &L, const void *p)
{
	if(!p)
		return -2;
	for(size_t i = 0; i < L.m_vIds.size(); i++)
		if(L.m_vIds[i] == p)
			return i;
	return -1;
}
void Id(SLayout &L, const void *p) { I32(IdIndex(L, p)); }
void Rect(const CUIRect &R)
{
	F32(R.x);
	F32(R.y);
	F32(R.w);
	F32(R.h);
}
void Bool(bool b) { U8(b); }
void LineInputState(CLineInput &In)
{
	Str(In.GetString());
	U64(In.GetLength());
	U64(In.GetNumChars());
	U64(In.GetCursorOffset());
	U64(In.GetSelectionStart());
	U64(In.GetSelectionEnd());
	F32(In.GetScrollOffset());
	F32(In.GetScrollOffsetChange());
	F32(In.GetCaretPosition().x);
	F32(In.GetCaretPosition().y);
	Bool(In.IsActive());
	const CLineInput::SMouseSelection *pSel = In.GetMouseSelection();
	Bool(pSel->m_Selecting);
	F32(pSel->m_PressMouse.x);
	F32(pSel->m_ReleaseMouse.x);
}
void EditState(EEditState S) { I32((int)S); }

void RegisterIds(SLayout &L)
{
	CUi &Ui = *L.m_pUi;
	auto Add = [&](const void *p) { L.m_vIds.push_back(p); };
	for(auto &B : L.m_aBtn)
		Add(&B);
	Add(&L.m_Input1);
	Add(L.m_Input1.GetClearButtonId());
	Add(&L.m_Input2);
	Add(L.m_Input2.GetClearButtonId());
	Add(&L.m_Input3);
	Add(L.m_Input3.GetClearButtonId());
	for(auto &I : L.m_aIds)
		Add(&I);
	for(auto &I : L.m_aListIds)
		Add(&I);
	for(auto &B : L.m_aRegionBtns)
		Add(&B);
	Add(&L.m_CustomId);
	Add(&L.m_DropDown.m_SelectionPopupContext);
	Add(&L.m_DropDown.m_ButtonContainer);
	Add(&L.m_DropDownRegion.m_ScrollPos);
	Add(&L.m_ListBox.m_ScrollRegion.m_ScrollPos);
	Add(&L.m_Region.m_ScrollPos);
	Add(&L.m_HRegion.m_ScrollPos);
	Add(&L.m_Msg);
	Add(&L.m_Msg2);
	Add(&L.m_Confirm);
	Add(&L.m_Confirm.m_CancelButton);
	Add(&L.m_Confirm.m_ConfirmButton);
	Add(&L.m_Picker);
	Add(&L.m_Picker.m_HuePickerId);
	Add(&L.m_Picker.m_ColorPickerId);
	for(auto &I : L.m_Picker.m_aValueSelectorIds)
		Add(&I);
	for(auto &B : L.m_Picker.m_aModeButtons)
		Add(&B);
	Add(&L.m_Sel);
	Add(&L.m_SelRegion.m_ScrollPos);
	Add(&Ui.m_ActiveValueSelectorState.m_NumberInput);
	Add(Ui.m_ActiveValueSelectorState.m_NumberInput.GetClearButtonId());
	Add(&Ui.m_BackButtonId);
}

CUi::EPopupMenuFunctionResult CustomPopup(void *pContext, CUIRect View, bool Active)
{
	SLayout &L = *static_cast<SLayout *>(pContext);
	CUi &Ui = *L.m_pUi;
	U32(0x70000000);
	Rect(View);
	Bool(Active);
	CUIRect Label, Close, Nested;
	View.HSplitTop(16.0f, &Label, &View);
	Ui.DoLabel(&Label, "Custom popup", 10.0f, TEXTALIGN_ML);
	View.HSplitTop(16.0f, &Close, &View);
	View.HSplitTop(4.0f, nullptr, &View);
	View.HSplitTop(16.0f, &Nested, &View);
	const int CloseRes = Ui.DoButton_PopupMenu(&L.m_aBtn[10], "Close all", &Close, 10.0f, TEXTALIGN_MC);
	const int NestedRes = Ui.DoButton_PopupMenu(&L.m_aBtn[11], "Nested", &Nested, 10.0f, TEXTALIGN_MC);
	I32(CloseRes);
	I32(NestedRes);
	if(NestedRes)
		Ui.ShowPopupMessage(Nested.x + Nested.w, Nested.y, &L.m_Msg2);
	if(CloseRes)
		return CUi::POPUP_CLOSE_CURRENT_AND_DESCENDANTS;
	return CUi::POPUP_KEEP_OPEN;
}

void RunFrame(SLayout &L, IGraphics *G, ITextRender *T)
{
	CUi &Ui = *L.m_pUi;
	U32(0xF0000000);
	I32(L.m_Frame);

	Ui.Update();
	F32(Ui.MousePos().x);
	F32(Ui.MousePos().y);
	F32(Ui.MouseDelta().x);
	F32(Ui.MouseDelta().y);
	for(int i = 0; i < 3; i++)
	{
		I32(Ui.MouseButton(i));
		I32(Ui.MouseButtonClicked(i));
	}
	Id(L, Ui.HotItem());
	Id(L, Ui.ActiveItem());
	Id(L, Ui.HotScrollRegion());
	Bool(Ui.m_TouchState.m_AnyPressed);
	Bool(Ui.m_TouchState.m_PrimaryPressed);
	Bool(Ui.m_TouchState.m_SecondaryPressed);

	Ui.StartCheck();
	Ui.MapScreen();
	const CUIRect Screen = *Ui.Screen();
	Rect(Screen);
	F32(Ui.PixelSize());
	Ui.DoBackButton();

	CUIRect View, Row, B;
	Screen.Margin(10.0f, &View);

	// ---- row A: buttons ----
	View.HSplitTop(20.0f, &Row, &View);
	View.HSplitTop(5.0f, nullptr, &View);
	auto Next = [&](float W) {
		Row.VSplitLeft(W, &B, &Row);
		Row.VSplitLeft(5.0f, nullptr, &Row);
		Rect(B);
	};

	Next(100.0f);
	{
		const int Res = Ui.DoButton_Menu(*L.m_apEl[0], &L.m_aBtn[0], []() { return "Message"; }, &B);
		I32(Res);
		if(Res)
			Ui.ShowPopupMessage(B.x, B.y + B.h, &L.m_Msg);
	}
	Next(100.0f);
	{
		char aText[32];
		str_format(aText, sizeof(aText), "Confirm %d", L.m_ConfirmCount);
		SMenuButtonProperties Props;
		Props.m_HintRequiresStringCheck = true;
		Props.m_HintCanChangePositionOrSize = true;
		Props.m_Flags = BUTTONFLAG_ALL;
		Props.m_Corners = IGraphics::CORNER_T;
		Props.m_FontFactor = 0.2f;
		Props.m_Color = ColorRGBA(0.2f, 0.6f, 1.0f, 0.5f);
		const int Res = Ui.DoButton_Menu(*L.m_apEl[1], &L.m_aBtn[1], [&]() { return aText; }, &B, Props);
		I32(Res);
		if(Res)
		{
			L.m_ConfirmCount++;
			str_copy(L.m_Confirm.m_aMessage, "Do you really want to confirm this rather long question?");
			L.m_Confirm.YesNoButtons();
			Ui.ShowPopupConfirm(B.x, B.y + B.h, &L.m_Confirm);
		}
	}
	Next(20.0f);
	{
		const int Res = Ui.DoButton_FontIcon(&L.m_aBtn[2], FontIcon::CIRCLE_CHEVRON_DOWN, L.m_Toggle, &B, BUTTONFLAG_ALL);
		I32(Res);
		if(Res)
			L.m_Toggle ^= 1;
	}
	Next(80.0f);
	{
		const int Res = Ui.DoButton_PopupMenu(&L.m_aBtn[3], "Colors", &B, 10.0f, TEXTALIGN_ML, 2.0f, false, true);
		I32(Res);
		if(Res)
		{
			L.m_Picker.m_Alpha = L.m_Toggle;
			L.m_Picker.m_pHslaColor = &L.m_PickerHsla;
			Ui.ShowPopupColorPicker(B.x, B.y + B.h, &L.m_Picker);
		}
	}
	Next(80.0f);
	{
		const int Res = Ui.DoButton_PopupMenu(&L.m_aBtn[4], "Select", &B, 10.0f, TEXTALIGN_MC, 0.0f, true, true);
		I32(Res);
		if(Res)
		{
			L.m_Sel.Reset();
			L.m_Sel.m_pScrollRegion = &L.m_SelRegion;
			str_copy(L.m_Sel.m_aMessage, "Pick one of the entries below");
			for(int i = 0; i < 12; i++)
			{
				char aEntry[32];
				str_format(aEntry, sizeof(aEntry), "Entry %d", i);
				L.m_Sel.m_vEntries.emplace_back(aEntry);
			}
			L.m_Sel.m_Width = 160.0f;
			Ui.ShowPopupSelection(B.x, B.y + B.h, &L.m_Sel);
		}
	}
	Next(20.0f);
	I32(Ui.DoButton_FontIcon(&L.m_aBtn[5], FontIcon::MAGNIFYING_GLASS, 0, &B, BUTTONFLAG_LEFT, IGraphics::CORNER_L, false, ColorRGBA(0.2f, 0.4f, 0.6f, 0.8f)));
	Next(80.0f);
	{
		const int Res = Ui.DoButton_PopupMenu(&L.m_aBtn[6], "Custom", &B, 10.0f, TEXTALIGN_MC);
		I32(Res);
		if(Res)
			Ui.DoPopupMenu((const SPopupMenuId *)&L.m_CustomId, B.x, B.y + B.h, 120.0f, 80.0f, &L, CustomPopup);
	}
	Next(80.0f);
	{
		SMenuButtonProperties Props;
		Props.m_ShowDropDownIcon = true;
		I32(Ui.DoButton_Menu(*L.m_apEl[2], &L.m_aBtn[7], []() { return "Drop"; }, &B, Props));
	}
	Next(60.0f);
	{
		I32(Ui.DoButtonLogic(&L.m_aIds[0], 0, &B, BUTTONFLAG_LEFT));
		B.Draw(ColorRGBA(1.0f, 1.0f, 1.0f, 0.25f * Ui.ButtonColorMul(&L.m_aIds[0])), IGraphics::CORNER_ALL, 4.0f);
		Ui.DoLabel(&B, "Tip", 10.0f, TEXTALIGN_MC);
		Ui.DoToolTip(&L.m_aIds[0], &B, "A tooltip that explains what this button does", 150.0f);
	}
	Next(60.0f);
	{
		// double click logic on a plain button
		const int Res = Ui.DoButtonLogic(&L.m_aIds[1], 0, &B, BUTTONFLAG_LEFT);
		I32(Res);
		if(Res)
			Bool(Ui.DoDoubleClickLogic(&L.m_aIds[1]));
		B.Draw(ColorRGBA(0.0f, 0.0f, 0.0f, 0.3f), IGraphics::CORNER_ALL, 2.0f);
	}

	// ---- row B: edit boxes and drop down ----
	View.HSplitTop(20.0f, &Row, &View);
	View.HSplitTop(5.0f, nullptr, &View);
	Next(200.0f);
	{
		std::vector<STextColorSplit> vSplits = {STextColorSplit(1, 3, ColorRGBA(1.0f, 0.3f, 0.3f, 1.0f))};
		Bool(Ui.DoEditBox(&L.m_Input1, &B, 12.0f, IGraphics::CORNER_ALL, vSplits));
		LineInputState(L.m_Input1);
	}
	Next(150.0f);
	Bool(Ui.DoClearableEditBox(&L.m_Input2, &B, 12.0f));
	LineInputState(L.m_Input2);
	Next(200.0f);
	Bool(Ui.DoEditBox_Search(&L.m_Input3, &B, 12.0f, true));
	LineInputState(L.m_Input3);
	Next(150.0f);
	L.m_DropSel = Ui.DoDropDown(&B, L.m_DropSel, DROP_STRS, 5, L.m_DropDown);
	I32(L.m_DropSel);

	// ---- row C: labels ----
	View.HSplitTop(20.0f, &Row, &View);
	View.HSplitTop(5.0f, nullptr, &View);
	Next(150.0f);
	{
		SLabelProperties Props;
		Props.m_EllipsisAtEnd = true;
		Props.m_pTooltipId = &L.m_aIds[2];
		Bool(Ui.DoLabel(&B, "Ellipsis label that is far too long to fit", 12.0f, TEXTALIGN_MC, Props).m_Truncated);
		Ui.DoButtonLogic(&L.m_aIds[2], 0, &B, BUTTONFLAG_LEFT);
	}
	Next(150.0f);
	{
		SLabelProperties Props;
		Props.m_StopAtEnd = true;
		Props.m_MinimumFontSize = 8.0f;
		Bool(Ui.DoLabel(&B, "Stop at end label that is also too long", 14.0f, TEXTALIGN_MR, Props).m_Truncated);
	}
	Next(150.0f);
	Bool(Ui.DoLabel(&B, "Shrinking label text", 20.0f, TEXTALIGN_BL).m_Truncated);
	Next(150.0f);
	{
		// the tooltip keeps the text pointer until it renders: the buffer must
		// outlive the frame
		char *aText = L.m_aStreamText;
		str_format(aText, sizeof(L.m_aStreamText), "Streamed text number %d", L.m_Frame / 7);
		SLabelProperties Props;
		Props.m_MaxWidth = 60.0f;
		Props.m_EllipsisAtEnd = true;
		Props.m_pTooltipId = &L.m_aIds[3];
		Ui.DoLabelStreamed(*L.m_apEl[3]->Rect(0), &B, aText, 10.0f, TEXTALIGN_MC, Props);
		Bool(L.m_apEl[3]->Rect(0)->m_Cursor.m_Truncated);
		Ui.DoButtonLogic(&L.m_aIds[3], 0, &B, BUTTONFLAG_LEFT);
	}
	Next(150.0f);
	Ui.DoLabelStreamed(*L.m_apEl[3]->Rect(1), &B, "Partial streamed text", 10.0f, TEXTALIGN_TR, {}, 7);

	// ---- row D: multi-line label, scrollbars, value selectors, picker ----
	View.HSplitTop(100.0f, &Row, &View);
	View.HSplitTop(5.0f, nullptr, &View);
	Next(120.0f);
	{
		SLabelProperties Props;
		Props.m_MaxWidth = 120.0f;
		Bool(Ui.DoLabel(&B, "Multi line text that is wrapped across several lines in the box", 10.0f, TEXTALIGN_TL, Props).m_Truncated);
		CUIRect Auto = B;
		Auto.HSplitTop(50.0f, nullptr, &Auto);
		Bool(Ui.DoLabel_AutoLineSize("Auto line", 10.0f, TEXTALIGN_ML, &Auto, 20.0f).m_Truncated);
		Rect(Auto);
	}
	Next(20.0f);
	L.m_SV = Ui.DoScrollbarV(&L.m_aIds[4], &B, L.m_SV);
	F32(L.m_SV);
	Next(300.0f);
	{
		CUIRect Col = B, R;
		Col.HSplitTop(20.0f, &R, &Col);
		L.m_SH = Ui.DoScrollbarH(&L.m_aIds[5], &R, L.m_SH);
		F32(L.m_SH);
		Col.HSplitTop(20.0f, &R, &Col);
		const ColorRGBA Inner(0.2f, 0.8f, 0.3f, 1.0f);
		R.VMargin(10.0f, &R);
		R.HMargin(5.0f, &R);
		L.m_SC = Ui.DoScrollbarH(&L.m_aIds[6], &R, L.m_SC, &Inner);
		F32(L.m_SC);
		Col.HSplitTop(20.0f, &R, &Col);
		Bool(Ui.DoScrollbarOption(&L.m_aIds[7], &L.m_Opt1, &R, "Linear", 0, 100));
		I32(L.m_Opt1);
		Col.HSplitTop(20.0f, &R, &Col);
		Bool(Ui.DoScrollbarOption(&L.m_aIds[8], &L.m_Opt2, &R, "Log", 0, 1000, &CUi::ms_LogarithmicScrollbarScale, CUi::SCROLLBAR_OPTION_INFINITE, "ms"));
		I32(L.m_Opt2);
		Bool(Ui.DoScrollbarOption(&L.m_aIds[9], &L.m_Opt3, &Col, "Delayed", 5, 50, &CUi::ms_LinearScrollbarScale, CUi::SCROLLBAR_OPTION_MULTILINE | CUi::SCROLLBAR_OPTION_DELAYUPDATE | CUi::SCROLLBAR_OPTION_NOCLAMPVALUE));
		I32(L.m_Opt3);
	}
	Next(150.0f);
	{
		CUIRect Col = B, R;
		Col.HSplitTop(20.0f, &R, &Col);
		SValueSelectorProperties Props;
		Props.m_Step = 5;
		Props.m_Scale = 2.0f;
		const SEditResult<int64_t> Res = Ui.DoValueSelectorWithState(&L.m_aIds[10], &R, "Val", L.m_Val1, -10, 1000, Props);
		L.m_Val1 = Res.m_Value;
		EditState(Res.m_State);
		U64(L.m_Val1);
		Col.HSplitTop(20.0f, &R, &Col);
		SValueSelectorProperties HexProps;
		HexProps.m_IsHex = true;
		L.m_Val2 = Ui.DoValueSelector(&L.m_aIds[11], &R, "", L.m_Val2, 0, 0xFFFFFF, HexProps);
		U64(L.m_Val2);
		Col.HSplitTop(40.0f, &R, &Col);
		float X = -1.0f, Y = -1.0f;
		const EEditState Picked = Ui.DoPickerLogic(&L.m_aIds[12], &R, &X, &Y);
		EditState(Picked);
		if(Picked != EEditState::NONE)
		{
			F32(X);
			F32(Y);
		}
		R.Draw4(ColorRGBA(1, 0, 0, 1), ColorRGBA(0, 1, 0, 1), ColorRGBA(0, 0, 1, 1), ColorRGBA(1, 1, 1, 1), IGraphics::CORNER_ALL, 4.0f);
		bool Clicked = false, Abrupted = false;
		I32(Ui.DoDraggableButtonLogic(&L.m_aIds[13], 0, &Col, &Clicked, &Abrupted));
		Bool(Clicked);
		Bool(Abrupted);
		Col.DrawOutline(ColorRGBA(1.0f, 1.0f, 0.0f, 1.0f));
	}

	// ---- row E: list box, scroll regions, misc ----
	View.HSplitTop(210.0f, &Row, &View);
	View.HSplitTop(5.0f, nullptr, &View);
	Next(250.0f);
	{
		L.m_ListBox.DoHeader(&B, "Items", 20.0f, 2.0f);
		L.m_ListBox.DoStart(15.0f, NUM_LIST, 2, 3, L.m_ListSel);
		for(int i = 0; i < NUM_LIST; i++)
		{
			if(i == 9)
			{
				const CListboxItem Sub = L.m_ListBox.DoSubheader();
				Bool(Sub.m_Visible);
				Rect(Sub.m_Rect);
			}
			const CListboxItem Item = L.m_ListBox.DoNextItem(&L.m_aListIds[i], i == L.m_ListSel, 3.0f);
			Bool(Item.m_Visible);
			Bool(Item.m_Selected);
			Rect(Item.m_Rect);
			if(Item.m_Visible)
			{
				char aName[16];
				str_format(aName, sizeof(aName), "Item %d", i);
				Ui.DoLabel(&Item.m_Rect, aName, 10.0f, TEXTALIGN_ML);
			}
		}
		L.m_ListSel = L.m_ListBox.DoEnd();
		I32(L.m_ListSel);
		Bool(L.m_ListBox.WasItemSelected());
		Bool(L.m_ListBox.WasItemActivated());
		Bool(L.m_ListBox.ScrollbarShown());
	}
	Next(200.0f);
	{
		CUIRect Content = B;
		CScrollRegionParams Params;
		Params.m_ScrollUnit = 15.0f;
		Params.m_ClipBgColor = ColorRGBA(0.0f, 0.0f, 0.0f, 0.2f);
		Params.m_ScrollbarBgColor = ColorRGBA(1.0f, 1.0f, 1.0f, 0.1f);
		L.m_Region.Begin(&Content, &Params);
		Rect(Content);
		for(int i = 0; i < NUM_REGION; i++)
		{
			CUIRect Slot;
			Content.HSplitTop(15.0f, &Slot, &Content);
			Content.HSplitTop(2.0f, nullptr, &Content);
			const bool Visible = L.m_Region.AddRect(Slot, i == 12 && L.m_ScrollHere);
			Bool(Visible);
			if(Visible)
			{
				char aName[16];
				str_format(aName, sizeof(aName), "Row %d", i);
				const int Res = Ui.DoButton_PopupMenu(&L.m_aRegionBtns[i], aName, &Slot, 10.0f, TEXTALIGN_ML, 2.0f);
				I32(Res);
				if(Res)
					L.m_ScrollHere = !L.m_ScrollHere;
			}
		}
		if(L.m_Frame % 11 == 5)
			L.m_Region.DoEdgeScrolling();
		L.m_Region.End();
		Bool(L.m_Region.ScrollbarShown());
		Bool(L.m_Region.Animating());
		F32(L.m_Region.m_ScrollPos);
	}
	Next(300.0f);
	{
		CUIRect Col = B, R;
		Col.HSplitTop(40.0f, &R, &Col);
		CUIRect Content = R;
		CScrollRegionParams Params;
		Params.m_ScrollHorizontal = true;
		Params.m_ScrollbarThickness = 10.0f;
		Params.m_ScrollbarNoOuterMargin = true;
		Params.m_ScrollbarMargin = 2.0f;
		Params.m_ForceShowScrollbar = true;
		L.m_HRegion.Begin(&Content, &Params);
		for(int i = 0; i < NUM_HREGION; i++)
		{
			CUIRect Cell;
			Content.VSplitLeft(40.0f, &Cell, &Content);
			Bool(L.m_HRegion.AddRect(Cell));
			Cell.Margin(2.0f, &Cell);
			Cell.Draw(ColorRGBA(0.5f, 0.5f, i / 10.0f, 0.5f), IGraphics::CORNER_ALL, 3.0f);
		}
		L.m_HRegion.End();
		F32(L.m_HRegion.m_ScrollPos);
		Col.HSplitTop(5.0f, nullptr, &Col);
		Col.HSplitTop(12.0f, &R, &Col);
		Ui.RenderProgressBar(R, (L.m_Frame % 20) / 20.0f);
		Col.HSplitTop(5.0f, nullptr, &Col);
		Col.HSplitTop(40.0f, &R, &Col);
		SProgressSpinnerProperties Spinner;
		Ui.RenderProgressSpinner(vec2(R.x + 20.0f, R.y + 20.0f), 15.0f, Spinner);
		Spinner.m_Progress = (L.m_Frame % 9) / 8.0f;
		Spinner.m_Color = ColorRGBA(0.2f, 1.0f, 0.2f, 1.0f);
		Spinner.m_Segments = 24;
		Ui.RenderProgressSpinner(vec2(R.x + 70.0f, R.y + 20.0f), 15.0f, Spinner);
		Col.HSplitTop(5.0f, nullptr, &Col);
		Col.HSplitTop(20.0f, &R, &Col);
		Ui.RenderTime(R, 12.0f, 125 + L.m_Frame, false, 340 + L.m_Frame * 7, L.m_Frame % 2, L.m_SecondsText, L.m_MillisText, ColorRGBA(1.0f, 1.0f, 0.5f, 1.0f));
		Col.HSplitTop(20.0f, &R, &Col);
		Ui.RenderTime(R, 12.0f, 3700, false, 5, false, L.m_SecondsText, L.m_MillisText, ColorRGBA(1.0f, 1.0f, 1.0f, 1.0f));
		Ui.RenderTime(R, 12.0f, 1, true, 5, false, L.m_SecondsText, L.m_MillisText, ColorRGBA(1.0f, 1.0f, 1.0f, 1.0f));
		Col.HSplitTop(20.0f, &R, &Col);
		CUIRect Mid1, Mid2;
		R.VSplitMid(&Mid1, &Mid2, 4.0f);
		Rect(Mid1);
		Rect(Mid2);
		R.HSplitMid(&Mid1, &Mid2, 2.0f);
		Rect(Mid1);
		Rect(Mid2);
		R.HSplitBottom(5.0f, &Mid1, &Mid2);
		Rect(Mid1);
		Rect(Mid2);
		Bool(R.Inside(Ui.MousePos()));
		F32(R.Center().x);
		F32(R.Center().y);
		Bool(Ui.MouseHovered(&R));
		Bool(Ui.MouseInsideClip());
	}

	Ui.RenderPopupMenus();
	Bool(Ui.IsPopupOpen());
	Bool(Ui.IsPopupHovered());
	Bool(Ui.IsPopupOpen(&L.m_Confirm));
	I32(L.m_Confirm.m_Result);
	I32(L.m_Sel.m_SelectionIndex);
	Bool(L.m_Sel.m_pSelection != nullptr);
	EditState(L.m_Picker.m_State);
	I32(L.m_Picker.m_ColorMode);
	F32(L.m_Picker.m_HsvaColor.x);
	F32(L.m_Picker.m_HsvaColor.y);
	F32(L.m_Picker.m_HsvaColor.z);
	F32(L.m_Picker.m_HsvaColor.a);
	F32(L.m_Picker.m_RgbaColor.r);
	F32(L.m_Picker.m_RgbaColor.g);
	F32(L.m_Picker.m_RgbaColor.b);
	F32(L.m_Picker.m_RgbaColor.a);
	U32(L.m_PickerHsla);
	LineInputState(Ui.m_ActiveValueSelectorState.m_NumberInput);

	Ui.RenderBackButton();
	Ui.OnRenderTooltip();
	CLineInput::RenderCandidates();
	Ui.FinishCheck();
	Ui.ClearHotkeys();
	Id(L, Ui.HotItem());
	Id(L, Ui.NextHotItem());
	Id(L, Ui.ActiveItem());
	Id(L, Ui.m_pLastActiveItem);
	Id(L, CLineInput::GetActiveInput());
	Bool(Ui.CheckMouseLock());
	Bool(Ui.m_MouseSlow);
	I32(g_Config.m_ClBackButtonX);
	I32(g_Config.m_ClBackButtonY);
	G->Swap();
	L.m_Frame++;
	mem_zero(L.m_pInput->m_aPress, sizeof(L.m_pInput->m_aPress));
	Ui.SetMouseSlow(false);
}

std::string OpText(const SOp &Op) { return std::string(Op.m_aB.begin(), Op.m_aB.end()); }

int64_t I64(const int32_t *p) { return (int64_t)(((uint64_t)(uint32_t)p[1] << 32) | (uint32_t)p[0]); }

} // namespace

// stand-ins for base/time.cpp: the test drives the clocks
std::chrono::nanoseconds time_get_nanoseconds() { return std::chrono::nanoseconds(g_ClockNs); }
int64_t time_get() { return g_TimeGet; }
int64_t time_get_impl() { return g_TimeGet; }
void set_new_tick() {}
void str_timestamp(char *buffer, int buffer_size) { snprintf(buffer, buffer_size, "2000-01-01_00-00-00"); }
void str_timestamp_format(char *buffer, int buffer_size, const char *format) { snprintf(buffer, buffer_size, "2000-01-01_00-00-00"); }

// str_time from base/time.cpp (copied verbatim)
int str_time(int64_t centisecs, ETimeFormat format, char *buffer, int buffer_size)
{
	dbg_assert(buffer_size > 0, "Invalid buffer size: %d", buffer_size);

	const int sec = 100;
	const int min = 60 * sec;
	const int hour = 60 * min;
	const int day = 24 * hour;

	if(centisecs < 0)
		centisecs = 0;

	switch(format)
	{
	case ETimeFormat::DAYS:
		if(centisecs >= day)
			return str_format(buffer, buffer_size, "%" PRId64 "d %02" PRId64 ":%02" PRId64 ":%02" PRId64, centisecs / day,
				(centisecs % day) / hour, (centisecs % hour) / min, (centisecs % min) / sec);
		[[fallthrough]];
	case ETimeFormat::HOURS:
		if(centisecs >= hour)
			return str_format(buffer, buffer_size, "%02" PRId64 ":%02" PRId64 ":%02" PRId64, centisecs / hour,
				(centisecs % hour) / min, (centisecs % min) / sec);
		[[fallthrough]];
	case ETimeFormat::MINS:
		return str_format(buffer, buffer_size, "%02" PRId64 ":%02" PRId64, centisecs / min,
			(centisecs % min) / sec);
	case ETimeFormat::HOURS_CENTISECS:
		if(centisecs >= hour)
			return str_format(buffer, buffer_size, "%02" PRId64 ":%02" PRId64 ":%02" PRId64 ".%02" PRId64, centisecs / hour,
				(centisecs % hour) / min, (centisecs % min) / sec, centisecs % sec);
		[[fallthrough]];
	case ETimeFormat::MINS_CENTISECS:
		if(centisecs >= min)
			return str_format(buffer, buffer_size, "%02" PRId64 ":%02" PRId64 ".%02" PRId64, centisecs / min,
				(centisecs % min) / sec, centisecs % sec);
		[[fallthrough]];
	case ETimeFormat::SECS_CENTISECS:
		return str_format(buffer, buffer_size, "%02" PRId64 ".%02" PRId64, (centisecs % min) / sec, centisecs % sec);
	default:
		dbg_assert_failed("Invalid time format: %d", (int)format);
	}
}

IGraphicsBackend *CreateGraphicsBackend(TTranslateFunc &&TranslateFunc)
{
	g_pBackend = new CRecordingBackend();
	return g_pBackend;
}

extern "C" {

// caps: 7 backend flags, canvas w/h; cfg: screen w/h
void cpp_ui_run(const int32_t *pCaps, const int32_t *pCfg, const char *pFontDir, const uint8_t *pProgram, size_t ProgramSize, uint8_t **ppOut, size_t *pOutSize)
{
	g_Log.clear();
	g_FontDir = pFontDir;
	g_ClockNs = 0;
	g_TimeGet = 0;
	g_Fake.m_UseTrianglesAsQuad = pCaps[0];
	g_Fake.m_TileBuffering = pCaps[1];
	g_Fake.m_QuadBuffering = pCaps[2];
	g_Fake.m_TextBuffering = pCaps[3];
	g_Fake.m_QuadContainerBuffering = pCaps[4];
	g_Fake.m_Uses2DTextureArrays = pCaps[5];
	g_Fake.m_TextureArraysSupport = pCaps[6];
	g_Fake.m_CanvasWidth = pCaps[7];
	g_Fake.m_CanvasHeight = pCaps[8];
	g_Fake.m_CutoutLeft = 0;
	g_Fake.m_CutoutRight = 0;

	mem_zero(&g_Config, sizeof(g_Config));
	g_Config.m_GfxScreenWidth = pCfg[0];
	g_Config.m_GfxScreenHeight = pCfg[1];
	g_Config.m_GfxGLMajor = 3;
	g_Config.m_GfxGLMinor = 3;
	g_Config.m_UiMousesens = 200;
	g_Config.m_UiControllerSens = 100;
	g_Config.m_UiSmoothScrollTime = 500;
	g_Config.m_ClBackButton = 0;
	g_Config.m_ClBackButtonX = 5000;
	g_Config.m_ClBackButtonY = 5000;

	static CNullKernel s_NullKernel;
	void *pMem = calloc(1, sizeof(CGraphics_Threaded));
	CGraphics_Threaded *pG = new(pMem) CGraphics_Threaded();
	CKernel::Attach(pG, &s_NullKernel);
	IGraphics *G = pG;
	U32(0xC0000000);
	I32(pG->Init());
	I32(G->ScreenWidth());
	I32(G->ScreenHeight());

	CFontStorage FontStorage;
	CTextKernel TextKernel;
	TextKernel.m_pGraphics = G;
	TextKernel.m_pStorage = &FontStorage;
	IEngineTextRender *pTR = CreateEngineTextRender();
	CKernel::Attach(pTR, &TextKernel);
	pTR->Init();
	ITextRender *T = pTR;
	{
		const std::vector<uint8_t> *pIndex = FontFile(g_FontDir + "/index.json");
		g_IndexJson = pIndex ? std::string(pIndex->begin(), pIndex->end()) : "<missing>";
		U8(T->LoadFonts());
	}

	// the line input statics start like in a fresh process (the Rust side
	// runs every program on a fresh thread for its thread-locals)
	CLineInput::ms_pActiveInput = nullptr;
	CLineInput::ms_ActiveInputPriority = EInputPriority::NONE;
	CLineInput::ms_CompositionWindowPosition = vec2(0.0f, 0.0f);
	CLineInput::ms_CompositionLineHeight = 0.0f;

	memset(g_aClientMem, 0, sizeof(g_aClientMem));
	FakeClient()->m_GlobalTime = 0.0f;
	FakeClient()->m_RenderFrameTime = 0.0001f;

	{
		CFakeInput Input;
		CUiKernel UiKernel;
		UiKernel.m_pGraphics = G;
		UiKernel.m_pTextRender = T;
		UiKernel.m_pInput = &Input;
		std::unique_ptr<CUi> pUi = std::make_unique<CUi>();
		pUi->Init(&UiKernel);
		std::unique_ptr<SLayout> pLayout = std::make_unique<SLayout>();
		SLayout &L = *pLayout;
		L.m_pUi = pUi.get();
		L.m_pInput = &Input;
		for(int i = 0; i < 3; i++)
			L.m_apEl[i] = pUi->GetNewUIElement(0);
		L.m_apEl[3] = pUi->GetNewUIElement(2);
		L.m_Input2.SetHidden(true);
		L.m_Input1.Set("Hello wörld");
		L.m_Input3.SetEmptyText("type here");
		L.m_Input3.SetClipboardLineCallback([](const char *pLine) {
			U32(0x5B000000);
			Str(pLine);
		});
		str_copy(L.m_Msg.m_aMessage, "Hello, this is a popup message that is long enough to wrap.");
		L.m_Msg.DefaultColor(T);
		str_copy(L.m_Msg2.m_aMessage, "Nested error");
		L.m_Msg2.ErrorColor();
		L.m_DropDown.m_SelectionPopupContext.m_pScrollRegion = &L.m_DropDownRegion;
		L.m_Picker.m_HsvaColor = ColorHSVA(0.3f, 0.6f, 0.8f, 1.0f);
		L.m_Picker.m_RgbaColor = color_cast<ColorRGBA>(L.m_Picker.m_HsvaColor);
		L.m_Picker.m_HslaColor = color_cast<ColorHSLA>(L.m_Picker.m_HsvaColor);
		RegisterIds(L);

		for(const SOp &Op : Parse(pProgram, ProgramSize))
		{
			const int32_t *I = Op.m_aI.data();
			const float *F = Op.m_aF.data();
			U32(0xE0000000 | Op.m_Op);
			switch(Op.m_Op)
			{
			case 1: // key state
				Input.m_aKeys[I[0]] = I[1];
				if(I[1])
					Input.m_aPress[I[0]] = true;
				break;
			case 2: // cursor move
				pUi->OnCursorMove(F[0], F[1]);
				break;
			case 3: // input event
			{
				IInput::CEvent Event;
				Event.m_Flags = I[0];
				Event.m_Key = I[1];
				Event.m_InputCount = 0;
				str_copy(Event.m_aText, OpText(Op).c_str());
				Bool(pUi->OnInput(Event));
				break;
			}
			case 4: // touch fingers
			{
				Input.m_vTouch.clear();
				for(size_t i = 0; i + 3 < Op.m_aF.size(); i += 4)
				{
					IInput::CTouchFingerState State;
					State.m_Finger = IInput::CTouchFinger();
					State.m_Position = vec2(F[i], F[i + 1]);
					State.m_Delta = vec2(F[i + 2], F[i + 3]);
					State.m_PressTime = std::chrono::nanoseconds(0);
					Input.m_vTouch.push_back(State);
				}
				break;
			}
			case 5: // clipboard
				Input.m_Clipboard = OpText(Op);
				break;
			case 6: // composition: cursor, selected candidate; text "\n" candidates...
			{
				const std::string All = OpText(Op);
				std::vector<std::string> vParts;
				size_t Begin = 0;
				for(size_t i = 0; i <= All.size(); i++)
				{
					if(i == All.size() || All[i] == '\n')
					{
						vParts.push_back(All.substr(Begin, i - Begin));
						Begin = i + 1;
					}
				}
				Input.m_Composition = vParts[0];
				Input.m_vCandidates.assign(vParts.begin() + 1, vParts.end());
				Input.m_CompositionCursor = I[0];
				Input.m_CandidateSelected = I[1];
				break;
			}
			case 7: // clocks
				FakeClient()->m_GlobalTime = F[0];
				FakeClient()->m_RenderFrameTime = F[1];
				g_TimeGet = I64(I);
				g_ClockNs = I64(I + 2);
				break;
			case 8:
				RunFrame(L, G, T);
				break;
			case 9: // config
				g_Config.m_ClBackButton = I[0];
				g_Config.m_ClBackButtonX = I[1];
				g_Config.m_ClBackButtonY = I[2];
				g_Config.m_UiMousesens = I[3];
				g_Config.m_UiSmoothScrollTime = I[4];
				break;
			case 10:
				pUi->SetEnabled(I[0]);
				break;
			case 11:
				pUi->OnWindowResize();
				break;
			case 12:
			{
				float X = F[0], Y = F[1];
				pUi->ConvertMouseMove(&X, &Y, (IInput::ECursorType)I[0]);
				F32(X);
				F32(Y);
				break;
			}
			case 13:
				pUi->SetMouseSlow(I[0]);
				break;
			case 14: // line input operations outside the UI
			{
				CLineInput *apInputs[] = {&L.m_Input1, &L.m_Input2, &L.m_Input3};
				CLineInput &In = *apInputs[I[0]];
				switch(I[1])
				{
				case 0: In.Set(OpText(Op).c_str()); break;
				case 1: In.Insert(OpText(Op).c_str(), I[2]); break;
				case 2: In.Append(OpText(Op).c_str()); break;
				case 3: In.SetRange(OpText(Op).c_str(), I[2], I[3]); break;
				case 4: In.Clear(); break;
				case 5: In.SelectAll(); break;
				case 6: In.SetCursorOffset(I[2]); break;
				case 7: U64(In.OffsetFromActualToDisplay(I[2])); U64(In.OffsetFromDisplayToActual(I[2])); break;
				case 8:
					if(str_utf8_check(In.GetString()))
						Str(In.GetDisplayedString());
					break;
				}
				LineInputState(In);
				break;
			}
			case 15: // CLineInputNumber
			{
				CLineInputNumber Num;
				switch(I[0])
				{
				case 0: Num.SetInteger(I[1], I[2], I[3]); break;
				case 1: Num.SetInteger64(I64(I + 1), I[3], I[4]); break;
				case 2: Num.SetFloat(F[0]); break;
				case 3: Num.Set(OpText(Op).c_str()); break;
				}
				Str(Num.GetString());
				I32(Num.GetInteger(10));
				I32(Num.GetInteger(16));
				U64(Num.GetInteger64(10));
				U64(Num.GetInteger64(16));
				F32(Num.GetFloat());
				break;
			}
			case 16: // scrollbar scales
			{
				const IScrollbarScale *pScale = I[0] ? (const IScrollbarScale *)&CUi::ms_LogarithmicScrollbarScale : &CUi::ms_LinearScrollbarScale;
				F32(pScale->ToRelative(I[1], I[2], I[3]));
				I32(pScale->ToAbsolute(F[0], I[2], I[3]));
				break;
			}
			default: U32(0xBADBAD00 | Op.m_Op); break;
			}
		}
		if(CLineInput::GetActiveInput())
			CLineInput::GetActiveInput()->Deactivate();
		pUi->OnElementsReset();
		L.m_SecondsText.Reset(T);
		L.m_MillisText.Reset(T);
		pLayout.reset();
		pUi.reset();
	}
	pTR->Shutdown();
	delete pTR;
	G->Swap();
	U32(0xD0000000);
	pG->Shutdown();
	pG->~CGraphics_Threaded();
	free(pMem);
	*ppOut = (uint8_t *)malloc(g_Log.size());
	memcpy(*ppOut, g_Log.data(), g_Log.size());
	*pOutSize = g_Log.size();
}
void cpp_ui_free(uint8_t *p) { free(p); }
}
